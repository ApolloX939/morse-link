//! Practice sessions.

use eframe::egui::text::LayoutJob;
use eframe::egui::{Button, FontId, Key, RichText, Stroke, TextEdit, TextFormat, TextStyle, Ui};
use morse_core::training::{Grade, KOCH, Mode, SendReport};

use super::style::{self, AMBER, TEXT, WRONG};
use super::{Page, Screen, keys, stats};
use crate::station::Station;
use crate::store::Settings;
use crate::training::{Phase, Training};

impl Screen {
    pub(super) fn train(
        &mut self,
        ui: &mut Ui,
        station: &mut Station,
        settings: &mut Settings,
        now: u64,
    ) {
        match self.page {
            Page::Learn => self.learn(ui, station, settings, now),
            Page::Drill => self.drill(ui, station, settings, now),
            Page::Send => send(ui, station, now),
            Page::Copy => self.copy(ui, station, settings, now),
            Page::Stats => stats::show(ui, &station.training.progress),
        }
    }

    fn learn(&mut self, ui: &mut Ui, station: &mut Station, settings: &mut Settings, now: u64) {
        let training = &mut station.training;
        if training.phase() != Phase::Idle {
            return self.type_along(ui, training, now);
        }
        lesson(ui, training);
        if let Some(grade) = training.grade() {
            let passed = grade.passed();
            grade_view(ui, grade, "groups");
            if let Some(next) = training.next_character() {
                let label = format!("Passed! Add {next}");
                if ui.add(style::main_button(label)).clicked() {
                    training.jump_to(training.progress.known().len() + 1);
                }
            } else if passed {
                ui.label("Passed, and you know every character. Try Copy, or a faster speed.");
            } else {
                ui.label("90% passes the lesson. The ones you missed will come up more often.");
            }
        }
        self.start_button(ui, station, Mode::Learn, now);
        speeds(ui, settings);
    }

    fn copy(&mut self, ui: &mut Ui, station: &mut Station, settings: &mut Settings, now: u64) {
        let training = &mut station.training;
        if training.phase() != Phase::Idle {
            return self.type_along(ui, training, now);
        }
        ui.label("A minute of words, radio terms and callsigns, using the characters you know.");
        if let Some(problem) = training.problem() {
            ui.label(RichText::new(problem).color(AMBER));
        }
        if let Some(grade) = training.grade() {
            grade_view(ui, grade, "words");
        }
        self.start_button(ui, station, Mode::Copy, now);
        speeds(ui, settings);
    }

    fn drill(&mut self, ui: &mut Ui, station: &mut Station, settings: &mut Settings, now: u64) {
        let training = &mut station.training;
        let (answered, right) = training.score();
        let score = format!("{right} of {answered} right");
        if training.phase() == Phase::Idle {
            ui.label("One character at a time. Type it as soon as you recognize it.");
            if answered > 0 {
                style::title(ui, score);
            }
            self.start_button(ui, station, Mode::Drill, now);
            speeds(ui, settings);
            return;
        }
        let is_waiting = training.phase() == Phase::Answering;
        ui.heading(if is_waiting {
            "What was that?".into()
        } else {
            verdict(training)
        });
        ui.label(score);
        self.typing_field(ui, training, "Your answer", now);
        ui.horizontal(|ui| {
            if ui.add_enabled(is_waiting, Button::new("Replay")).clicked() {
                training.replay(now);
                self.wants_focus = true;
            }
            if ui.add_enabled(is_waiting, Button::new("Show me")).clicked() {
                training.give_up(now);
                self.wants_focus = true;
            }
            if ui.add(style::main_button("Stop")).clicked() {
                training.finish(now);
            }
        });
    }

    fn start_button(&mut self, ui: &mut Ui, station: &mut Station, mode: Mode, now: u64) {
        if ui.add(style::main_button("Start")).clicked() {
            station.start(mode, now);
            self.wants_focus = true;
        }
    }

    /// What to do while code plays: type, or stop early.
    fn type_along(&mut self, ui: &mut Ui, training: &mut Training, now: u64) {
        ui.label(if training.phase() == Phase::Playing {
            "Type what you hear. Skip anything you miss."
        } else {
            "That's all. Finish typing."
        });
        let is_done = self.typing_field(ui, training, "What you hear", now);
        ui.horizontal(|ui| {
            if ui.add(style::main_button("Grade now")).clicked() || is_done {
                training.finish(now);
            }
            if ui.button("Cancel").clicked() {
                training.cancel(now);
                training.clear();
            }
        });
    }

    /// Returns whether Enter was pressed.
    fn typing_field(
        &mut self,
        ui: &mut Ui,
        training: &mut Training,
        label: &str,
        now: u64,
    ) -> bool {
        let name = ui.label(RichText::new(label).small());
        let mut text = training.typed().to_owned();
        let edit = TextEdit::singleline(&mut text)
            .font(FontId::monospace(22.0))
            .desired_width(f32::INFINITY);
        let response = ui.add(edit).labelled_by(name.id);
        if response.changed() {
            training.type_text(&text, now);
        }
        if std::mem::take(&mut self.wants_focus) {
            response.request_focus();
        }
        let is_done = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if is_done {
            self.wants_focus = true;
        }
        is_done
    }
}

