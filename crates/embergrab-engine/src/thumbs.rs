//! Thumbnail fetching, caching and decoding (off the UI thread).

use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_W: u32 = 480;
const MAX_H: u32 = 360;

/// Decoded RGBA thumbnail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn cache_path(dir: &Path, url: &str) -> PathBuf {
    let h = Sha256::digest(url.as_bytes());
    let name: String = h.iter().take(12).map(|b| format!("{b:02x}")).collect();
    dir.join(format!("{name}.img"))
}

pub fn decode(bytes: &[u8]) -> Result<Thumb, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let img = if img.width() > MAX_W || img.height() > MAX_H {
        img.thumbnail(MAX_W, MAX_H)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Ok(Thumb {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

pub async fn fetch(client: &reqwest::Client, cache_dir: &Path, url: &str) -> Result<Thumb, String> {
    let path = cache_path(cache_dir, url);
    if let Ok(bytes) = tokio::fs::read(&path).await
        && let Ok(t) = tokio::task::spawn_blocking(move || decode(&bytes))
            .await
            .map_err(|e| e.to_string())?
    {
        return Ok(t);
    }
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if !ct.is_empty() && !ct.starts_with("image/") && !ct.starts_with("application/octet-stream") {
        return Err(format!("not an image ({ct})"));
    }
    let mut buf = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        if buf.len() + chunk.len() > MAX_BYTES {
            return Err("thumbnail too large".into());
        }
        buf.extend_from_slice(&chunk);
    }
    let _ = tokio::fs::write(&path, &buf).await;
    tokio::task::spawn_blocking(move || decode(&buf))
        .await
        .map_err(|e| e.to_string())?
}

/// Deletes cached thumbnails older than `max_age`.
pub fn prune(dir: &Path, max_age: std::time::Duration) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let now = std::time::SystemTime::now();
    for e in rd.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age > max_age);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_and_downscales() {
        let img = image::RgbImage::from_pixel(1280, 720, image::Rgb([200, 100, 30]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encode");
        let t = decode(&png).expect("decode");
        assert_eq!((t.width, t.height), (480, 270));
        assert_eq!(t.rgba.len(), 480 * 270 * 4);
        assert!(decode(b"not an image").is_err());
    }
}
