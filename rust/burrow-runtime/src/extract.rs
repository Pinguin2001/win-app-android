//! Rootfs extraction (SPEC §6.5): `tar.zst`, `tar.gz` or plain `tar` into a directory.
//!
//! - Never writes outside `dest`: absolute paths, `..` components and paths that would
//!   pass through a symlink are rejected (a hostile archive cannot redirect writes).
//! - Symlinks are kept as they are (absolute targets are guest paths, never followed here).
//! - Hard links are made as hard links where the filesystem allows it, otherwise as copies.
//!   Either is compatible with proot's `--link2symlink`, which only affects links the guest
//!   creates later.
//! - ELF files become read-only (`0555` if executable, else `0444`), which is what Android 14+
//!   expects of code an app maps executable, and what exec Strategy A relies on (§6.3).
//! - Ownership is ignored (everything belongs to the app uid). setuid/setgid bits are kept on
//!   files: they give the app nothing outside proot, but proot's fake_id0 makes an exec of such
//!   a file pretend root, which is how `sudo`, `su` and `passwd` work in the guest. A filesystem
//!   that refuses them gets the file without them (counted in `setid_dropped`); the bits are
//!   also returned in `ExtractStats::setid` for proot's list, since Android drops them.
//! - Device nodes and FIFOs are skipped: the guest gets the host's `/dev` through a bind.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];
const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];

#[derive(Debug, thiserror::Error)]
pub enum ExtractError {
    #[error("archive entry {0:?} would be written outside the destination")]
    PathTraversal(PathBuf),
    #[error("archive entry {0:?} passes through a symlink")]
    SymlinkInPath(PathBuf),
    #[error(
        "hard link {link:?} points to {target:?}, which is not a regular file extracted earlier"
    )]
    BadHardLink { link: PathBuf, target: PathBuf },
    #[error("{path:?}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> ExtractError + '_ {
    move |source| ExtractError::Io {
        path: path.to_owned(),
        source,
    }
}

/// What an extraction did, for logs and tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtractStats {
    pub files: u64,
    pub elf_files: u64,
    pub dirs: u64,
    pub symlinks: u64,
    pub hard_links: u64,
    /// Hard links the filesystem refused, written as copies instead.
    pub hard_link_copies: u64,
    pub skipped_special: u64,
    pub bytes: u64,
    /// Files whose setuid/setgid bit was kept, and those the filesystem refused it for.
    pub setid_files: u64,
    pub setid_dropped: u64,
    /// Every setuid/setgid file of the archive (path relative to `dest`, `mode & 0o6000`),
    /// whatever the filesystem kept: Android drops the bits on app data, so proot reads them
    /// from the list `install_rootfs` writes (`PROOT_BURROW_SETID_LIST`, ADR-0011).
    pub setid: Vec<(PathBuf, u32)>,
}

/// Counts the compressed bytes read, for a progress bar.
struct Counting<R, F> {
    inner: R,
    read: u64,
    progress: F,
}

impl<R: Read, F: FnMut(u64)> Read for Counting<R, F> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        (self.progress)(self.read);
        Ok(n)
    }
}

/// Extracts `archive` into `dest` (created if missing). `progress` receives the number of
/// archive bytes consumed so far.
pub fn extract_archive(
    archive: &Path,
    dest: &Path,
    progress: impl FnMut(u64),
) -> Result<ExtractStats, ExtractError> {
    let file = File::open(archive).map_err(io_err(archive))?;
    let mut reader = BufReader::with_capacity(
        1 << 20,
        Counting {
            inner: file,
            read: 0,
            progress,
        },
    );
    let head = reader.fill_buf().map_err(io_err(archive))?;
    let stream: Box<dyn Read> = if head.starts_with(&ZSTD_MAGIC) {
        Box::new(zstd::stream::read::Decoder::with_buffer(reader).map_err(io_err(archive))?)
    } else if head.starts_with(&GZIP_MAGIC) {
        Box::new(flate2::bufread::GzDecoder::new(reader))
    } else {
        Box::new(reader)
    };
    extract_tar(stream, dest)
}

