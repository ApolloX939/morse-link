//! Progress over time.

use chrono::{DateTime, Local};
use eframe::egui::{
    Align2, CursorIcon, FontId, Grid, Pos2, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2,
    vec2,
};
use morse_core::training::{CharStats, Mode, Progress, Session};

use super::style::{self, AMBER, BACKGROUND, CHART_LINE, FAINT_TEXT, OUTLINE, TEXT};

const MIX_UPS: usize = 8;
const LATEST: usize = 20;
const BOX_WIDTH: f32 = 54.0;

pub fn show(ui: &mut Ui, progress: &Progress) {
    let sessions = &progress.sessions;
    if sessions.is_empty() {
        ui.label("Your progress will appear here after your first practice session.");
        return;
    }
    let (sent, correct) = progress.practiced().fold((0, 0), |(s, c), (_, stats)| {
        (s + stats.sent, c + stats.correct)
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 28.0;
        tile(ui, progress.known().len().to_string(), "characters learned");
        tile(ui, sessions.len().to_string(), "sessions");
        if let Some(percent) = (100 * correct).checked_div(sent) {
            tile(ui, format!("{percent}%"), "right overall");
        }
    });
    if sent > 0 {
        characters(ui, progress);
    }

    let of = |mode| sessions.iter().filter(move |s| s.mode == mode);
    let score = |s: &Session| f64::from(s.score);
    let percent = |v: f64| format!("{v:.0}%");
    let points = |mode, value: &dyn Fn(&Session) -> f64| -> Vec<Point> {
        of(mode).map(|s| (s.at, value(s))).collect()
    };
    chart(
        ui,
        "Learn: characters right",
        &points(Mode::Learn, &score),
        Some(100.0),
        &percent,
    );
    chart(
        ui,
        "Copy: characters right",
        &points(Mode::Copy, &score),
        Some(100.0),
        &percent,
    );
    chart(
        ui,
        "Copy: speed",
        &points(Mode::Copy, &|s| s.wpm),
        None,
        &|v| format!("{v:.0} WPM"),
    );
    let reactions: Vec<Point> = of(Mode::Drill)
        .filter_map(|s| Some((s.at, f64::from(s.reaction_ms?) / 1000.0)))
        .collect();
    let seconds = |v: f64| format!("{v:.1} s");
    chart(
        ui,
        "Drill: reaction time (lower is better)",
        &reactions,
        None,
        &seconds,
    );
    chart(
        ui,
        "Send: timing",
        &points(Mode::Send, &score),
        Some(100.0),
        &percent,
    );

    let mix_ups = progress.mix_ups();
    if !mix_ups.is_empty() {
        ui.add_space(8.0);
        style::title(ui, "Characters you mix up");
        for (sent, typed, times) in mix_ups.iter().take(MIX_UPS) {
            let times = match times {
                1 => "once".into(),
                n => format!("{n} times"),
            };
            ui.label(format!("{sent} heard as {typed}, {times}"));
        }
    }
    history(ui, sessions);
}

fn tile(ui: &mut Ui, value: String, label: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.heading(value);
        style::small(ui, label);
    });
}

fn characters(ui: &mut Ui, progress: &Progress) {
    ui.add_space(8.0);
    style::title(ui, "Characters");
    style::small(ui, "Percent right lately, and average reaction time");
    // Boxes don't wrap by themselves.
    let gap = ui.spacing().item_spacing.x;
    let per_row = ((ui.available_width() + gap) / (BOX_WIDTH + gap)).max(1.0) as usize;
    let practiced: Vec<_> = progress.practiced().collect();
    for row in practiced.chunks(per_row) {
        ui.horizontal(|ui| {
            for (character, stats) in row {
                character_box(ui, *character, stats);
            }
        });
    }
    style::small(ui, "Highlighted characters are below 90%.");
}

fn character_box(ui: &mut Ui, character: char, stats: &CharStats) {
    let recent = (stats.recent_accuracy() * 100.0).round();
    let outline = if recent < 90.0 { AMBER } else { OUTLINE };
    let (rect, response) = ui.allocate_exact_size(vec2(BOX_WIDTH, 66.0), Sense::hover());
    let reaction = stats.reaction_ms().map_or("–".into(), |ms| {
        format!("{:.1} s", f64::from(ms) / 1000.0)
    });
    response.widget_info(|| {
        let text = format!("{character}: {recent:.0}%, {reaction}");
        WidgetInfo::labeled(Role::Label, true, text)
    });
    let painter = ui.painter();
    let stroke = Stroke::new(1.0, outline);
    painter.rect_stroke(rect, 8.0, stroke, StrokeKind::Inside);
    let small = FontId::proportional(12.5);
    for (y, text, font) in [
        (17.0, character.to_string(), FontId::monospace(18.0)),
        (36.0, format!("{recent:.0}%"), small.clone()),
        (52.0, reaction, small),
    ] {
        let place = rect.center_top() + vec2(0.0, y);
        painter.text(place, Align2::CENTER_CENTER, text, font, TEXT);
    }
}

