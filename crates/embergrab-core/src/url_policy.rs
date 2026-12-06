//! URL validation and network-target policy.
//!
//! Every URL EmberGrab touches — user input, redirects, thumbnails, component
//! downloads — goes through these checks. The goal is that a malicious link or
//! redirect can never make EmberGrab read local files, talk to the user's LAN
//! or router, or smuggle command-line options into an external tool.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use thiserror::Error;
use url::{Host, Url};

/// Upper bound on accepted URL length. Real media URLs are far shorter.
pub const MAX_URL_LEN: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UrlError {
    #[error("That doesn't look like a web address.")]
    Malformed,
    #[error("Only http:// and https:// links are supported (got \"{0}:\").")]
    Scheme(String),
    #[error("Links that contain a username or password are not accepted.")]
    Credentials,
    #[error("The link has no host name.")]
    NoHost,
    #[error("The link is too long.")]
    TooLong,
    #[error("Links to this computer or the local network are blocked (enable them in Settings → Network).")]
    LocalTarget,
}

/// Network policy knobs. The defaults are the safe ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UrlPolicy {
    /// Allow targets on loopback / private / link-local networks (e.g. a NAS).
    pub allow_local_network: bool,
}

/// Parses and validates a single user-supplied URL.
///
/// Accepts scheme-less input like `youtube.com/watch?v=…` by assuming `https://`.
pub fn validate(input: &str, policy: UrlPolicy) -> Result<Url, UrlError> {
    let input = input.trim();
    if input.is_empty() {
        return Err(UrlError::Malformed);
    }
    if input.len() > MAX_URL_LEN {
        return Err(UrlError::TooLong);
    }
    let url = match Url::parse(input) {
        Ok(u) if u.scheme() == "http" || u.scheme() == "https" => u,
        // `example.com:8080/x` parses with scheme "example.com"; treat it as scheme-less.
        Ok(_) if looks_like_host_port(input) => parse_with_https(input)?,
        Ok(u) => return Err(UrlError::Scheme(u.scheme().to_string())),
        Err(url::ParseError::RelativeUrlWithoutBase) => parse_with_https(input)?,
        Err(_) => return Err(UrlError::Malformed),
    };
    check_url(&url, policy)?;
    Ok(url)
}

fn looks_like_host_port(input: &str) -> bool {
    // "host.tld:1234/..." — the part before ':' contains a dot and the part after starts with digits.
    match input.split_once(':') {
        Some((host, rest)) => {
            host.contains('.')
                && !host.contains('/')
                && rest.chars().next().is_some_and(|c| c.is_ascii_digit())
        }
        None => false,
    }
}

fn parse_with_https(input: &str) -> Result<Url, UrlError> {
    // Reject things like "C:\Users\file.mp4" or "\\server\share" before guessing a scheme.
    if input.starts_with(['\\', '/', '-']) || input.contains('\\') || input.contains(char::is_whitespace) {
        return Err(UrlError::Malformed);
    }
    let first = input.split(['/', '?', '#']).next().unwrap_or("");
    if !first.contains('.') && !first.starts_with('[') {
        return Err(UrlError::Malformed);
    }
    Url::parse(&format!("https://{input}")).map_err(|_| UrlError::Malformed)
}

/// Checks an already-parsed URL (used for redirects and secondary fetches too).
pub fn check_url(url: &Url, policy: UrlPolicy) -> Result<(), UrlError> {
    match url.scheme() {
        "http" | "https" => {}
        other => return Err(UrlError::Scheme(other.to_string())),
    }
    if url.as_str().len() > MAX_URL_LEN {
        return Err(UrlError::TooLong);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(UrlError::Credentials);
    }
    match url.host() {
        None => Err(UrlError::NoHost),
        Some(Host::Domain(d)) => {
            if !policy.allow_local_network && is_local_hostname(d) {
                Err(UrlError::LocalTarget)
            } else {
                Ok(())
            }
        }
        Some(Host::Ipv4(ip)) => check_ip(IpAddr::V4(ip), policy),
        Some(Host::Ipv6(ip)) => check_ip(IpAddr::V6(ip), policy),
    }
}

