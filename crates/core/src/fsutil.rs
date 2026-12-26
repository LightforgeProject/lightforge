//! Filesystem operations several modules share: atomic replace, copying a
//! tree, directory size.

use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Replace `path` with `bytes` via a temp file in the same directory and a
/// rename, so a crash leaves the old file or the new one, never a torn one.
///
/// An existing file keeps its mode. A new one gets 0644, not tempfile's 0600.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mode = match std::fs::metadata(path) {
        Ok(meta) => meta.permissions().mode() & 0o7777,
        Err(_) => 0o644,
    };
    write_atomic_with_mode(path, bytes, mode)
}

/// [`write_atomic`] at a fixed mode: game files Wine and the client read, and
/// the config, which is the user's alone.
pub(crate) fn write_atomic_with_mode(path: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    // A linked file, a dotfile manager's `config.toml`, is written where the
    // link points: renaming over the link would replace it with a copy.
    let target = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => std::fs::canonicalize(path).ok(),
        _ => None,
    };
    let path = target.as_deref().unwrap_or(path);
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;

    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.as_file().set_permissions(PermissionsExt::from_mode(mode))?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;

    // Durability of the rename, not of the contents.
    if let Ok(handle) = std::fs::File::open(dir) {
        let _ = handle.sync_all();
    }
    Ok(())
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> (PathBuf, io::Error) + '_ {
    move |e| (path.to_path_buf(), e)
}

/// Copy every file under `from` into the same place under `to`, modes
/// included, and on disk when this returns: callers delete `from` next. The
/// error names the path it failed on.
///
/// Symlinks stay links with the same target text: a `WTF` or `AddOns` linked
/// to a shared folder must not become a second copy of it.
pub(crate) fn copy_tree(from: &Path, to: &Path) -> Result<(), (PathBuf, io::Error)> {
    copy_entries(from, to)?;
    // One flush for the whole filesystem: an fsync per file costs seconds
    // on a prefix's tens of thousands.
    let dir = std::fs::File::open(to).map_err(at(to))?;
    // SAFETY: `dir` is an open descriptor for the whole call.
    match unsafe { libc::syncfs(std::os::fd::AsRawFd::as_raw_fd(&dir)) } {
        0 => Ok(()),
        _ => Err((to.to_path_buf(), io::Error::last_os_error())),
    }
}

fn copy_entries(from: &Path, to: &Path) -> Result<(), (PathBuf, io::Error)> {
    std::fs::create_dir_all(to).map_err(at(to))?;
    // An entry that cannot be listed fails the copy: the source goes next.
    for entry in std::fs::read_dir(from).map_err(at(from))? {
        let entry = entry.map_err(at(from))?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        match entry.file_type().map_err(at(&source))? {
            kind if kind.is_dir() => copy_entries(&source, &target)?,
            kind if kind.is_file() => {
                std::fs::copy(&source, &target).map_err(at(&target))?;
            }
            kind if kind.is_symlink() => {
                let link = std::fs::read_link(&source).map_err(at(&source))?;
                std::os::unix::fs::symlink(&link, &target).map_err(at(&target))?;
                // A relative link into a sibling flavour of the old install.
                if !target.exists() {
                    tracing::warn!(
                        "{} points at {}, which is not there from {}",
                        source.display(),
                        link.display(),
                        target.display()
                    );
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The filesystem facts for `path`, which must exist.
pub(crate) fn statvfs(path: &Path) -> io::Result<libc::statvfs> {
    use std::os::unix::ffi::OsStrExt;

    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `c_path` is NUL-terminated and `stat` is a correctly sized
    // out-parameter that statvfs fills on success.
    if unsafe { libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: statvfs returned 0, so the struct is initialised.
    Ok(unsafe { stat.assume_init() })
}

/// Whether `path`'s filesystem is mounted read-only, as an image-based
/// system's root is. `false` when it cannot be asked.
pub(crate) fn read_only(path: &Path) -> bool {
    statvfs(path).is_ok_and(|stat| stat.f_flag & libc::ST_RDONLY != 0)
}

/// Recursive size, best-effort: an unreadable entry counts as nothing rather
/// than failing the whole report.
///
/// Symlinks are not followed. The prefix holds one pointing at the game
/// install, and following it would count the game twice.
pub(crate) fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(t) if t.is_dir() => dir_size(&entry.path()),
            Ok(t) if t.is_file() => entry.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

/// [`dir_size`] of a folder, or the size of a file.
pub(crate) fn entry_size(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => dir_size(path),
        Ok(meta) if meta.is_file() => meta.len(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_through_a_symlink_keeps_the_link() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("dotfiles/config.toml");
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::write(&real, "old").unwrap();
        let link = dir.path().join("config.toml");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        write_atomic(&link, b"new").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"new");
    }

    #[test]
    fn an_extracted_file_lands_readable_with_its_directories_made() {
        let dir = std::env::temp_dir().join(format!("lightforge-extract-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("Utils").join("swiftshader").join("libEGL.dll");

        write_atomic_with_mode(&path, b"MZ...", 0o644).unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), b"MZ...");
        // tempfile would leave these 0600; Wine and the client have to read them.
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o644, "{mode:o}");

        // Overwriting an existing file works, and leaves no temporary behind.
        write_atomic_with_mode(&path, b"MZ newer", 0o644).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"MZ newer");
        let siblings: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().flatten().collect();
        assert_eq!(siblings.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_copied_tree_keeps_its_symlinks_as_links() {
        let root = tempfile::tempdir().unwrap();
        let (from, to, shared) = (root.path().join("from"), root.path().join("to"), root.path().join("shared"));
        std::fs::create_dir_all(from.join("Interface")).unwrap();
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(from.join("Config.wtf"), b"SET locale \"enUS\"").unwrap();
        std::fs::write(from.join("Interface/AddOns.txt"), b"BigWigs: enabled").unwrap();
        std::os::unix::fs::symlink(&shared, from.join("WTF")).unwrap();
        std::os::unix::fs::symlink("Config.wtf", from.join("Config.link")).unwrap();

        copy_tree(&from, &to).unwrap();

        assert_eq!(std::fs::read(to.join("Config.wtf")).unwrap(), b"SET locale \"enUS\"");
        assert_eq!(std::fs::read(to.join("Interface/AddOns.txt")).unwrap(), b"BigWigs: enabled");
        for (name, target) in [("WTF", shared.as_path()), ("Config.link", Path::new("Config.wtf"))] {
            let link = to.join(name);
            assert!(link.symlink_metadata().unwrap().file_type().is_symlink(), "{name} is still a link");
            assert_eq!(std::fs::read_link(&link).unwrap(), target);
        }
    }
}