/// Extracts an uncompressed tar stream into `dest`.
pub fn extract_tar(stream: impl Read, dest: &Path) -> Result<ExtractStats, ExtractError> {
    fs::create_dir_all(dest).map_err(io_err(dest))?;
    let mut stats = ExtractStats::default();
    // Directory modes are applied last, so a read-only directory can still be filled.
    let mut dir_modes: Vec<(PathBuf, u32)> = Vec::new();
    let mut archive = tar::Archive::new(stream);
    let entries = archive.entries().map_err(io_err(dest))?;
    for entry in entries {
        let mut entry = entry.map_err(io_err(dest))?;
        let raw = entry.path().map_err(io_err(dest))?.into_owned();
        let Some(rel) = sanitize(&raw)? else { continue };
        let target = dest.join(&rel);
        let header = entry.header();
        let raw_mode = header.mode().unwrap_or(0o644);
        // The sticky bit is kept on directories (/tmp, /var/tmp) so the guest sees the modes it
        // expects; setuid/setgid on files, for proot's setuid emulation.
        let mode = raw_mode & 0o777;
        let setid = raw_mode & 0o6000;
        let mtime = header.mtime().unwrap_or(0);
        let kind = header.entry_type();
        ensure_parents(dest, &rel)?;

        if kind.is_dir() {
            match fs::symlink_metadata(&target) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => {
                    remove(&target)?;
                    fs::create_dir(&target).map_err(io_err(&target))?;
                }
                Err(_) => fs::create_dir(&target).map_err(io_err(&target))?,
            }
            // The app must always be able to update and delete its own tree.
            dir_modes.push((target, (raw_mode & 0o1777) | 0o700));
            stats.dirs += 1;
        } else if kind.is_symlink() {
            let link = entry
                .link_name()
                .map_err(io_err(&target))?
                .ok_or_else(|| ExtractError::Io {
                    path: target.clone(),
                    source: io::Error::new(io::ErrorKind::InvalidData, "symlink without target"),
                })?
                .into_owned();
            replace_non_dir(&target)?;
            symlink(&link, &target).map_err(io_err(&target))?;
            stats.symlinks += 1;
        } else if kind.is_hard_link() {
            let link = entry
                .link_name()
                .map_err(io_err(&target))?
                .map(|l| l.into_owned())
                .unwrap_or_default();
            let Some(src_rel) = sanitize(&link)? else {
                return Err(ExtractError::BadHardLink {
                    link: rel,
                    target: link,
                });
            };
            let src = dest.join(&src_rel);
            match fs::symlink_metadata(&src) {
                Ok(m) if m.is_file() && !has_symlink_parent(dest, &src_rel) => {}
                _ => {
                    return Err(ExtractError::BadHardLink {
                        link: rel,
                        target: src_rel,
                    });
                }
            }
            replace_non_dir(&target)?;
            if let Some(&(_, bits)) = stats.setid.iter().find(|(p, _)| *p == src_rel) {
                stats.setid.push((rel.clone(), bits));
            }
            if fs::hard_link(&src, &target).is_err() {
                // Android's SELinux policy may deny link(2) in app data: copy instead.
                fs::copy(&src, &target).map_err(io_err(&target))?;
                stats.hard_link_copies += 1;
            }
            stats.hard_links += 1;
        } else if kind.is_file() || kind == tar::EntryType::Continuous {
            replace_non_dir(&target)?;
            let mut out = OpenOptions::new()
                .write(true)
                // O_CREAT|O_EXCL never follows a symlink at the final component.
                .create_new(true)
                .mode(0o600)
                .open(&target)
                .map_err(io_err(&target))?;
            let mut head = [0u8; 4];
            let n = read_up_to(&mut entry, &mut head).map_err(io_err(&target))?;
            out.write_all(&head[..n]).map_err(io_err(&target))?;
            let copied = io::copy(&mut entry, &mut out).map_err(io_err(&target))?;
            let is_elf = n == 4 && head == ELF_MAGIC;
            let final_mode = if is_elf {
                if mode & 0o111 != 0 { 0o555 } else { 0o444 }
            } else {
                mode | 0o400
            };
            out.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(mtime))
                .map_err(io_err(&target))?;
            if setid != 0 {
                stats.setid.push((rel.clone(), setid));
            }
            if setid != 0
                && out
                    .set_permissions(fs::Permissions::from_mode(final_mode | setid))
                    .is_ok()
            {
                stats.setid_files += 1;
            } else {
                stats.setid_dropped += u64::from(setid != 0);
                out.set_permissions(fs::Permissions::from_mode(final_mode))
                    .map_err(io_err(&target))?;
            }
            stats.files += 1;
            stats.elf_files += u64::from(is_elf);
            stats.bytes += n as u64 + copied;
        } else if matches!(
            kind,
            tar::EntryType::Char | tar::EntryType::Block | tar::EntryType::Fifo
        ) {
            stats.skipped_special += 1;
        }
        // Other types (pax/GNU metadata) are consumed by the tar crate itself.
    }
    // Deepest first, so a parent's mode never blocks setting a child's.
    dir_modes.sort_by_key(|(p, _)| std::cmp::Reverse(p.components().count()));
    for (dir, mode) in dir_modes {
        fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).map_err(io_err(&dir))?;
    }
    Ok(stats)
}

