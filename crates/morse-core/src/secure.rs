//! Encryption between a phone and the server, using the Noise `NK` handshake.
//! The phone knows the server's public key in advance and stays anonymous.

use std::fmt;

use snow::params::DHChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::{Builder, HandshakeState, TransportState};

const PATTERN: &str = "Noise_NK_25519_ChaChaPoly_BLAKE2s";

/// Both sides must agree on this, so change it when the protocol changes.
const PROLOGUE: &[u8] = b"morse-link/1";

/// Bytes that encryption adds to each message.
const TAG_BYTES: usize = 16;

/// Large enough for either handshake message.
const HANDSHAKE_BYTES: usize = 128;

const KEY_BYTES: usize = 32;

/// The server's secret key. It has no `Debug`, so that it can't end up in logs.
pub struct PrivateKey([u8; KEY_BYTES]);

/// Identifies the server. Safe to share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicKey([u8; KEY_BYTES]);

/// A phone's half-finished connection.
pub struct Handshake(HandshakeState);

/// Encrypts and decrypts messages, which must arrive in the order sent.
pub struct SecureChannel(TransportState);

#[derive(Debug, PartialEq, Eq)]
pub enum SecureError {
    BadKey,
    HandshakeFailed,
    MessageTooLong,
    /// The message was changed, replayed, or not meant for this connection.
    DecryptFailed,
}

impl fmt::Display for SecureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::BadKey => "the key is not 64 hexadecimal digits",
            Self::HandshakeFailed => "the encrypted connection could not be set up",
            Self::MessageTooLong => "the message is too long to encrypt",
            Self::DecryptFailed => "a message could not be decrypted",
        })
    }
}

impl std::error::Error for SecureError {}

impl PrivateKey {
    pub fn generate() -> Self {
        let pair = builder()
            .generate_keypair()
            .expect("the system can provide random numbers");
        Self(
            pair.private
                .try_into()
                .expect("Curve25519 keys are 32 bytes"),
        )
    }

    pub fn from_hex(text: &str) -> Result<Self, SecureError> {
        key_from_hex(text).map(Self)
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    pub fn public(&self) -> PublicKey {
        let mut dh = DefaultResolver
            .resolve_dh(&DHChoice::Curve25519)
            .expect("snow is built with Curve25519");
        dh.set(&self.0);
        PublicKey(
            dh.pubkey()
                .try_into()
                .expect("Curve25519 keys are 32 bytes"),
        )
    }
}

impl PublicKey {
    pub fn from_hex(text: &str) -> Result<Self, SecureError> {
        key_from_hex(text).map(Self)
    }
}

impl fmt::Display for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex::encode(self.0))
    }
}

impl Handshake {
    /// Also returns the first message, for the phone to send.
    pub fn start(server: &PublicKey) -> Result<(Self, Vec<u8>), SecureError> {
        let mut state = builder()
            .prologue(PROLOGUE)
            .and_then(|b| b.remote_public_key(&server.0))
            .and_then(Builder::build_initiator)
            .map_err(|_| SecureError::HandshakeFailed)?;
        let hello = write_handshake(&mut state)?;
        Ok((Self(state), hello))
    }

    /// Takes the server's reply, which proves that it holds the private key.
    pub fn finish(mut self, reply: &[u8]) -> Result<SecureChannel, SecureError> {
        read_handshake(&mut self.0, reply)?;
        into_channel(self.0)
    }
}

/// Answers a phone's first message. Also returns the reply to send back.
pub fn accept(key: &PrivateKey, hello: &[u8]) -> Result<(SecureChannel, Vec<u8>), SecureError> {
    let mut state = builder()
        .prologue(PROLOGUE)
        .and_then(|b| b.local_private_key(&key.0))
        .and_then(Builder::build_responder)
        .map_err(|_| SecureError::HandshakeFailed)?;
    read_handshake(&mut state, hello)?;
    let reply = write_handshake(&mut state)?;
    Ok((into_channel(state)?, reply))
}

impl SecureChannel {
    pub fn encrypt(&mut self, text: &str) -> Result<Vec<u8>, SecureError> {
        let mut sealed = vec![0; text.len() + TAG_BYTES];
        self.0
            .write_message(text.as_bytes(), &mut sealed)
            .map_err(|_| SecureError::MessageTooLong)?;
        Ok(sealed)
    }

    pub fn decrypt(&mut self, sealed: &[u8]) -> Result<String, SecureError> {
        let mut text = vec![0; sealed.len()];
        let length = self
            .0
            .read_message(sealed, &mut text)
            .map_err(|_| SecureError::DecryptFailed)?;
        text.truncate(length);
        String::from_utf8(text).map_err(|_| SecureError::DecryptFailed)
    }
}

