//! Driving `cargo doc` and reading project information from `cargo metadata`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use cargo_metadata::{Metadata, MetadataCommand, Package};

/// Information needed to package one crate's documentation.
#[derive(Debug, Clone)]
pub struct CrateInfo {
    pub package_name: String,
    pub version: String,
    /// The rustdoc output directory name, e.g. `my_crate` for a package
    /// named `my-crate`.
    pub doc_crate_name: String,
    pub doc_dir: PathBuf,
}

/// Run `cargo metadata --no-deps` (workspace members only).
pub fn metadata(manifest_path: Option<&Path>) -> Result<Metadata> {
    let mut command = MetadataCommand::new();
    command.no_deps();
    if let Some(path) = manifest_path {
        command.manifest_path(path);
    }
    command
        .exec()
        .context("running `cargo metadata` (is cargo installed and the manifest valid?)")
}

/// Run `cargo metadata` including the whole dependency graph.
pub fn metadata_with_deps(manifest_path: Option<&Path>) -> Result<Metadata> {
    let mut command = MetadataCommand::new();
    if let Some(path) = manifest_path {
        command.manifest_path(path);
    }
    command
        .exec()
        .context("running `cargo metadata` (is cargo installed and the manifest valid?)")
}

/// Find a package by name in metadata that includes dependencies.
pub fn find_package<'a>(metadata: &'a Metadata, name: &str) -> Option<&'a Package> {
    metadata.packages.iter().find(|package| package.name == name)
}

/// Build [`CrateInfo`] from a package and its metadata.
pub fn info_for(metadata: &Metadata, package: &Package) -> CrateInfo {
    CrateInfo {
        package_name: package.name.clone(),
        version: package.version.to_string(),
        doc_crate_name: doc_crate_name(package),
        doc_dir: metadata
            .target_directory
            .as_std_path()
            .join("doc"),
    }
}

/// Pick the requested package, or the only/root package.
pub fn package_from_metadata<'a>(
    metadata: &'a Metadata,
    requested: Option<&str>,
) -> Result<&'a Package> {
    if let Some(requested) = requested {
        return metadata
            .packages
            .iter()
            .find(|package| package.name == requested)
            .with_context(|| {
                let available = metadata
                    .packages
                    .iter()
                    .map(|package| package.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "package '{}' not found in workspace; available packages: {}",
                    requested, available
                )
            });
    }

    if let Some(root) = metadata.root_package() {
        return Ok(root);
    }
    if metadata.packages.len() == 1 {
        return Ok(&metadata.packages[0]);
    }

    let available = metadata
        .packages
        .iter()
        .map(|package| package.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    bail!(
        "the workspace contains multiple packages; choose one with -p/--package:\n  {}",
        available
    )
}

/// Resolve the package name, version and rustdoc directory.
pub fn resolve(manifest_path: Option<&Path>, requested: Option<&str>) -> Result<CrateInfo> {
    let metadata = metadata(manifest_path)?;
    let package = package_from_metadata(&metadata, requested)?;
    Ok(info_for(&metadata, package))
}

/// The directory rustdoc uses for a package: the lib target name if it has a
/// library, otherwise the first binary target, otherwise the package name with
/// hyphens replaced by underscores.
pub fn doc_crate_name(package: &Package) -> String {
    let is_lib = |kind: &String| {
        matches!(
            kind.as_str(),
            "lib" | "rlib" | "dylib" | "cdylib" | "staticlib" | "proc-macro"
        )
    };
    let is_bin = |kind: &String| kind == "bin";

    package
        .targets
        .iter()
        .find(|target| target.kind.iter().any(is_lib))
        .or_else(|| {
            package
                .targets
                .iter()
                .find(|target| target.kind.iter().any(is_bin))
        })
        .map(|target| target.name.clone())
        .unwrap_or_else(|| package.name.replace('-', "_"))
}

/// Run `cargo doc` for one package.
pub fn run_cargo_doc(
    manifest_path: Option<&Path>,
    package: Option<&str>,
    no_deps: bool,
) -> Result<()> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.arg("doc");
    if no_deps {
        command.arg("--no-deps");
    }
    if let Some(package) = package {
        command.arg("-p").arg(package);
    }
    if let Some(path) = manifest_path {
        command.arg("--manifest-path").arg(path);
    }
    command.arg("--color").arg("never");

    let output = command
        .output()
        .context("running `cargo doc` (is cargo on PATH?)")?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "`cargo doc` failed with {}:\n{}{}",
            output.status,
            stdout,
            stderr
        );
    }
    Ok(())
}

/// List crate directories under a rustdoc output root (directories containing
/// an `index.html`).
pub fn find_doc_crates(doc_dir: &Path) -> Result<Vec<String>> {
    if !doc_dir.is_dir() {
        bail!("{} is not a directory", doc_dir.display());
    }
    let mut crates = Vec::new();
    for entry in fs::read_dir(doc_dir)
        .with_context(|| format!("reading {}", doc_dir.display()))?
    {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            "search.index" | "static.files" | "trait.impl" | "type.impl" | "src"
        ) {
            continue;
        }
        if entry.path().join("index.html").is_file() {
            crates.push(name);
        }
    }
    crates.sort();
    Ok(crates)
}
