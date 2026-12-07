#![allow(clippy::unwrap_used, clippy::expect_used)] // build script: failing loudly is correct
//! Renders the EmberGrab icon (SVG) into a multi-size `.ico` and embeds it,
//! together with version details, into `embergrab.exe` on Windows. That's
//! what Explorer, the taskbar and Task Manager show.

use std::path::PathBuf;

const ICON: &str = "../../assets/brand/embergrab-icon.svg";
const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn main() {
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let svg = std::fs::read(ICON).expect("read icon SVG");
    let tree = resvg::usvg::Tree::from_data(&svg, &resvg::usvg::Options::default()).expect("parse icon SVG");

    let mut images = Vec::new();
    for size in SIZES {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
        let scale = size as f32 / tree.size().width();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        let png = pixmap.encode_png().expect("encode PNG");
        if size == 256 {
            std::fs::write(out.join("embergrab-256.png"), &png).unwrap();
        }
        images.push((size, png));
    }

    // ICO container with PNG-compressed entries (supported since Windows Vista).
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, png) in &images {
        let dim = if *size >= 256 { 0 } else { *size as u8 };
        ico.extend_from_slice(&[dim, dim, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in &images {
        ico.extend_from_slice(png);
    }
    let ico_path = out.join("embergrab.ico");
    std::fs::write(&ico_path, ico).unwrap();

    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico_path.to_str().unwrap())
        .set("ProductName", "EmberGrab")
        .set("FileDescription", "EmberGrab")
        .set("CompanyName", "Domin-Studio")
        .set("LegalCopyright", "Copyright (c) 2026 Domin-Studio")
        .set("OriginalFilename", "embergrab.exe");
    res.compile().expect("embed Windows resources");
}