/// When a session took place, and one of its results.
type Point = (u64, f64);

/// One measure over time. Point at it to read a session's value.
fn chart(
    ui: &mut Ui,
    title: &str,
    points: &[Point],
    top: Option<f64>,
    format: &dyn Fn(f64) -> String,
) {
    let [_, .., latest] = points else { return };
    ui.add_space(8.0);
    style::title(ui, title);
    let highest = top.unwrap_or_else(|| {
        let most = points.iter().map(|p| p.1).fold(0.0, f64::max);
        (most * 1.2).max(0.1)
    });

    // The line above the plot shows the chosen session, so leave room for it.
    let caption_height = 18.0;
    let size = vec2(ui.available_width(), 110.0 + caption_height);
    let (area, response) = ui.allocate_exact_size(size, Sense::hover());
    let response = response.on_hover_cursor(CursorIcon::Crosshair);
    let mut plot = area;
    plot.min += vec2(58.0, caption_height + 8.0);
    plot.max -= vec2(8.0, 8.0);

    let last = points.len() - 1;
    let place = |i: usize| -> Pos2 {
        let across = i as f32 / last as f32;
        let up = (points[i].1 / highest) as f32;
        pos2(
            plot.left() + plot.width() * across,
            plot.bottom() - plot.height() * up,
        )
    };
    let hovered = response.hover_pos().map(|pointer| {
        let across = (pointer.x - plot.left()) / plot.width();
        (across.clamp(0.0, 1.0) * last as f32).round() as usize
    });
    let chosen = hovered.unwrap_or(last);
    response.widget_info(|| {
        let text = format!("{title}, latest {}", format(latest.1));
        WidgetInfo::labeled(Role::Label, true, text)
    });

    let painter = ui.painter();
    let small = FontId::proportional(12.0);
    let caption = format!("{}: {}", date(points[chosen].0), format(points[chosen].1));
    painter.text(
        area.left_top(),
        Align2::LEFT_TOP,
        caption,
        small.clone(),
        FAINT_TEXT,
    );
    for share in [0.0, 0.5, 1.0] {
        let y = plot.bottom() - plot.height() * share as f32;
        painter.hline(plot.x_range(), y, Stroke::new(1.0, OUTLINE));
        let label = pos2(area.left(), y);
        painter.text(
            label,
            Align2::LEFT_CENTER,
            format(highest * share),
            small.clone(),
            FAINT_TEXT,
        );
    }
    if hovered.is_some() {
        painter.vline(
            place(chosen).x,
            plot.y_range(),
            Stroke::new(1.0, FAINT_TEXT),
        );
    }
    painter.line(
        (0..=last).map(place).collect(),
        Stroke::new(2.0, CHART_LINE),
    );
    painter.circle_filled(place(chosen), 6.0, BACKGROUND);
    painter.circle_filled(place(chosen), 4.0, CHART_LINE);
}

fn history(ui: &mut Ui, sessions: &[Session]) {
    ui.add_space(8.0);
    style::title(ui, "Latest sessions");
    ui.spacing_mut().interact_size.y = 0.0;
    Grid::new("history")
        .num_columns(3)
        .spacing([24.0, 6.0])
        .show(ui, |ui| {
            for session in sessions.iter().rev().take(LATEST) {
                style::small(ui, date(session.at));
                style::small(ui, format!("{:?}", session.mode));
                style::small(
                    ui,
                    match session.mode {
                        Mode::Send => format!("{}% timing, {:.0} WPM", session.score, session.wpm),
                        _ => format!("{} of {} right", session.correct, session.sent),
                    },
                );
                ui.end_row();
            }
        });
}

fn date(seconds: u64) -> String {
    let time = i64::try_from(seconds).ok();
    let time = time.and_then(|s| DateTime::from_timestamp(s, 0));
    time.map_or_else(String::new, |t| {
        let local = t.with_timezone(&Local);
        local.format("%b %-d, %Y %-I:%M %p").to_string()
    })
}
