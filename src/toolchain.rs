//! Discover rustup toolchains and their installed std documentation.

use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};

/// One rustup toolchain directory.
#[derive(Debug, Clone)]
pub struct Toolchain {
    pub name: String,
    pub dir: PathBuf,
    pub html_dir: PathBuf,
    pub version: Option<String>,
    pub has_docs: bool,
    pub is_default: bool,
}

impl Toolchain {
    /// Display name used in the interactive picker and `rsdocs list`.
    pub fn display(&self) -> String {
        let version = self.version.as_deref().unwrap_or("unknown");
        let default = if self.is_default { " [default]" } else { "" };
        let docs = if self.has_docs { "" } else { " [no rust-docs]" };
        format!("{} ({}):{}{}", self.name, version, default, docs)
    }
}

/// Resolve `RUSTUP_HOME`.
///
/// Precedence: explicit CLI argument, `RUSTUP_HOME`, `~/.rustup`.
pub fn rustup_home(explicit: Option<&Path>) -> Result<PathBuf> {
    let home = if let Some(path) = explicit {
        path.to_path_buf()
    } else if let Some(path) = std::env::var_os("RUSTUP_HOME") {
        PathBuf::from(path)
    } else {
        let home = home_dir().context(
            "cannot determine the home directory; pass --rustup-home or set RUSTUP_HOME",
        )?;
        home.join(".rustup")
    };

    if !home.is_dir() {
        bail!(
            "rustup home {} does not exist (pass --rustup-home or set RUSTUP_HOME)",
            home.display()
        );
    }
    Ok(home)
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
    }
}

/// Discover every directory under `<rustup-home>/toolchains`.
pub fn discover(home: &Path) -> Result<Vec<Toolchain>> {
    let toolchains_dir = home.join("toolchains");
    if !toolchains_dir.is_dir() {
        bail!(
            "{} does not contain a toolchains directory",
            home.display()
        );
    }

    let default_name = fs::read_to_string(home.join("settings.toml"))
        .ok()
        .and_then(|settings| parse_default_toolchain(&settings));

    let mut toolchains = Vec::new();
    for entry in fs::read_dir(&toolchains_dir)
        .with_context(|| format!("reading {}", toolchains_dir.display()))?
    {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let dir = entry.path();
        let html_dir = dir.join("share").join("doc").join("rust").join("html");
        let has_docs = html_dir.join("std").join("index.html").is_file();
        let version = version_of(&dir, &html_dir);
        toolchains.push(Toolchain {
            is_default: default_name.as_deref() == Some(name.as_str()),
            name,
            dir,
            html_dir,
            version,
            has_docs,
        });
    }

    toolchains.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.name.cmp(&b.name)));
    Ok(toolchains)
}

/// Read `default_toolchain = "…"` from rustup's settings.toml.
pub fn parse_default_toolchain(settings: &str) -> Option<String> {
    for line in settings.lines() {
        let line = line.trim();
        let Some(value) = line.strip_prefix("default_toolchain") else {
            continue;
        };
        let Some((_, value)) = value.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches(['"', '\'']);
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    None
}

fn version_of(toolchain_dir: &Path, html_dir: &Path) -> Option<String> {
    if let Ok(html) = fs::read_to_string(html_dir.join("version_info.html")) {
        if let Some(version) = crate::naming::extract_rust_version(&html) {
            return Some(version);
        }
    }

    let rustc = toolchain_dir
        .join("bin")
        .join(format!("rustc{}", std::env::consts::EXE_SUFFIX));
    let output = Command::new(&rustc).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    crate::naming::parse_rustc_version(&text)
}

/// Select one toolchain that has the std documentation installed.
///
/// If `requested` is given it is matched by directory name. Otherwise a single
/// candidate is selected automatically, and multiple candidates produce an
/// interactive numbered prompt when stdin is a terminal.
pub fn select(
    toolchains: &[Toolchain],
    requested: Option<&str>,
    interactive: bool,
) -> Result<Toolchain> {
    if let Some(requested) = requested {
        let found = toolchains
            .iter()
            .find(|toolchain| toolchain.name == requested)
            .with_context(|| {
                let available = toolchains
                    .iter()
                    .map(|toolchain| toolchain.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "toolchain '{}' not found; available toolchains: {}",
                    requested, available
                )
            })?;
        if !found.has_docs {
            bail!(
                "toolchain '{}' does not have rust-docs installed; run:\n  rustup component add rust-docs --toolchain {}",
                found.name,
                found.name
            );
        }
        return Ok(found.clone());
    }

    let candidates: Vec<&Toolchain> = toolchains
        .iter()
        .filter(|toolchain| toolchain.has_docs)
        .collect();

    match candidates.len() {
        0 => bail!(
            "no toolchain with rust-docs found; install it with:\n  rustup component add rust-docs"
        ),
        1 => Ok(candidates[0].clone()),
        _ if !interactive => {
            let list = candidates
                .iter()
                .map(|toolchain| format!("  {}", toolchain.display()))
                .collect::<Vec<_>>()
                .join("\n");
            bail!(
                "multiple toolchains have rust-docs installed; choose one with --toolchain:\n{}",
                list
            )
        }
        _ => prompt_select(&candidates),
    }
}

fn prompt_select(candidates: &[&Toolchain]) -> Result<Toolchain> {
    let default_index = candidates
        .iter()
        .position(|toolchain| toolchain.is_default)
        .unwrap_or(0);

    println!("Multiple toolchains with rust-docs found:");
    for (index, toolchain) in candidates.iter().enumerate() {
        let marker = if index == default_index { "*" } else { " " };
        println!("  {}) {} {}", index + 1, marker, toolchain.display());
    }

    loop {
        print!(
            "Select toolchain [1-{}] (default {}): ",
            candidates.len(),
            default_index + 1
        );
        io::stdout().flush().ok();
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            bail!("no toolchain selected");
        }
        let line = line.trim();
        if line.is_empty() {
            return Ok(candidates[default_index].clone());
        }
        if let Ok(number) = line.parse::<usize>() {
            if (1..=candidates.len()).contains(&number) {
                return Ok(candidates[number - 1].clone());
            }
        }
        if let Some(found) = candidates.iter().find(|toolchain| toolchain.name == line) {
            return Ok((*found).clone());
        }
        println!("Invalid selection: {line}");
    }
}