/// Checks a resolved address against the policy (called by the DNS resolver so
/// DNS-rebinding to a private address is caught too).
pub fn check_ip(ip: IpAddr, policy: UrlPolicy) -> Result<(), UrlError> {
    if policy.allow_local_network || is_public_ip(ip) {
        Ok(())
    } else {
        Err(UrlError::LocalTarget)
    }
}

fn is_local_hostname(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h == "localhost"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h.ends_with(".internal")
        || h.ends_with(".lan")
        || h.ends_with(".home.arpa")
        || !h.contains('.')
}

/// True for globally routable unicast addresses.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xC0) == 64) // 100.64.0.0/10 shared address space (CGNAT)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24 IETF protocol assignments
        || (o[0] == 198 && (o[1] & 0xFE) == 18) // 198.18.0.0/15 benchmarking
        || o[0] >= 240) // 240.0.0.0/4 reserved
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let seg = ip.segments();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || (seg[0] & 0xFE00) == 0xFC00 // fc00::/7 unique local
        || (seg[0] & 0xFFC0) == 0xFE80 // fe80::/10 link local
        || (seg[0] & 0xFFC0) == 0xFEC0 // fec0::/10 site local (deprecated)
        || (seg[0] == 0x2001 && seg[1] == 0x0DB8) // documentation
        || (seg[0] == 0x0064 && seg[1] == 0xFF9B) // NAT64 can map to private v4
        || (seg[0] == 0 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0 && seg[4] == 0 && seg[5] == 0)) // v4-compatible
}

/// Extracts candidate URLs from pasted text (one per line, or separated by spaces).
/// Returns them in order, without duplicates. Invalid tokens are returned in
/// `rejected` so the UI can explain them.
pub fn extract_urls(text: &str) -> (Vec<String>, Vec<String>) {
    let mut found: Vec<String> = Vec::new();
    let mut rejected = Vec::new();
    for raw in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let token = raw
            .trim_matches(|c: char| matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}'))
            .trim_end_matches(['.', '!']);
        if token.is_empty() {
            continue;
        }
        let looks_like_url = token.starts_with("http://")
            || token.starts_with("https://")
            || token.starts_with("www.")
            || (token.contains('.') && token.contains('/') && !token.contains('\\'));
        if looks_like_url {
            if !found.iter().any(|f| f == token) {
                found.push(token.to_string());
            }
        } else {
            rejected.push(token.to_string());
        }
    }
    (found, rejected)
}

const TRACKING_PARAMS: &[&str] = &[
    "si",
    "feature",
    "fbclid",
    "gclid",
    "igshid",
    "igsh",
    "mibextid",
    "ref_src",
    "ref_url",
    "_r",
    "_t",
    "pp",
    "embeds_referring_euri",
    "source_ve_path",
    "t",
];

