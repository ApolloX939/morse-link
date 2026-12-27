// Without this, Windows opens a console next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{Context, IconData, Ui, ViewportBuilder};
use morse_desktop::sound::{Beeper, Speaker};
use morse_desktop::station::Station;
use morse_desktop::store::Store;
use morse_desktop::ui::{self, Screen};

/// Often enough for an even rhythm.
const TICK: Duration = Duration::from_millis(4);
const REOPEN_SOUND_AFTER: Duration = Duration::from_secs(3);

fn main() -> eframe::Result {
    let icon = IconData {
        rgba: ui::icon(),
        width: ui::ICON_SIZE,
        height: ui::ICON_SIZE,
    };
    let mut options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Morse Link")
            .with_app_id("morse-link")
            .with_inner_size([480.0, 760.0])
            .with_min_inner_size([420.0, 560.0])
            .with_icon(icon),
        ..Default::default()
    };
    // Waiting for the screen would delay the keys.
    options.glow_options.vsync = false;

    eframe::run_native(
        "Morse Link",
        options,
        Box::new(|creation| {
            ui::apply_style(&creation.egui_ctx);
            Ok(Box::new(App::new(creation.egui_ctx.clone())))
        }),
    )
}

struct App {
    station: Arc<Mutex<Station>>,
    clock: Clock,
    screen: Screen,
}

impl App {
    fn new(context: Context) -> Self {
        let clock = Clock(Instant::now());
        let beeper = Beeper::default();
        let switch = beeper.clone();
        let station = Station::new(
            Store::for_user(),
            Box::new(move |user, on, at| switch.set(user, on, clock.instant(at))),
        );
        let station = Arc::new(Mutex::new(station));
        let watched = Arc::downgrade(&station);
        // Its own thread keeps the rhythm while the window is moved or hidden.
        thread::spawn(move || run(&watched, clock, &beeper, &context));
        Self {
            station,
            clock,
            screen: Screen::default(),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let mut station = lock(&self.station);
        self.screen.show(ui, &mut station, self.clock.now());
    }
}

/// Keeps the station and its sound going until the app closes.
fn run(station: &Weak<Mutex<Station>>, clock: Clock, beeper: &Beeper, context: &Context) {
    let mut speaker = Speaker::open(beeper);
    let mut opened = Instant::now();
    while let Some(station) = station.upgrade() {
        let failure = match &speaker {
            Ok(speaker) => speaker.failure(),
            Err(reason) => Some(reason.clone()),
        }
        .map(|reason| format!("No sound: {reason}"));
        if failure.is_some() && opened.elapsed() > REOPEN_SOUND_AFTER {
            drop(speaker);
            speaker = Speaker::open(beeper);
            opened = Instant::now();
        }
        let has_news = {
            let mut station = lock(&station);
            let is_new = station.set_sound_problem(failure);
            station.tick(clock.now()) || is_new
        };
        if has_news {
            context.request_repaint();
        }
        thread::sleep(TICK);
    }
}

/// Milliseconds since the app started. They start above zero, because the
/// keyer looks back in time.
#[derive(Debug, Clone, Copy)]
struct Clock(Instant);

impl Clock {
    const HEAD_START: u64 = 60_000;

    fn now(self) -> u64 {
        self.0.elapsed().as_millis() as u64 + Self::HEAD_START
    }

    fn instant(self, ms: u64) -> Instant {
        self.0 + Duration::from_millis(ms.saturating_sub(Self::HEAD_START))
    }
}

fn lock(station: &Mutex<Station>) -> MutexGuard<'_, Station> {
    station.lock().unwrap_or_else(PoisonError::into_inner)
}
