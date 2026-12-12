//! Copying documentation trees and publishing the final package atomically.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use walkdir::WalkDir;

/// Number of files and bytes copied.
#[derive(Debug, Default, Clone, Copy)]
pub struct CopyStats {
    pub files: usize,
    pub bytes: u64,
}

impl CopyStats {
    pub fn add(&mut self, other: CopyStats) {
        self.files += other.files;
        self.bytes += other.bytes;
    }
}

/// Options for [`stage_and_publish`].
#[derive(Debug, Clone)]
pub struct PublishOptions {
    pub out_dir: PathBuf,
    pub package_name: String,
    pub zip: bool,
    pub force: bool,
    pub keep: bool,
    /// Set the UTF-8 name flag on every zip entry.
    pub utf8_names: bool,
}

/// Result of publishing a package.
#[derive(Debug)]
pub struct PublishResult {
    pub package_dir: Option<PathBuf>,
    pub zip_path: Option<PathBuf>,
    pub files: usize,
    pub bytes: u64,
    pub archive_bytes: u64,
}

/// Create the output directory if needed.
pub fn prepare_out_dir(out_dir: &Path) -> Result<()> {
    fs::create_dir_all(out_dir)
        .with_context(|| format!("creating output directory {}", out_dir.display()))?;
    Ok(())
}

/// Build a package in a temporary staging directory and publish it.
///
/// `build` receives the package root (already named `<package_name>`) and is
/// expected to fill it. The staging directory lives inside `out_dir`, so the
/// final move is a cheap rename on the same filesystem.
pub fn stage_and_publish<F>(options: &PublishOptions, build: F) -> Result<PublishResult>
where
    F: FnOnce(&Path) -> Result<CopyStats>,
{
    prepare_out_dir(&options.out_dir)?;

    let staging = tempfile::Builder::new()
        .prefix(".rsdocs-")
        .tempdir_in(&options.out_dir)
        .with_context(|| {
            format!(
                "creating a staging directory in {}",
                options.out_dir.display()
            )
        })?;
    let package_root = staging.path().join(&options.package_name);
    fs::create_dir_all(&package_root)?;

    let stats = build(&package_root)?;

    let final_dir = options.out_dir.join(&options.package_name);
    let final_zip = options.out_dir.join(format!("{}.zip", options.package_name));

    if options.force {
        remove_if_exists(&final_dir)?;
        remove_if_exists(&final_zip)?;
    } else {
        let writes_directory = !options.zip || options.keep;
        if writes_directory && final_dir.exists() {
            bail!(
                "{} already exists; pass --force to replace it",
                final_dir.display()
            );
        }
        if options.zip && final_zip.exists() {
            bail!(
                "{} already exists; pass --force to replace it",
                final_zip.display()
            );
        }
    }

    if options.zip {
        let temp_zip = tempfile::Builder::new()
            .prefix(".rsdocs-")
            .suffix(".zip")
            .tempfile_in(&options.out_dir)
            .with_context(|| {
                format!(
                    "creating a temporary zip in {}",
                    options.out_dir.display()
                )
            })?
            .into_temp_path();

        let zip_stats = crate::zip::create_zip_with(
            &package_root,
            temp_zip.as_ref(),
            &options.package_name,
            options.utf8_names,
        )?;
        temp_zip
            .persist(&final_zip)
            .with_context(|| format!("moving zip into {}", final_zip.display()))?;

        let package_dir = if options.keep {
            fs::rename(&package_root, &final_dir).with_context(|| {
                format!(
                    "keeping the uncompressed package at {}",
                    final_dir.display()
                )
            })?;
            Some(final_dir)
        } else {
            None
        };

        Ok(PublishResult {
            package_dir,
            zip_path: Some(final_zip),
            files: stats.files,
            bytes: stats.bytes,
            archive_bytes: zip_stats.archive_bytes,
        })
    } else {
        fs::rename(&package_root, &final_dir)
            .with_context(|| format!("moving package to {}", final_dir.display()))?;
        Ok(PublishResult {
            package_dir: Some(final_dir),
            zip_path: None,
            files: stats.files,
            bytes: stats.bytes,
            archive_bytes: 0,
        })
    }
}

/// Remove a file or directory if it exists.
pub fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.is_dir() {
                fs::remove_dir_all(path)
                    .with_context(|| format!("removing {}", path.display()))?;
            } else {
                fs::remove_file(path).with_context(|| format!("removing {}", path.display()))?;
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("inspecting {}", path.display())),
    }
}

/// Copy an entire directory tree.
pub fn copy_dir(src: &Path, dst: &Path) -> Result<CopyStats> {
    copy_dir_with(src, dst, |_| false)
}

