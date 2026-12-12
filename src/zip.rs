//! A deliberately small ZIP writer for documentation packages.
//!
//! Rustdoc's files are ordinary files, the archives are far below 4 GiB and
//! have far fewer than 65 535 entries, so ZIP32 is enough. Writing the format
//! ourselves lets us set the UTF-8 name flag (general purpose bit 11) on every
//! entry, which the common `zip` crate only does for non-ASCII names.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::{bail, Context, Result};
use flate2::write::DeflateEncoder;
use flate2::Compression;
use walkdir::WalkDir;

const LOCAL_HEADER_SIGNATURE: u32 = 0x0403_4b50;
const CENTRAL_HEADER_SIGNATURE: u32 = 0x0201_4b50;
const EOCD_SIGNATURE: u32 = 0x0605_4b50;
const UTF8_FLAG: u16 = 0x0800;
const VERSION_NEEDED: u16 = 20;
const DOS_DATE_1980_01_01: u16 = 0x0021;

/// Statistics for a created archive.
#[derive(Debug, Default, Clone, Copy)]
pub struct ZipStats {
    pub files: usize,
    pub uncompressed_bytes: u64,
    pub archive_bytes: u64,
}

struct CentralEntry {
    name: Vec<u8>,
    crc32: u32,
    compressed_size: u32,
    uncompressed_size: u32,
    method: u16,
    local_offset: u32,
}

/// Create a ZIP archive from `src_root` with UTF-8 names enabled.
///
/// Every entry is stored under `<top_level>/…` with forward slashes, and the
/// UTF-8 name flag is set unconditionally.
pub fn create_zip(src_root: &Path, zip_path: &Path, top_level: &str) -> Result<ZipStats> {
    create_zip_with(src_root, zip_path, top_level, true)
}

/// Create a ZIP archive, optionally setting the UTF-8 name flag.
pub fn create_zip_with(
    src_root: &Path,
    zip_path: &Path,
    top_level: &str,
    utf8_names: bool,
) -> Result<ZipStats> {
    if !src_root.is_dir() {
        bail!("{} is not a directory", src_root.display());
    }
    let top_level = top_level.trim_matches(['/', '\\']);
    let flags = if utf8_names { UTF8_FLAG } else { 0 };

    let mut files: Vec<(std::path::PathBuf, String)> = Vec::new();
    for entry in WalkDir::new(src_root).follow_links(false) {
        let entry = entry.with_context(|| format!("walking {}", src_root.display()))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry.path().strip_prefix(src_root).with_context(|| {
            format!(
                "{} is not under {}",
                entry.path().display(),
                src_root.display()
            )
        })?;
        let relative = relative.to_string_lossy().replace('\\', "/");
        let name = if top_level.is_empty() {
            relative
        } else {
            format!("{top_level}/{relative}")
        };
        files.push((entry.path().to_path_buf(), name));
    }
    files.sort_by(|a, b| a.1.cmp(&b.1));

    if files.len() > u16::MAX as usize {
        bail!(
            "{} files are too many for ZIP32 (maximum {})",
            files.len(),
            u16::MAX
        );
    }

    let file = File::create(zip_path)
        .with_context(|| format!("creating {}", zip_path.display()))?;
    let mut writer = BufWriter::new(file);

    let mut central = Vec::with_capacity(files.len());
    let mut offset: u64 = 0;
    let mut stats = ZipStats::default();

    for (path, name) in files {
        let data = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let original_len = data.len();
        let crc32 = crc32fast::hash(&data);
        let compressed = deflate(&data)?;
        let (method, payload) = if compressed.len() < data.len() {
            (8u16, compressed)
        } else {
            (0u16, data)
        };

        let name_length = u16::try_from(name.len())
            .with_context(|| format!("file name is too long: {name}"))?;
        let compressed_size =
            u32::try_from(payload.len()).context("compressed file is too large for ZIP32")?;
        let uncompressed_size =
            u32::try_from(original_len).context("file is too large for ZIP32")?;
        let local_offset = u32::try_from(offset).context("archive too large for ZIP32")?;

        let central_entry = CentralEntry {
            name: name.into_bytes(),
            crc32,
            compressed_size,
            uncompressed_size,
            method,
            local_offset,
        };

        write_local_header(&mut writer, &central_entry, flags)?;
        writer.write_all(&payload).with_context(|| {
            format!(
                "writing {}",
                String::from_utf8_lossy(&central_entry.name)
            )
        })?;

        central.push(central_entry);

        offset += 30 + u64::from(name_length) + u64::from(compressed_size);
        stats.files += 1;
        stats.uncompressed_bytes += original_len as u64;
    }

    let central_start = offset;
    for entry in &central {
        write_central_header(&mut writer, entry, flags)?;
        offset += 46 + entry.name.len() as u64;
    }
    let central_size = offset - central_start;

    write_eocd(
        &mut writer,
        u16::try_from(central.len()).context("too many entries")?,
        u32::try_from(central_size).context("central directory too large for ZIP32")?,
        u32::try_from(central_start).context("archive too large for ZIP32")?,
    )?;

    writer.flush()?;
    drop(writer);

    stats.archive_bytes = fs::metadata(zip_path)
        .with_context(|| format!("reading {}", zip_path.display()))?
        .len();
    Ok(stats)
}