/// `true` when stdin is an interactive terminal.
pub fn stdin_is_terminal() -> bool {
    io::stdin().is_terminal()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_toolchain() {
        let settings = "version = \"12\"\ndefault_toolchain = \"stable-x86_64-pc-windows-msvc\"\nprofile = \"default\"\n";
        assert_eq!(
            parse_default_toolchain(settings).as_deref(),
            Some("stable-x86_64-pc-windows-msvc")
        );
        assert_eq!(parse_default_toolchain("version = \"12\"\n"), None);
    }

    #[test]
    fn discovers_fake_toolchains() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        fs::create_dir_all(home.join("toolchains")).unwrap();
        fs::write(
            home.join("settings.toml"),
            "default_toolchain = \"stable-x86_64-pc-windows-msvc\"\n",
        )
        .unwrap();

        make_fake_toolchain(
            home,
            "stable-x86_64-pc-windows-msvc",
            Some("1.100.0"),
            true,
        );
        make_fake_toolchain(
            home,
            "nightly-x86_64-pc-windows-msvc",
            Some("1.102.0-nightly"),
            false,
        );

        let toolchains = discover(home).unwrap();
        assert_eq!(toolchains.len(), 2);
        assert_eq!(toolchains[0].name, "stable-x86_64-pc-windows-msvc");
        assert!(toolchains[0].is_default);
        assert!(toolchains[0].has_docs);
        assert_eq!(toolchains[0].version.as_deref(), Some("1.100.0"));
        assert!(!toolchains[1].has_docs);

        let selected = select(&toolchains, None, false).unwrap();
        assert_eq!(selected.name, "stable-x86_64-pc-windows-msvc");

        let error = select(&toolchains, None, false);
        assert!(error.is_ok());
    }

    #[test]
    fn reports_missing_docs_for_requested_toolchain() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        fs::create_dir_all(home.join("toolchains")).unwrap();
        make_fake_toolchain(home, "nightly", Some("1.102.0-nightly"), false);
        let toolchains = discover(home).unwrap();
        let error = select(&toolchains, Some("nightly"), false).unwrap_err();
        assert!(error.to_string().contains("rust-docs"));
    }

    fn make_fake_toolchain(home: &Path, name: &str, version: Option<&str>, docs: bool) {
        let root = home.join("toolchains").join(name);
        let html = root.join("share").join("doc").join("rust").join("html");
        if docs {
            fs::create_dir_all(html.join("std")).unwrap();
            fs::write(html.join("std").join("index.html"), "std").unwrap();
        }
        if let Some(version) = version {
            fs::create_dir_all(&html).unwrap();
            fs::write(
                html.join("version_info.html"),
                format!(
                    "<span class=\"white-sticker\"><a href=\"https://www.rust-lang.org\">Rust</a> {version}</span>"
                ),
            )
            .unwrap();
        }
    }
}
