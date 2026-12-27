//! Uses the screens the way a person would.

use eframe::egui::{Event, Key, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use morse_core::training::Mode;
use morse_desktop::station::Station;
use morse_desktop::store::{Layout, Settings};
use morse_desktop::training::Phase;
use morse_desktop::ui::{Screen, apply_style};

struct App {
    station: Station,
    screen: Screen,
    now: u64,
}

fn open() -> Harness<'static, App> {
    let app = App {
        station: Station::new(None, Box::new(|_, _, _| {})),
        screen: Screen::default(),
        now: 60_000,
    };
    let mut harness = Harness::builder().with_size([480.0, 760.0]).build_ui_state(
        |ui, app: &mut App| {
            app.station.tick(app.now);
            app.screen.show(ui, &mut app.station, app.now);
        },
        app,
    );
    apply_style(&harness.ctx);
    harness.run();
    harness
}

/// Lets time pass.
fn wait(harness: &mut Harness<'_, App>, ms: u64) {
    let end = harness.state().now + ms;
    while harness.state().now < end {
        harness.state_mut().now += 4;
        let now = harness.state().now;
        harness.state_mut().station.tick(now);
    }
    harness.run();
}

fn click(harness: &mut Harness<'_, App>, label: &str) {
    harness.get_by_label(label).click();
    harness.run();
}

fn heard(harness: &Harness<'_, App>) -> String {
    let lines = harness.state().station.lines();
    lines.iter().map(|l| l.text.trim()).collect()
}

#[test]
fn space_is_the_key() {
    let mut app = open();
    for length in [80, 300] {
        app.key_down(Key::Space);
        app.run();
        assert!(app.state().station.is_keying());
        wait(&mut app, length);
        app.key_up(Key::Space);
        app.run();
        wait(&mut app, 100);
    }
    wait(&mut app, 1_000);
    assert_eq!(heard(&app), "A");
}

#[test]
fn space_does_not_click_what_was_clicked_last() {
    let mut app = open();
    click(&mut app, "2 keys");
    click(&mut app, "1 key");
    app.key_press(Key::Space);
    app.run();
    assert_eq!(app.state().station.settings().layout, Layout::OneKey);
    assert!(!app.state().station.is_on());
}

#[test]
fn z_and_x_key_dits_and_dahs() {
    let mut app = open();
    click(&mut app, "2 keys");
    app.key_press(Key::X);
    app.key_press(Key::Z);
    app.run();
    wait(&mut app, 2_000);
    assert_eq!(heard(&app), "N");
    app.get_by_label("dah  —").click();
    app.run();
    wait(&mut app, 2_000);
    assert_eq!(heard(&app), "N T");
}

/// Clicks the pad for both mouse buttons, and lets the code play.
fn click_pad(app: &mut Harness<'_, App>, buttons: &[PointerButton]) {
    for button in buttons {
        app.get_by_label_contains("Left click")
            .click_button(*button);
        app.run();
    }
    wait(app, 2_500);
}

#[test]
fn left_click_is_a_dit_and_right_click_a_dah() {
    let mut app = open();
    click(&mut app, "Mouse");
    let (left, right) = (PointerButton::Primary, PointerButton::Secondary);
    click_pad(&mut app, &[left, right]);
    assert_eq!(heard(&app), "A");
    // Z and X stay the same.
    app.key_press(Key::X);
    app.run();
    wait(&mut app, 2_500);
    assert_eq!(heard(&app), "A T");
}

#[test]
fn mouse_buttons_can_be_swapped() {
    let mut app = open();
    assert!(app.query_by_label("Swap buttons").is_none());
    click(&mut app, "Mouse");
    app.get_by_label("Left click: dit  •\nRight click: dah  —");
    click(&mut app, "Swap buttons");
    app.get_by_label("Left click: dah  —\nRight click: dit  •");
    let (left, right) = (PointerButton::Primary, PointerButton::Secondary);
    click_pad(&mut app, &[left, right]);
    assert_eq!(heard(&app), "N");
}

#[test]
fn mouse_buttons_may_overlap() {
    let mut app = open();
    click(&mut app, "Mouse");
    let pos = app.get_by_label_contains("Left click").rect().center();
    let (left, right) = (PointerButton::Primary, PointerButton::Secondary);
    app.event(Event::PointerMoved(pos));
    app.run();
    for (button, pressed) in [(left, true), (right, true), (left, false), (right, false)] {
        app.event(Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        });
        app.run();
    }
    wait(&mut app, 2_500);
    assert_eq!(heard(&app), "A");
}

#[test]
fn a_new_layout_shows_at_once() {
    let mut app = open();
    app.get_by_label("2 keys").click();
    app.run();
    assert!(app.query_by_label("Hold to key").is_none());
    app.key_press(Key::Z);
    app.run();
    wait(&mut app, 2_500);
    assert_eq!(heard(&app), "E");
}

#[test]
fn clicks_outside_the_pad_do_not_key() {
    let mut app = open();
    click(&mut app, "Mouse");
    app.get_by_label("Connect").click_secondary();
    app.run();
    click(&mut app, "Train");
    click(&mut app, "Talk");
    wait(&mut app, 2_500);
    assert_eq!(heard(&app), "");
}