fn deflate(data: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data)?;
    Ok(encoder.finish()?)
}

fn write_local_header<W: Write>(
    writer: &mut W,
    entry: &CentralEntry,
    flags: u16,
) -> Result<()> {
    let name_length = u16::try_from(entry.name.len()).context("file name too long")?;
    write_u32(writer, LOCAL_HEADER_SIGNATURE)?;
    write_u16(writer, VERSION_NEEDED)?;
    write_u16(writer, flags)?;
    write_u16(writer, entry.method)?;
    write_u16(writer, 0)?; // DOS time
    write_u16(writer, DOS_DATE_1980_01_01)?;
    write_u32(writer, entry.crc32)?;
    write_u32(writer, entry.compressed_size)?;
    write_u32(writer, entry.uncompressed_size)?;
    write_u16(writer, name_length)?;
    write_u16(writer, 0)?; // extra field length
    writer.write_all(&entry.name)?;
    Ok(())
}

fn write_central_header<W: Write>(
    writer: &mut W,
    entry: &CentralEntry,
    flags: u16,
) -> Result<()> {
    write_u32(writer, CENTRAL_HEADER_SIGNATURE)?;
    write_u16(writer, VERSION_NEEDED)?; // version made by
    write_u16(writer, VERSION_NEEDED)?; // version needed
    write_u16(writer, flags)?;
    write_u16(writer, entry.method)?;
    write_u16(writer, 0)?; // DOS time
    write_u16(writer, DOS_DATE_1980_01_01)?;
    write_u32(writer, entry.crc32)?;
    write_u32(writer, entry.compressed_size)?;
    write_u32(writer, entry.uncompressed_size)?;
    write_u16(
        writer,
        u16::try_from(entry.name.len()).context("file name too long")?,
    )?;
    write_u16(writer, 0)?; // extra field length
    write_u16(writer, 0)?; // comment length
    write_u16(writer, 0)?; // disk number start
    write_u16(writer, 0)?; // internal attributes
    write_u32(writer, 0)?; // external attributes
    write_u32(writer, entry.local_offset)?;
    writer.write_all(&entry.name)?;
    Ok(())
}

fn write_eocd<W: Write>(
    writer: &mut W,
    entries: u16,
    central_size: u32,
    central_offset: u32,
) -> Result<()> {
    write_u32(writer, EOCD_SIGNATURE)?;
    write_u16(writer, 0)?; // this disk
    write_u16(writer, 0)?; // disk with central directory
    write_u16(writer, entries)?;
    write_u16(writer, entries)?;
    write_u32(writer, central_size)?;
    write_u32(writer, central_offset)?;
    write_u16(writer, 0)?; // comment length
    Ok(())
}

