//! Exposes `morse-core` to Kotlin.

mod training;

use std::sync::{Mutex, MutexGuard};

use morse_core::protocol::{ClientMessage, ServerMessage};
use morse_core::secure::{self, PublicKey, SecureError};
use morse_core::{keyer, morse, morse::Symbol};

uniffi::setup_scaffolding!();

/// The public key of the server this app is built for.
const SERVER_KEY: &str = include_str!("../../../server.pub");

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

impl From<SecureError> for ProtocolException {
    fn from(error: SecureError) -> Self {
        error.to_string().into()
    }
}

#[uniffi::export]
pub fn built_in_server_key() -> String {
    SERVER_KEY.trim().to_owned()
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
    Ok(ClientMessage::join(&callsign, &channel)?.to_json())
}

#[uniffi::export]
pub fn signal_message(symbol: Symbol, unit_ms: u32) -> String {
    ClientMessage::Signal { symbol, unit_ms }.to_json()
}

#[uniffi::export]
pub fn parse_server_message(json: &str) -> Result<ServerMessage, ProtocolException> {
    Ok(ServerMessage::from_json(json)?)
}

/// See [`secure::Handshake`].
#[derive(uniffi::Object)]
pub struct Handshake {
    hello: Vec<u8>,
    /// Empty once finished.
    state: Mutex<Option<secure::Handshake>>,
}

#[uniffi::export]
impl Handshake {
    #[uniffi::constructor]
    pub fn new(server_key: &str) -> Result<Self, ProtocolException> {
        let (state, hello) = secure::Handshake::start(&PublicKey::from_hex(server_key)?)?;
        let state = Mutex::new(Some(state));
        Ok(Self { hello, state })
    }

    /// The first message to send to the server.
    pub fn hello(&self) -> Vec<u8> {
        self.hello.clone()
    }

    /// Takes the server's reply. Works only once.
    pub fn finish(&self, reply: Vec<u8>) -> Result<SecureChannel, ProtocolException> {
        let state = lock(&self.state)
            .take()
            .ok_or(SecureError::HandshakeFailed)?;
        Ok(SecureChannel(Mutex::new(state.finish(&reply)?)))
    }
}

/// See [`secure::SecureChannel`].
#[derive(uniffi::Object)]
pub struct SecureChannel(Mutex<secure::SecureChannel>);

#[uniffi::export]
impl SecureChannel {
    pub fn encrypt(&self, text: &str) -> Result<Vec<u8>, ProtocolException> {
        Ok(lock(&self.0).encrypt(text)?)
    }

    pub fn decrypt(&self, sealed: Vec<u8>) -> Result<String, ProtocolException> {
        Ok(lock(&self.0).decrypt(&sealed)?)
    }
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

    pub fn correct(&self) {
        lock(&self.0).correct();
    }

    pub fn poll(&self, now: u64) -> Option<Symbol> {
        lock(&self.0).poll(now)
    }

    pub fn reset(&self) {
        lock(&self.0).reset();
    }
}

/// See [`morse::Decoded`].
#[derive(uniffi::Enum)]
pub enum Decoded {
    Text { text: String },
    EraseWord,
}

/// Removes the last word and any space after it.
#[uniffi::export]
pub fn erase_word(mut text: String) -> String {
    morse::erase_word(&mut text);
    text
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

    pub fn push(&self, symbol: Symbol) -> Option<Decoded> {
        lock(&self.0).push(symbol).map(|decoded| match decoded {
            morse::Decoded::Text(text) => Decoded::Text { text },
            morse::Decoded::EraseWord => Decoded::EraseWord,
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("no code panics while holding the lock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_server_key_is_valid() {
        assert!(PublicKey::from_hex(&built_in_server_key()).is_ok());
    }
}
