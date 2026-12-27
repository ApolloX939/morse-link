//! The beep. Changes carry the time they were meant for, so the rhythm stays
//! exact even though sound is produced a block at a time.

use std::collections::VecDeque;
use std::f64::consts::TAU;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};

const FREQUENCY: f64 = 650.0;
const VOLUME: f64 = 0.5;
/// How long the sound takes to fade in or out, because a sudden change clicks.
const FADE_SECONDS: f64 = 0.005;
/// Plenty, unless nothing is taking the changes because there is no sound.
const MAX_WAITING: usize = 256;

/// Who wants the beep on. It sounds while anyone does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum User {
    Keying,
    Playing,
}

#[derive(Debug, Clone, Copy)]
struct Change {
    user: User,
    on: bool,
    at: Instant,
}

#[derive(Debug, Default)]
struct Shared {
    changes: VecDeque<Change>,
    failure: Option<String>,
}

/// Turns the beep on and off from any thread.
#[derive(Debug, Clone, Default)]
pub struct Beeper(Arc<Mutex<Shared>>);

impl Beeper {
    pub fn set(&self, user: User, on: bool, at: Instant) {
        let changes = &mut self.lock().changes;
        if changes.len() == MAX_WAITING {
            changes.pop_front();
        }
        changes.push_back(Change { user, on, at });
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Produces the beep for as long as it exists.
pub struct Speaker {
    beeper: Beeper,
    _stream: Stream,
}

impl Speaker {
    pub fn open(beeper: &Beeper) -> Result<Self, String> {
        *beeper.lock() = Shared::default();
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("no speakers or headphones found")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let format = config.sample_format();
        let config = config.config();
        let stream = match format {
            SampleFormat::F32 => stream::<f32>(&device, config, beeper),
            SampleFormat::I16 => stream::<i16>(&device, config, beeper),
            SampleFormat::I32 => stream::<i32>(&device, config, beeper),
            SampleFormat::U8 => stream::<u8>(&device, config, beeper),
            SampleFormat::U16 => stream::<u16>(&device, config, beeper),
            other => return Err(format!("the sound format {other} is not supported")),
        }
        .and_then(|s| s.play().map(|()| s))
        .map_err(|e| e.to_string())?;
        Ok(Self {
            beeper: beeper.clone(),
            _stream: stream,
        })
    }

    /// Why the sound stopped working, if it did.
    pub fn failure(&self) -> Option<String> {
        self.beeper.lock().failure.clone()
    }
}

fn stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    beeper: &Beeper,
) -> Result<Stream, cpal::Error> {
    let mut tone = Tone::new(f64::from(config.sample_rate));
    let channels = usize::from(config.channels);
    let (source, failures) = (beeper.clone(), beeper.clone());
    device.build_output_stream(
        config,
        move |data: &mut [T], _| {
            let mut shared = source.lock();
            let samples = tone.render(data.len() / channels, Instant::now(), &mut shared.changes);
            for (frame, sample) in data.chunks_mut(channels).zip(samples) {
                frame.fill(T::from_sample(sample));
            }
        },
        move |error| match error.kind() {
            ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
            _ => failures.lock().failure = Some(error.to_string()),
        },
        None,
    )
}

/// Generates the samples.
struct Tone {
    rate: f64,
    /// The time that the next sample stands for.
    next: Option<Instant>,
    keying: bool,
    playing: bool,
    gain: f64,
    phase: f64,
}

impl Tone {
    fn new(rate: f64) -> Self {
        Self {
            rate,
            next: None,
            keying: false,
            playing: false,
            gain: 0.0,
            phase: 0.0,
        }
    }