fn write_u16<W: Write>(writer: &mut W, value: u16) -> Result<()> {
    writer.write_all(&value.to_le_bytes())?;
    Ok(())
}

fn write_u32<W: Write>(writer: &mut W, value: u32) -> Result<()> {
    writer.write_all(&value.to_le_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn writes_utf8_flag_and_readable_entries() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), b"hello world").unwrap();
        fs::write(src.join("中文.txt"), "你好".as_bytes()).unwrap();
        fs::write(src.join("sub").join("b.txt"), b"nested").unwrap();

        let zip_path = dir.path().join("out.zip");
        let stats = create_zip(&src, &zip_path, "pkg").unwrap();
        assert_eq!(stats.files, 3);

        let bytes = fs::read(&zip_path).unwrap();
        let eocd = find_eocd(&bytes).expect("EOCD");
        let entries = read_u16(&bytes, eocd + 10) as usize;
        assert_eq!(entries, 3);
        let central_offset = read_u32(&bytes, eocd + 16) as usize;

        let mut offset = central_offset;
        let mut names = Vec::new();
        for _ in 0..entries {
            assert_eq!(read_u32(&bytes, offset), CENTRAL_HEADER_SIGNATURE);
            let flags = read_u16(&bytes, offset + 8);
            assert_eq!(flags & UTF8_FLAG, UTF8_FLAG, "UTF-8 flag missing");
            let name_len = read_u16(&bytes, offset + 28) as usize;
            let name = std::str::from_utf8(&bytes[offset + 46..offset + 46 + name_len])
                .unwrap()
                .to_string();
            assert!(name.starts_with("pkg/"));
            names.push(name);
            offset += 46 + name_len + read_u16(&bytes, offset + 30) as usize
                + read_u16(&bytes, offset + 32) as usize;
        }
        names.sort();
        assert_eq!(names, vec!["pkg/a.txt", "pkg/sub/b.txt", "pkg/中文.txt"]);

        let a = read_entry(&bytes, central_offset, "pkg/a.txt").unwrap();
        assert_eq!(a, b"hello world");
        let nested = read_entry(&bytes, central_offset, "pkg/sub/b.txt").unwrap();
        assert_eq!(nested, b"nested");
        let chinese = read_entry(&bytes, central_offset, "pkg/中文.txt").unwrap();
        assert_eq!(chinese, "你好".as_bytes());
    }

    fn find_eocd(bytes: &[u8]) -> Option<usize> {
        let signature = EOCD_SIGNATURE.to_le_bytes();
        bytes
            .windows(4)
            .rposition(|window| window == signature)
    }

    fn read_u16(bytes: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    }

    fn read_u32(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    }

    fn read_entry(bytes: &[u8], central_offset: usize, wanted: &str) -> Option<Vec<u8>> {
        let entries = read_u16(bytes, find_eocd(bytes)? + 10) as usize;
        let mut offset = central_offset;
        for _ in 0..entries {
            let name_len = read_u16(bytes, offset + 28) as usize;
            let name = std::str::from_utf8(&bytes[offset + 46..offset + 46 + name_len]).ok()?;
            let local_offset = read_u32(bytes, offset + 42) as usize;
            let method = read_u16(bytes, offset + 10);
            let compressed_size = read_u32(bytes, offset + 20) as usize;
            let uncompressed_size = read_u32(bytes, offset + 24) as usize;
            let local_name_len = read_u16(bytes, local_offset + 26) as usize;
            let local_extra_len = read_u16(bytes, local_offset + 28) as usize;
            let data_start = local_offset + 30 + local_name_len + local_extra_len;
            if name == wanted {
                let payload = &bytes[data_start..data_start + compressed_size];
                if method == 0 {
                    return Some(payload.to_vec());
                }
                let mut decoder =
                    flate2::read::DeflateDecoder::new(payload);
                let mut out = Vec::with_capacity(uncompressed_size);
                decoder.read_to_end(&mut out).ok()?;
                return Some(out);
            }
            offset += 46 + name_len;
        }
        None
    }
}
