//! Relays Morse signals between phones in the same channel.

mod hub;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::routing::get;
use morse_core::protocol::{ClientMessage, ServerMessage};
use tokio::time::{Instant, interval, sleep_until, timeout, timeout_at};

use hub::Hub;

/// Real messages are far smaller than this.
const MAX_MESSAGE_BYTES: usize = 4096;

/// How the server notices phones that vanished without disconnecting.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub ping_every: Duration,
    pub give_up_after: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            ping_every: Duration::from_secs(15),
            give_up_after: Duration::from_secs(40),
        }
    }
}

#[derive(Clone)]
struct App {
    hub: Arc<Hub>,
    timing: Timing,
}

/// The relay, with its WebSocket endpoint at `/ws`.
pub fn app(timing: Timing) -> Router {
    let hub = Arc::default();
    Router::new()
        .route("/ws", get(connect))
        .with_state(App { hub, timing })
}

async fn connect(State(app): State<App>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(MAX_MESSAGE_BYTES)
        .on_upgrade(async move |mut socket| {
            if let Err(reason) = serve(&mut socket, &app).await {
                let error = Message::text(ServerMessage::Error { reason }.to_json());
                // The phone may already be gone, so failing to tell it is fine.
                let _ = timeout(app.timing.give_up_after, async {
                    socket.send(error).await?;
                    socket.send(Message::Close(None)).await
                })
                .await;
            }
        })
}

/// Runs one phone's session. `Err` holds a reason to report to that phone.
async fn serve(socket: &mut WebSocket, app: &App) -> Result<(), String> {
    let Timing {
        ping_every,
        give_up_after,
    } = app.timing;

    let deadline = Instant::now() + give_up_after;
    let Ok(first) = timeout_at(deadline, next_message(socket)).await else {
        return Err("timed out waiting for join".into());
    };
    let (callsign, channel) = match first? {
        Some(ClientMessage::Join { callsign, channel }) => (callsign, channel),
        Some(_) => return Err("join a channel first".into()),
        None => return Ok(()),
    };
    let mut seat = app.hub.join(&callsign, &channel)?;

    let mut ping = interval(ping_every);
    let mut deadline = Instant::now() + give_up_after;
    loop {
        let outgoing = tokio::select! {
            incoming = socket.recv() => {
                let Some(Ok(frame)) = incoming else { return Ok(()) };
                deadline = Instant::now() + give_up_after;
                match parse(frame)? {
                    Some(ClientMessage::Signal { symbol, unit_ms }) => {
                        seat.signal(symbol, unit_ms);
                    }
                    Some(ClientMessage::Join { .. }) => return Err("already joined".into()),
                    None => {}
                }
                continue;
            }
            message = seat.next() => match message {
                Some(message) => Message::text(message.to_json()),
                None => return Err("connection is too slow".into()),
            },
            _ = ping.tick() => Message::Ping(Default::default()),
            () = sleep_until(deadline) => return Ok(()),
        };
        // A dead connection can block sends, so they share the deadline.
        match timeout_at(deadline, socket.send(outgoing)).await {
            Ok(Ok(())) => {}
            _ => return Ok(()),
        }
    }
}

/// The next protocol message, or `None` once the phone disconnects.
async fn next_message(socket: &mut WebSocket) -> Result<Option<ClientMessage>, String> {
    while let Some(Ok(frame)) = socket.recv().await {
        if let Some(message) = parse(frame)? {
            return Ok(Some(message));
        }
    }
    Ok(None)
}

/// Pings, pongs, and close frames carry no protocol message.
fn parse(frame: Message) -> Result<Option<ClientMessage>, String> {
    match frame {
        Message::Text(text) => ClientMessage::from_json(&text).map(Some),
        Message::Binary(_) => Err("binary messages are not supported".into()),
        _ => Ok(None),
    }
}
