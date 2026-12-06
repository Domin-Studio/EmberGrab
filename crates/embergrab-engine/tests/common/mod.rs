//! Minimal HTTP/1.1 test server with Range / If-Range support and fault injection.

#![allow(dead_code, clippy::unwrap_used)] // test-only helper

/// (method, Range header, If-Range header, status)
pub type RequestLog = Vec<(String, Option<String>, Option<String>, u16)>;

use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Clone, Default)]
pub struct ServerState {
    pub data: Arc<Mutex<Vec<u8>>>,
    pub etag: Arc<Mutex<String>>,
    pub content_type: Arc<Mutex<String>>,
    pub ranges: Arc<Mutex<bool>>,
    /// Drop the connection after this many body bytes (applies once).
    pub drop_after: Arc<Mutex<Option<usize>>>,
    /// Sleep between 16 KiB chunks (ms) to make downloads slow enough to pause.
    pub chunk_delay_ms: Arc<Mutex<u64>>,
    /// Log of (method, Range header, If-Range header, status).
    pub log: Arc<Mutex<RequestLog>>,
}

impl ServerState {
    pub fn new(data: Vec<u8>, content_type: &str) -> Self {
        let s = Self::default();
        *s.data.lock().unwrap() = data;
        *s.etag.lock().unwrap() = "\"v1\"".into();
        *s.content_type.lock().unwrap() = content_type.into();
        *s.ranges.lock().unwrap() = true;
        s
    }
    pub fn requests(&self) -> RequestLog {
        self.log.lock().unwrap().clone()
    }
}

/// Starts the server; returns its base URL.
pub async fn serve(state: ServerState) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let st = state.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    let n = match sock.read(&mut tmp).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => n,
                    };
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let req = String::from_utf8_lossy(&buf).to_string();
                let mut lines = req.lines();
                let method = lines
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string();
                let header = |name: &str| {
                    req.lines()
                        .find(|l| {
                            l.to_ascii_lowercase()
                                .starts_with(&format!("{}:", name.to_ascii_lowercase()))
                        })
                        .map(|l| l.split_once(':').map(|x| x.1).unwrap_or("").trim().to_string())
                };
                let range = header("range");
                let if_range = header("if-range");
                let data = st.data.lock().unwrap().clone();
                let etag = st.etag.lock().unwrap().clone();
                let ct = st.content_type.lock().unwrap().clone();
                let ranges_ok = *st.ranges.lock().unwrap();
                let total = data.len();

                let mut start = 0usize;
                let mut status = 200u16;
                if let (true, Some(r)) = (ranges_ok, &range) {
                    let validator_ok = if_range.as_ref().is_none_or(|v| *v == etag);
                    if validator_ok
                        && let Some(s) = r
                            .strip_prefix("bytes=")
                            .and_then(|x| x.split('-').next())
                            .and_then(|x| x.parse::<usize>().ok())
                        {
                            if s >= total {
                                status = 416;
                            } else {
                                start = s;
                                status = 206;
                            }
                        }
                }
                st.log
                    .lock()
                    .unwrap()
                    .push((method.clone(), range.clone(), if_range.clone(), status));
                let mut head = match status {
                    206 => format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{total}\r\nContent-Length: {}\r\n",
                        total - 1,
                        total - start
                    ),
                    416 => format!(
                        "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\n"
                    ),
                    _ => format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\n"),
                };
                head.push_str(&format!(
                    "Content-Type: {ct}\r\nETag: {etag}\r\nConnection: close\r\n"
                ));
                if ranges_ok {
                    head.push_str("Accept-Ranges: bytes\r\n");
                }
                head.push_str("\r\n");
                if sock.write_all(head.as_bytes()).await.is_err() || method == "HEAD" || status == 416 {
                    return;
                }
                let body = &data[start..];
                let drop_after = st.drop_after.lock().unwrap().take();
                let delay = *st.chunk_delay_ms.lock().unwrap();
                let mut sent = 0usize;
                for chunk in body.chunks(16 * 1024) {
                    if let Some(limit) = drop_after
                        && sent + chunk.len() > limit
                    {
                        let _ = sock.write_all(&chunk[..limit - sent]).await;
                        return; // abrupt close mid-body
                    }
                    if sock.write_all(chunk).await.is_err() {
                        return;
                    }
                    sent += chunk.len();
                    if delay > 0 {
                        tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                    }
                }
                let _ = sock.shutdown().await;
            });
        }
    });
    format!("http://{addr}")
}

pub fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u32).wrapping_mul(2654435761).to_le_bytes()[0] ^ seed)
        .collect()
}

/// Path to an FFmpeg binary for tests, if one is installed.
pub fn ffmpeg_bins() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let p = embergrab_engine::tools::discover(std::path::Path::new("does-not-exist"));
    Some((p.ffmpeg?, p.ffprobe?))
}

/// Generates a short synthetic test clip (colour bars + tone) with FFmpeg.
pub fn make_clip(ffmpeg: &std::path::Path, out: &std::path::Path, vcodec: &str, acodec: &str) {
    let status = std::process::Command::new(ffmpeg)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=25:duration=3",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=3",
        ])
        .args(["-c:v", vcodec, "-c:a", acodec, "-shortest"])
        .arg(out)
        .status()
        .expect("run ffmpeg");
    assert!(status.success(), "ffmpeg failed to create test clip");
}
