//! Who is in which channel.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use morse_core::morse::Symbol;
use morse_core::protocol::ServerMessage;
use tokio::sync::mpsc::{Receiver, Sender, channel};

/// Messages a phone may fall behind by before it is disconnected.
const BACKLOG: usize = 256;

/// Phones in one channel, keyed by lowercase callsign.
type Members = HashMap<String, Member>;

#[derive(Default)]
pub struct Hub {
    channels: Mutex<HashMap<String, Members>>,
}

struct Member {
    callsign: String,
    /// `None` once the phone has fallen too far behind.
    outbox: Option<Sender<ServerMessage>>,
}

/// A phone's place in a channel. Dropping it leaves the channel.
pub struct Seat {
    hub: Arc<Hub>,
    channel: String,
    callsign: String,
    inbox: Receiver<ServerMessage>,
}

impl Hub {
    pub fn join(self: &Arc<Self>, callsign: &str, channel_name: &str) -> Result<Seat, String> {
        let (outbox, inbox) = channel(BACKLOG);
        let mut channels = self.lock();
        let members = channels.entry(channel_name.to_owned()).or_default();
        if members.contains_key(&key(callsign)) {
            return Err(format!("callsign {callsign} is already in use here"));
        }

        let mut peers: Vec<_> = members.values().map(|m| m.callsign.clone()).collect();
        peers.sort();
        let joined = ServerMessage::Joined {
            channel: channel_name.to_owned(),
            peers,
        };
        outbox.try_send(joined).expect("a new inbox has room");

        let callsign = callsign.to_owned();
        tell_others(
            members,
            &callsign,
            &ServerMessage::PeerJoined {
                callsign: callsign.clone(),
            },
        );
        let member = Member {
            callsign: callsign.clone(),
            outbox: Some(outbox),
        };
        members.insert(key(&callsign), member);
        Ok(Seat {
            hub: self.clone(),
            channel: channel_name.to_owned(),
            callsign,
            inbox,
        })
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Members>> {
        self.channels
            .lock()
            .expect("no code panics while holding the lock")
    }
}

impl Seat {
    /// The next message for this phone, or `None` if it fell too far behind.
    pub async fn next(&mut self) -> Option<ServerMessage> {
        self.inbox.recv().await
    }

    /// Relays a symbol to everyone else in the channel.
    pub fn signal(&self, symbol: Symbol, unit_ms: u32) {
        if let Some(members) = self.hub.lock().get_mut(&self.channel) {
            let from = self.callsign.clone();
            tell_others(
                members,
                &self.callsign,
                &ServerMessage::Signal {
                    from,
                    symbol,
                    unit_ms,
                },
            );
        }
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut channels = self.hub.lock();
        let Some(members) = channels.get_mut(&self.channel) else {
            return;
        };
        members.remove(&key(&self.callsign));
        if members.is_empty() {
            channels.remove(&self.channel);
        } else {
            let callsign = self.callsign.clone();
            tell_others(
                members,
                &self.callsign,
                &ServerMessage::PeerLeft { callsign },
            );
        }
    }
}

fn key(callsign: &str) -> String {
    callsign.to_lowercase()
}

fn tell_others(members: &mut Members, sender: &str, message: &ServerMessage) {
    let sender = key(sender);
    for (_, member) in members.iter_mut().filter(|(k, _)| **k != sender) {
        // Never wait here: one slow phone must not hold up the channel.
        if member
            .outbox
            .as_ref()
            .is_some_and(|o| o.try_send(message.clone()).is_err())
        {
            member.outbox = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_phone_that_falls_behind_is_cut_off_without_affecting_others() {
        let hub = Arc::new(Hub::default());
        let a = hub.join("A", "lobby").unwrap();
        let mut slow = hub.join("SLOW", "lobby").unwrap();
        for _ in 0..BACKLOG + 1 {
            a.signal(Symbol::Dit, 60);
        }
        let mut received = 0;
        while slow.next().await.is_some() {
            received += 1;
        }
        assert_eq!(received, BACKLOG);

        let mut fresh = hub.join("FRESH", "lobby").unwrap();
        fresh.next().await;
        a.signal(Symbol::Dah, 60);
        let from = "A".into();
        let expected = ServerMessage::Signal {
            from,
            symbol: Symbol::Dah,
            unit_ms: 60,
        };
        assert_eq!(fresh.next().await, Some(expected));
    }

    #[test]
    fn empty_channels_are_forgotten() {
        let hub = Arc::new(Hub::default());
        drop(hub.join("A", "lobby").unwrap());
        assert!(hub.lock().is_empty());
    }
}
