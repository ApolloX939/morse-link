//! The Morse keys, on screen and on the keyboard.

use eframe::egui::{
    Align2, Event, FontId, Key, Response, Role, Sense, Slider, Ui, Vec2, WidgetInfo, vec2,
};
use morse_core::morse::{MAX_WPM, MIN_WPM};

use super::style::{AMBER, FAINT_TEXT, ON_AMBER, RAISED, TEXT};
use crate::station::Station;
use crate::store::Settings;

const HOLD_KEY: Key = Key::Space;
const DIT_KEY: Key = Key::Z;
const DAH_KEY: Key = Key::X;
const ERASE_KEY: Key = Key::Backspace;

pub fn show(ui: &mut Ui, station: &mut Station, settings: &mut Settings, now: u64) {
    // Read these first, so that Space doesn't also click a button.
    let keyboard = read_keyboard(ui);
    // Training judges every dit, so a correction would only do harm there.
    if keyboard.erases && !station.is_training() {
        station.erase_word();
    }

    ui.horizontal(|ui| {
        ui.selectable_value(&mut settings.two_buttons, false, "1 key");
        ui.selectable_value(&mut settings.two_buttons, true, "2 keys");
        // Leaves room for the smallest window.
        ui.spacing_mut().slider_width = 75.0;
        speed(ui, "Speed", &mut settings.wpm);
    });

    let height = 130.0;
    if station.settings().two_buttons {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
            let size = vec2(width, height);
            for (label, hint, is_dah, keyed) in [
                ("dit  •", "Z", false, keyboard.dits),
                ("dah  —", "X", true, keyboard.dahs),
            ] {
                let response = key(ui, label, hint, false, size);
                for _ in 0..keyed + usize::from(is_tapped(ui, &response)) {
                    station.tap(is_dah);
                }
            }
        });
    } else {
        let size = vec2(ui.available_width(), height);
        let is_down = station.is_keying();
        let response = key(ui, "Hold to key", "Space", is_down, size);
        let is_held = keyboard.is_holding || response.is_pointer_button_down_on();
        station.hold(is_held, now);
    }
}

/// A choice of speed, in words per minute.
pub fn speed(ui: &mut Ui, label: &str, wpm: &mut u32) {
    let name = ui.label(label);
    ui.add(Slider::new(wpm, MIN_WPM..=MAX_WPM).suffix(" WPM"))
        .labelled_by(name.id);
}

#[derive(Default)]
struct Keyboard {
    is_holding: bool,
    dits: usize,
    dahs: usize,
    erases: bool,
}

/// Takes the keys used for Morse, unless they are needed for typing.
fn read_keyboard(ui: &Ui) -> Keyboard {
    if ui.text_edit_focused() {
        return Keyboard::default();
    }
    ui.input_mut(|input| {
        let mut keyboard = Keyboard {
            is_holding: input.key_down(HOLD_KEY),
            ..Keyboard::default()
        };
        input.events.retain(|event| {
            let Event::Key {
                key,
                pressed,
                repeat,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            if modifiers.any() || ![HOLD_KEY, DIT_KEY, DAH_KEY, ERASE_KEY].contains(key) {
                return true;
            }
            let is_tap = *pressed && !*repeat;
            keyboard.dits += usize::from(is_tap && *key == DIT_KEY);
            keyboard.dahs += usize::from(is_tap && *key == DAH_KEY);
            keyboard.erases |= is_tap && *key == ERASE_KEY;
            false
        });
        keyboard
    })
}

/// Whether a key was just pressed with the mouse, or clicked by a screen reader.
fn is_tapped(ui: &Ui, response: &Response) -> bool {
    let (is_pressed, is_released) =
        ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_released()));
    (is_pressed && response.contains_pointer()) || (response.clicked() && !is_released)
}

fn key(ui: &mut Ui, label: &str, hint: &str, is_down: bool, size: Vec2) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let is_down = is_down || response.is_pointer_button_down_on();
    let (fill, text, faint) = if is_down {
        (AMBER, ON_AMBER, ON_AMBER)
    } else {
        (RAISED, TEXT, FAINT_TEXT)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 20.0, fill);
    let center = rect.center();
    painter.text(
        center - vec2(0.0, 10.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(22.0),
        text,
    );
    painter.text(
        center + vec2(0.0, 20.0),
        Align2::CENTER_CENTER,
        format!("or the {hint} key"),
        FontId::proportional(13.0),
        faint,
    );
    response
}
