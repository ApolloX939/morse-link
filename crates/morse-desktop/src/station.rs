//! Everything the app does, apart from showing it. Times are milliseconds on
//! any steady clock.

use std::collections::HashMap;
use std::mem;

use morse_core::keyer::Keyer;
use morse_core::morse::{Decoded, Decoder, Symbol};
use morse_core::protocol::{ClientMessage, ServerMessage};
use morse_core::training::{Mode, Press, Spacing};

use crate::address::server_url;
use crate::playback::Playback;
use crate::relay::{Event, Link, Relay};
use crate::sound::User;
use crate::store::{Settings, Store};
use crate::training::Training;

const MAX_LINES: usize = 200;

/// Decoded text from one sender. `from` is `None` for this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub from: Option<String>,
    pub text: String,
}

/// Turns the beep on or off at the given time.
pub type Sound = Box<dyn FnMut(User, bool, u64) + Send>;

pub struct Station {
    pub training: Training,
    settings: Settings,
    store: Option<Store>,
    sound: Sound,
    keyer: Keyer,
    playback: Playback,
    relay: Option<Relay>,
    link: Link,
    problem: Option<String>,
    save_problem: Option<String>,
    sound_problem: Option<String>,
    lines: Vec<Line>,
    peers: Vec<String>,
    my_decoder: Decoder,
    peer_decoders: HashMap<String, Decoder>,
    /// Whether the training pages are open. Nothing keyed there is sent.
    is_training: bool,
    /// When the key that is being held went down.
    held_since: Option<u64>,
    /// When the beep of a tapped dit or dah ends.
    tap_ends: Option<u64>,
}