fn read_up_to(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// Strips `./`, rejects absolute paths and `..`. `None` for the archive root itself.
fn sanitize(raw: &Path) -> Result<Option<PathBuf>, ExtractError> {
    let mut out = PathBuf::new();
    for c in raw.components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) | Component::ParentDir => {
                return Err(ExtractError::PathTraversal(raw.to_owned()));
            }
        }
    }
    Ok(if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    })
}

fn has_symlink_parent(dest: &Path, rel: &Path) -> bool {
    let mut cur = dest.to_owned();
    let Some(parent) = rel.parent() else {
        return false;
    };
    for c in parent.components() {
        cur.push(c);
        if fs::symlink_metadata(&cur)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return true;
        }
    }
    false
}

/// Creates missing parent directories of `rel`; fails if one of them is a symlink.
fn ensure_parents(dest: &Path, rel: &Path) -> Result<(), ExtractError> {
    let mut cur = dest.to_owned();
    let Some(parent) = rel.parent() else {
        return Ok(());
    };
    for c in parent.components() {
        cur.push(c);
        match fs::symlink_metadata(&cur) {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(ExtractError::SymlinkInPath(rel.to_owned()));
            }
            Ok(m) if m.is_dir() => {}
            Ok(_) => {
                remove(&cur)?;
                fs::create_dir(&cur).map_err(io_err(&cur))?;
            }
            Err(_) => fs::create_dir(&cur).map_err(io_err(&cur))?,
        }
    }
    Ok(())
}

/// Removes whatever is at `path` unless it is a directory (a later entry replaces an earlier one).
fn replace_non_dir(path: &Path) -> Result<(), ExtractError> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => Err(ExtractError::Io {
            path: path.to_owned(),
            source: io::Error::new(io::ErrorKind::AlreadyExists, "a directory is in the way"),
        }),
        Ok(_) => remove(path),
        Err(_) => Ok(()),
    }
}

