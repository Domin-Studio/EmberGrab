//! Safe file naming for untrusted media titles.
//!
//! Titles come from remote metadata and must never be able to escape the target
//! directory, hit reserved Windows device names, or overwrite unrelated files.

use std::path::{Path, PathBuf};

/// Maximum length (in chars) of a generated file stem. Leaves room for
/// ` (999)`, a language tag and an extension inside the 255-char component limit,
/// and keeps full paths comfortably below legacy `MAX_PATH` for typical folders.
pub const MAX_STEM_CHARS: usize = 150;

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
    "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Turns an arbitrary title into a safe single path component (no extension).
///
/// - path separators and `<>:"|?*` become look-alike or plain characters
/// - control characters and Unicode bidi/format overrides are dropped
/// - whitespace runs collapse to one space; leading/trailing dots and spaces trimmed
/// - reserved Windows device names get a trailing underscore
/// - length capped at [`MAX_STEM_CHARS`] on a char boundary
/// - empty results fall back to `fallback`
pub fn sanitize_stem(title: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(title.len().min(MAX_STEM_CHARS * 2));
    let mut last_space = false;
    for ch in title.chars() {
        let mapped = match ch {
            '/' | '\\' => Some('-'),
            ':' => Some('-'),
            '*' => Some('_'),
            '?' => Some(' '),
            '"' => Some('\''),
            '<' => Some('('),
            '>' => Some(')'),
            '|' => Some('-'),
            c if c.is_control() => Some(' '),
            // Bidi controls, zero-width and other format chars can disguise extensions.
            '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}' => None,
            c => Some(c),
        };
        let Some(c) = mapped else { continue };
        if c.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(c);
            last_space = false;
        }
    }

    let mut stem: String = out.chars().take(MAX_STEM_CHARS).collect();
    let trimmed_len = stem.trim_end_matches(['.', ' ']).len();
    stem.truncate(trimmed_len);
    let stem = stem.trim_start_matches(['.', ' ']).to_string();

    let stem = if stem.is_empty() {
        sanitize_fallback(fallback)
    } else {
        stem
    };
    // Windows treats `CON`, `CON.txt`, `con .mp4` … as the device, so the marker must go
    // before the first dot, not at the end.
    let (base, rest) = stem.split_at(stem.find('.').unwrap_or(stem.len()));
    if RESERVED.contains(&base.trim_end().to_ascii_uppercase().as_str()) {
        format!("{}_{rest}", base.trim_end())
    } else {
        stem
    }
}

fn sanitize_fallback(fallback: &str) -> String {
    let s: String = fallback
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if s.is_empty() { "download".into() } else { s }
}

/// Sanitises a file extension: lowercase ASCII alphanumerics only, max 8 chars.
pub fn sanitize_ext(ext: &str) -> Option<String> {
    let e: String = ext.trim_start_matches('.').to_ascii_lowercase();
    if e.is_empty() || e.len() > 8 || !e.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(e)
}

/// Returns `dir/stem.ext`, or `dir/stem (2).ext`, `dir/stem (3).ext`, … — the first
/// candidate for which `exists` returns false. Never returns an existing path.
pub fn unique_path(dir: &Path, stem: &str, ext: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let make = |n: u32| {
        let name = if n <= 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        dir.join(name)
    };
    let mut n = 1;
    loop {
        let candidate = make(n);
        if !exists(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// True when `child` is lexically inside `parent` (no `..` escapes). Both paths
/// should already be absolute.
pub fn is_within(parent: &Path, child: &Path) -> bool {
    use std::path::Component;
    let mut depth: i64 = 0;
    let rel = match child.strip_prefix(parent) {
        Ok(r) => r,
        Err(_) => return false,
    };
    for c in rel.components() {
        match c {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn strips_separators_and_traversal() {
        assert_eq!(
            sanitize_stem("../../Windows/System32", "x"),
            "-..-Windows-System32"
        );
        assert_eq!(sanitize_stem("a\\b/c", "x"), "a-b-c");
        assert!(!sanitize_stem("..\\..\\evil", "x").contains(['/', '\\']));
    }

    #[test]
    fn windows_illegal_chars() {
        assert_eq!(
            sanitize_stem("What? Why: \"this\" <is> |x| *", "x"),
            "What Why- 'this' (is) -x- _"
        );
    }

    #[test]
    fn reserved_names() {
        assert_eq!(sanitize_stem("CON", "x"), "CON_");
        assert_eq!(sanitize_stem("nul", "x"), "nul_");
        assert_eq!(sanitize_stem("com1.backup", "x"), "com1_.backup");
        assert_eq!(sanitize_stem("aux .log", "x"), "aux_.log");
        assert_eq!(sanitize_stem("CONSOLE", "x"), "CONSOLE");
    }

    #[test]
    fn trims_dots_spaces_and_controls() {
        assert_eq!(sanitize_stem("  ..hidden. . ", "x"), "hidden");
        assert_eq!(sanitize_stem("line\nbreak\ttab", "x"), "line break tab");
        assert_eq!(sanitize_stem("a    b", "x"), "a b");
    }

    #[test]
    fn removes_bidi_overrides() {
        // "invoice\u{202E}4pm.exe" would render as "invoiceexe.mp4"
        let s = sanitize_stem("invoice\u{202E}4pm.exe", "x");
        assert_eq!(s, "invoice4pm.exe");
    }

    #[test]
    fn empty_falls_back() {
        assert_eq!(sanitize_stem("", "dQw4w9WgXcQ"), "dQw4w9WgXcQ");
        assert_eq!(sanitize_stem("...", "../id"), "id");
        assert_eq!(sanitize_stem("   ", ""), "download");
    }

    #[test]
    fn length_capped_on_char_boundary() {
        let long = "ж".repeat(400);
        let s = sanitize_stem(&long, "x");
        assert_eq!(s.chars().count(), MAX_STEM_CHARS);
    }

    #[test]
    fn unicode_preserved() {
        assert_eq!(sanitize_stem("日本語のタイトル 🎵", "x"), "日本語のタイトル 🎵");
    }

    #[test]
    fn ext_sanitising() {
        assert_eq!(sanitize_ext(".MP4").as_deref(), Some("mp4"));
        assert_eq!(sanitize_ext("m4a").as_deref(), Some("m4a"));
        assert_eq!(sanitize_ext("exe/../x"), None);
        assert_eq!(sanitize_ext(""), None);
    }

    #[test]
    fn unique_paths() {
        let dir = Path::new("C:/dl");
        let taken: HashSet<PathBuf> = [dir.join("a.mp4"), dir.join("a (2).mp4")].into_iter().collect();
        assert_eq!(
            unique_path(dir, "a", "mp4", |p| taken.contains(p)),
            dir.join("a (3).mp4")
        );
        assert_eq!(
            unique_path(dir, "b", "mp4", |p| taken.contains(p)),
            dir.join("b.mp4")
        );
    }

    #[test]
    fn within() {
        let p = Path::new("C:/dl");
        assert!(is_within(p, Path::new("C:/dl/a/b.mp4")));
        assert!(!is_within(p, Path::new("C:/dl/../x.mp4")));
        assert!(!is_within(p, Path::new("C:/other/x.mp4")));
        assert!(is_within(p, Path::new("C:/dl/a/../b.mp4")));
    }
}
