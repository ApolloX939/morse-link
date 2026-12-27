//! What the window shows.

mod keys;
mod stats;
mod style;
mod talk;
mod train;

pub use style::{ICON_SIZE, apply_style, icon};

use eframe::egui::{CentralPanel, Frame, Margin, Panel, ScrollArea, Ui};

use crate::station::Station;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    #[default]
    Learn,
    Drill,
    Send,
    Copy,
    Stats,
}

impl Page {
    const ALL: [(Self, &str); 5] = [
        (Self::Learn, "Learn"),
        (Self::Drill, "Drill"),
        (Self::Send, "Send"),
        (Self::Copy, "Copy"),
        (Self::Stats, "Stats"),
    ];
}

#[derive(Debug, Default)]
pub struct Screen {
    page: Page,
    /// Puts the cursor in the answer field at the next opportunity.
    wants_focus: bool,
}

impl Screen {
    pub fn show(&mut self, ui: &mut Ui, station: &mut Station, now: u64) {
        let old = station.settings().clone();
        let mut settings = old.clone();

        Panel::top("tabs")
            .frame(padding(12, 0))
            .show_separator_line(false)
            .show(ui, |ui| self.tabs(ui, station, now));

        let has_keys = !station.is_training() || self.page == Page::Send;
        if has_keys {
            let panel = Panel::bottom("keys")
                .frame(padding(8, 12))
                .show_separator_line(false)
                .show(ui, |ui| keys::show(ui, station, &mut settings, now));
            // Its height is only a guess at first, which puts it too low.
            if panel.response.rect.bottom() > ui.max_rect().bottom() + 1.0 {
                ui.ctx().request_discard("the keys did not fit");
            }
        }
        CentralPanel::default().frame(padding(8, 4)).show(ui, |ui| {
            for problem in [station.sound_problem(), station.save_problem()]
                .into_iter()
                .flatten()
            {
                style::problem(ui, problem);
            }
            if station.is_training() {
                ScrollArea::vertical()
                    .id_salt(self.page as u8)
                    .auto_shrink(false)
                    .show(ui, |ui| self.train(ui, station, &mut settings, now));
            } else {
                talk::show(ui, station, &mut settings);
            }
        });
        if settings != old {
            station.update(settings, now);
        }
    }

    fn tabs(&mut self, ui: &mut Ui, station: &mut Station, now: u64) {
        ui.horizontal(|ui| {
            let width = style::tab_width(ui, 2);
            for (label, is_training) in [("Talk", false), ("Train", true)] {
                let is_open = station.is_training() == is_training;
                if style::tab(ui, label, is_open, width, 18.0).clicked() && !is_open {
                    station.open_training(is_training, now);
                }
            }
        });
        if !station.is_training() {
            return;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let width = style::tab_width(ui, Page::ALL.len());
            for (page, label) in Page::ALL {
                let is_open = self.page == page;
                if style::tab(ui, label, is_open, width, 15.0).clicked() && !is_open {
                    station.open_training(true, now);
                    self.page = page;
                }
            }
        });
    }
}

fn padding(top: i8, bottom: i8) -> Frame {
    Frame::new().fill(style::BACKGROUND).inner_margin(Margin {
        left: 16,
        right: 16,
        top,
        bottom,
    })
}