fn remove(path: &Path) -> Result<(), ExtractError> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(path).map_err(io_err(path)),
        Ok(_) => fs::remove_file(path).map_err(io_err(path)),
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    /// Builds a tar in memory. Each entry: (path, kind, mode, data or link target).
    fn tar_of(entries: &[(&str, tar::EntryType, u32, &[u8])]) -> Vec<u8> {
        let mut b = tar::Builder::new(Vec::new());
        for (path, kind, mode, data) in entries {
            let mut h = tar::Header::new_gnu();
            h.set_entry_type(*kind);
            h.set_mode(*mode);
            h.set_mtime(1_700_000_000);
            if kind.is_symlink() || kind.is_hard_link() {
                h.set_size(0);
                // Raw header fields: the builder's safe setters reject `..` and absolute paths,
                // which these tests need to feed in.
                let name = &mut h.as_old_mut().name;
                name[..path.len()].copy_from_slice(path.as_bytes());
                let link = &mut h.as_old_mut().linkname;
                link[..data.len()].copy_from_slice(data);
                h.set_cksum();
                b.append(&h, io::empty()).unwrap();
            } else {
                h.set_size(data.len() as u64);
                let name = &mut h.as_old_mut().name;
                name[..path.len()].copy_from_slice(path.as_bytes());
                h.set_cksum();
                b.append(&h, *data).unwrap();
            }
        }
        b.into_inner().unwrap()
    }

    use tar::EntryType::{Directory as D, Link as H, Regular as F, Symlink as S};

    #[test]
    fn extracts_files_links_and_modes() {
        let elf = b"\x7fELF\x02\x01\x01rest-of-binary";
        let t = tar_of(&[
            ("./usr/", D, 0o755, b""),
            ("./usr/bin/", D, 0o755, b""),
            ("./usr/bin/prog", F, 0o755, elf),
            ("./usr/lib/libx.so.1", F, 0o644, elf),
            ("./usr/bin/script", F, 0o755, b"#!/bin/sh\necho hi\n"),
            ("./etc/shadow", F, 0o640, b"root:*:"),
            ("./bin", S, 0o777, b"usr/bin"),
            ("./etc/abs", S, 0o777, b"/usr/bin/prog"),
            ("./usr/bin/prog2", H, 0o755, b"./usr/bin/prog"),
            ("./dev/null", tar::EntryType::Char, 0o666, b""),
            ("./ro/", D, 0o555, b""),
            ("./ro/file", F, 0o644, b"x"),
            ("./tmp/", D, 0o1777, b""),
            ("./usr/bin/su", F, 0o4755, b"#!/bin/sh\n"),
            ("./usr/bin/sudo", F, 0o4755, elf),
            ("./usr/bin/crontab", F, 0o2755, elf),
        ]);
        let d = tempfile::tempdir().unwrap();
        let s = extract_tar(&t[..], d.path()).unwrap();
        let p = |r: &str| d.path().join(r);
        let mode = |r: &str| fs::symlink_metadata(p(r)).unwrap().mode() & 0o7777;
        assert_eq!(mode("usr/bin/prog"), 0o555);
        assert_eq!(mode("usr/lib/libx.so.1"), 0o444);
        assert_eq!(mode("usr/bin/script"), 0o755);
        assert_eq!(mode("etc/shadow"), 0o640);
        assert_eq!(mode("ro"), 0o755, "read-only dirs stay writable by the app");
        assert_eq!(mode("tmp"), 0o1777, "sticky bit kept");
        // setuid/setgid stay, for proot's setuid emulation (sudo in the guest); ELF files stay
        // read-only.
        assert_eq!(mode("usr/bin/su"), 0o4755);
        assert_eq!(mode("usr/bin/sudo"), 0o4555);
        assert_eq!(mode("usr/bin/crontab"), 0o2555);
        assert_eq!((s.setid_files, s.setid_dropped), (3, 0));
        let listed: Vec<_> = s
            .setid
            .iter()
            .map(|(p, m)| (p.to_str().unwrap(), *m))
            .collect();
        assert_eq!(
            listed,
            [
                ("usr/bin/su", 0o4000),
                ("usr/bin/sudo", 0o4000),
                ("usr/bin/crontab", 0o2000)
            ]
        );
        assert_eq!(fs::read_link(p("bin")).unwrap(), PathBuf::from("usr/bin"));
        assert_eq!(
            fs::read_link(p("etc/abs")).unwrap(),
            PathBuf::from("/usr/bin/prog")
        );
        assert_eq!(fs::read(p("usr/bin/prog2")).unwrap(), elf);
        assert!(!p("dev/null").exists());
        assert_eq!(
            fs::metadata(p("usr/bin/prog")).unwrap().mtime(),
            1_700_000_000
        );
        assert_eq!(s.files, 8);
        assert_eq!(s.elf_files, 4);
        assert_eq!(s.symlinks, 2);
        assert_eq!(s.hard_links, 1);
        assert_eq!(s.skipped_special, 1);
    }

    #[test]
    fn rejects_traversal() {
        for bad in ["../evil", "/etc/evil", "a/../../evil"] {
            let d = tempfile::tempdir().unwrap();
            let r = extract_tar(&tar_of(&[(bad, F, 0o644, b"x")])[..], d.path());
            assert!(
                matches!(r, Err(ExtractError::PathTraversal(_))),
                "{bad}: {r:?}"
            );
        }
    }

    #[test]
    fn rejects_writes_through_symlinks() {
        let outside = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        let target = outside.path().to_str().unwrap().as_bytes();
        let t = tar_of(&[
            ("escape", S, 0o777, target),
            ("escape/owned", F, 0o644, b"x"),
        ]);
        let r = extract_tar(&t[..], d.path());
        assert!(matches!(r, Err(ExtractError::SymlinkInPath(_))), "{r:?}");
        assert!(!outside.path().join("owned").exists());

        // A symlink as the final component is replaced, not written through.
        let d = tempfile::tempdir().unwrap();
        let t = tar_of(&[("f", S, 0o777, target), ("f", F, 0o644, b"new")]);
        extract_tar(&t[..], d.path()).unwrap();
        assert_eq!(fs::read(d.path().join("f")).unwrap(), b"new");
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn rejects_bad_hard_links() {
        let d = tempfile::tempdir().unwrap();
        let t = tar_of(&[("x", H, 0o644, b"/etc/passwd")]);
        assert!(matches!(
            extract_tar(&t[..], d.path()),
            Err(ExtractError::PathTraversal(_))
        ));
        let d = tempfile::tempdir().unwrap();
        let t = tar_of(&[("x", H, 0o644, b"missing")]);
        assert!(matches!(
            extract_tar(&t[..], d.path()),
            Err(ExtractError::BadHardLink { .. })
        ));
    }

    #[test]
    fn reads_zstd_and_gzip() {
        let t = tar_of(&[("hello", F, 0o644, b"world")]);
        let dir = tempfile::tempdir().unwrap();
        let zst = dir.path().join("a.tar.zst");
        fs::write(&zst, zstd::encode_all(&t[..], 3).unwrap()).unwrap();
        let gz = dir.path().join("a.tar.gz");
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(&t).unwrap();
        fs::write(&gz, enc.finish().unwrap()).unwrap();
        for a in [&zst, &gz] {
            let out = dir
                .path()
                .join(format!("out-{}", a.extension().unwrap().to_str().unwrap()));
            let mut last = 0;
            extract_archive(a, &out, |n| last = n).unwrap();
            assert_eq!(fs::read(out.join("hello")).unwrap(), b"world");
            assert_eq!(last, fs::metadata(a).unwrap().len());
        }
    }
}
