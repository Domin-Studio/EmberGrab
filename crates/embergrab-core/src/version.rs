//! Comparing EmberGrab release versions (`v0.1.0`, `0.2.0-beta.1`, …).

/// Parses `v1.2.3` / `1.2.3` / `1.2.3-beta.1` into (major, minor, patch, is_pre_release).
fn parse(v: &str) -> Option<(u64, u64, u64, bool)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match v.split_once(['-', '+']) {
        Some((c, rest)) => (c, !rest.is_empty() && v.contains('-')),
        None => (v, false),
    };
    let mut it = core.split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next().unwrap_or("0").parse().ok()?;
    let patch = it.next().unwrap_or("0").parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((major, minor, patch, pre))
}

/// True if `latest` is a newer release than `current`. Unparseable versions
/// are never reported as newer, and a pre-release only beats an older version.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse(latest), parse(current)) {
        (Some((a, b, c, pre_l)), Some((x, y, z, pre_c))) => {
            if (a, b, c) != (x, y, z) {
                (a, b, c) > (x, y, z)
            } else {
                pre_c && !pre_l
            }
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(is_newer("v1.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.0.9", "0.1.0"));
        assert!(is_newer("0.1.0", "0.1.0-beta.1"));
        assert!(!is_newer("0.1.0-beta.2", "0.1.0"));
        assert!(!is_newer("latest", "0.1.0"));
        assert!(!is_newer("v0.2.0.1", "0.1.0"));
    }
}
