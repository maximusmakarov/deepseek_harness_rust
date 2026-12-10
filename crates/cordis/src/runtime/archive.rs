//! Archive extraction for runtime packs.
//!
//! Both containers Node ships are unpacked under the same fail-closed rules: no
//! absolute paths, no `..`, no links that leave the pack, no special files and
//! a cap on the unpacked size. Duplicate entries overwrite, as in tar/zip.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read};
use std::path::{Component, Path, PathBuf};

use dshr_core::{DshrError, Result};

use super::ArchiveKind;

/// Ceiling on the unpacked size of one pack (zip bombs, crafted tarballs).
const MAX_UNPACKED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

pub(crate) fn strip_root(path: &Path, strip: usize) -> Result<Option<PathBuf>> {
    let components: Vec<Component<'_>> = path.components().collect();
    for component in &components {
        if !matches!(component, Component::Normal(_) | Component::CurDir) {
            return Err(DshrError::invalid_input(format!(
                "runtime pack: refusing unsafe path '{}'",
                path.display()
            )));
        }
    }
    if components.len() <= strip {
        return Ok(None);
    }
    let mut out = PathBuf::new();
    for component in components.iter().skip(strip) {
        if let Component::Normal(part) = component {
            out.push(part);
        }
    }
    Ok((!out.as_os_str().is_empty()).then_some(out))
}

pub(crate) fn ensure_directory(root: &Path, relative: &Path) -> Result<PathBuf> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(part) = component else {
            return Err(DshrError::invalid_input(format!(
                "runtime pack: refusing unsafe directory '{}'",
                relative.display()
            )));
        };
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
            Ok(_) => {
                return Err(DshrError::invalid_input(format!(
                    "runtime pack: '{}' is not a plain directory",
                    current.display()
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&current)?,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(current)
}

/// A symlink may point anywhere inside the pack: its target is resolved from
/// the link's own directory, so `../lib/x` from `bin/npm` is fine while
/// `../../etc/passwd` is not.
pub(crate) fn link_target_is_safe(relative: &Path, link: &Path) -> bool {
    if link.is_absolute() {
        return false;
    }
    let mut depth = relative
        .parent()
        .map(|parent| {
            parent
                .components()
                .filter(|component| matches!(component, Component::Normal(_)))
                .count() as i64
        })
        .unwrap_or(0);
    for component in link.components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            Component::CurDir => {}
            _ => return false,
        }
    }
    true
}

pub(crate) fn extract(archive: &Path, dest: &Path, strip: usize, kind: ArchiveKind) -> Result<()> {
    match kind {
        ArchiveKind::TarGz => extract_tar_gz(archive, dest, strip),
        ArchiveKind::Zip => extract_zip(archive, dest, strip),
    }
}

pub(crate) fn extract_tar_gz(archive: &Path, dest: &Path, strip: usize) -> Result<()> {
    let file = File::open(archive)?;
    let decoder = flate2::read::GzDecoder::new(BufReader::new(file));
    let mut tar = tar::Archive::new(decoder);
    let mut unpacked = 0u64;
    let entries = tar.entries().map_err(|error| {
        DshrError::invalid_input(format!("runtime pack: cannot read archive: {error}"))
    })?;
    for entry in entries {
        let mut entry = entry.map_err(|error| {
            DshrError::invalid_input(format!("runtime pack: bad archive entry: {error}"))
        })?;
        let path = entry
            .path()
            .map_err(|error| {
                DshrError::invalid_input(format!("runtime pack: bad entry path: {error}"))
            })?
            .into_owned();
        let Some(relative) = strip_root(&path, strip)? else {
            continue;
        };
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            ensure_directory(dest, &relative)?;
            continue;
        }
        if kind.is_symlink() {
            let link = entry
                .link_name()
                .map_err(|error| {
                    DshrError::invalid_input(format!("runtime pack: bad symlink: {error}"))
                })?
                .map(|link| link.into_owned())
                .ok_or_else(|| {
                    DshrError::invalid_input(format!(
                        "runtime pack: symlink '{}' has no target",
                        relative.display()
                    ))
                })?;
            if !link_target_is_safe(&relative, &link) {
                return Err(DshrError::invalid_input(format!(
                    "runtime pack: symlink '{}' -> '{}' leaves the pack",
                    relative.display(),
                    link.display()
                )));
            }
            create_symlink(dest, &relative, &link)?;
            continue;
        }
        if !kind.is_file() {
            return Err(DshrError::invalid_input(format!(
                "runtime pack: unsupported entry type for '{}'",
                relative.display()
            )));
        }
        unpacked = unpacked.saturating_add(entry.size());
        if unpacked > MAX_UNPACKED_BYTES {
            return Err(DshrError::invalid_input(format!(
                "runtime pack: unpacked size exceeds {MAX_UNPACKED_BYTES} bytes"
            )));
        }
        let target = ensure_directory(dest, relative.parent().unwrap_or_else(|| Path::new("")))?
            .join(relative.file_name().ok_or_else(|| {
                DshrError::invalid_input(format!(
                    "runtime pack: entry '{}' has no file name",
                    relative.display()
                ))
            })?);
        let mode = entry.header().mode().unwrap_or(0o644);
        // Duplicate entries are legal in tar; overwrite rather than fail.
        let mut handle = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(handle) => handle,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                fs::remove_file(&target)?;
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&target)?
            }
            Err(error) => return Err(error.into()),
        };
        io::copy(&mut entry, &mut handle)?;
        drop(handle);
        set_mode(&target, mode)?;
    }
    Ok(())
}

