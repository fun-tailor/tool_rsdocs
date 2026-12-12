//! Rendering of the small first-level redirect page used by the documentation
//! libraries.
//!
//! The generated page is deliberately tiny and dependency-free. It uses a meta
//! refresh, a JavaScript `location.replace` and a normal link so that browsers,
//! simple readers and "scan the first level for index.html" tools all have a
//! chance to follow it.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Name used when an `index.html` already exists in the output root.
pub const SHELL_FALLBACK_NAME: &str = "(shell)index.html";

/// Normalize a user supplied target into a relative URL.
///
/// * `clap` / `./clap` / `clap/` become `./clap/index.html`
/// * `./clap/index.html` stays as it is
/// * `https://…` and `/absolute/path` are kept, with `/index.html` appended if
///   they end in a slash.
pub fn normalize_target(target: &str) -> Result<String> {
    let target = target.trim();
    if target.is_empty() {
        anyhow::bail!("target must not be empty");
    }

    let target = target.replace('\\', "/");
    let is_external_or_absolute = target.starts_with("http://")
        || target.starts_with("https://")
        || target.starts_with("//")
        || target.starts_with('/');

    let needs_dot_prefix = !is_external_or_absolute
        && !target.starts_with("./")
        && !target.starts_with("../");
    let mut result = if needs_dot_prefix {
        format!("./{target}")
    } else {
        target
    };

    // External and absolute targets are only extended when they clearly point at
    // a directory (trailing slash); otherwise we cannot tell a folder from a
    // page path and must not guess.
    let looks_like_directory = if is_external_or_absolute {
        result.ends_with('/')
    } else {
        let last_segment = result
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default();
        result.ends_with('/')
            || last_segment.is_empty()
            || last_segment == "."
            || last_segment == ".."
            || !last_segment.contains('.')
    };
    if looks_like_directory {
        if !result.ends_with('/') {
            result.push('/');
        }
        result.push_str("index.html");
    }

    Ok(result)
}

/// Escape text for use in HTML text and attribute values.
pub fn html_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Produce a quoted JavaScript string literal.
pub fn js_string_literal(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Render the redirect page. `target` must already be normalized.
pub fn render(target: &str, title: &str, text: Option<&str>, lang: &str) -> String {
    let title = title.trim();
    let text = text.unwrap_or(title);
    let escaped_target = html_escape(target);
    let escaped_title = html_escape(title);
    let escaped_text = html_escape(text);
    let escaped_lang = html_escape(lang);
    let js_target = js_string_literal(target);

    format!(
        concat!(
            "<!DOCTYPE html>\n",
            "<html lang=\"{lang}\">\n",
            "<head>\n",
            "  <meta charset=\"utf-8\">\n",
            "  <meta http-equiv=\"refresh\" content=\"0; url={target}\">\n",
            "  <title>{title}</title>\n",
            "  <script>location.replace({js});</script>\n",
            "</head>\n",
            "<body>\n",
            "  <p>Redirecting to <a href=\"{target}\">{text}</a>\u{2026}</p>\n",
            "</body>\n",
            "</html>\n"
        ),
        lang = escaped_lang,
        target = escaped_target,
        title = escaped_title,
        js = js_target,
        text = escaped_text,
    )
}

/// Read `<title>…</title>` from a rustdoc index page and remove the ` - Rust`
/// suffix.
pub fn derive_title_from_index(path: &Path) -> Option<String> {
    let html = fs::read_to_string(path).ok()?;
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = lower[start..].find('>')? + start;
    let content_start = open_end + 1;
    let content_end = lower[content_start..].find("</title>")? + content_start;
    let title = html.get(content_start..content_end)?.trim();
    if title.is_empty() {
        None
    } else {
        Some(crate::naming::strip_doc_title(title))
    }
}

/// Pick the default shell output path. If `index.html` already exists we must
/// not touch it, so the shell is written next to it as `(shell)index.html`.
///
/// Returns `(path, used_fallback)`.
pub fn default_output_path(root: &Path) -> (PathBuf, bool) {
    let normal = root.join("index.html");
    if normal.exists() {
        (root.join(SHELL_FALLBACK_NAME), true)
    } else {
        (normal, false)
    }
}

/// Write a rendered shell page to `path`, creating parent directories.
pub fn write_page(
    path: &Path,
    target: &str,
    title: &str,
    text: Option<&str>,
    lang: &str,
) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
    }
    let html = render(target, title, text, lang);
    fs::write(path, html).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

/// Write the shell page into a package root, respecting the "never overwrite
/// an existing index.html" rule.
///
/// Returns `(written_path, used_fallback)`.
pub fn write_package_shell(
    package_root: &Path,
    target: &str,
    title: &str,
    text: Option<&str>,
    lang: &str,
) -> Result<(PathBuf, bool)> {
    let (path, used_fallback) = default_output_path(package_root);
    write_page(&path, target, title, text, lang)?;
    Ok((path, used_fallback))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_targets() {
        assert_eq!(normalize_target("clap").unwrap(), "./clap/index.html");
        assert_eq!(normalize_target("./clap").unwrap(), "./clap/index.html");
        assert_eq!(normalize_target("./clap/").unwrap(), "./clap/index.html");
        assert_eq!(
            normalize_target("./clap/index.html").unwrap(),
            "./clap/index.html"
        );
        assert_eq!(
            normalize_target("..\\clap").unwrap(),
            "../clap/index.html"
        );
        assert_eq!(
            normalize_target("https://example.com/docs").unwrap(),
            "https://example.com/docs"
        );
        assert_eq!(
            normalize_target("https://example.com/docs/").unwrap(),
            "https://example.com/docs/index.html"
        );
        assert_eq!(normalize_target("/api/").unwrap(), "/api/index.html");
    }

    #[test]
    fn renders_escaped_page() {
        let html = render("./a/index.html", "A <docs>", None, "en");
        assert!(html.contains("<title>A &lt;docs&gt;</title>"));
        assert!(html.contains("content=\"0; url=./a/index.html\""));
        assert!(html.contains("location.replace(\"./a/index.html\")"));
        assert!(html.contains("href=\"./a/index.html\""));
        assert!(html.contains("A &lt;docs&gt;"));
    }

    #[test]
    fn escapes_script_breaking_text() {
        let html = render("./a/index.html", "x", Some("</script>"), "en");
        // Only the closing tag of the redirect script itself may remain.
        assert_eq!(html.matches("</script>").count(), 1);
        assert!(html.contains("location.replace(\"./a/index.html\")"));
        assert!(html.contains("&lt;/script&gt;"));
    }

    #[test]
    fn uses_fallback_when_index_exists() {
        let dir = tempfile::tempdir().unwrap();
        let (path, fallback) = default_output_path(dir.path());
        assert_eq!(path, dir.path().join("index.html"));
        assert!(!fallback);

        fs::write(dir.path().join("index.html"), "original").unwrap();
        let (path, fallback) = default_output_path(dir.path());
        assert_eq!(path, dir.path().join(SHELL_FALLBACK_NAME));
        assert!(fallback);
    }

    #[test]
    fn derives_title_from_index() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("index.html");
        fs::write(&index, "<html><head><title>clap - Rust</title></head></html>").unwrap();
        assert_eq!(derive_title_from_index(&index).as_deref(), Some("clap"));
    }

    #[test]
    fn js_literal_escapes() {
        assert_eq!(js_string_literal("a\"b"), "\"a\\\"b\"");
        assert_eq!(js_string_literal("</script>"), "\"\\u003c/script\\u003e\"");
    }
}