#[test]
fn the_mouse_works_for_sending_exercises() {
    let mut app = open();
    click(&mut app, "Mouse");
    click(&mut app, "Train");
    click(&mut app, "Send");
    click(&mut app, "Start");
    click_pad(&mut app, &[PointerButton::Primary]);
    wait(&mut app, 2_000);
    assert_eq!(app.state().station.training.report().unwrap().text, "E");
}

/// Keys T, which takes effect within 2 seconds.
fn key_t(app: &mut Harness<'_, App>) {
    app.key_down(Key::Space);
    app.run();
    wait(app, 300);
    app.key_up(Key::Space);
    app.run();
    wait(app, 2_000);
}

#[test]
fn backspace_and_the_button_erase_a_word() {
    let mut app = open();
    key_t(&mut app);
    key_t(&mut app);
    assert_eq!(heard(&app), "T T");
    app.key_press(Key::Backspace);
    app.run();
    wait(&mut app, 3_000);
    assert_eq!(heard(&app), "T");
    click(&mut app, "Erase word");
    wait(&mut app, 3_000);
    assert_eq!(heard(&app), "");
}

#[test]
fn backspace_edits_text_while_typing() {
    let mut app = open();
    key_t(&mut app);
    app.get_by_label("Callsign").focus();
    app.run();
    app.get_by_label("Callsign").type_text("AB");
    app.run();
    app.key_press(Key::Backspace);
    app.run();
    wait(&mut app, 3_000);
    assert_eq!(app.state().station.settings().callsign, "A");
    assert_eq!(heard(&app), "T");
}

#[test]
fn backspace_does_not_spoil_a_sending_exercise() {
    let mut app = open();
    click(&mut app, "Train");
    click(&mut app, "Send");
    click(&mut app, "Start");
    app.key_press(Key::Backspace);
    app.run();
    wait(&mut app, 6_000);
    assert_eq!(app.state().station.training.phase(), Phase::Sending);
    assert!(app.state().station.training.report().is_none());
}

#[test]
fn typing_does_not_key() {
    let mut app = open();
    app.get_by_label("Callsign").focus();
    app.run();
    app.get_by_label("Callsign").type_text("AZ X");
    app.key_press(Key::Space);
    app.run();
    wait(&mut app, 2_000);
    assert_eq!(app.state().station.settings().callsign, "AZ X");
    assert_eq!(heard(&app), "");
}

#[test]
fn explains_why_it_can_not_connect() {
    let mut app = open();
    click(&mut app, "Connect");
    app.get_by_label_contains("Enter a server");
    assert!(!app.state().station.is_on());
}

#[test]
fn a_lesson_can_be_typed_along_and_graded() {
    let mut app = open();
    click(&mut app, "Train");
    app.get_by_label("Lesson 1 of 40");
    click(&mut app, "Start");
    wait(&mut app, 12_000);
    let sent = app.state().station.training.sent().trim().to_lowercase();
    assert!(!sent.is_empty());
    // The cursor is already in the field.
    assert!(app.get_by_label("What you hear").is_focused());
    app.get_by_label("What you hear").type_text(&sent);
    app.run();
    app.key_press(Key::Enter);
    app.run();
    app.get_by_label("100% correct");
    click(&mut app, "Passed! Add U");
    app.get_by_label("Lesson 2 of 40");
}

#[test]
fn a_drill_takes_one_answer_after_another() {
    let mut app = open();
    click(&mut app, "Train");
    click(&mut app, "Drill");
    click(&mut app, "Start");
    for count in 1..=2 {
        wait(&mut app, 4_500);
        assert_eq!(app.state().station.training.phase(), Phase::Answering);
        // The same answer twice in a row must count both times.
        app.get_by_label("Your answer").type_text("k");
        app.run();
        assert_eq!(app.state().station.training.score().0, count);
    }
    click(&mut app, "Stop");
    app.get_by_label("1 of 2 right");
    click(&mut app, "Stats");
    app.get_by_label("sessions");
}

#[test]
fn sending_is_graded() {
    let mut app = open();
    click(&mut app, "Train");
    click(&mut app, "Send");
    click(&mut app, "Start");
    app.key_press(Key::Space);
    app.run();
    wait(&mut app, 4_000);
    app.get_by_label("A receiver would hear");
    assert_eq!(heard(&app), "", "training stays private");
}

#[test]
fn copy_says_when_it_is_too_early() {
    let mut app = open();
    click(&mut app, "Train");
    click(&mut app, "Copy");
    click(&mut app, "Start");
    app.get_by_label_contains("Copy needs more characters");
}

#[test]
fn stats_show_charts_and_history() {
    let mut app = open();
    for i in 0..5 {
        let training = &mut app.state_mut().station.training;
        let progress = &mut training.progress;
        progress.finish(
            Mode::Learn,
            "KMKM",
            "KMKK",
            10.0,
            1_797_000_000 + i * 90_000,
        );
    }
    click(&mut app, "Train");
    click(&mut app, "Stats");
    app.get_by_label_contains("Learn: characters right, latest 75%");
    app.get_by_label("M heard as K, 5 times");
    assert_eq!(app.query_all_by_label("3 of 4 right").count(), 5);
}

#[test]
fn changed_speeds_are_used() {
    let mut app = open();
    let faster = Settings {
        wpm: 24,
        ..Settings::default()
    };
    let now = app.state().now;
    app.state_mut().station.update(faster, now);
    app.run();
    assert_eq!(app.state().station.training.sending_unit_ms, 50);
}
