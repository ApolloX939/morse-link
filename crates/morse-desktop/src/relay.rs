//! Stays connected to a channel on the relay server, from a thread of its own.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use morse_core::protocol::{ClientMessage, ServerMessage};
use morse_core::secure::{Handshake, PublicKey, SecureChannel};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{Instant, interval, sleep, timeout, timeout_at};
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

/// The public key of the server this app is built for.
const SERVER_KEY: &str = include_str!("../../../server.pub");

const WRONG_KEY: &str = "This server doesn't have the key this app was built for";
const NOT_UNDERSTOOD: &str = "The server sent something this app doesn't understand";
const SILENT: &str = "The server stopped responding";
const CLOSED: &str = "The server closed the connection";

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub retry_after: Duration,
    /// How long to wait for a connection, and for its handshake.
    pub patience: Duration,
    /// Pings reveal a dead connection that would otherwise look idle.
    pub ping_every: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            retry_after: Duration::from_secs(3),
            patience: Duration::from_secs(10),
            ping_every: Duration::from_secs(15),
        }
    }
}

/// State of the connection to the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    Offline,
    Connecting,
    Online,
    Retrying(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Link(Link),
    Message(ServerMessage),
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Connects, and reconnects after any failure, until dropped.
#[derive(Debug)]
pub struct Relay {
    outgoing: UnboundedSender<ClientMessage>,
    events: mpsc::Receiver<Event>,
}

impl Relay {
    pub fn connect(url: String, join: ClientMessage) -> Self {
        let key = PublicKey::from_hex(SERVER_KEY).expect("server.pub holds a key");
        Self::connect_to(url, key, join, Timing::default())
    }

    pub fn connect_to(url: String, key: PublicKey, join: ClientMessage, timing: Timing) -> Self {
        let (outgoing, mut orders) = unbounded_channel();
        let (sender, events) = mpsc::channel();
        thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let runtime = match runtime {
                Ok(runtime) => runtime,
                Err(e) => {
                    let _ = sender.send(Event::Link(Link::Retrying(e.to_string())));
                    return;
                }
            };
            let line = Line {
                url,
                key,
                join,
                timing,
                events: sender,
            };
            runtime.block_on(line.keep_open(&mut orders));
        });
        Self { outgoing, events }
    }

    /// Sends a message, or drops it unless online.
    pub fn send(&self, message: ClientMessage) {
        // The thread only ends when this is dropped.
        let _ = self.outgoing.send(message);
    }

    pub fn next_event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

/// Everything needed to connect.
struct Line {
    url: String,
    key: PublicKey,
    join: ClientMessage,
    timing: Timing,
    events: mpsc::Sender<Event>,
}

impl Line {
    async fn keep_open(&self, orders: &mut UnboundedReceiver<ClientMessage>) {
        loop {
            self.report(Event::Link(Link::Connecting));
            let Some(reason) = self.session(orders).await else {
                return;
            };
            self.report(Event::Link(Link::Retrying(reason)));
            if while_open(orders, sleep(self.timing.retry_after))
                .await
                .is_none()
            {
                return;
            }
        }
    }

    /// Runs one connection and returns why it ended, or `None` if no longer wanted.
    async fn session(&self, orders: &mut UnboundedReceiver<ClientMessage>) -> Option<String> {
        let (mut socket, mut channel) = match while_open(orders, self.open()).await? {
            Ok(open) => open,
            Err(reason) => return Some(reason),
        };
        let mut joined = false;
        let mut pings = interval(self.timing.ping_every);
        let mut heard = Instant::now();
        loop {
            let silent_at = heard + self.timing.ping_every * 2;
            tokio::select! {
                order = orders.recv() => {
                    let Some(message) = order else {
                        let _ = timeout(Duration::from_secs(1), socket.close(None)).await;
                        return None;
                    };
                    if joined && let Err(reason) = send(&mut socket, &mut channel, &message).await {
                        return Some(reason);
                    }
                }
                _ = pings.tick() => {
                    if let Err(e) = socket.send(Message::Ping(Default::default())).await {
                        return Some(explain(&e));
                    }
                }
                incoming = timeout_at(silent_at, socket.next()) => {
                    let sealed = match incoming {
                        Err(_) => return Some(SILENT.into()),
                        Ok(None | Some(Ok(Message::Close(_)))) => return Some(CLOSED.into()),
                        Ok(Some(Err(e))) => return Some(explain(&e)),
                        Ok(Some(Ok(message))) => message,
                    };
                    heard = Instant::now();
                    if !sealed.is_binary() {
                        continue;
                    }
                    let message = channel
                        .decrypt(&sealed.into_data())
                        .map_err(|e| e.to_string())
                        .and_then(|json| ServerMessage::from_json(&json));
                    match message {
                        Err(_) => return Some(NOT_UNDERSTOOD.into()),
                        Ok(ServerMessage::Error { reason }) => return Some(reason),
                        Ok(message) => {
                            if matches!(message, ServerMessage::Joined { .. }) {
                                joined = true;
                                self.report(Event::Link(Link::Online));
                            }
                            self.report(Event::Message(message));
                        }
                    }
                }
            }
        }
    }

    /// Connects, sets up encryption, and asks to join.
    async fn open(&self) -> Result<(Socket, SecureChannel), String> {
        let deadline = Instant::now() + self.timing.patience;
        let (mut socket, _) = timeout_at(deadline, connect_async(&self.url))
            .await
            .map_err(|_| "The server didn't answer")?
            .map_err(|e| explain(&e))?;
        let (handshake, hello) = Handshake::start(&self.key).map_err(|e| e.to_string())?;
        socket
            .send(Message::binary(hello))
            .await
            .map_err(|e| explain(&e))?;
        let reply = loop {
            match timeout_at(deadline, socket.next()).await {
                Err(_) => return Err(SILENT.into()),
                Ok(Some(Ok(Message::Binary(reply)))) => break reply,
                Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
                Ok(_) => return Err(WRONG_KEY.into()),
            }
        };
        let mut channel = handshake.finish(&reply).map_err(|_| WRONG_KEY)?;
        send(&mut socket, &mut channel, &self.join).await?;
        Ok((socket, channel))
    }

    fn report(&self, event: Event) {
        // Nobody listens anymore if the connection is being closed.
        let _ = self.events.send(event);
    }
}

async fn send(
    socket: &mut Socket,
    channel: &mut SecureChannel,
    message: &ClientMessage,
) -> Result<(), String> {
    let sealed = channel
        .encrypt(&message.to_json())
        .map_err(|e| e.to_string())?;
    let sent = socket.send(Message::binary(sealed)).await;
    sent.map_err(|e| explain(&e))
}

/// Waits for `work`, dropping orders meanwhile. Returns `None` once no longer wanted.
async fn while_open<T>(
    orders: &mut UnboundedReceiver<ClientMessage>,
    work: impl Future<Output = T>,
) -> Option<T> {
    tokio::pin!(work);
    loop {
        tokio::select! {
            result = &mut work => return Some(result),
            order = orders.recv() => { order?; }
        }
    }
}

fn explain(error: &tungstenite::Error) -> String {
    match error {
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => CLOSED.into(),
        tungstenite::Error::Io(e) => e.to_string(),
        other => other.to_string(),
    }
}
