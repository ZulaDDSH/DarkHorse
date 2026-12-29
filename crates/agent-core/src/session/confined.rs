//! The workspace changes a rewind makes, each done through a parent directory it holds open.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Component, Path};

use crate::error::CoreError;

use platform::{Dir, Permissions};

struct Entry {
    is_dir: bool,
    /// Permission bits of a regular file, where they can be carried to its replacement.
    permissions: Option<Permissions>,
}

#[cfg(unix)]
mod platform {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io;
    use std::os::fd::OwnedFd;
    use std::path::Path;

    use rustix::fs::{AtFlags, FileType, Mode, OFlags};
    use rustix::io::Errno;

    use super::Entry;

    pub(super) type Permissions = Mode;

    /// Names are resolved against the held descriptor, so renaming a parent cannot redirect them.
    #[derive(Debug)]
    pub(super) struct Dir(OwnedFd);

    impl Dir {
        pub(super) fn root(path: &Path) -> io::Result<Self> {
            let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
            Ok(Self(rustix::fs::open(path, flags, Mode::empty())?))
        }

        /// `None` when `name` is not a real directory: missing, a file or a symlink.
        pub(super) fn child(&self, name: &OsStr) -> io::Result<Option<Self>> {
            let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            match rustix::fs::openat(&self.0, name, flags, Mode::empty()) {
                Ok(fd) => Ok(Some(Self(fd))),
                Err(Errno::NOENT | Errno::NOTDIR | Errno::LOOP) => Ok(None),
                Err(err) => Err(err.into()),
            }
        }

        pub(super) fn entry(&self, name: &OsStr) -> io::Result<Option<Entry>> {
            match rustix::fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => {
                    let kind = FileType::from_raw_mode(stat.st_mode);
                    let bits =
                        Mode::from_raw_mode(stat.st_mode) & (Mode::RWXU | Mode::RWXG | Mode::RWXO);
                    Ok(Some(Entry {
                        is_dir: kind == FileType::Directory,
                        permissions: (kind == FileType::RegularFile).then_some(bits),
                    }))
                }
                Err(Errno::NOENT) => Ok(None),
                Err(err) => Err(err.into()),
            }
        }

        pub(super) fn create_dir(&self, name: &OsStr) -> io::Result<()> {
            let mode = Mode::RWXU | Mode::RWXG | Mode::RWXO;
            Ok(rustix::fs::mkdirat(&self.0, name, mode)?)
        }

        pub(super) fn remove(&self, name: &OsStr) -> io::Result<()> {
            Ok(rustix::fs::unlinkat(&self.0, name, AtFlags::empty())?)
        }

        /// Fails rather than follow anything already at `name`. A file that will get
        /// `permissions` is private until it does.
        pub(super) fn create(
            &self,
            name: &OsStr,
            permissions: Option<Permissions>,
        ) -> io::Result<File> {
            let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
            let mut mode = Mode::RUSR | Mode::WUSR;
            if permissions.is_none() {
                mode |= Mode::RGRP | Mode::WGRP | Mode::ROTH | Mode::WOTH;
            }
            Ok(File::from(rustix::fs::openat(&self.0, name, flags, mode)?))
        }
    }

    pub(super) fn set_permissions(file: &File, permissions: Permissions) -> io::Result<()> {
        Ok(rustix::fs::fchmod(file, permissions)?)
    }
}

#[cfg(windows)]
mod platform {
    use std::ffi::OsStr;
    use std::fs::{self, File, OpenOptions};
    use std::io::{self, ErrorKind};
    use std::os::windows::fs::{FileTypeExt as _, OpenOptionsExt as _};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use super::Entry;

    /// Read and write, but not delete: nothing can rename or remove a directory held this way.
    const SHARE_WITHOUT_DELETE: u32 = 0x1 | 0x2;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    /// A replacement inherits its parent's access rules.
    #[allow(dead_code)]
    #[derive(Debug, Clone, Copy)]
    pub(super) struct Permissions;

