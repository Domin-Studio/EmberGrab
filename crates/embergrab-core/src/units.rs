//! Human-readable formatting of sizes, speeds and durations.

const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// Formats a byte count using binary multiples (1 KB = 1024 B), which is what
/// Windows Explorer displays.
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// Formats a transfer rate in bytes per second, e.g. `4.20 MB/s`.
pub fn format_speed(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec <= 0.0 {
        return "0 B/s".into();
    }
    format!("{}/s", format_bytes(bytes_per_sec.round() as u64))
}

/// Formats a media duration: `4:05`, `1:02:03`.
pub fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "--:--".into();
    }
    let total = seconds.round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Formats an ETA compactly: `45s`, `3m 10s`, `2h 05m`.
pub fn format_eta(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "—".into();
    }
    let total = seconds.round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

/// Parses a user-entered speed limit such as `500K`, `2.5M`, `1G`, `800` (bytes).
/// Returns bytes per second.
pub fn parse_rate(input: &str) -> Option<u64> {
    let s = input
        .trim()
        .trim_end_matches("/s")
        .trim_end_matches(['B', 'b'])
        .trim();
    if s.is_empty() {
        return None;
    }
    let (num, mult) = match s.chars().last()? {
        'k' | 'K' => (&s[..s.len() - 1], 1024.0),
        'm' | 'M' => (&s[..s.len() - 1], 1024.0 * 1024.0),
        'g' | 'G' => (&s[..s.len() - 1], 1024.0 * 1024.0 * 1024.0),
        _ => (s, 1.0),
    };
    let value: f64 = num.trim().parse().ok()?;
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    Some((value * mult).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.00 KB");
        assert_eq!(format_bytes(1536 * 1024), "1.50 MB");
        assert_eq!(format_bytes(150 * 1024 * 1024), "150 MB");
        assert_eq!(format_bytes(12 * 1024 * 1024 * 1024 + 1), "12.0 GB");
    }

    #[test]
    fn speeds() {
        assert_eq!(format_speed(0.0), "0 B/s");
        assert_eq!(format_speed(f64::NAN), "0 B/s");
        assert_eq!(format_speed(2048.0), "2.00 KB/s");
        assert_eq!(format_speed(5.0 * 1024.0 * 1024.0), "5.00 MB/s");
        assert_eq!(format_speed(1.5 * 1024.0 * 1024.0 * 1024.0), "1.50 GB/s");
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(5.0), "0:05");
        assert_eq!(format_duration(245.0), "4:05");
        assert_eq!(format_duration(3723.0), "1:02:03");
        assert_eq!(format_duration(-1.0), "--:--");
        assert_eq!(format_eta(45.0), "45s");
        assert_eq!(format_eta(190.0), "3m 10s");
        assert_eq!(format_eta(7500.0), "2h 05m");
    }

    #[test]
    fn rates() {
        assert_eq!(parse_rate("800"), Some(800));
        assert_eq!(parse_rate("500K"), Some(512_000));
        assert_eq!(parse_rate("2.5 MB/s"), Some(2_621_440));
        assert_eq!(parse_rate("1g"), Some(1_073_741_824));
        assert_eq!(parse_rate(""), None);
        assert_eq!(parse_rate("-1M"), None);
        assert_eq!(parse_rate("fast"), None);
    }
}
