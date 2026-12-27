//! The Morse keys, on screen and on the keyboard.

use eframe::egui::{
    self, Align, Align2, Event, FontId, Key, Rect, Response, Role, Sense, Slider, Ui, Vec2,
    WidgetInfo, vec2,
};
use morse_core::morse::{MAX_WPM, MIN_WPM};

use super::style::{AMBER, FAINT_TEXT, ON_AMBER, RAISED, TEXT};
use crate::station::Station;
use crate::store::{Layout, Settings};

const DIT: &str = "dit  •";
const DAH: &str = "dah  —";
const HEIGHT: f32 = 130.0;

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
        for (layout, label) in [
            (Layout::OneKey, "1 key"),
            (Layout::TwoKeys, "2 keys"),
            (Layout::MouseButtons, "Mouse"),
        ] {
            ui.selectable_value(&mut settings.layout, layout, label);
        }
        if settings.layout == Layout::MouseButtons {
            ui.checkbox(&mut settings.swap_mouse_buttons, "Swap buttons");
        }
    });
    ui.horizontal(|ui| {
        speed(ui, "Speed", &mut settings.wpm);
        if !station.is_training() {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let hint = "Sends 8 dits, which erases your last word for everyone (Backspace)";
                if ui.button("Erase word").on_hover_text(hint).clicked() {
                    station.erase_word();
                }
            });
        }
    });

    let size = vec2(ui.available_width(), HEIGHT);
    // The station gets changed settings only after this.
    match settings.layout {
        Layout::OneKey => {
            let is_down = station.is_keying();
            let response = key(ui, "Hold to key", "or the Space key", is_down, size);
            let is_held = keyboard.is_holding || response.is_pointer_button_down_on();
            station.hold(is_held, now);
            return;
        }
        Layout::TwoKeys => {
            ui.horizontal(|ui| {
                let gap = ui.spacing().item_spacing.x;
                let size = vec2((size.x - gap) / 2.0, HEIGHT);
                for (label, hint, is_dah) in
                    [(DIT, "or the Z key", false), (DAH, "or the X key", true)]
                {
                    let response = key(ui, label, hint, false, size);
                    if is_tapped(ui, &response) {
                        station.tap(is_dah);
                    }
                }
            });
        }
        Layout::MouseButtons => {
            let is_swapped = settings.swap_mouse_buttons;
            let (left, right) = if is_swapped { (DAH, DIT) } else { (DIT, DAH) };
            let label = format!("Left click: {left}\nRight click: {right}");
            let rect = Rect::from_min_size(ui.cursor().min, size);
            let is_down = ui.input(|i| {
                let is_over = i
                    .pointer
                    .interact_pos()
                    .is_some_and(|pos| rect.contains(pos));
                is_over && (i.pointer.primary_down() || i.pointer.secondary_down())
            });
            let pad = key(ui, &label, "or the Z and X keys", is_down, size);
            if is_tapped(ui, &pad) {
                station.tap(is_swapped);
            }
            if pad.contains_pointer() && ui.input(|i| i.pointer.secondary_pressed()) {
                station.tap(!is_swapped);
            }
        }
    }
    for (taps, is_dah) in [(keyboard.dits, false), (keyboard.dahs, true)] {
        for _ in 0..taps {
            station.tap(is_dah);
        }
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
    // Keeps the text in the middle when the label has two lines.
    let drop = if label.contains('\n') { 13.0 } else { 0.0 };
    let center = rect.center() + vec2(0.0, drop);
    painter.text(
        center + vec2(0.0, 8.0),
        Align2::CENTER_BOTTOM,
        label,
        FontId::proportional(22.0),
        text,
    );
    painter.text(
        center + vec2(0.0, 14.0),
        Align2::CENTER_TOP,
        hint,
        FontId::proportional(13.0),
        faint,
    );
    response
}
