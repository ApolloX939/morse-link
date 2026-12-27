use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use morse_core::morse::Symbol;
use morse_core::protocol::{ClientMessage, ServerMessage};
use morse_core::secure::{Handshake, PrivateKey, PublicKey, SecureChannel};
use morse_server::{Timing, app};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

const PATIENCE: Duration = Duration::from_secs(5);

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Where a test server is, and the key that phones expect it to have.
struct Server {
    url: String,
    key: PublicKey,
}

async fn start(timing: Timing) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let private = PrivateKey::generate();
    let key = private.public();
    tokio::spawn(async move { axum::serve(listener, app(timing, private)).await.unwrap() });
    Server { url, key }
}

async fn open(server: &Server) -> Socket {
    connect_async(&server.url).await.unwrap().0
}

/// The next message, or `None` once the connection has closed.
async fn receive(socket: &mut Socket) -> Option<Message> {
    loop {
        match timeout(PATIENCE, socket.next())
            .await
            .expect("server went quiet")
        {
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(Message::Close(_)) | Err(_)) | None => return None,
            Some(Ok(message)) => return Some(message),
        }
    }
}

struct Phone {
    socket: Socket,
    channel: SecureChannel,
}

impl Phone {
    async fn connect(server: &Server) -> Self {
        let mut socket = open(server).await;
        let (handshake, hello) = Handshake::start(&server.key).unwrap();
        socket.send(Message::binary(hello)).await.unwrap();
        let reply = receive(&mut socket).await.expect("a handshake reply");
        let channel = handshake.finish(&reply.into_data()).unwrap();
        Self { socket, channel }
    }

    /// Connects, joins, and returns the callsigns already in the channel.
    async fn join(server: &Server, callsign: &str, channel: &str) -> (Self, Vec<String>) {
        let mut phone = Self::connect(server).await;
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
        let sealed = self.channel.encrypt(text).unwrap();
        self.socket.send(Message::binary(sealed)).await.unwrap();
    }

    /// The next server message, or `None` once the connection has closed.
    async fn next(&mut self) -> Option<ServerMessage> {
        let sealed = receive(&mut self.socket).await?;
        let text = self.channel.decrypt(&sealed.into_data()).unwrap();
        Some(ServerMessage::from_json(&text).unwrap())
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
    let server = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&server, "A", "lobby").await;
    let (mut b, _) = Phone::join(&server, "B", "lobby").await;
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
    let server = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&server, "A", "lobby").await;
    let (mut b, _) = Phone::join(&server, "B", "lobby").await;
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
    let server = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&server, "A", "one").await;
    let (mut b, _) = Phone::join(&server, "B", "one").await;
    let (mut c, peers) = Phone::join(&server, "C", "two").await;
    assert!(peers.is_empty());
    a.send(signal(Symbol::Dit)).await;
    assert_eq!(b.next().await, heard("A", Symbol::Dit));
    // The first thing C hears is D, so A's signal never reached C.
    let _d = Phone::join(&server, "D", "two").await;
    assert_eq!(
        c.next().await,
        Some(ServerMessage::PeerJoined {
            callsign: "D".into()
        })
    );
}

#[tokio::test]
async fn announces_arrivals_and_departures() {
    let server = start(Timing::default()).await;
    let (mut a, peers) = Phone::join(&server, "A", "lobby").await;
    assert!(peers.is_empty());
    let (b, peers) = Phone::join(&server, "B", "lobby").await;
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
    let server = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&server, "A", "lobby").await;
    let (b, _) = Phone::join(&server, "B", "lobby").await;
    a.next().await;

    let mut copy = Phone::connect(&server).await;
    copy.send_join("b", "lobby").await;
    assert!(matches!(
        copy.next().await,
        Some(ServerMessage::Error { .. })
    ));
    assert_eq!(copy.next().await, None);

    Phone::join(&server, "B", "elsewhere").await;
    drop(b);
    assert_eq!(
        a.next().await,
        Some(ServerMessage::PeerLeft {
            callsign: "B".into()
        })
    );
    Phone::join(&server, "B", "lobby").await;
}

#[tokio::test]
async fn must_join_before_signaling() {
    let server = start(Timing::default()).await;
    let mut phone = Phone::connect(&server).await;
    phone.send(signal(Symbol::Dit)).await;
    assert!(matches!(
        phone.next().await,
        Some(ServerMessage::Error { .. })
    ));
    assert_eq!(phone.next().await, None);
}

#[tokio::test]
async fn a_bad_message_gets_an_error_and_disconnects_only_its_sender() {
    let server = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&server, "A", "lobby").await;
    let (mut b, _) = Phone::join(&server, "B", "lobby").await;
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
    let server = start(Timing {
        ping_every: Duration::from_millis(50),
        give_up_after: Duration::from_millis(500),
    })
    .await;
    let (mut a, _) = Phone::join(&server, "A", "lobby").await;
    // B is never polled again, so it never answers a ping.
    let (_b, _) = Phone::join(&server, "B", "lobby").await;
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

#[tokio::test]
async fn refuses_phones_that_do_not_encrypt() {
    let server = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&server, "A", "lobby").await;
    let join = ClientMessage::Join {
        callsign: "PLAIN".into(),
        channel: "lobby".into(),
    };
    for message in [
        Message::text(join.to_json()),
        Message::binary(join.to_json()),
    ] {
        let mut socket = open(&server).await;
        socket.send(message).await.unwrap();
        assert_eq!(receive(&mut socket).await, None);
    }
    // A hears nothing about them before the next real phone arrives.
    let _b = Phone::join(&server, "B", "lobby").await;
    assert_eq!(
        a.next().await,
        Some(ServerMessage::PeerJoined {
            callsign: "B".into()
        })
    );
}

#[tokio::test]
async fn refuses_phones_that_expect_another_server_key() {
    let server = start(Timing::default()).await;
    let (_, hello) = Handshake::start(&PrivateKey::generate().public()).unwrap();
    let mut socket = open(&server).await;
    socket.send(Message::binary(hello)).await.unwrap();
    assert_eq!(receive(&mut socket).await, None);
}

#[tokio::test]
async fn hangs_up_on_phones_that_never_start_the_handshake() {
    let server = start(Timing {
        ping_every: Duration::from_millis(50),
        give_up_after: Duration::from_millis(200),
    })
    .await;
    let mut socket = open(&server).await;
    assert_eq!(receive(&mut socket).await, None);
}

#[tokio::test]
async fn a_message_that_cannot_be_decrypted_ends_the_connection() {
    let server = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&server, "A", "lobby").await;
    a.socket.send(Message::binary(vec![7; 40])).await.unwrap();
    assert!(matches!(a.next().await, Some(ServerMessage::Error { .. })));
    assert_eq!(a.next().await, None);
}

/// Hanging up right away would make the phone's next message, such as an answer
/// to a ping, reset the connection and discard the reason.
#[tokio::test]
async fn the_reason_survives_if_the_phone_is_still_sending() {
    let server = start(Timing::default()).await;
    let (mut a, _) = Phone::join(&server, "A", "lobby").await;
    a.send_text("garbage").await;
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        a.send_text("more").await;
    }
    assert!(matches!(a.next().await, Some(ServerMessage::Error { .. })));
}
