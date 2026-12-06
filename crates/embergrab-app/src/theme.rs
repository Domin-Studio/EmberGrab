//! EmberGrab's visual identity: the Ember product-family palette (amber →
//! orange → crimson flame on warm near-black), Segoe UI on Windows, Phosphor icons.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke,
    TextStyle,
};
use std::sync::Arc;

// Brand (Ember flame, tuned for a light background)
pub const AMBER: Color32 = Color32::from_rgb(0xF2, 0x8C, 0x18);
pub const ORANGE: Color32 = Color32::from_rgb(0xE8, 0x64, 0x1E);
pub const CRIMSON: Color32 = Color32::from_rgb(0xD4, 0x12, 0x2E);

// Surfaces — light, plain and calm.
pub const BG: Color32 = Color32::from_rgb(0xF3, 0xF4, 0xF6);
pub const SURFACE: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const SURFACE_RAISED: Color32 = Color32::from_rgb(0xF7, 0xF8, 0xFA);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0xEC, 0xEE, 0xF1);
pub const BORDER: Color32 = Color32::from_rgb(0xE1, 0xE4, 0xE8);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0xC9, 0xCE, 0xD5);
/// Progress-bar track, thumbnail placeholders.
/// Inactive tabs.
pub const TAB_IDLE: Color32 = Color32::from_rgb(0xE9, 0xEB, 0xEE);
/// "Ember" half of the wordmark.
pub const WORDMARK: Color32 = Color32::from_rgb(0x33, 0x36, 0x3B);
/// Selected table row.
pub const SELECTED_ROW: Color32 = Color32::from_rgb(0xE8, 0x64, 0x1E);
pub const TRACK: Color32 = Color32::from_rgb(0xE6, 0xE8, 0xEC);

// Text
pub const TEXT: Color32 = Color32::from_rgb(0x1E, 0x22, 0x28);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x5E, 0x66, 0x71);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x98, 0x9F, 0xA8);
pub const ON_ACCENT: Color32 = Color32::WHITE;

// Status
pub const SUCCESS: Color32 = Color32::from_rgb(0x1E, 0x8E, 0x4E);
pub const WARNING: Color32 = Color32::from_rgb(0xB8, 0x6E, 0x00);
pub const ERROR: Color32 = Color32::from_rgb(0xCC, 0x33, 0x33);
pub const INFO: Color32 = Color32::from_rgb(0x2B, 0x6C, 0xD4);

pub const RADIUS: u8 = 10;
pub const RADIUS_SMALL: u8 = 7;

pub const SEMIBOLD: &str = "semibold";
pub const LIGHT: &str = "light";

pub fn light() -> FontFamily {
    FontFamily::Name(LIGHT.into())
}

pub fn semibold() -> FontFamily {
    FontFamily::Name(SEMIBOLD.into())
}

pub fn heading(size: f32) -> FontId {
    FontId::new(size, semibold())
}

/// Loads Segoe UI from the Windows fonts folder when available (it isn't
/// redistributed — only read from the user's system), with egui's bundled
/// fonts as fallback, plus the Phosphor icon font.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let windir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:\\Windows".into());
    let load = |name: &str| std::fs::read(windir.join("Fonts").join(name)).ok();

    let mut semibold_stack: Vec<String> = Vec::new();
    if let Some(regular) = load("segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe".into(), Arc::new(FontData::from_owned(regular)));
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            fam.insert(0, "segoe".into());
        }
        semibold_stack.push("segoe".into());
    }
    if let Some(sb) = load("seguisb.ttf") {
        fonts
            .font_data
            .insert("segoe-semibold".into(), Arc::new(FontData::from_owned(sb)));
        semibold_stack.insert(0, "segoe-semibold".into());
    }
    if let Some(sym) = load("seguisym.ttf") {
        fonts
            .font_data
            .insert("segoe-symbol".into(), Arc::new(FontData::from_owned(sym)));
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            fam.push("segoe-symbol".into());
        }
    }
    let mut light_stack: Vec<String> = Vec::new();
    if let Some(l) = load("segoeuil.ttf") {
        fonts
            .font_data
            .insert("segoe-light".into(), Arc::new(FontData::from_owned(l)));
        light_stack.push("segoe-light".into());
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    // Semibold family = semibold face, then the regular proportional stack (incl. icons).
    let mut stack = semibold_stack;
    stack.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    stack.dedup();
    fonts.families.insert(semibold(), stack);
    light_stack.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    light_stack.dedup();
    fonts.families.insert(light(), light_stack);
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
            (TextStyle::Heading, FontId::new(22.0, semibold())),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = egui::vec2(10.0, 8.0);
        s.button_padding = egui::vec2(12.0, 6.0);
        s.interact_size.y = 32.0;
        s.combo_height = 320.0;
        s.scroll.bar_width = 8.0;
        s.scroll.floating = true;

        let v = &mut style.visuals;
        v.dark_mode = false;
        v.override_text_color = Some(TEXT);
        v.weak_text_color = Some(TEXT_MUTED);
        v.panel_fill = BG;
        v.window_fill = SURFACE;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(12);
        v.window_shadow = Shadow {
            offset: [0, 10],
            blur: 30,
            spread: 0,
            color: Color32::from_black_alpha(40),
        };
        v.popup_shadow = Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(30),
        };
        v.menu_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = SURFACE;
        v.text_edit_bg_color = Some(SURFACE);
        v.faint_bg_color = SURFACE_RAISED;
        v.hyperlink_color = ORANGE;
        v.warn_fg_color = WARNING;
        v.error_fg_color = ERROR;
        v.selection.bg_fill = ORANGE.gamma_multiply(0.22);
        v.selection.stroke = Stroke::new(1.0, ORANGE);
        v.text_cursor.stroke = Stroke::new(2.0, ORANGE);

        let r = CornerRadius::same(RADIUS_SMALL);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = SURFACE;
        w.noninteractive.weak_bg_fill = SURFACE;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.corner_radius = r;
        w.inactive.bg_fill = SURFACE;
        w.inactive.weak_bg_fill = SURFACE;
        w.inactive.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.corner_radius = r;
        w.hovered.bg_fill = SURFACE_HOVER;
        w.hovered.weak_bg_fill = SURFACE_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, ORANGE.gamma_multiply(0.7));
        w.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;
        w.active.bg_fill = SURFACE_HOVER;
        w.active.weak_bg_fill = SURFACE_HOVER;
        w.active.bg_stroke = Stroke::new(1.0, ORANGE);
        w.active.fg_stroke = Stroke::new(1.0, TEXT);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;
        w.open = w.active;
    });
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
        .shadow(Shadow {
            offset: [0, 1],
            blur: 4,
            spread: 0,
            color: Color32::from_black_alpha(10),
        })
}

pub fn inset_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE_RAISED)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_SMALL))
        .inner_margin(Margin::same(12))
}
