//! Colors and small building blocks, matching the phone app.

use eframe::egui::{
    Align2, Button, Color32, Context, CornerRadius, FontId, Response, RichText, Role, Sense,
    Stroke, TextStyle, Theme, Ui, Visuals, WidgetInfo, vec2,
};

pub const AMBER: Color32 = Color32::from_rgb(0xFF, 0xC1, 0x45);
pub const ON_AMBER: Color32 = Color32::from_rgb(0x2A, 0x1D, 0x00);
pub const BACKGROUND: Color32 = Color32::from_rgb(0x0E, 0x1A, 0x26);
pub const RAISED: Color32 = Color32::from_rgb(0x1D, 0x32, 0x47);
pub const OUTLINE: Color32 = Color32::from_rgb(0x4A, 0x5A, 0x6A);
pub const TEXT: Color32 = Color32::from_rgb(0xE6, 0xE8, 0xEC);
pub const FAINT_TEXT: Color32 = Color32::from_rgb(0xA8, 0xB3, 0xBF);
pub const WRONG: Color32 = Color32::from_rgb(0xFF, 0xB4, 0xAB);
/// A darker step of amber, which reads better as a thin line.
pub const CHART_LINE: Color32 = Color32::from_rgb(0xC9, 0x8A, 0x1B);

pub const ICON_SIZE: u32 = 64;

pub fn apply_style(context: &Context) {
    context.set_theme(Theme::Dark);
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = BACKGROUND;
    visuals.extreme_bg_color = Color32::from_rgb(0x08, 0x11, 0x1A);
    visuals.override_text_color = Some(TEXT);
    visuals.weak_text_color = Some(FAINT_TEXT);
    visuals.selection.bg_fill = Color32::from_rgb(0x5A, 0x43, 0x0C);
    visuals.selection.stroke = Stroke::new(1.0, AMBER);
    let widgets = &mut visuals.widgets;
    widgets.inactive.bg_stroke = Stroke::new(1.0, OUTLINE);
    widgets.inactive.bg_fill = RAISED;
    widgets.inactive.weak_bg_fill = BACKGROUND;
    widgets.hovered.weak_bg_fill = RAISED;
    widgets.hovered.bg_stroke = Stroke::new(1.0, AMBER);
    widgets.active.bg_stroke = Stroke::new(1.0, AMBER);
    for widget in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(8);
    }
    context.set_visuals_of(Theme::Dark, visuals);
    context.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(14.0, 7.0);
        style.spacing.interact_size.y = 30.0;
        for (kind, size) in [
            (TextStyle::Body, 15.0),
            (TextStyle::Button, 15.0),
            (TextStyle::Monospace, 16.0),
            (TextStyle::Small, 12.5),
            (TextStyle::Heading, 24.0),
        ] {
            if let Some(font) = style.text_styles.get_mut(&kind) {
                font.size = size;
            }
        }
    });
}

/// The letter A in amber, as pixels.
pub fn icon() -> Vec<u8> {
    let size = ICON_SIZE as i32;
    let mut pixels = Vec::new();
    for y in 0..size {
        for x in 0..size {
            let is_mark = |left: i32, right: i32| {
                // A bar with round ends, 14 pixels high.
                let nearest = x.clamp(left + 7, right - 7);
                (x - nearest).pow(2) + (y - 32).pow(2) <= 49
            };
            let color = if is_mark(8, 22) || is_mark(28, 57) {
                AMBER
            } else {
                BACKGROUND
            };
            pixels.extend(color.to_array());
        }
    }
    pixels
}

/// The width of each of `count` tabs that share a row.
pub fn tab_width(ui: &Ui, count: usize) -> f32 {
    let gaps = ui.spacing().item_spacing.x * (count - 1) as f32;
    (ui.available_width() - gaps) / count as f32
}

pub fn tab(ui: &mut Ui, label: &str, is_open: bool, width: f32, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_open, label));
    let color = if is_open {
        AMBER
    } else if response.hovered() || response.has_focus() {
        TEXT
    } else {
        FAINT_TEXT
    };
    let painter = ui.painter();
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(size),
        color,
    );
    let line = if is_open {
        Stroke::new(3.0, AMBER)
    } else {
        Stroke::new(1.0, OUTLINE)
    };
    painter.hline(rect.x_range(), rect.bottom() - 1.5, line);
    response
}

pub fn main_button(text: impl Into<String>) -> Button<'static> {
    Button::new(RichText::new(text).color(ON_AMBER)).fill(AMBER)
}

pub fn title(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(17.0).strong());
}

pub fn small(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).small().color(FAINT_TEXT));
}

pub fn problem(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(WRONG));
}