/// Unpacks a `.zip` pack under the same rules as the tarball extractor: no
/// absolute paths, no `..`, no links leaving the pack, no special files, and a
/// cap on the unpacked size.
/// Whether a zip entry's Unix mode marks a special file (FIFO, socket, device).
/// The `zip` writer can only produce regular files, directories and — through
/// `add_symlink` — links, so this classification is unit-tested instead of being
/// exercised through a crafted archive.
pub(crate) fn zip_special_entry(mode: u32) -> bool {
    let file_type = mode & 0o170000;
    file_type != 0 && file_type != 0o040000 && file_type != 0o100000 && file_type != 0o120000
}

pub(crate) fn extract_zip(archive: &Path, dest: &Path, strip: usize) -> Result<()> {
    let file = File::open(archive)?;
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(|error| {
        DshrError::invalid_input(format!("runtime pack: cannot read archive: {error}"))
    })?;
    let mut unpacked = 0u64;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|error| {
            DshrError::invalid_input(format!("runtime pack: bad archive entry: {error}"))
        })?;
        // `enclosed_name` rejects absolute paths and `..` segments, the same
        // escapes the tarball extractor refuses.
        let path = entry.enclosed_name().ok_or_else(|| {
            DshrError::invalid_input(format!(
                "runtime pack: entry '{}' leaves the pack",
                entry
                    .name()
                    .map(|name| name.to_string())
                    .unwrap_or_default()
            ))
        })?;
        let Some(relative) = strip_root(&path, strip)? else {
            continue;
        };
        let mode = entry.unix_mode().unwrap_or(0o644);
        if entry.is_dir() {
            ensure_directory(dest, &relative)?;
            continue;
        }
        // A zip stores a symlink as a regular entry whose content is the target;
        // the Unix mode carries the link bit.
        if mode & 0o170000 == 0o120000 {
            let mut link = String::new();
            entry.read_to_string(&mut link).map_err(|error| {
                DshrError::invalid_input(format!("runtime pack: bad symlink: {error}"))
            })?;
            let link = PathBuf::from(link);
            if !link_target_is_safe(&relative, &link) {
                return Err(DshrError::invalid_input(format!(
                    "runtime pack: symlink '{}' -> '{}' leaves the pack",
                    relative.display(),
                    link.display()
                )));
            }
            create_symlink(dest, &relative, &link)?;
            continue;
        }
        if zip_special_entry(mode) {
            return Err(DshrError::invalid_input(format!(
                "runtime pack: unsupported entry type for '{}'",
                relative.display()
            )));
        }
        unpacked = unpacked.saturating_add(entry.size());
        if unpacked > MAX_UNPACKED_BYTES {
            return Err(DshrError::invalid_input(format!(
                "runtime pack: unpacked size exceeds {MAX_UNPACKED_BYTES} bytes"
            )));
        }
        let target = ensure_directory(dest, relative.parent().unwrap_or_else(|| Path::new("")))?
            .join(relative.file_name().ok_or_else(|| {
                DshrError::invalid_input(format!(
                    "runtime pack: entry '{}' has no file name",
                    relative.display()
                ))
            })?);
        // Duplicate names are legal in a zip; overwrite rather than fail.
        let mut handle = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(handle) => handle,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                fs::remove_file(&target)?;
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&target)?
            }
            Err(error) => return Err(error.into()),
        };
        io::copy(&mut entry, &mut handle)?;
        drop(handle);
        set_mode(&target, mode)?;
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn create_symlink(root: &Path, relative: &Path, link: &Path) -> Result<()> {
    let target = ensure_directory(root, relative.parent().unwrap_or_else(|| Path::new("")))?.join(
        relative.file_name().ok_or_else(|| {
            DshrError::invalid_input("runtime pack: symlink has no name".to_owned())
        })?,
    );
    if fs::symlink_metadata(&target).is_ok() {
        let _ = fs::remove_file(&target);
    }
    std::os::unix::fs::symlink(link, &target)?;
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn create_symlink(_root: &Path, relative: &Path, _link: &Path) -> Result<()> {
    Err(DshrError::invalid_input(format!(
        "runtime pack: symlinks are not supported on this platform ('{}')",
        relative.display()
    )))
}

#[cfg(unix)]
pub(crate) fn set_mode(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if mode & 0o111 != 0 { 0o755 } else { 0o644 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn set_mode(_path: &Path, _mode: u32) -> Result<()> {
    Ok(())
}