    #[derive(Debug)]
    pub(super) struct Dir {
        path: PathBuf,
        pins: Vec<Arc<File>>,
    }

    impl Dir {
        #[allow(clippy::unnecessary_wraps)]
        pub(super) fn root(path: &Path) -> io::Result<Self> {
            Ok(Self {
                path: path.to_path_buf(),
                pins: Vec::new(),
            })
        }

        /// `None` when `name` is not a real directory: missing, a file, a symlink or a junction.
        pub(super) fn child(&self, name: &OsStr) -> io::Result<Option<Self>> {
            let path = self.path.join(name);
            let opened = OpenOptions::new()
                .read(true)
                .share_mode(SHARE_WITHOUT_DELETE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&path);
            let pin = match opened {
                Ok(pin) => pin,
                Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
                Err(err) => return Err(err),
            };
            if !pin.metadata()?.is_dir() {
                return Ok(None);
            }
            let mut pins = self.pins.clone();
            pins.push(Arc::new(pin));
            Ok(Some(Self { path, pins }))
        }

        pub(super) fn entry(&self, name: &OsStr) -> io::Result<Option<Entry>> {
            match fs::symlink_metadata(self.path.join(name)) {
                Ok(meta) => Ok(Some(Entry {
                    is_dir: meta.is_dir(),
                    permissions: None,
                })),
                Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
                Err(err) => Err(err),
            }
        }

        pub(super) fn create_dir(&self, name: &OsStr) -> io::Result<()> {
            fs::create_dir(self.path.join(name))
        }

        /// Windows removes a directory symlink or junction only as a directory.
        pub(super) fn remove(&self, name: &OsStr) -> io::Result<()> {
            let path = self.path.join(name);
            if fs::symlink_metadata(&path)?.file_type().is_symlink_dir() {
                fs::remove_dir(path)
            } else {
                fs::remove_file(path)
            }
        }

        pub(super) fn create(
            &self,
            name: &OsStr,
            _permissions: Option<Permissions>,
        ) -> io::Result<File> {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(self.path.join(name))
        }
    }

    #[allow(clippy::unnecessary_wraps)]
    pub(super) fn set_permissions(_file: &File, _permissions: Permissions) -> io::Result<()> {
        Ok(())
    }
}

/// The parts of a workspace-relative path, refusing any that would leave the workspace.
fn relative_parts(rel: &str) -> Result<Vec<&OsStr>, CoreError> {
    Path::new(rel)
        .components()
        .map(|part| match part {
            Component::Normal(part) => Ok(part),
            _ => Err(CoreError::InvalidConfig(format!(
                "checkpoint path {rel:?} is not inside the workspace"
            ))),
        })
        .collect()
}

/// Whether every directory between `root` and `rel` is a real directory, not a symlink or
/// missing, so `root.join(rel)` names a place inside `root`.
pub(super) fn parents_are_real_dirs(root: &Path, rel: &str) -> Result<bool, CoreError> {
    let parts = relative_parts(rel)?;
    let mut dir = root.to_path_buf();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        dir.push(part);
        if !fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir()) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Removes the file or symlink at `rel` under `root`, never a directory, and never through a
/// symlink in a parent: that entry would be outside `root`. Returns how many it removed.
pub(super) fn remove_entry(root: &Path, rel: &str) -> Result<usize, CoreError> {
    let parts = relative_parts(rel)?;
    let Some((leaf, parents)) = parts.split_last() else {
        return Ok(0);
    };
    let mut dir = Dir::root(root)?;
    for part in parents {
        let Some(child) = dir.child(part)? else {
            return Ok(0);
        };
        dir = child;
    }
    match dir.entry(leaf)? {
        Some(entry) if !entry.is_dir => {
            dir.remove(leaf)?;
            Ok(1)
        }
        _ => Ok(0),
    }
}