impl Station {
    /// Without a `store`, nothing is remembered.
    pub fn new(store: Option<Store>, sound: Sound) -> Self {
        let settings = store
            .as_ref()
            .map_or_else(Settings::default, Store::load_settings);
        let progress = store.as_ref().map(Store::load_progress).unwrap_or_default();
        let keyer = Keyer::new(settings.wpm);
        Self {
            training: Training::new(progress, spacing(&settings), keyer.unit_ms()),
            settings,
            store,
            sound,
            keyer,
            playback: Playback::default(),
            relay: None,
            link: Link::Offline,
            problem: None,
            save_problem: None,
            sound_problem: None,
            lines: Vec::new(),
            peers: Vec::new(),
            my_decoder: Decoder::default(),
            peer_decoders: HashMap::new(),
            is_training: false,
            held_since: None,
            tap_ends: None,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn link(&self) -> &Link {
        &self.link
    }

    /// Whether the network is switched on, even if it can't connect.
    pub fn is_on(&self) -> bool {
        self.relay.is_some()
    }

    /// Why the network could not be switched on.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn save_problem(&self) -> Option<&str> {
        self.save_problem.as_deref()
    }

    pub fn sound_problem(&self) -> Option<&str> {
        self.sound_problem.as_deref()
    }

    /// Returns whether this is a change.
    pub fn set_sound_problem(&mut self, problem: Option<String>) -> bool {
        let is_new = self.sound_problem != problem;
        self.sound_problem = problem;
        is_new
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn peers(&self) -> &[String] {
        &self.peers
    }

    pub fn is_training(&self) -> bool {
        self.is_training
    }

    /// Whether something is being keyed right now.
    pub fn is_keying(&self) -> bool {
        self.held_since.is_some() || self.tap_ends.is_some()
    }

    pub fn update(&mut self, new: Settings, now: u64) {
        if new == self.settings {
            return;
        }
        let old = mem::replace(&mut self.settings, new);
        if self.settings.layout != old.layout {
            self.stop_keying(now);
        }
        self.keyer.set_wpm(self.settings.wpm);
        self.training.spacing = spacing(&self.settings);
        self.training.sending_unit_ms = self.keyer.unit_ms();
        let saved = self.store.as_ref().map(|s| s.save_settings(&self.settings));
        self.note_saved(saved);
    }

    pub fn open_training(&mut self, open: bool, now: u64) {
        self.is_training = open;
        self.stop_keying(now);
        self.training.cancel(now);
        self.training.clear();
    }

    pub fn turn_network(&mut self, on: bool) {
        self.relay = None;
        self.link = Link::Offline;
        self.peers.clear();
        self.problem = None;
        if !on {
            return;
        }
        let Some(url) = server_url(&self.settings.server) else {
            self.problem = Some("Enter a server, such as 192.168.1.5 or wss://example.com".into());
            return;
        };
        match ClientMessage::join(&self.settings.callsign, &self.settings.channel) {
            Ok(join) => self.use_relay(Relay::connect(url, join)),
            Err(reason) => self.problem = Some(format!("The {reason}")),
        }
    }

    pub fn use_relay(&mut self, relay: Relay) {
        self.relay = Some(relay);
        self.link = Link::Connecting;
    }

    /// Holds or lets go of the single key.
    pub fn hold(&mut self, down: bool, now: u64) {
        match (down, self.held_since) {
            (true, None) => {
                self.held_since = Some(now);
                self.keyer.press(now);
                if self.is_training {
                    self.training.key_down();
                }
                (self.sound)(User::Keying, true, now);
            }
            (false, Some(since)) => {
                self.held_since = None;
                (self.sound)(User::Keying, false, now);
                if let Some(symbol) = self.keyer.release(now) {
                    self.keyed(symbol);
                }
                if self.is_training {
                    let (down, up) = (since, now);
                    self.training.keyed(Press { down, up });
                }
            }
            _ => {}
        }
    }

    pub fn tap(&mut self, is_dah: bool) {
        if is_dah {
            self.keyer.tap_dah();
        } else {
            self.keyer.tap_dit();
        }
    }

    /// Sends the signal for a mistake, which erases the last word for everyone.
    pub fn erase_word(&mut self) {
        self.keyer.correct();
    }

    pub fn start(&mut self, mode: Mode, now: u64) {
        self.training.start(mode, now);
    }

    /// Does everything that is due. Call it every few milliseconds. Returns
    /// whether anything happened that may need showing.
    pub fn tick(&mut self, now: u64) -> bool {
        let mut is_news = false;
        while let Some(event) = self.relay.as_ref().and_then(Relay::next_event) {
            self.receive(event);
            is_news = true;
        }
        if let Some(end) = self.tap_ends
            && now >= end
        {
            self.tap_ends = None;
            (self.sound)(User::Keying, false, end);
            is_news = true;
        }
        while let Some(symbol) = self.keyer.poll(now) {
            self.keyed(symbol);
            let lit = u64::from(symbol.on_ms(self.keyer.unit_ms()));
            if lit > 0 {
                (self.sound)(User::Keying, true, now);
                self.tap_ends = Some(now + lit);
                if self.is_training {
                    let (down, up) = (now, now + lit);
                    self.training.keyed(Press { down, up });
                }
            }
            is_news = true;
        }

        let phase = self.training.phase();
        while let Some((on, at)) = self.training.poll(now) {
            (self.sound)(User::Playing, on, at);
        }
        is_news |= self.training.phase() != phase;
        while let Some((on, at)) = self.playback.poll(now) {
            (self.sound)(User::Playing, on, at);
        }
        if self.training.take_news() {
            let progress = &self.training.progress;
            let saved = self.store.as_ref().map(|s| s.save_progress(progress));
            self.note_saved(saved);
            is_news = true;
        }
        is_news
    }

    fn keyed(&mut self, symbol: Symbol) {
        if self.is_training {
            return;
        }
        if let Some(relay) = self.relay.as_ref().filter(|_| self.link == Link::Online) {
            let unit_ms = self.keyer.unit_ms();
            relay.send(ClientMessage::Signal { symbol, unit_ms });
        }
        if let Some(decoded) = self.my_decoder.push(symbol) {
            self.show(None, &decoded);
        }
    }

    fn receive(&mut self, event: Event) {
        match event {
            Event::Link(link) => {
                if link != Link::Online {
                    self.peers.clear();
                }
                self.link = link;
            }
            Event::Message(ServerMessage::Joined { peers, .. }) => {
                self.peers = peers;
                self.peer_decoders.clear();
            }
            Event::Message(ServerMessage::PeerJoined { callsign }) => self.peers.push(callsign),
            Event::Message(ServerMessage::PeerLeft { callsign }) => {
                // Callsigns need not be unique, so remove only one.
                if let Some(i) = self.peers.iter().position(|p| *p == callsign) {
                    self.peers.remove(i);
                }
                self.peer_decoders.remove(&callsign);
            }
            Event::Message(ServerMessage::Signal {
                from,
                symbol,
                unit_ms,
            }) => {
                // Playing it now would get mixed up with the training.
                if !self.is_training {
                    self.playback.add(symbol, unit_ms);
                }
                let decoder = self.peer_decoders.entry(from.clone()).or_default();
                if let Some(decoded) = decoder.push(symbol) {
                    self.show(Some(from), &decoded);
                }
            }
            Event::Message(ServerMessage::Error { .. }) => {}
        }
    }

    fn show(&mut self, from: Option<String>, decoded: &Decoded) {
        match decoded {
            Decoded::Text(text) => self.append(from, text),
            Decoded::EraseWord => {
                // Others may have sent something since.
                if let Some(i) = self.lines.iter().rposition(|l| l.from == from) {
                    decoded.apply(&mut self.lines[i].text);
                    if self.lines[i].text.is_empty() {
                        self.lines.remove(i);
                    }
                }
            }
        }
    }

    fn append(&mut self, from: Option<String>, text: &str) {
        match self.lines.last_mut() {
            Some(last) if last.from == from => last.text.push_str(text),
            _ if text.trim().is_empty() => {}
            _ => self.lines.push(Line {
                from,
                text: text.into(),
            }),
        }
        if self.lines.len() > MAX_LINES {
            self.lines.remove(0);
        }
    }

    fn stop_keying(&mut self, now: u64) {
        self.keyer.reset();
        self.held_since = None;
        self.tap_ends = None;
        (self.sound)(User::Keying, false, now);
    }

    fn note_saved(&mut self, saved: Option<std::io::Result<()>>) {
        self.save_problem = match saved {
            Some(Err(e)) => Some(format!("Your changes could not be saved: {e}")),
            _ => None,
        };
    }
}

fn spacing(settings: &Settings) -> Spacing {
    Spacing::new(settings.character_wpm, settings.overall_wpm)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::store::Layout;

    type Heard = Arc<Mutex<Vec<(User, bool, u64)>>>;

    fn station() -> (Station, Heard) {
        let heard = Heard::default();
        let log = heard.clone();
        let sound = Box::new(move |user, on, at| log.lock().unwrap().push((user, on, at)));
        (Station::new(None, sound), heard)
    }

    fn run(station: &mut Station, from: u64, to: u64) {
        for now in (from..to).step_by(4) {
            station.tick(now);
        }
    }

    fn signal(from: &str, symbol: Symbol) -> Event {
        Event::Message(ServerMessage::Signal {
            from: from.into(),
            symbol,
            unit_ms: 60,
        })
    }

    #[test]
    fn holding_the_key_beeps_and_spells() {
        let (mut station, heard) = station();
        station.hold(true, 1_000);
        station.hold(true, 1_010);
        assert!(station.is_keying());
        station.hold(false, 1_080);
        run(&mut station, 1_080, 1_180);
        station.hold(true, 1_180);
        station.hold(false, 1_480);
        run(&mut station, 1_480, 3_000);
        assert_eq!(station.lines()[0].text, "A ");
        let expected = [(true, 1_000), (false, 1_080), (true, 1_180), (false, 1_480)];
        let heard: Vec<_> = heard.lock().unwrap().iter().map(|h| (h.1, h.2)).collect();
        assert_eq!(heard, expected);
    }

    #[test]
    fn taps_become_evenly_spaced_code() {
        let (mut station, heard) = station();
        let two_keys = Settings {
            layout: Layout::TwoKeys,
            ..Settings::default()
        };
        station.update(two_keys, 0);
        heard.lock().unwrap().clear();
        station.tap(true);
        station.tap(false);
        run(&mut station, 1_000, 3_000);
        assert_eq!(station.lines()[0].text, "N ");
        let heard: Vec<_> = heard.lock().unwrap().iter().map(|h| (h.1, h.2)).collect();
        let expected = [(true, 1_000), (false, 1_300), (true, 1_400), (false, 1_500)];
        assert_eq!(heard, expected);
    }

    #[test]
    fn plays_and_spells_what_others_send() {
        let (mut station, heard) = station();
        for (from, symbol) in [
            ("A", Symbol::Dit),
            ("A", Symbol::LetterGap),
            ("B", Symbol::Dah),
            ("B", Symbol::LetterGap),
        ] {
            station.receive(signal(from, symbol));
        }
        run(&mut station, 1_000, 2_000);
        let lines: Vec<_> = station
            .lines()
            .iter()
            .map(|l| (l.from.as_deref().unwrap(), l.text.as_str()))
            .collect();
        assert_eq!(lines, [("A", "E"), ("B", "T")]);
        assert_eq!(heard.lock().unwrap().len(), 4);
    }

    #[test]
    fn training_keeps_keying_private() {
        let (mut station, heard) = station();
        station.open_training(true, 0);
        station.start(Mode::Send, 0);
        station.hold(true, 100);
        station.hold(false, 200);
        run(&mut station, 200, 4_000);
        assert!(station.training.report().is_some());
        assert!(station.lines().is_empty());

        heard.lock().unwrap().clear();
        station.receive(signal("A", Symbol::Dit));
        run(&mut station, 4_000, 5_000);
        assert!(heard.lock().unwrap().is_empty());
    }

    #[test]
    fn explains_what_is_missing() {
        let (mut station, _) = station();
        station.turn_network(true);
        assert!(station.problem().unwrap().contains("Enter a server"));
        let settings = Settings {
            server: "127.0.0.1".into(),
            ..Settings::default()
        };
        station.update(settings, 0);
        station.turn_network(true);
        assert_eq!(station.problem(), Some("The callsign is empty"));
        assert!(!station.is_on());
    }

    #[test]
    fn keeps_track_of_who_is_there() {
        let (mut station, _) = station();
        let joined = |c: &str| Event::Message(ServerMessage::PeerJoined { callsign: c.into() });
        station.receive(Event::Link(Link::Online));
        for name in ["A", "A", "B"] {
            station.receive(joined(name));
        }
        station.receive(Event::Message(ServerMessage::PeerLeft {
            callsign: "A".into(),
        }));
        assert_eq!(station.peers(), ["A", "B"]);
        station.receive(Event::Link(Link::Connecting));
        assert!(station.peers().is_empty());
    }

    fn spell(station: &mut Station, from: &str, code: &str) {
        for mark in code.chars() {
            let symbol = match mark {
                '.' => Symbol::Dit,
                '-' => Symbol::Dah,
                ' ' => Symbol::LetterGap,
                _ => Symbol::WordGap,
            };
            station.receive(signal(from, symbol));
        }
    }

    #[test]
    fn a_correction_erases_only_the_senders_last_word() {
        let (mut station, _) = station();
        spell(&mut station, "A", ".- /- ");
        spell(&mut station, "B", "-. ");
        spell(&mut station, "A", "........ ");
        let texts = |station: &Station| -> Vec<String> {
            station.lines().iter().map(|l| l.text.clone()).collect()
        };
        assert_eq!(texts(&station), ["A ", "N"]);
        spell(&mut station, "A", "........ ");
        assert_eq!(texts(&station), ["N"]);
        spell(&mut station, "C", "........ ");
        assert_eq!(texts(&station), ["N"]);
    }

    #[test]
    fn erasing_is_sent_as_eight_dits() {
        let (mut station, heard) = station();
        station.hold(true, 1_000);
        station.hold(false, 1_300);
        run(&mut station, 1_300, 3_000);
        assert_eq!(station.lines()[0].text, "T ");
        heard.lock().unwrap().clear();
        station.erase_word();
        run(&mut station, 3_000, 6_000);
        assert!(station.lines().is_empty());
        assert_eq!(heard.lock().unwrap().len(), 16);
    }
}
