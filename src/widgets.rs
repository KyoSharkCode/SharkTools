//! The pieces the screens are made of, with the look of SharkCut's own
//! (`Boton.qml`, `Chip.qml`, `Pestana.qml`): panels, buttons, chips, switches.

use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, CursorIcon, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::theme;

/// Space between the border of a panel and what it holds.
pub const PANEL_PADDING: f32 = 18.0;

/// Draws a panel of `size` (a raised rectangle with a thin border) and lays
/// `content` out inside it.
pub fn panel<R>(ui: &mut Ui, size: Vec2, border: Color32, content: impl FnOnce(&mut Ui) -> R) -> R {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect(rect, theme::RADIO, theme::PANEL, Stroke::new(1.0, border), StrokeKind::Inside);
    }
    let builder = egui::UiBuilder::new().max_rect(rect.shrink(PANEL_PADDING)).layout(egui::Layout::top_down(egui::Align::Min));
    let mut child = ui.new_child(builder);
    content(&mut child)
}

#[derive(Clone, Copy, PartialEq)]
pub enum ButtonKind {
    /// The main action: raised, with the accent on border and text.
    Primary,
    /// An update: like the main action, in the colour of notices.
    Update,
    /// Any other action: transparent with a quiet border.
    Plain,
}

/// A button with the style of the theme.
pub fn button(ui: &mut Ui, text: &str, kind: ButtonKind, enabled: bool) -> Response {
    let accent = match kind {
        ButtonKind::Primary => Some(theme::ACENTO),
        ButtonKind::Update => Some(theme::AVISO),
        ButtonKind::Plain => None,
    };
    let color = accent.unwrap_or(theme::TEXTO);
    let font = if accent.is_some() { theme::bold(theme::TAM_TEXTO) } else { theme::body(theme::TAM_TEXTO) };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let size = vec2((galley.size().x + 28.0).max(72.0), 32.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let fade = if enabled { 1.0 } else { 0.4 };
        let fill = if enabled && response.is_pointer_button_down_on() {
            theme::BORDE
        } else if (enabled && response.hovered()) || accent.is_some() {
            theme::PANEL_ELEVADO
        } else {
            Color32::TRANSPARENT
        };
        let border = accent.unwrap_or(theme::BORDE).gamma_multiply(fade);
        ui.painter().rect(rect, theme::RADIO, fill.gamma_multiply(fade), Stroke::new(1.0, border), StrokeKind::Inside);
        let origin = rect.center() - galley.size() / 2.0;
        ui.painter().galley_with_override_text_color(origin, galley, color.gamma_multiply(fade));
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A quiet action written as text, underlined under the pointer.
pub fn text_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), theme::body(theme::TAM_TEXTO), color);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(4.0, 8.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let origin = rect.center() - galley.size() / 2.0;
        let (width, height) = (galley.size().x, galley.size().y);
        ui.painter().galley(origin, galley, color);
        if response.hovered() {
            let y = origin.y + height + 0.5;
            ui.painter().line_segment([pos2(origin.x, y), pos2(origin.x + width, y)], Stroke::new(1.0, color));
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A square button with three dots, for the menu of less common actions.
pub fn more_button(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if response.hovered() { theme::PANEL_ELEVADO } else { Color32::TRANSPARENT };
        ui.painter().rect(rect, theme::RADIO, fill, Stroke::new(1.0, theme::BORDE), StrokeKind::Inside);
        for offset in [-5.0, 0.0, 5.0] {
            ui.painter().circle_filled(rect.center() + vec2(offset, 0.0), 1.5, theme::TEXTO_SECUNDARIO);
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A discreet label in capitals inside a bordered pill.
pub fn chip(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let mut job = egui::text::LayoutJob::default();
    let format = egui::TextFormat {
        font_id: theme::bold(theme::TAM_TEXTO_PEQUENO),
        color,
        extra_letter_spacing: 1.0,
        ..Default::default()
    };
    job.append(&text.to_uppercase(), 0.0, format);
    let galley = ui.painter().layout_job(job);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(14.0, 6.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let radius = CornerRadius::from(rect.height() / 2.0);
        ui.painter().rect(rect, radius, theme::PANEL_ELEVADO, Stroke::new(1.0, theme::BORDE), StrokeKind::Inside);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    response
}

/// A tab of the top bar.
pub fn tab(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let (font, color) = if selected {
        (theme::bold(theme::TAM_TEXTO), theme::TEXTO)
    } else {
        (theme::body(theme::TAM_TEXTO), theme::TEXTO_SECUNDARIO)
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 28.0, 30.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if selected {
            ui.painter().rect(rect, theme::RADIO, theme::PANEL_ELEVADO, Stroke::new(1.0, theme::ACENTO), StrokeKind::Inside);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, theme::RADIO, theme::PANEL);
        }
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// An on/off switch.
pub fn switch(ui: &mut Ui, on: &mut bool, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, mut response) = ui.allocate_exact_size(vec2(38.0, 20.0), sense);
    if enabled && response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *on, ""));
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let fade = if enabled { 1.0 } else { 0.4 };
        let (track, border) = if *on { (theme::ACENTO.gamma_multiply(0.3), theme::ACENTO) } else { (theme::FONDO, theme::BORDE) };
        let radius = CornerRadius::from(rect.height() / 2.0);
        ui.painter().rect(rect, radius, track.gamma_multiply(fade), Stroke::new(1.0, border.gamma_multiply(fade)), StrokeKind::Inside);
        let x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), how_on);
        let knob = if *on { theme::ACENTO } else { theme::TEXTO_SECUNDARIO };
        ui.painter().circle_filled(pos2(x, rect.center().y), 6.0, knob.gamma_multiply(fade));
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A progress bar; without a `fraction` it draws a band moving from side to side.
pub fn progress(ui: &mut Ui, width: f32, fraction: Option<f32>, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.painter().rect(rect, 3.0, theme::FONDO, Stroke::new(1.0, theme::BORDE), StrokeKind::Outside);
    let bar = match fraction {
        Some(fraction) => {
            let width = (rect.width() * fraction.clamp(0.0, 1.0)).max(rect.height());
            Rect::from_min_size(rect.min, vec2(width, rect.height()))
        }
        None => {
            let time = ui.input(|input| input.time) as f32;
            let band = rect.width() * 0.3;
            let phase = (time * 0.9).rem_euclid(2.0);
            let offset = (rect.width() - band) * if phase < 1.0 { phase } else { 2.0 - phase };
            Rect::from_min_size(rect.min + vec2(offset, 0.0), vec2(band, rect.height()))
        }
    };
    ui.painter().rect_filled(bar, 3.0, color);
}

/// The settings button: a cog, highlighted while the settings are open.
pub fn gear_button(ui: &mut Ui, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if selected || response.hovered() { theme::PANEL_ELEVADO } else { Color32::TRANSPARENT };
        let border = if selected { theme::ACENTO } else { theme::BORDE };
        ui.painter().rect(rect, theme::RADIO, fill, Stroke::new(1.0, border), StrokeKind::Inside);
        let color = if selected || response.hovered() { theme::TEXTO } else { theme::TEXTO_SECUNDARIO };
        let center = rect.center();
        // Eight teeth around a ring.
        for tooth in 0..8 {
            let angle = tooth as f32 * std::f32::consts::TAU / 8.0;
            let direction = vec2(angle.cos(), angle.sin());
            ui.painter().line_segment([center + direction * 6.0, center + direction * 9.0], Stroke::new(2.6, color));
        }
        ui.painter().circle_stroke(center, 5.2, Stroke::new(2.2, color));
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A filter of the library: a pill that is outlined in the accent when chosen.
pub fn filter(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let (font, color) = if selected {
        (theme::bold(theme::TAM_TEXTO), theme::TEXTO)
    } else {
        (theme::body(theme::TAM_TEXTO), theme::TEXTO_SECUNDARIO)
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 24.0, 28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let radius = CornerRadius::from(rect.height() / 2.0);
        let (fill, border) = if selected {
            (theme::PANEL_ELEVADO, theme::ACENTO)
        } else if response.hovered() {
            (theme::PANEL_ELEVADO, theme::BORDE)
        } else {
            (theme::PANEL, theme::BORDE)
        };
        ui.painter().rect(rect, radius, fill, Stroke::new(1.0, border), StrokeKind::Inside);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// The button to support the project: a heart and a text.
pub fn support_button(ui: &mut Ui, text: &str) -> Response {
    let color = theme::AVISO;
    let galley = ui.painter().layout_no_wrap(text.to_string(), theme::bold(theme::TAM_TEXTO), color);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 46.0, 30.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if response.hovered() { theme::BORDE } else { theme::PANEL_ELEVADO };
        ui.painter().rect(rect, theme::RADIO, fill, Stroke::new(1.0, color.gamma_multiply(0.7)), StrokeKind::Inside);
        // A heart: two circles and a triangle under them.
        let heart = pos2(rect.left() + 19.0, rect.center().y - 0.5);
        for side in [-1.0, 1.0] {
            ui.painter().circle_filled(heart + vec2(side * 2.9, -1.8), 3.2, color);
        }
        let triangle = vec![heart + vec2(-5.7, -0.3), heart + vec2(5.7, -0.3), heart + vec2(0.0, 6.2)];
        ui.painter().add(egui::Shape::convex_polygon(triangle, color, Stroke::NONE));
        let origin = pos2(rect.left() + 32.0, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(origin, galley, color);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}