    /// The next `count` samples. They cover the time just before `now`, because
    /// everything that was to happen by then is known.
    fn render<'a>(
        &'a mut self,
        count: usize,
        now: Instant,
        changes: &'a mut VecDeque<Change>,
    ) -> impl Iterator<Item = f32> + 'a {
        let length = Duration::from_secs_f64(count as f64 / self.rate);
        let ideal = now.checked_sub(length).unwrap_or(now);
        let start = match self.next {
            Some(next) if distance(next, ideal) <= length.max(Duration::from_millis(15)) => next,
            _ => ideal,
        };
        self.next = Some(start + length);
        (0..count).map(move |i| {
            if !changes.is_empty() {
                let time = start + Duration::from_secs_f64(i as f64 / self.rate);
                changes.retain(|change| {
                    let is_due = change.at <= time;
                    if is_due {
                        match change.user {
                            User::Keying => self.keying = change.on,
                            User::Playing => self.playing = change.on,
                        }
                    }
                    !is_due
                });
            }
            let target = f64::from(self.keying || self.playing);
            let step = 1.0 / (FADE_SECONDS * self.rate);
            self.gain += (target - self.gain).clamp(-step, step);
            self.phase = (self.phase + TAU * FREQUENCY / self.rate) % TAU;
            (self.phase.sin() * self.gain * VOLUME) as f32
        })
    }
}

fn distance(a: Instant, b: Instant) -> Duration {
    a.max(b) - a.min(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 48_000;

    fn change(user: User, on: bool, at: Instant) -> Change {
        Change { user, on, at }
    }

    /// The first and last sample that can be heard.
    fn audible(samples: &[f32]) -> Option<(usize, usize)> {
        let first = samples.iter().position(|s| s.abs() > 0.001)?;
        let last = samples.iter().rposition(|s| s.abs() > 0.001)?;
        Some((first, last))
    }

    #[test]
    fn beep_length_does_not_depend_on_block_edges() {
        let start = Instant::now();
        let ms = |ms| start + Duration::from_millis(ms);
        let mut tone = Tone::new(RATE as f64);
        let mut changes = VecDeque::from([
            change(User::Playing, true, ms(33)),
            change(User::Playing, false, ms(93)),
        ]);
        let mut samples = Vec::new();
        for block in 1..=20 {
            // Blocks are asked for a little early or late.
            let now = ms(block * 10 + block % 3);
            samples.extend(tone.render(RATE / 100, now, &mut changes));
        }
        let (first, last) = audible(&samples).unwrap();
        let length_ms = (last - first) as f64 * 1000.0 / RATE as f64;
        // The fade out adds 5 ms.
        assert!((length_ms - 65.0).abs() < 1.5, "{length_ms}");
        assert!(changes.is_empty());
    }

    #[test]
    fn sounds_until_nobody_wants_it() {
        let start = Instant::now();
        let mut tone = Tone::new(RATE as f64);
        let mut changes = VecDeque::from([
            change(User::Playing, true, start),
            change(User::Keying, true, start),
            change(User::Playing, false, start),
        ]);
        let mut render = |changes: &mut _, ms| {
            let now = start + Duration::from_millis(ms);
            tone.render(RATE / 50, now, changes).collect::<Vec<_>>()
        };
        render(&mut changes, 20);
        assert!(audible(&render(&mut changes, 40)).is_some());
        changes.push_back(change(User::Keying, false, start));
        render(&mut changes, 60);
        assert_eq!(audible(&render(&mut changes, 80)), None);
    }

    #[test]
    fn never_jumps() {
        let start = Instant::now();
        let mut tone = Tone::new(RATE as f64);
        let mut changes = VecDeque::from([
            change(User::Keying, true, start),
            change(User::Keying, false, start + Duration::from_millis(50)),
        ]);
        let now = start + Duration::from_millis(100);
        let samples: Vec<f32> = tone.render(RATE / 10, now, &mut changes).collect();
        let biggest = samples
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(biggest < 0.05, "{biggest}");
        assert!(samples.iter().all(|s| s.abs() <= 1.0));
    }

    #[test]
    fn forgets_old_changes_when_there_is_no_sound() {
        let beeper = Beeper::default();
        for _ in 0..1000 {
            beeper.set(User::Keying, true, Instant::now());
        }
        assert_eq!(beeper.lock().changes.len(), MAX_WAITING);
    }
}