fn builder<'a>() -> Builder<'a> {
    Builder::new(PATTERN.parse().expect("the pattern is valid"))
}

fn write_handshake(state: &mut HandshakeState) -> Result<Vec<u8>, SecureError> {
    let mut message = vec![0; HANDSHAKE_BYTES];
    let length = state
        .write_message(&[], &mut message)
        .map_err(|_| SecureError::HandshakeFailed)?;
    message.truncate(length);
    Ok(message)
}

fn read_handshake(state: &mut HandshakeState, message: &[u8]) -> Result<(), SecureError> {
    state
        .read_message(message, &mut [0; HANDSHAKE_BYTES])
        .map(drop)
        .map_err(|_| SecureError::HandshakeFailed)
}

fn into_channel(state: HandshakeState) -> Result<SecureChannel, SecureError> {
    state
        .into_transport_mode()
        .map(SecureChannel)
        .map_err(|_| SecureError::HandshakeFailed)
}

fn key_from_hex(text: &str) -> Result<[u8; KEY_BYTES], SecureError> {
    let mut key = [0; KEY_BYTES];
    hex::decode_to_slice(text.trim(), &mut key).map_err(|_| SecureError::BadKey)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connect() -> (SecureChannel, SecureChannel) {
        let key = PrivateKey::generate();
        let (handshake, hello) = Handshake::start(&key.public()).unwrap();
        let (server, reply) = accept(&key, &hello).unwrap();
        (handshake.finish(&reply).unwrap(), server)
    }

    #[test]
    fn both_sides_can_talk_after_the_handshake() {
        let (mut phone, mut server) = connect();
        for text in ["join", "", "dit"] {
            let sealed = phone.encrypt(text).unwrap();
            assert_eq!(server.decrypt(&sealed).unwrap(), text);
        }
        let sealed = server.encrypt("joined").unwrap();
        assert_eq!(phone.decrypt(&sealed).unwrap(), "joined");
    }

    #[test]
    fn messages_are_not_readable_on_the_wire() {
        let (mut phone, _) = connect();
        let first = phone.encrypt("a secret message").unwrap();
        let second = phone.encrypt("a secret message").unwrap();
        assert!(!first.windows(6).any(|w| w == b"secret"));
        assert_ne!(first, second);
    }

    #[test]
    fn a_server_with_another_key_cannot_accept() {
        let expected = PrivateKey::generate();
        let (_, hello) = Handshake::start(&expected.public()).unwrap();
        assert!(accept(&PrivateKey::generate(), &hello).is_err());
    }

    #[test]
    fn a_forged_reply_is_rejected() {
        let key = PrivateKey::generate();
        let (handshake, _) = Handshake::start(&key.public()).unwrap();
        let (_, other_hello) = Handshake::start(&key.public()).unwrap();
        let (_, other_reply) = accept(&key, &other_hello).unwrap();
        assert!(handshake.finish(&other_reply).is_err());
    }

    #[test]
    fn changed_and_replayed_messages_are_rejected() {
        let (mut phone, mut server) = connect();
        let sealed = phone.encrypt("dit").unwrap();
        let mut changed = sealed.clone();
        changed[0] ^= 1;
        assert!(server.decrypt(&changed).is_err());
        assert_eq!(server.decrypt(&sealed).unwrap(), "dit");
        assert!(server.decrypt(&sealed).is_err());
    }

    #[test]
    fn garbage_is_an_error() {
        let key = PrivateKey::generate();
        let (handshake, _) = Handshake::start(&key.public()).unwrap();
        assert!(accept(&key, b"").is_err());
        assert!(accept(&key, &[7; 200]).is_err());
        assert!(handshake.finish(b"nope").is_err());
        assert!(connect().0.decrypt(b"short").is_err());
    }

    #[test]
    fn keys_survive_being_saved_as_text() {
        let key = PrivateKey::generate();
        let loaded = PrivateKey::from_hex(&format!("{}\n", key.to_hex())).unwrap();
        assert_eq!(loaded.public(), key.public());
        let public = PublicKey::from_hex(&key.public().to_string()).unwrap();
        assert_eq!(public, key.public());
        assert!(PublicKey::from_hex("abcd").is_err());
        assert!(PrivateKey::from_hex("not hex").is_err());
    }

    /// From RFC 7748, section 6.1.
    #[test]
    fn public_keys_match_a_published_example() {
        let private = "77076d0a7318a57d3c16c17251b26645\
                       df4c2f87ebc0992ab177fba51db92c2a";
        let public = "8520f0098930a754748b7ddcb43ef75a\
                      0dbf3a0d26381af4eba4a98eaa9b4e6a";
        let key = PrivateKey::from_hex(private).unwrap();
        assert_eq!(key.public().to_string(), public);
    }
}
