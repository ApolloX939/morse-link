//! Talking to others in a channel.

use eframe::egui::{Align, Checkbox, Layout, RichText, ScrollArea, TextEdit, Ui};
use morse_core::protocol::MAX_NAME_CHARS;

use super::style::{self, AMBER};
use crate::relay::Link;
use crate::station::Station;
use crate::store::Settings;

pub fn show(ui: &mut Ui, station: &mut Station, settings: &mut Settings) {
    let mut is_on = station.is_on();
    let label = RichText::new("Connect").size(17.0).strong();
    if ui.add(Checkbox::new(&mut is_on, label)).changed() {
        station.turn_network(is_on);
    }
    if let Some(problem) = station.problem() {
        style::problem(ui, problem);
    } else {
        style::small(ui, status(station));
    }
    if !is_on {
        connection(ui, settings);
    }
    ui.separator();

    let button_height = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    ScrollArea::vertical()
        .id_salt("messages")
        .max_height(ui.available_height() - button_height)
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if station.lines().is_empty() {
                style::small(ui, "What you and others key will appear here.");
            }
            for line in station.lines() {
                let from = line.from.as_deref().unwrap_or("You");
                ui.label(RichText::new(from).small().color(AMBER));
                ui.label(RichText::new(&line.text).size(18.0));
            }
        });
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let button = ui.button("Erase word");
        let hint = "Sends 8 dits, which erases your last word for everyone (Backspace)";
        if button.on_hover_text(hint).clicked() {
            station.erase_word();
        }
    });
}

fn status(station: &Station) -> String {
    match station.link() {
        Link::Offline => "Off".into(),
        Link::Connecting => "Connecting…".into(),
        Link::Retrying(reason) => format!("Retrying: {reason}"),
        Link::Online => {
            let channel = station.settings().channel.trim();
            let others = match station.peers() {
                [] => "nobody else yet".into(),
                peers => peers.join(", "),
            };
            format!("In {channel} with {others}")
        }
    }
}

fn connection(ui: &mut Ui, settings: &mut Settings) {
    let field = |ui: &mut Ui, label: &str, hint: &str, text: &mut String, limit: usize| {
        ui.vertical(|ui| {
            let name = ui.label(RichText::new(label).small());
            let edit = TextEdit::singleline(text)
                .hint_text(hint)
                .char_limit(limit)
                .desired_width(f32::INFINITY);
            ui.add(edit).labelled_by(name.id);
        });
    };
    field(ui, "Server", "192.168.1.5", &mut settings.server, 200);
    ui.columns(2, |columns| {
        let callsign = &mut settings.callsign;
        field(&mut columns[0], "Callsign", "", callsign, MAX_NAME_CHARS);
        let channel = &mut settings.channel;
        field(&mut columns[1], "Channel", "", channel, MAX_NAME_CHARS);
    });
}
