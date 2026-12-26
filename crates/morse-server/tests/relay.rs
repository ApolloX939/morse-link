use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use morse_core::morse::Symbol;
use morse_core::protocol::{ClientMessage, ServerMessage};
use morse_server::{Timing, app};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

const PATIENCE: Duration = Duration::from_secs(5);

async fn start(timing: Timing) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app(timing)).await.unwrap() });
    url
}

struct Phone(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Phone {
    async fn connect(url: &str) -> Self {
        Self(connect_async(url).await.unwrap().0)
    }

    /// Connects, joins, and returns the callsigns already in the channel.
    async fn join(url: &str, callsign: &str, channel: &str) -> (Self, Vec<String>) {
        let mut phone = Self::connect(url).await;
        phone.send_join(callsign, channel).await;
        match phone.next().await {
            Some(ServerMessage::Joined { peers, .. }) => (phone, peers),
            other => panic!("expected joined, got {other:?}"),
        }
    }

    async fn send_join(&mut self, callsign: &str, channel: &str) {
        let (callsign, channel) = (callsign.into(), channel.into());
        self.send(ClientMessage::Join { callsign, channel }).await;
    }

    async fn send(&mut self, message: ClientMessage) {
        self.send_text(&message.to_json()).await;
    }

    async fn send_text(&mut self, text: &str) {
        self.0.send(Message::text(text)).await.unwrap();
    }

    /// The next server message, or `None` once the connection has closed.
    async fn next(&mut self) -> Option<ServerMessage> {
        loop {
            match timeout(PATIENCE, self.0.next())
                .await
                .expect("server went quiet")
            {
                Some(Ok(Message::Text(text))) => {
                    return Some(ServerMessage::from_json(&text).unwrap());
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                _ => return None,
            }
        }
    }
}

fn signal(symbol: Symbol) -> ClientMessage {
    ClientMessage::Signal {
        symbol,
        unit_ms: 60,
    }
}

fn heard(from: &str, symbol: Symbol) -> Option<ServerMessage> {
    Some(ServerMessage::Signal {
        from: from.into(),
        symbol,
        unit_ms: 60,
    })
}

#[tokio::test]
async fn relays_signals_in_order_to_others_in_the_channel() {
    let url = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&url, "A", "lobby").await;
    let (mut b, _) = Phone::join(&url, "B", "lobby").await;
    let symbols = [Symbol::Dit, Symbol::Dah, Symbol::LetterGap, Symbol::WordGap];
    for symbol in symbols {
        a.send(signal(symbol)).await;
    }
    for symbol in symbols {
        assert_eq!(b.next().await, heard("A", symbol));
    }
}

#[tokio::test]
async fn sender_does_not_hear_an_echo() {
    let url = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&url, "A", "lobby").await;
    let (mut b, _) = Phone::join(&url, "B", "lobby").await;
    assert_eq!(
        a.next().await,
        Some(ServerMessage::PeerJoined {
            callsign: "B".into()
        })
    );
    a.send(signal(Symbol::Dit)).await;
    assert_eq!(b.next().await, heard("A", Symbol::Dit));
    b.send(signal(Symbol::Dah)).await;
    assert_eq!(a.next().await, heard("B", Symbol::Dah));
}

#[tokio::test]
async fn channels_are_separate() {
    let url = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&url, "A", "one").await;
    let (mut b, _) = Phone::join(&url, "B", "one").await;
    let (mut c, peers) = Phone::join(&url, "C", "two").await;
    assert!(peers.is_empty());
    a.send(signal(Symbol::Dit)).await;
    assert_eq!(b.next().await, heard("A", Symbol::Dit));
    // The first thing C hears is D, so A's signal never reached C.
    let _d = Phone::join(&url, "D", "two").await;
    assert_eq!(
        c.next().await,
        Some(ServerMessage::PeerJoined {
            callsign: "D".into()
        })
    );
}

#[tokio::test]
async fn announces_arrivals_and_departures() {
    let url = start(Timing::default()).await;
    let (mut a, peers) = Phone::join(&url, "A", "lobby").await;
    assert!(peers.is_empty());
    let (b, peers) = Phone::join(&url, "B", "lobby").await;
    assert_eq!(peers, ["A"]);
    assert_eq!(
        a.next().await,
        Some(ServerMessage::PeerJoined {
            callsign: "B".into()
        })
    );
    drop(b);
    assert_eq!(
        a.next().await,
        Some(ServerMessage::PeerLeft {
            callsign: "B".into()
        })
    );
}

#[tokio::test]
async fn a_callsign_is_unique_within_a_channel_until_its_owner_leaves() {
    let url = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&url, "A", "lobby").await;
    let (b, _) = Phone::join(&url, "B", "lobby").await;
    a.next().await;

    let mut copy = Phone::connect(&url).await;
    copy.send_join("b", "lobby").await;
    assert!(matches!(
        copy.next().await,
        Some(ServerMessage::Error { .. })
    ));
    assert_eq!(copy.next().await, None);

    Phone::join(&url, "B", "elsewhere").await;
    drop(b);
    assert_eq!(
        a.next().await,
        Some(ServerMessage::PeerLeft {
            callsign: "B".into()
        })
    );
    Phone::join(&url, "B", "lobby").await;
}

#[tokio::test]
async fn must_join_before_signaling() {
    let url = start(Timing::default()).await;
    let mut phone = Phone::connect(&url).await;
    phone.send(signal(Symbol::Dit)).await;
    assert!(matches!(
        phone.next().await,
        Some(ServerMessage::Error { .. })
    ));
    assert_eq!(phone.next().await, None);
}

#[tokio::test]
async fn a_bad_message_gets_an_error_and_disconnects_only_its_sender() {
    let url = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&url, "A", "lobby").await;
    let (mut b, _) = Phone::join(&url, "B", "lobby").await;
    a.next().await;
    b.send_text("garbage").await;
    assert!(matches!(b.next().await, Some(ServerMessage::Error { .. })));
    assert_eq!(b.next().await, None);
    assert_eq!(
        a.next().await,
        Some(ServerMessage::PeerLeft {
            callsign: "B".into()
        })
    );
}

#[tokio::test]
async fn drops_phones_that_stop_answering_pings() {
    let url = start(Timing {
        ping_every: Duration::from_millis(50),
        give_up_after: Duration::from_millis(500),
    })
    .await;
    let (mut a, _) = Phone::join(&url, "A", "lobby").await;
    // B is never polled again, so it never answers a ping.
    let (_b, _) = Phone::join(&url, "B", "lobby").await;
    assert_eq!(
        a.next().await,
        Some(ServerMessage::PeerJoined {
            callsign: "B".into()
        })
    );
    assert_eq!(
        a.next().await,
        Some(ServerMessage::PeerLeft {
            callsign: "B".into()
        })
    );
}
