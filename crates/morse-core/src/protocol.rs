//! JSON messages exchanged over the WebSocket.

use serde::{Deserialize, Serialize};

use crate::morse::{MAX_WPM, MIN_WPM, Symbol, unit_ms};

/// Longest callsign or channel name, in characters.
pub const MAX_NAME_CHARS: usize = 32;

/// Sent by a phone to the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Join { callsign: String, channel: String },
    Signal { symbol: Symbol, unit_ms: u32 },
}

/// Sent by the server to a phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// `peers` lists everyone who was already in the channel.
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

impl ClientMessage {
    /// Applies the server's rules for names up front.
    pub fn join(callsign: &str, channel: &str) -> Result<Self, String> {
        Ok(Self::Join {
            callsign: clean_name("callsign", callsign)?,
            channel: clean_name("channel", channel)?,
        })
    }

    pub fn to_json(&self) -> String {
        to_json(self)
    }

    /// Parses and validates a message, so the server can trust the result.
    pub fn from_json(json: &str) -> Result<Self, String> {
        match serde_json::from_str(json).map_err(|e| e.to_string())? {
            Self::Join { callsign, channel } => Self::join(&callsign, &channel),
            Self::Signal { unit_ms: unit, .. }
                if !(unit_ms(MAX_WPM)..=unit_ms(MIN_WPM)).contains(&unit) =>
            {
                Err(format!("unit_ms {unit} is out of range"))
            }
            signal => Ok(signal),
        }
    }
}

impl ServerMessage {
    pub fn to_json(&self) -> String {
        to_json(self)
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }
}

fn to_json(message: &impl Serialize) -> String {
    serde_json::to_string(message).expect("messages contain only strings and numbers")
}

fn clean_name(field: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        Err(format!("{field} is empty"))
    } else if name.chars().count() > MAX_NAME_CHARS {
        Err(format!(
            "{field} is longer than {MAX_NAME_CHARS} characters"
        ))
    } else if name.chars().any(char::is_control) {
        Err(format!("{field} contains control characters"))
    } else {
        Ok(name.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::morse::Symbol;

    #[test]
    fn join_has_a_stable_wire_format() {
        let json = r#"{"type":"join","callsign":"K1ABC","channel":"lobby"}"#;
        let message = ClientMessage::Join {
            callsign: "K1ABC".into(),
            channel: "lobby".into(),
        };
        assert_eq!(message.to_json(), json);
        assert_eq!(ClientMessage::from_json(json), Ok(message));
    }

    #[test]
    fn signal_has_a_stable_wire_format() {
        let json = r#"{"type":"signal","symbol":"letter_gap","unit_ms":60}"#;
        let message = ClientMessage::Signal {
            symbol: Symbol::LetterGap,
            unit_ms: 60,
        };
        assert_eq!(message.to_json(), json);
        assert_eq!(ClientMessage::from_json(json), Ok(message));
    }

    #[test]
    fn server_messages_round_trip() {
        for message in [
            ServerMessage::Joined {
                channel: "lobby".into(),
                peers: vec!["K1ABC".into()],
            },
            ServerMessage::PeerJoined {
                callsign: "K1ABC".into(),
            },
            ServerMessage::PeerLeft {
                callsign: "K1ABC".into(),
            },
            ServerMessage::Signal {
                from: "K1ABC".into(),
                symbol: Symbol::Dah,
                unit_ms: 60,
            },
            ServerMessage::Error {
                reason: "nope".into(),
            },
        ] {
            assert_eq!(ServerMessage::from_json(&message.to_json()), Ok(message));
        }
    }

    #[test]
    fn join_trims_names() {
        let json = r#"{"type":"join","callsign":" K1ABC ","channel":" lobby "}"#;
        let expected = ClientMessage::Join {
            callsign: "K1ABC".into(),
            channel: "lobby".into(),
        };
        assert_eq!(ClientMessage::from_json(json), Ok(expected));
    }

    #[test]
    fn join_rejects_bad_names() {
        for name in ["", "   ", "a\\nb", &"x".repeat(MAX_NAME_CHARS + 1)] {
            let callsign = format!(r#"{{"type":"join","callsign":"{name}","channel":"lobby"}}"#);
            let channel = format!(r#"{{"type":"join","callsign":"K1ABC","channel":"{name}"}}"#);
            assert!(ClientMessage::from_json(&callsign).is_err(), "{callsign}");
            assert!(ClientMessage::from_json(&channel).is_err(), "{channel}");
        }
    }

    #[test]
    fn signal_rejects_speeds_outside_the_supported_range() {
        for unit_ms in [0, 29, 241, 4_000_000_000_u32] {
            let json = format!(r#"{{"type":"signal","symbol":"dit","unit_ms":{unit_ms}}}"#);
            assert!(ClientMessage::from_json(&json).is_err(), "{unit_ms}");
        }
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(ClientMessage::from_json("hello").is_err());
        assert!(ClientMessage::from_json(r#"{"type":"explode"}"#).is_err());
    }
}