/// A normalised key used for duplicate detection: lowercase host without
/// `www.`/`m.`, no fragment, tracking params removed, remaining params sorted.
pub fn dedupe_key(url: &Url) -> String {
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let host = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("m."))
        .unwrap_or(&host)
        .to_string();
    let mut params: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !k.starts_with("utm_") && !TRACKING_PARAMS.contains(&k.as_ref()))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    params.sort();
    let path = url.path().trim_end_matches('/');
    let mut key = format!("{host}{path}");
    if !params.is_empty() {
        key.push('?');
        let q: Vec<String> = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
        key.push_str(&q.join("&"));
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> Url {
        validate(s, UrlPolicy::default()).unwrap_or_else(|e| panic!("{s}: {e}"))
    }
    fn err(s: &str) -> UrlError {
        validate(s, UrlPolicy::default()).expect_err(s)
    }

    #[test]
    fn accepts_normal_urls() {
        assert_eq!(
            ok("https://www.youtube.com/watch?v=abc").host_str(),
            Some("www.youtube.com")
        );
        assert_eq!(ok("  http://vimeo.com/123  ").scheme(), "http");
        assert_eq!(ok("youtube.com/watch?v=abc").scheme(), "https");
        assert_eq!(ok("example.com:8443/video.mp4").port(), Some(8443));
    }

    #[test]
    fn rejects_dangerous_schemes() {
        assert!(matches!(err("file:///C:/Windows/win.ini"), UrlError::Scheme(_)));
        assert!(matches!(err("javascript:alert(1)"), UrlError::Scheme(_)));
        assert!(matches!(err("ftp://example.com/x.mp4"), UrlError::Scheme(_)));
        assert!(matches!(err("data:text/html,hi"), UrlError::Scheme(_)));
        assert!(matches!(
            err("C:\\Windows\\win.ini"),
            UrlError::Scheme(_) | UrlError::Malformed
        ));
        assert_eq!(err("\\\\server\\share\\x.mp4"), UrlError::Malformed);
        assert_eq!(err("--exec calc"), UrlError::Malformed);
        assert_eq!(err("-o/etc/passwd"), UrlError::Malformed);
        assert_eq!(err(""), UrlError::Malformed);
        assert_eq!(err("hello"), UrlError::Malformed);
    }

    #[test]
    fn rejects_credentials() {
        assert_eq!(err("https://user:pw@example.com/v.mp4"), UrlError::Credentials);
        assert_eq!(err("https://user@example.com/v.mp4"), UrlError::Credentials);
    }

    #[test]
    fn rejects_local_targets() {
        for u in [
            "http://localhost/x",
            "http://127.0.0.1:8080/",
            "http://10.0.0.1/",
            "http://192.168.1.1/",
            "http://172.16.5.4/",
            "http://169.254.169.254/latest/meta-data",
            "http://[::1]/",
            "http://[fe80::1]/",
            "http://[fd00::1]/",
            "http://[::ffff:192.168.0.1]/",
            "http://0.0.0.0/",
            "http://100.64.1.1/",
            "http://router/",
            "http://nas.local/v.mp4",
            "http://2130706433/", // decimal 127.0.0.1
            "http://0x7f.1/",     // hex 127.0.0.1
        ] {
            assert_eq!(err(u), UrlError::LocalTarget, "{u}");
        }
    }

    #[test]
    fn local_allowed_when_enabled() {
        let p = UrlPolicy {
            allow_local_network: true,
        };
        assert!(validate("http://192.168.1.20/movie.mp4", p).is_ok());
        assert!(validate("http://nas.local/movie.mp4", p).is_ok());
    }

    #[test]
    fn public_ips() {
        assert!(is_public_ip("8.8.8.8".parse().unwrap()));
        assert!(is_public_ip("2606:4700::1111".parse().unwrap()));
        assert!(!is_public_ip("::ffff:10.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("198.18.0.1".parse().unwrap()));
        assert!(!is_public_ip("255.255.255.255".parse().unwrap()));
    }

    #[test]
    fn extracts_multiple() {
        let text = "Check these:\nhttps://youtu.be/abc,\n(https://vimeo.com/1)\nhttps://youtu.be/abc\nnot-a-url\nwww.dailymotion.com/video/x8";
        let (urls, rejected) = extract_urls(text);
        assert_eq!(
            urls,
            vec![
                "https://youtu.be/abc",
                "https://vimeo.com/1",
                "www.dailymotion.com/video/x8"
            ]
        );
        assert!(rejected.contains(&"not-a-url".to_string()));
    }

    #[test]
    fn dedupe_keys() {
        let a = ok("https://www.youtube.com/watch?v=abc&si=xyz&utm_source=x#t=10");
        let b = ok("https://m.youtube.com/watch?v=abc");
        assert_eq!(dedupe_key(&a), dedupe_key(&b));
        let c = ok("https://example.com/a/?b=2&a=1");
        assert_eq!(dedupe_key(&c), "example.com/a?a=1&b=2");
    }
}
