//! Exposes `morse-core` to Kotlin.

use std::sync::{Mutex, MutexGuard};

use morse_core::protocol::{ClientMessage, ServerMessage};
use morse_core::{keyer, morse, morse::Symbol};

uniffi::setup_scaffolding!();

#[uniffi::remote(Enum)]
pub enum Symbol {
    Dit,
    Dah,
    LetterGap,
    WordGap,
}

#[uniffi::remote(Enum)]
pub enum ServerMessage {
    Joined {
        channel: String,
        peers: Vec<String>,
    },
    PeerJoined {
        callsign: String,
    },
    PeerLeft {
        callsign: String,
    },
    Signal {
        from: String,
        symbol: Symbol,
        unit_ms: u32,
    },
    Error {
        reason: String,
    },
}

#[derive(Debug, PartialEq, thiserror::Error, uniffi::Error)]
pub enum ProtocolException {
    #[error("{reason}")]
    Invalid { reason: String },
}

impl From<String> for ProtocolException {
    fn from(reason: String) -> Self {
        Self::Invalid { reason }
    }
}

#[uniffi::export]
pub fn min_wpm() -> u32 {
    morse::MIN_WPM
}

#[uniffi::export]
pub fn max_wpm() -> u32 {
    morse::MAX_WPM
}

#[uniffi::export]
pub fn on_ms(symbol: Symbol, unit_ms: u32) -> u32 {
    symbol.on_ms(unit_ms)
}

#[uniffi::export]
pub fn off_ms(symbol: Symbol, unit_ms: u32) -> u32 {
    symbol.off_ms(unit_ms)
}

/// Builds a join message, applying the server's rules for names up front.
#[uniffi::export]
pub fn join_message(callsign: String, channel: String) -> Result<String, ProtocolException> {
    let json = ClientMessage::Join { callsign, channel }.to_json();
    Ok(ClientMessage::from_json(&json)?.to_json())
}

#[uniffi::export]
pub fn signal_message(symbol: Symbol, unit_ms: u32) -> String {
    ClientMessage::Signal { symbol, unit_ms }.to_json()
}

#[uniffi::export]
pub fn parse_server_message(json: &str) -> Result<ServerMessage, ProtocolException> {
    Ok(ServerMessage::from_json(json)?)
}

/// See [`keyer::Keyer`].
#[derive(uniffi::Object)]
pub struct Keyer(Mutex<keyer::Keyer>);

#[uniffi::export]
impl Keyer {
    #[uniffi::constructor]
    pub fn new(wpm: u32) -> Self {
        Self(Mutex::new(keyer::Keyer::new(wpm)))
    }

    pub fn set_wpm(&self, wpm: u32) {
        lock(&self.0).set_wpm(wpm);
    }

    pub fn unit_ms(&self) -> u32 {
        lock(&self.0).unit_ms()
    }

    pub fn press(&self, now: u64) {
        lock(&self.0).press(now);
    }

    pub fn release(&self, now: u64) -> Option<Symbol> {
        lock(&self.0).release(now)
    }

    pub fn tap_dit(&self) {
        lock(&self.0).tap_dit();
    }

    pub fn tap_dah(&self) {
        lock(&self.0).tap_dah();
    }

    pub fn poll(&self, now: u64) -> Option<Symbol> {
        lock(&self.0).poll(now)
    }

    pub fn reset(&self) {
        lock(&self.0).reset();
    }
}

/// See [`morse::Decoder`].
#[derive(Default, uniffi::Object)]
pub struct Decoder(Mutex<morse::Decoder>);

#[uniffi::export]
impl Decoder {
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&self, symbol: Symbol) -> Option<String> {
        lock(&self.0).push(symbol)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("no code panics while holding the lock")
}
