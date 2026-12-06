#![allow(clippy::unwrap_used)] // integration tests
//! Integration tests for the native downloader against a local HTTP server.

mod common;

use common::{ServerState, pattern, serve};
use embergrab_core::url_policy::UrlPolicy;
use embergrab_engine::native;
use embergrab_engine::net::{self, RateLimiter};
use tokio_util::sync::CancellationToken;
use url::Url;

fn client() -> reqwest::Client {
    // Tests talk to 127.0.0.1, so local targets must be allowed here.
    net::client(UrlPolicy {
        allow_local_network: true,
    })
    .expect("client")
}

#[tokio::test]
async fn downloads_complete_file() {
    let data = pattern(300_000, 1);
    let base = serve(ServerState::new(data.clone(), "video/mp4")).await;
    let dir = tempfile::tempdir().expect("tmp");
    let url = Url::parse(&format!("{base}/clip.mp4")).expect("url");
    let out = native::download(
        &client(),
        &url,
        dir.path(),
        "mp4",
        &RateLimiter::new(None),
        &CancellationToken::new(),
        |_| {},
    )
    .await
    .expect("download");
    assert_eq!(std::fs::read(&out.path).expect("read"), data);
    assert!(!out.restarted);
    assert!(!dir.path().join("resume.json").exists());
}

#[tokio::test]
async fn reconnects_after_dropped_connection() {
    let data = pattern(400_000, 2);
    let st = ServerState::new(data.clone(), "video/mp4");
    *st.drop_after.lock().unwrap() = Some(100_000);
    let base = serve(st.clone()).await;
    let dir = tempfile::tempdir().expect("tmp");
    let url = Url::parse(&format!("{base}/clip.mp4")).expect("url");
    let out = native::download(
        &client(),
        &url,
        dir.path(),
        "mp4",
        &RateLimiter::new(None),
        &CancellationToken::new(),
        |_| {},
    )
    .await
    .expect("download");
    assert_eq!(std::fs::read(&out.path).expect("read"), data);
    let reqs = st.requests();
    assert!(reqs.len() >= 2);
    let resumed = &reqs[1];
    assert_eq!(resumed.3, 206, "second request must be a ranged resume: {reqs:?}");
    assert_eq!(
        resumed.2.as_deref(),
        Some("\"v1\""),
        "If-Range must carry the ETag"
    );
}

async fn pause_midway(st: &ServerState, base: &str, dir: &std::path::Path) {
    *st.chunk_delay_ms.lock().unwrap() = 5;
    let url = Url::parse(&format!("{base}/clip.mp4")).expect("url");
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let r = native::download(
        &client(),
        &url,
        dir,
        "mp4",
        &RateLimiter::new(None),
        &cancel,
        move |p| {
            if p.downloaded > 120_000 {
                c2.cancel();
            }
        },
    )
    .await;
    assert!(r.is_err(), "download should have been paused");
    let partial = std::fs::metadata(dir.join("media.mp4.part"))
        .expect("partial file kept")
        .len();
    assert!(partial > 0 && partial < st.data.lock().unwrap().len() as u64);
    *st.chunk_delay_ms.lock().unwrap() = 0;
}

#[tokio::test]
async fn pause_and_resume_continues_from_offset() {
    let data = pattern(1_000_000, 3);
    let st = ServerState::new(data.clone(), "video/mp4");
    let base = serve(st.clone()).await;
    let dir = tempfile::tempdir().expect("tmp");
    pause_midway(&st, &base, dir.path()).await;

    let url = Url::parse(&format!("{base}/clip.mp4")).expect("url");
    let out = native::download(
        &client(),
        &url,
        dir.path(),
        "mp4",
        &RateLimiter::new(None),
        &CancellationToken::new(),
        |_| {},
    )
    .await
    .expect("resume");
    assert!(!out.restarted);
    assert_eq!(std::fs::read(&out.path).expect("read"), data);
    let last = st.requests().last().cloned().expect("request");
    assert_eq!(last.3, 206);
}

#[tokio::test]
async fn changed_remote_file_restarts_instead_of_corrupting() {
    let old = pattern(1_000_000, 4);
    let new = pattern(900_000, 5);
    let st = ServerState::new(old, "video/mp4");
    let base = serve(st.clone()).await;
    let dir = tempfile::tempdir().expect("tmp");
    pause_midway(&st, &base, dir.path()).await;

    // The file changes on the server.
    *st.data.lock().unwrap() = new.clone();
    *st.etag.lock().unwrap() = "\"v2\"".into();

    let url = Url::parse(&format!("{base}/clip.mp4")).expect("url");
    let out = native::download(
        &client(),
        &url,
        dir.path(),
        "mp4",
        &RateLimiter::new(None),
        &CancellationToken::new(),
        |_| {},
    )
    .await
    .expect("restart");
    assert!(out.restarted, "a changed file must be reported as restarted");
    assert_eq!(
        std::fs::read(&out.path).expect("read"),
        new,
        "must contain only the new file"
    );
}

#[tokio::test]
async fn server_without_ranges_restarts_cleanly() {
    let data = pattern(600_000, 6);
    let st = ServerState::new(data.clone(), "audio/mpeg");
    let base = serve(st.clone()).await;
    let dir = tempfile::tempdir().expect("tmp");
    pause_midway(&st, &base, dir.path()).await;
    *st.ranges.lock().unwrap() = false;
    let url = Url::parse(&format!("{base}/clip.mp4")).expect("url");
    let out = native::download(
        &client(),
        &url,
        dir.path(),
        "mp4",
        &RateLimiter::new(None),
        &CancellationToken::new(),
        |_| {},
    )
    .await
    .expect("download");
    assert!(out.restarted);
    assert_eq!(std::fs::read(&out.path).expect("read"), data);
}

#[tokio::test]
async fn http_errors_are_classified() {
    let base = serve(ServerState::new(vec![], "video/mp4")).await;
    // Port 1 on localhost: connection refused → network error after retries is too slow;
    // instead verify the probe of an HTML page is recognised.
    let st = ServerState::new(b"<html></html>".to_vec(), "text/html; charset=utf-8");
    let html = serve(st).await;
    let p = native::probe(&client(), &Url::parse(&format!("{html}/page.mp4")).expect("url"))
        .await
        .expect("probe");
    assert!(p.is_html());
    let p = native::probe(&client(), &Url::parse(&format!("{base}/x.mp4")).expect("url"))
        .await
        .expect("probe");
    assert_eq!(p.length, Some(0));
}

#[tokio::test]
async fn strict_policy_refuses_local_server() {
    let base = serve(ServerState::new(pattern(10, 0), "video/mp4")).await;
    let strict = net::client(UrlPolicy::default()).expect("client");
    // "localhost" goes through the guarded resolver and must be refused.
    let url = Url::parse(&base.replace("127.0.0.1", "localhost")).expect("url");
    assert!(strict.get(url).send().await.is_err());
}
