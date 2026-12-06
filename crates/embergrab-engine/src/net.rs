//! HTTP client with EmberGrab's network policy, and a shared rate limiter.
//!
//! - DNS answers are filtered through [`url_policy::check_ip`], so a public
//!   host name that resolves to a private address (DNS rebinding) is refused.
//! - Every redirect hop is re-validated (scheme, credentials, local targets),
//!   HTTPS→HTTP downgrades are refused, and chains are capped at 10 hops.

use embergrab_core::url_policy::{self, UrlPolicy};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

pub const USER_AGENT: &str = concat!("EmberGrab/", env!("CARGO_PKG_VERSION"));

struct GuardedResolver {
    policy: UrlPolicy,
}

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let policy = self.policy;
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let allowed: Vec<SocketAddr> = addrs
                .into_iter()
                .filter(|a| url_policy::check_ip(a.ip(), policy).is_ok())
                .collect();
            if allowed.is_empty() {
                return Err(
                    format!("{host} resolves only to local or private addresses, which are blocked").into(),
                );
            }
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

/// Builds the shared HTTP client.
pub fn client(policy: UrlPolicy) -> reqwest::Result<reqwest::Client> {
    let redirect = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("too many redirects");
        }
        let downgrade = attempt.previous().last().is_some_and(|p| p.scheme() == "https")
            && attempt.url().scheme() == "http";
        if downgrade {
            return attempt.error("refusing redirect from HTTPS to HTTP");
        }
        match url_policy::check_url(attempt.url(), policy) {
            Ok(()) => attempt.follow(),
            Err(e) => attempt.error(e.to_string()),
        }
    });
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .dns_resolver(GuardedResolver { policy })
        .redirect(redirect)
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .pool_idle_timeout(Duration::from_secs(30))
        .build()
}

/// A token-bucket rate limiter shared by all native downloads.
#[derive(Clone)]
pub struct RateLimiter {
    inner: Arc<Mutex<Bucket>>,
}

struct Bucket {
    rate: Option<u64>,
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    pub fn new(rate: Option<u64>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Bucket {
                rate,
                tokens: 0.0,
                last: Instant::now(),
            })),
        }
    }

    pub async fn set_rate(&self, rate: Option<u64>) {
        let mut b = self.inner.lock().await;
        b.rate = rate.filter(|r| *r > 0);
        b.tokens = 0.0;
        b.last = Instant::now();
    }

    /// Waits until `bytes` may be consumed. Returns immediately when unlimited.
    pub async fn acquire(&self, bytes: usize) {
        loop {
            let wait = {
                let mut b = self.inner.lock().await;
                let Some(rate) = b.rate else { return };
                let now = Instant::now();
                let elapsed = now.duration_since(b.last).as_secs_f64();
                b.last = now;
                // Allow at most ~250 ms of burst.
                b.tokens = (b.tokens + elapsed * rate as f64).min(rate as f64 / 4.0 + bytes as f64);
                if b.tokens >= bytes as f64 {
                    b.tokens -= bytes as f64;
                    return;
                }
                Duration::from_secs_f64((bytes as f64 - b.tokens) / rate as f64)
            };
            tokio::time::sleep(wait.min(Duration::from_millis(500))).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn rate_limiter_enforces_rate() {
        let rl = RateLimiter::new(Some(100_000));
        let start = Instant::now();
        for _ in 0..20 {
            rl.acquire(10_000).await; // 200 KB total at 100 KB/s ≈ 2 s (minus burst)
        }
        let secs = start.elapsed().as_secs_f64();
        assert!((1.5..=2.5).contains(&secs), "took {secs}s");
    }

    #[tokio::test]
    async fn unlimited_is_instant() {
        let rl = RateLimiter::new(None);
        let start = std::time::Instant::now();
        for _ in 0..1000 {
            rl.acquire(1 << 20).await;
        }
        assert!(start.elapsed() < Duration::from_millis(200));
    }

    #[tokio::test]
    async fn resolver_refuses_private_answers() {
        let strict = GuardedResolver {
            policy: UrlPolicy::default(),
        };
        let name: Name = "localhost".parse().expect("name");
        assert!(
            strict.resolve(name).await.is_err(),
            "loopback answer must be refused"
        );
        let lenient = GuardedResolver {
            policy: UrlPolicy {
                allow_local_network: true,
            },
        };
        let name: Name = "localhost".parse().expect("name");
        assert!(lenient.resolve(name).await.is_ok());
    }
}
