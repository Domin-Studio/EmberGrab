//! EmberGrab desktop app.

// No console window for release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod pages;
mod theme;
mod widgets;

use eframe::egui;
use embergrab_engine::paths::AppPaths;

pub const ICON_SVG: &[u8] = include_bytes!("../../../assets/brand/embergrab-icon.svg");
pub const MARK_SVG: &[u8] = include_bytes!("../../../assets/brand/embergrab-mark.svg");

/// Rasterises a bundled SVG into a texture.
pub fn load_svg_texture(
    ctx: &egui::Context,
    name: &str,
    svg: &[u8],
    size: u32,
) -> Option<egui::TextureHandle> {
    let img = egui_extras::image::load_svg_bytes_with_size(
        svg,
        egui::SizeHint::Size {
            width: size,
            height: size,
            maintain_aspect_ratio: true,
        },
        &Default::default(),
    )
    .ok()?;
    Some(ctx.load_texture(name, img, egui::TextureOptions::LINEAR))
}

fn window_icon() -> Option<egui::IconData> {
    let img = egui_extras::image::load_svg_bytes_with_size(
        ICON_SVG,
        egui::SizeHint::Size {
            width: 256,
            height: 256,
            maintain_aspect_ratio: true,
        },
        &Default::default(),
    )
    .ok()?;
    Some(egui::IconData {
        width: img.resolution()[0] as u32,
        height: img.resolution()[1] as u32,
        rgba: img.as_raw().to_vec(),
    })
}

/// Logs go to a daily-rotated file in the app's logs folder (kept local, never uploaded).
fn init_logging(paths: &AppPaths) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::EnvFilter;
    std::fs::create_dir_all(&paths.logs_dir).ok()?;
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("embergrab")
        .filename_suffix("log")
        .max_log_files(7)
        .build(&paths.logs_dir)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_env("EMBERGRAB_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,wgpu=warn,eframe=warn,egui_glow=warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .init();
    Some(guard)
}

fn fatal(msg: &str) {
    tracing::error!("{msg}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("EmberGrab")
        .set_description(msg)
        .show();
}

fn main() {
    let paths = match AppPaths::standard() {
        Ok(p) => p,
        Err(e) => {
            fatal(&format!("EmberGrab couldn't find its data folders: {e}"));
            return;
        }
    };
    let _log_guard = init_logging(&paths);
    tracing::info!("EmberGrab {} starting", env!("CARGO_PKG_VERSION"));

    // Links passed as arguments (e.g. from a shortcut) are analysed on startup.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let startup_links = (!args.is_empty()).then(|| args.join(" "));

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("EmberGrab")
        .with_app_id("EmberGrab")
        .with_inner_size([1024.0, 768.0])
        .with_min_inner_size([780.0, 600.0])
        .with_drag_and_drop(true);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        persist_window: true,
        ..Default::default()
    };
    let result = eframe::run_native(
        "EmberGrab",
        options,
        Box::new(move |cc| match app::App::new(cc, paths, startup_links) {
            Ok(a) => Ok(Box::new(a)),
            Err(e) => Err(e.into()),
        }),
    );
    if let Err(e) = result {
        fatal(&format!("EmberGrab couldn't start: {e}"));
    }
}