fn lesson(ui: &mut Ui, training: &mut Training) {
    let known = training.progress.known();
    let count = known.len();
    style::title(ui, format!("Lesson {} of {}", count - 1, KOCH.len() - 1));
    let spaced: Vec<String> = known.chars().map(String::from).collect();
    ui.label(RichText::new(spaced.join(" ")).monospace());
    ui.horizontal(|ui| {
        if ui.add_enabled(count > 2, Button::new("Back")).clicked() {
            training.jump_to(count - 1);
        }
        let can_skip = count < KOCH.len();
        if ui.add_enabled(can_skip, Button::new("Skip")).clicked() {
            training.jump_to(count + 1);
        }
    });
}

/// How the latest answer in a drill went.
fn verdict(training: &Training) -> String {
    let Some(answer) = training.answer() else {
        return "Listen…".into();
    };
    let sent = answer.sent;
    match (answer.typed, answer.reaction_ms) {
        (None, _) => format!("That was {sent}"),
        (Some(typed), _) if typed != sent => format!("That was {sent}, not {typed}"),
        (_, Some(ms)) => format!("{sent} is right, in {:.1} s", f64::from(ms) / 1000.0),
        (_, None) => format!("{sent} is right"),
    }
}

fn speeds(ui: &mut Ui, settings: &mut Settings) {
    ui.add_space(8.0);
    ui.horizontal(|ui| keys::speed(ui, "Letters", &mut settings.character_wpm));
    ui.horizontal(|ui| keys::speed(ui, "Overall", &mut settings.overall_wpm));
    style::small(
        ui,
        "A lower overall speed adds time to think between letters.",
    );
}

fn send(ui: &mut Ui, station: &mut Station, now: u64) {
    let training = &station.training;
    let is_sending = training.phase() == Phase::Sending;
    let has_text = !training.sent().is_empty();
    if has_text {
        style::small(ui, "Key this");
        ui.label(RichText::new(training.sent()).monospace().size(28.0));
    } else {
        ui.label(
            "Key the text you're given with the keys below. Pause for 3 seconds to have it graded.",
        );
    }
    let label = match (is_sending, has_text) {
        (true, _) => "Different text",
        (false, true) => "Next",
        (false, false) => "Start",
    };
    if ui.add(style::main_button(label)).clicked() {
        station.start(Mode::Send, now);
    }
    if let Some(report) = station.training.report() {
        report_view(ui, report);
    }
}

fn report_view(ui: &mut Ui, report: &SendReport) {
    let number = |value: Option<f64>| value.map_or("–".into(), |v| format!("{v:.1}"));
    style::small(ui, "A receiver would hear");
    let text = report.text.trim();
    let text = if text.is_empty() { "nothing" } else { text };
    ui.label(RichText::new(text).monospace());
    style::title(
        ui,
        format!(
            "{}% copied · {}% timing · {:.1} WPM",
            report.copied, report.timing, report.wpm
        ),
    );
    style::small(
        ui,
        format!(
            "In dits: dah {} (3), inside letters {} (1), between letters {} (3), between words {} (7)",
            number(report.dah),
            number(report.inner_gap),
            number(report.letter_gap),
            number(report.word_gap),
        ),
    );
    for tip in report.tips.iter().take(3) {
        ui.label(format!("• {tip}"));
    }
}

fn grade_view(ui: &mut Ui, grade: &Grade, unit: &str) {
    ui.heading(format!(
        "{:.0}% correct",
        (grade.accuracy() * 100.0).floor()
    ));
    style::small(
        ui,
        format!(
            "{} of {} characters · {} extra · {} of {} {unit} perfect",
            grade.correct, grade.sent, grade.extra, grade.perfect_words, grade.words
        ),
    );
    let font = TextStyle::Monospace.resolve(ui.style());
    let right = TextFormat::simple(font.clone(), TEXT);
    let missed = TextFormat {
        underline: Stroke::new(1.0, WRONG),
        ..TextFormat::simple(font, WRONG)
    };
    let mut marks = LayoutJob::default();
    let mut word = 0;
    for mark in &grade.marks {
        if mark.word != word {
            marks.append("  ", 0.0, right.clone());
            word = mark.word;
        }
        let typed = mark.typed.unwrap_or('–');
        match mark.sent {
            None => marks.append(&format!("+{typed}"), 0.0, missed.clone()),
            Some(sent) if mark.is_correct() => {
                marks.append(&sent.to_string(), 0.0, right.clone());
            }
            Some(sent) => marks.append(&format!("{sent}({typed})"), 0.0, missed.clone()),
        }
    }
    ui.label(marks);
    style::small(
        ui,
        "Underlined: what was sent, then what you typed. + marks extra characters.",
    );
}
