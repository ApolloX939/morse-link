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
use morse_core::secure::{self, PrivateKey, SecureChannel};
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
    key: Arc<PrivateKey>,
    timing: Timing,
}

/// A connected phone, after the handshake.
struct Phone {
    socket: WebSocket,
    channel: SecureChannel,
}

/// The relay, with its WebSocket endpoint at `/ws`.
pub fn app(timing: Timing, key: PrivateKey) -> Router {
    let hub = Arc::default();
    let key = Arc::new(key);
    Router::new()
        .route("/ws", get(connect))
        .with_state(App { hub, key, timing })
}

async fn connect(State(app): State<App>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(MAX_MESSAGE_BYTES)
        .on_upgrade(async move |socket| {
            let patience = app.timing.give_up_after;
            // Without a handshake there is no safe way to explain, so just hang up.
            let Ok(Some(mut phone)) = timeout(patience, Phone::accept(socket, &app.key)).await
            else {
                return;
            };
            if let Err(reason) = serve(&mut phone, &app).await {
                // The phone may already be gone, so failing to tell it is fine.
                let _ = timeout(patience, async {
                    phone.send(&ServerMessage::Error { reason }).await?;
                    phone.socket.send(Message::Close(None)).await.ok()?;
                    // Hanging up with messages unread could discard the reason.
                    while let Some(Ok(_)) = phone.socket.recv().await {}
                    Some(())
                })
                .await;
            }
        })
}

/// Runs one phone's session. `Err` holds a reason to report to that phone.
async fn serve(phone: &mut Phone, app: &App) -> Result<(), String> {
    let Timing {
        ping_every,
        give_up_after,
    } = app.timing;

    let deadline = Instant::now() + give_up_after;
    let Ok(first) = timeout_at(deadline, phone.next_message()).await else {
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
        // A dead connection can block sends, so they share the deadline.
        let sent = tokio::select! {
            incoming = phone.socket.recv() => {
                let Some(Ok(frame)) = incoming else { return Ok(()) };
                deadline = Instant::now() + give_up_after;
                match phone.open(frame)? {
                    Some(ClientMessage::Signal { symbol, unit_ms }) => {
                        seat.signal(symbol, unit_ms);
                    }
                    Some(ClientMessage::Join { .. }) => return Err("already joined".into()),
                    None => {}
                }
                continue;
            }
            message = seat.next() => match message {
                Some(message) => timeout_at(deadline, phone.send(&message)).await,
                None => return Err("connection is too slow".into()),
            },
            _ = ping.tick() => {
                let ping = Message::Ping(Default::default());
                timeout_at(deadline, async { phone.socket.send(ping).await.ok() }).await
            }
            () = sleep_until(deadline) => return Ok(()),
        };
        let Ok(Some(())) = sent else { return Ok(()) };
    }
}

impl Phone {
    /// Performs the handshake, or returns `None` if the phone gets it wrong.
    async fn accept(mut socket: WebSocket, key: &PrivateKey) -> Option<Self> {
        while let Some(Ok(frame)) = socket.recv().await {
            match frame {
                Message::Binary(hello) => {
                    let (channel, reply) = secure::accept(key, &hello).ok()?;
                    socket.send(Message::Binary(reply.into())).await.ok()?;
                    return Some(Self { socket, channel });
                }
                Message::Ping(_) | Message::Pong(_) => {}
                Message::Text(_) | Message::Close(_) => return None,
            }
        }
        None
    }

    /// The next protocol message, or `None` once the phone disconnects.
    async fn next_message(&mut self) -> Result<Option<ClientMessage>, String> {
        while let Some(Ok(frame)) = self.socket.recv().await {
            if let Some(message) = self.open(frame)? {
                return Ok(Some(message));
            }
        }
        Ok(None)
    }

    /// Decrypts a frame. Pings, pongs, and close frames carry no message.
    fn open(&mut self, frame: Message) -> Result<Option<ClientMessage>, String> {
        match frame {
            Message::Binary(sealed) => {
                let json = self.channel.decrypt(&sealed).map_err(|e| e.to_string())?;
                ClientMessage::from_json(&json).map(Some)
            }
            Message::Text(_) => Err("messages must be encrypted".into()),
            _ => Ok(None),
        }
    }

    /// Returns `None` if the message could not be sent.
    async fn send(&mut self, message: &ServerMessage) -> Option<()> {
        let sealed = self.channel.encrypt(&message.to_json()).ok()?;
        self.socket.send(Message::Binary(sealed.into())).await.ok()
    }
}
