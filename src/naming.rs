//! Helpers for names, versions and the small amount of text parsing we need.

/// Characters that are not allowed in Windows file names.
const WINDOWS_INVALID: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Windows device names that cannot be used as a file or directory name.
const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Make a string safe to use as one path component on Windows (and harmless elsewhere).
pub fn sanitize_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if WINDOWS_INVALID.contains(&ch) || ch.is_control() {
            out.push('_');
        } else {
            out.push(ch);
        }
    }

    // Windows strips trailing dots and spaces; do it ourselves so the on-disk name is stable.
    while out.ends_with('.') || out.ends_with(' ') {
        out.pop();
    }
    let out = out.trim().to_string();

    let out = if out.is_empty() {
        "docs".to_string()
    } else {
        out
    };

    let stem = out
        .split_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(out.as_str());
    if WINDOWS_RESERVED
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(stem))
    {
        return format!("_{out}");
    }

    // Keep paths comfortably below the classic Windows limit.
    const MAX_LEN: usize = 120;
    if out.chars().count() <= MAX_LEN {
        out
    } else {
        let truncated: String = out.chars().take(MAX_LEN).collect();
        let truncated = truncated.trim_end_matches(['.', ' ']).to_string();
        if truncated.is_empty() {
            "docs".to_string()
        } else {
            truncated
        }
    }
}

/// Name for a packaged std documentation library, e.g. `rust-1.100.0` or
/// `rust-1.100.0-stable-x86_64-pc-windows-msvc`.
pub fn std_package_name(version: &str, toolchain_suffix: Option<&str>) -> String {
    let base = format!("rust-{}", sanitize_component(version));
    match toolchain_suffix {
        Some(suffix) if !suffix.trim().is_empty() => {
            format!("{base}-{}", sanitize_component(suffix))
        }
        _ => base,
    }
}

/// Name for a packaged single-crate documentation library, e.g. `clap-4.5.0`.
pub fn crate_package_name(package: &str, version: &str) -> String {
    format!(
        "{}-{}",
        sanitize_component(package),
        sanitize_component(version)
    )
}

/// Extract the Rust version from rustdoc's `version_info.html`.
///
/// The relevant fragment looks like:
/// `<span class="white-sticker"><a href="...">Rust</a> 1.100.0</span>`
pub fn extract_rust_version(html: &str) -> Option<String> {
    let marker = "Rust</a>";
    let rest = html.split_once(marker)?.1;
    let rest = rest.trim_start();
    let version: String = rest
        .chars()
        .take_while(|ch| !ch.is_whitespace() && *ch != '<')
        .collect();
    normalize_version(&version)
}

/// Parse `rustc 1.100.0 (hash date)` or `rustc 1.100.0-nightly (...)`.
pub fn parse_rustc_version(output: &str) -> Option<String> {
    let marker = "rustc ";
    let rest = output.split_once(marker)?.1;
    let version: String = rest.chars().take_while(|ch| !ch.is_whitespace()).collect();
    normalize_version(&version)
}

fn normalize_version(version: &str) -> Option<String> {
    let version = version.trim();
    if version.is_empty() || !version.starts_with(|ch: char| ch.is_ascii_digit()) {
        return None;
    }
    if !version
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '+'))
    {
        return None;
    }
    Some(version.to_string())
}

/// Strip the ` - Rust` suffix rustdoc puts on `<title>` values.
pub fn strip_doc_title(title: &str) -> String {
    let title = title.trim();
    let title = title
        .strip_suffix(" - Rust")
        .or_else(|| title.strip_suffix(" — Rust"))
        .unwrap_or(title);
    title.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_windows_invalid_characters() {
        assert_eq!(sanitize_component("a/b:c*?"), "a_b_c__");
        assert_eq!(sanitize_component("  ..  "), "docs");
        assert_eq!(sanitize_component("CON"), "_CON");
        assert_eq!(sanitize_component("con.txt"), "_con.txt");
        assert_eq!(sanitize_component("普通 名字"), "普通 名字");
    }

    #[test]
    fn builds_package_names() {
        assert_eq!(std_package_name("1.100.0", None), "rust-1.100.0");
        assert_eq!(
            std_package_name("1.100.0", Some("stable-x86_64-pc-windows-msvc")),
            "rust-1.100.0-stable-x86_64-pc-windows-msvc"
        );
        assert_eq!(crate_package_name("clap", "4.5.0"), "clap-4.5.0");
    }

    #[test]
    fn extracts_versions() {
        let html = r#"<span class="white-sticker"><a href="https://www.rust-lang.org">Rust</a> 1.100.0</span>"#;
        assert_eq!(extract_rust_version(html).as_deref(), Some("1.100.0"));
        assert_eq!(
            parse_rustc_version("rustc 1.100.0 (0ef1bc386 2026-11-09)\n").as_deref(),
            Some("1.100.0")
        );
        assert_eq!(
            parse_rustc_version("rustc 1.102.0-nightly (abc 2026-01-01)").as_deref(),
            Some("1.102.0-nightly")
        );
        assert_eq!(extract_rust_version("<html>no version</html>"), None);
    }

    #[test]
    fn strips_rustdoc_title_suffix() {
        assert_eq!(strip_doc_title("clap - Rust"), "clap");
        assert_eq!(strip_doc_title("std - Rust"), "std");
        assert_eq!(strip_doc_title("A — Rust"), "A");
        assert_eq!(strip_doc_title("Something else"), "Something else");
    }
}