/// Copy a directory tree, skipping paths for which `skip` returns true.
///
/// `skip` receives the path relative to `src`.
pub fn copy_dir_with<F>(src: &Path, dst: &Path, skip: F) -> Result<CopyStats>
where
    F: Fn(&Path) -> bool,
{
    if !src.is_dir() {
        bail!("{} is not a directory", src.display());
    }

    let mut stats = CopyStats::default();
    let walker = WalkDir::new(src)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            let relative = entry.path().strip_prefix(src).unwrap_or(entry.path());
            relative.as_os_str().is_empty() || !skip(relative)
        });

    for entry in walker {
        let entry = entry.with_context(|| format!("walking {}", src.display()))?;
        let relative = entry.path().strip_prefix(src).unwrap_or(entry.path());
        if relative.as_os_str().is_empty() {
            continue;
        }

        let target = dst.join(relative);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)
                .with_context(|| format!("creating {}", target.display()))?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("creating {}", parent.display()))?;
            }
            fs::copy(entry.path(), &target).with_context(|| {
                format!(
                    "copying {} to {}",
                    entry.path().display(),
                    target.display()
                )
            })?;
            stats.files += 1;
            stats.bytes += entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        }
    }
    Ok(stats)
}

/// Copy a single file, creating parent directories.
pub fn copy_file(src: &Path, dst: &Path) -> Result<CopyStats> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    fs::copy(src, dst)
        .with_context(|| format!("copying {} to {}", src.display(), dst.display()))?;
    let bytes = fs::metadata(dst).map(|meta| meta.len()).unwrap_or(0);
    Ok(CopyStats { files: 1, bytes })
}

/// Copy a file or directory if it exists. Returns `true` when something was copied.
pub fn copy_optional(src: &Path, dst: &Path) -> Result<bool> {
    if !src.exists() {
        return Ok(false);
    }
    if src.is_dir() {
        copy_dir(src, dst)?;
    } else {
        copy_file(src, dst)?;
    }
    Ok(true)
}

/// Find top-level files whose name matches `predicate`.
pub fn find_matching_top_level<F>(src_dir: &Path, predicate: F) -> Result<Vec<PathBuf>>
where
    F: Fn(&str) -> bool,
{
    let mut matches = Vec::new();
    for entry in fs::read_dir(src_dir)
        .with_context(|| format!("reading {}", src_dir.display()))?
    {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if predicate(&name) {
            matches.push(entry.path());
        }
    }
    matches.sort();
    Ok(matches)
}

/// Copy top-level files whose name matches `predicate` into `dst_dir`.
///
/// Returns the copied file names.
pub fn copy_matching_top_level<F>(
    src_dir: &Path,
    dst_dir: &Path,
    predicate: F,
) -> Result<Vec<String>>
where
    F: Fn(&str) -> bool,
{
    let mut copied = Vec::new();
    for path in find_matching_top_level(src_dir, predicate)? {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        copy_file(&path, &dst_dir.join(&name))?;
        copied.push(name);
    }
    Ok(copied)
}

/// Human readable byte count.
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let bytes = bytes as f64;
    if bytes >= GIB {
        format!("{:.2} GiB", bytes / GIB)
    } else if bytes >= MIB {
        format!("{:.1} MiB", bytes / MIB)
    } else if bytes >= KIB {
        format!("{:.1} KiB", bytes / KIB)
    } else {
        format!("{} B", bytes as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_filtered_tree() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(src.join("keep")).unwrap();
        fs::create_dir_all(src.join("skip")).unwrap();
        fs::write(src.join("keep").join("a.txt"), b"a").unwrap();
        fs::write(src.join("skip").join("b.txt"), b"b").unwrap();
        fs::write(src.join("root.txt"), b"root").unwrap();

        let dst = dir.path().join("dst");
        let stats = copy_dir_with(&src, &dst, |relative| {
            relative.components().next().map(|part| part.as_os_str() == "skip").unwrap_or(false)
        })
        .unwrap();

        assert!(dst.join("keep").join("a.txt").is_file());
        assert!(dst.join("root.txt").is_file());
        assert!(!dst.join("skip").exists());
        assert_eq!(stats.files, 2);
    }

    #[test]
    fn publishes_zip_and_keeps_directory() {
        let dir = tempfile::tempdir().unwrap();
        let options = PublishOptions {
            out_dir: dir.path().to_path_buf(),
            package_name: "demo-1.0.0".to_string(),
            zip: true,
            force: false,
            keep: true,
            utf8_names: true,
        };
        let result = stage_and_publish(&options, |root| {
            fs::write(root.join("index.html"), "x")?;
            Ok(CopyStats { files: 1, bytes: 1 })
        })
        .unwrap();

        assert!(result.zip_path.as_ref().unwrap().is_file());
        assert!(result.package_dir.as_ref().unwrap().join("index.html").is_file());
    }

    #[test]
    fn refuses_to_overwrite_without_force() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("demo.zip"), b"existing").unwrap();
        let options = PublishOptions {
            out_dir: dir.path().to_path_buf(),
            package_name: "demo".to_string(),
            zip: true,
            force: false,
            keep: false,
            utf8_names: true,
        };
        let error = stage_and_publish(&options, |_| Ok(CopyStats::default())).unwrap_err();
        assert!(error.to_string().contains("--force"));
    }
}
