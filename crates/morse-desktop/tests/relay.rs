//! Connects to the real server.

use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use morse_core::morse::Symbol;
use morse_core::protocol::{ClientMessage, ServerMessage};
use morse_core::secure::PrivateKey;
use morse_desktop::relay::{Event, Link, Relay, Timing};
use morse_desktop::station::Station;

const PATIENCE: Duration = Duration::from_secs(10);

fn timing() -> Timing {
    Timing {
        retry_after: Duration::from_millis(50),
        patience: Duration::from_secs(2),
        ping_every: Duration::from_secs(1),
    }
}

/// Runs a server until the test ends, and returns its port and private key.
fn start_server() -> (u16, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let key = PrivateKey::generate();
    let hex = key.to_hex();
    listener.set_nonblocking(true).unwrap();
    thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            let app = morse_server::app(morse_server::Timing::default(), key);
            axum::serve(listener, app).await.unwrap();
        });
    });
    (port, hex)
}

fn connect(port: u16, key: &str, callsign: &str) -> Relay {
    Relay::connect_to(
        format!("ws://127.0.0.1:{port}/ws"),
        PrivateKey::from_hex(key).unwrap().public(),
        ClientMessage::join(callsign, "test").unwrap(),
        timing(),
    )
}

fn wait_for(relay: &Relay, wanted: impl Fn(&Event) -> bool) -> Event {
    let limit = Instant::now() + PATIENCE;
    let mut seen = Vec::new();
    while Instant::now() < limit {
        match relay.next_event() {
            Some(event) if wanted(&event) => return event,
            Some(event) => seen.push(event),
            None => thread::sleep(Duration::from_millis(2)),
        }
    }
    panic!("it never came, only {seen:?}");
}

fn failure(relay: &Relay) -> String {
    match wait_for(relay, |e| matches!(e, Event::Link(Link::Retrying(_)))) {
        Event::Link(Link::Retrying(reason)) => reason,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn two_stations_hear_each_other() {
    let (port, key) = start_server();
    let mut a = Station::new(None, Box::new(|_, _, _| {}));
    let mut b = Station::new(None, Box::new(|_, _, _| {}));
    a.use_relay(connect(port, &key, "A"));
    b.use_relay(connect(port, &key, "B"));

    let start = Instant::now();
    let now = || start.elapsed().as_millis() as u64 + 1_000;
    let run_until =
        |a: &mut Station, b: &mut Station, done: &dyn Fn(&Station, &Station) -> bool| {
            let limit = Instant::now() + PATIENCE;
            while !done(a, b) {
                assert!(Instant::now() < limit, "{:?} {:?}", a.link(), b.link());
                a.tick(now());
                b.tick(now());
                thread::sleep(Duration::from_millis(2));
            }
        };
    run_until(&mut a, &mut b, &|a, b| {
        a.peers() == ["B"] && b.peers() == ["A"]
    });

    a.hold(true, now());
    thread::sleep(Duration::from_millis(50));
    a.hold(false, now());
    run_until(&mut a, &mut b, &|_, b| !b.lines().is_empty());
    assert_eq!(b.lines()[0].from.as_deref(), Some("A"));
    assert_eq!(b.lines()[0].text, "E");

    a.turn_network(false);
    run_until(&mut a, &mut b, &|_, b| b.peers().is_empty());
}

#[test]
fn reports_a_server_with_another_key() {
    let (port, _) = start_server();
    let other = PrivateKey::generate().to_hex();
    let reason = failure(&connect(port, &other, "A"));
    assert!(reason.contains("doesn't have the key"), "{reason}");
}

#[test]
fn keeps_trying_until_the_server_is_there() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let relay = connect(port, &PrivateKey::generate().to_hex(), "A");
    failure(&relay);
    wait_for(&relay, |e| *e == Event::Link(Link::Connecting));
    failure(&relay);
}

/// Also proves that the cryptography for `wss` is set up.
#[test]
fn reports_a_server_without_tls() {
    let (port, key) = start_server();
    let relay = Relay::connect_to(
        format!("wss://127.0.0.1:{port}/ws"),
        PrivateKey::from_hex(&key).unwrap().public(),
        ClientMessage::join("A", "test").unwrap(),
        timing(),
    );
    failure(&relay);
}

#[test]
fn drops_messages_sent_before_joining() {
    let (port, key) = start_server();
    let b = connect(port, &key, "B");
    wait_for(&b, |e| *e == Event::Link(Link::Online));
    let a = connect(port, &key, "A");
    let signal = |unit_ms| ClientMessage::Signal {
        symbol: Symbol::Dit,
        unit_ms,
    };
    a.send(signal(50));
    wait_for(&a, |e| *e == Event::Link(Link::Online));
    a.send(signal(60));
    let heard = wait_for(&b, |e| {
        matches!(e, Event::Message(ServerMessage::Signal { .. }))
    });
    assert!(matches!(
        heard,
        Event::Message(ServerMessage::Signal { unit_ms: 60, .. })
    ));
}
