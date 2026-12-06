//! Reusable UI pieces in the Ember style.

use crate::theme::{self, AMBER, BORDER, CRIMSON, ORANGE, SURFACE_RAISED, TEXT, TEXT_MUTED};
use eframe::egui::{
    self, Color32, CornerRadius, Mesh, Pos2, Rect, Response, RichText, Sense, Stroke, Ui, Vec2,
};
use egui_phosphor::regular as ph;

/// Linear interpolation across the Ember flame gradient (0 = amber, 1 = crimson).
pub fn flame(t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |a: Color32, b: Color32, t: f32| {
        Color32::from_rgb(
            (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t) as u8,
            (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t) as u8,
            (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t) as u8,
        )
    };
    if t < 0.5 {
        lerp(AMBER, ORANGE, t * 2.0)
    } else {
        lerp(ORANGE, CRIMSON, (t - 0.5) * 2.0)
    }
}

/// Fills a small rectangle with the flame gradient (used for underlines).
pub fn paint_flame_rect(painter: &egui::Painter, rect: Rect) {
    let mut mesh = Mesh::default();
    for (i, x) in [rect.left(), rect.right()].into_iter().enumerate() {
        let c = flame(i as f32);
        mesh.colored_vertex(Pos2::new(x, rect.top()), c);
        mesh.colored_vertex(Pos2::new(x, rect.bottom()), c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// Primary call-to-action button with the flame gradient.
pub fn primary_button(ui: &mut Ui, icon: &str, label: &str, enabled: bool) -> Response {
    primary_button_sized(ui, icon, label, enabled, 38.0)
}

/// Orange call-to-action button of an exact size (e.g. full width).
pub fn primary_button_fill(ui: &mut Ui, icon: &str, label: &str, enabled: bool, size: Vec2) -> Response {
    primary_button_impl(ui, icon, label, enabled, size.y, Some(size.x))
}

/// Large orange call-to-action button (flame gradient, white label).
pub fn primary_button_sized(ui: &mut Ui, icon: &str, label: &str, enabled: bool, height: f32) -> Response {
    primary_button_impl(ui, icon, label, enabled, height, None)
}

fn primary_button_impl(
    ui: &mut Ui,
    icon: &str,
    label: &str,
    enabled: bool,
    height: f32,
    width: Option<f32>,
) -> Response {
    let font = theme::heading(if height > 40.0 { 15.5 } else { 14.5 });
    let text = if icon.is_empty() {
        label.to_string()
    } else {
        format!("{icon}  {label}")
    };
    let text_color = if enabled {
        theme::ON_ACCENT
    } else {
        theme::TEXT_FAINT
    };
    let galley = ui.painter().layout_no_wrap(text, font, text_color);
    let size = Vec2::new(width.unwrap_or(galley.size().x + 40.0), height);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    if ui.is_rect_visible(rect) {
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered() && enabled);
        let painter = ui.painter_at(rect.expand(1.0));
        if enabled {
            let pressed = resp.is_pointer_button_down_on();
            let shade = 1.0 - 0.08 * hover - if pressed { 0.06 } else { 0.0 };
            paint_gradient_clipped(&painter, rect, shade);
        } else {
            painter.rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::TRACK);
        }
        let pos = rect.center() - galley.size() / 2.0;
        painter.galley(pos, galley, text_color);
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn paint_gradient_clipped(painter: &egui::Painter, rect: Rect, alpha: f32) {
    // Rounded-rectangle outline (convex), filled as a triangle fan whose vertex
    // colours follow the flame gradient from left to right.
    let r = (theme::RADIUS as f32).min(rect.height() / 2.0);
    let corners = [
        (Pos2::new(rect.right() - r, rect.top() + r), -90.0f32),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (Pos2::new(rect.left() + r, rect.bottom() - r), 90.0),
        (Pos2::new(rect.left() + r, rect.top() + r), 180.0),
    ];
    let mut outline = Vec::with_capacity(40);
    for (c, start) in corners {
        for i in 0..=8 {
            let a = (start + 90.0 * i as f32 / 8.0).to_radians();
            outline.push(c + Vec2::new(a.cos(), a.sin()) * r);
        }
    }
    let color_at = |p: Pos2| {
        let c = flame(0.15 + 0.5 * (p.x - rect.left()) / rect.width().max(1.0));
        Color32::from_rgb(
            (c.r() as f32 * alpha) as u8,
            (c.g() as f32 * alpha) as u8,
            (c.b() as f32 * alpha) as u8,
        )
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), color_at(rect.center()));
    for p in &outline {
        mesh.colored_vertex(*p, color_at(*p));
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Secondary button (surface fill).
pub fn button(ui: &mut Ui, icon: &str, label: &str) -> Response {
    let text = if label.is_empty() {
        icon.to_string()
    } else {
        format!("{icon}  {label}")
    };
    ui.add(
        egui::Button::new(RichText::new(text).size(14.0))
            .min_size(Vec2::new(0.0, 32.0))
            .corner_radius(CornerRadius::same(theme::RADIUS_SMALL)),
    )
}

/// Small icon-only button with tooltip.
pub fn icon_button(ui: &mut Ui, icon: &str, tooltip: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(icon).size(16.0))
            .frame_when_inactive(false)
            .min_size(Vec2::splat(30.0))
            .corner_radius(CornerRadius::same(theme::RADIUS_SMALL)),
    )
    .on_hover_text(tooltip)
}

/// Selectable chip used for quality/format choices.
pub fn chip(ui: &mut Ui, selected: bool, label: impl Into<String>) -> Response {
    let label = label.into();
    let font = egui::FontId::proportional(13.5);
    let color = if selected { theme::ON_ACCENT } else { TEXT };
    let galley = ui.painter().layout_no_wrap(label, font, color);
    let size = Vec2::new(galley.size().x + 22.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
        let r = CornerRadius::same(15);
        let p = ui.painter();
        if selected {
            p.rect_filled(rect, r, ORANGE);
        } else {
            let fill = SURFACE_RAISED.lerp_to_gamma(theme::SURFACE_HOVER, hover);
            p.rect_filled(rect, r, fill);
            p.rect_stroke(rect, r, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
        }
        p.galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Small rounded label, e.g. a support level or status.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::new(11.5, theme::semibold()),
        color,
    );
    let size = Vec2::new(galley.size().x + 14.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(10), color.gamma_multiply(0.16));
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, color);
    resp
}

/// Ember progress bar. `fraction = None` shows an indeterminate shimmer.
pub fn progress_bar(ui: &mut Ui, fraction: Option<f32>, width: f32, active: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    let r = CornerRadius::same(3);
    ui.painter().rect_filled(rect, r, theme::TRACK);
    match fraction {
        Some(f) => {
            let f = f.clamp(0.0, 1.0);
            if f > 0.0 {
                let fill =
                    Rect::from_min_size(rect.min, Vec2::new((rect.width() * f).max(6.0), rect.height()));
                let painter = ui.painter_at(fill);
                let mut mesh = Mesh::default();
                for (i, x) in [fill.left(), fill.right()].into_iter().enumerate() {
                    let c = flame(if i == 0 { 0.0 } else { f.max(0.3) });
                    mesh.colored_vertex(Pos2::new(x, fill.top()), c);
                    mesh.colored_vertex(Pos2::new(x, fill.bottom()), c);
                }
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(1, 2, 3);
                painter.add(egui::Shape::mesh(mesh));
            }
        }
        None if active => {
            let t = ui.input(|i| i.time) as f32;
            let seg = rect.width() * 0.25;
            let x = rect.left() + ((t * 0.6).fract() * (rect.width() + seg)) - seg;
            let bar = Rect::from_min_max(
                Pos2::new(x.max(rect.left()), rect.top()),
                Pos2::new((x + seg).min(rect.right()), rect.bottom()),
            );
            if bar.width() > 0.0 {
                ui.painter().rect_filled(bar, r, ORANGE);
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
        None => {}
    }
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(TEXT_MUTED)
}

pub fn small_muted(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(TEXT_MUTED).size(12.5)
}

/// Empty-state block for lists.
pub fn empty_state(ui: &mut Ui, icon: &str, title: &str, body: &str) {
    ui.add_space(48.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(icon).size(40.0).color(theme::TEXT_FAINT));
        ui.add_space(8.0);
        ui.label(RichText::new(title).font(theme::heading(17.0)));
        ui.add_space(2.0);
        ui.label(muted(body));
    });
}

/// A labelled toggle row for settings.
pub fn toggle_row(ui: &mut Ui, value: &mut bool, title: &str, help: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        changed = toggle(ui, value).changed();
        ui.vertical(|ui| {
            ui.label(RichText::new(title).color(TEXT));
            if !help.is_empty() {
                ui.label(small_muted(help));
            }
        });
    });
    ui.add_space(4.0);
    changed
}

/// iOS-style switch.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = Vec2::new(38.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let bg = theme::BORDER_STRONG.lerp_to_gamma(ORANGE, t);
    ui.painter().rect_filled(rect, CornerRadius::same(11), bg);
    let cx = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
    ui.painter()
        .circle_filled(Pos2::new(cx, rect.center().y), 8.0, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Colored notice line (icon + text).
pub fn notice(ui: &mut Ui, color: Color32, icon: &str, text: &str) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.10))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.35)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(icon).color(color));
                ui.label(RichText::new(text).color(TEXT).size(13.5));
            });
        });
}

pub const ICON_VIDEO: &str = ph::FILM_STRIP;
pub const ICON_AUDIO: &str = ph::MUSIC_NOTES;