/// Writes `bytes` to `rel` under `root` without following a symlink: a symlink or file where
/// a directory belongs, or a symlink where the file belongs, is removed and replaced, so the
/// write cannot land outside `root`. A replaced regular file keeps its permission bits.
pub(super) fn write_confined(root: &Path, rel: &str, bytes: &[u8]) -> Result<(), CoreError> {
    let parts = relative_parts(rel)?;
    let Some((leaf, parents)) = parts.split_last() else {
        return Err(CoreError::InvalidConfig(
            "checkpoint path is empty".to_owned(),
        ));
    };
    let mut dir = Dir::root(root)?;
    for part in parents {
        dir = child_or_replace(&dir, part)?;
    }
    let existing = dir.entry(leaf)?;
    if existing.as_ref().is_some_and(|entry| !entry.is_dir) {
        dir.remove(leaf)?;
    }
    let permissions = existing.and_then(|entry| entry.permissions);
    let mut file = dir.create(leaf, permissions)?;
    file.write_all(bytes)?;
    if let Some(permissions) = permissions {
        platform::set_permissions(&file, permissions)?;
    }
    Ok(())
}

fn child_or_replace(dir: &Dir, name: &OsStr) -> io::Result<Dir> {
    if let Some(child) = dir.child(name)? {
        return Ok(child);
    }
    if dir.entry(name)?.is_some() {
        dir.remove(name)?;
    }
    dir.create_dir(name)?;
    dir.child(name)?.ok_or_else(|| {
        io::Error::other(format!(
            "{} changed while it was being restored",
            name.to_string_lossy()
        ))
    })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[cfg(unix)]
    #[test]
    fn a_parent_swapped_for_a_symlink_after_it_was_opened_is_not_followed() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("workspace");
        let outside = dir.path().join("outside");
        fs::create_dir_all(ws.join("sub")).expect("create sub");
        fs::create_dir_all(&outside).expect("create outside");
        fs::write(ws.join("sub/old.txt"), "mine").expect("write old");
        fs::write(outside.join("old.txt"), "theirs").expect("write outside");

        let sub = Dir::root(&ws)
            .expect("root")
            .child(OsStr::new("sub"))
            .expect("open sub")
            .expect("a real directory");
        fs::rename(ws.join("sub"), ws.join("moved")).expect("move sub away");
        std::os::unix::fs::symlink(&outside, ws.join("sub")).expect("link sub");

        sub.remove(OsStr::new("old.txt")).expect("remove");
        sub.create(OsStr::new("new.txt"), None).expect("create");

        assert_eq!(
            fs::read_to_string(outside.join("old.txt")).expect("kept"),
            "theirs"
        );
        assert!(!outside.join("new.txt").exists());
        assert!(ws.join("moved/new.txt").exists());
    }

    #[cfg(windows)]
    fn junction(link: &Path, target: &Path) {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .status()
            .expect("mklink");
        assert!(status.success());
    }

    #[cfg(windows)]
    #[test]
    fn junctions_are_removed_or_replaced_and_never_followed() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("workspace");
        let outside = dir.path().join("outside");
        fs::create_dir_all(&ws).expect("create ws");
        fs::create_dir_all(&outside).expect("create outside");
        fs::write(outside.join("a.txt"), "theirs").expect("write outside");

        junction(&ws.join("extra"), &outside);
        assert_eq!(remove_entry(&ws, "extra").expect("remove junction"), 1);

        junction(&ws.join("sub"), &outside);
        write_confined(&ws, "sub/a.txt", b"mine").expect("replace junction");

        assert_eq!(
            fs::read_to_string(ws.join("sub/a.txt")).expect("read"),
            "mine"
        );
        assert_eq!(
            fs::read_to_string(outside.join("a.txt")).expect("kept"),
            "theirs"
        );
    }

    #[cfg(windows)]
    #[test]
    fn an_opened_parent_cannot_be_renamed_away() {
        let dir = tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("sub")).expect("create sub");
        let sub = Dir::root(dir.path())
            .expect("root")
            .child(OsStr::new("sub"))
            .expect("open sub")
            .expect("a real directory");
        assert!(fs::rename(dir.path().join("sub"), dir.path().join("moved")).is_err());
        drop(sub);
        fs::rename(dir.path().join("sub"), dir.path().join("moved")).expect("released");
    }
}
