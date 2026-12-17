//! Image manifest, verification and installation (SPEC §6.5).
//!
//! Order of trust: the manifest's minisign signature is checked against the public key
//! compiled into the app; each downloaded artifact's size and SHA-256 must then match the
//! signed manifest **before** anything is extracted. Installation extracts into a temporary
//! directory and switches `images/current` atomically, so a killed app never leaves a
//! half-installed `current`.

use crate::extract::{ExtractError, ExtractStats, extract_archive};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

/// The `manifest.json` published with each image release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub schema: u32,
    /// Image version, e.g. `2026.12.15-1`. Also the install directory name.
    pub version: String,
    /// Lowest `versionCode` of the app that can run this image.
    pub min_app_version: u64,
    /// `snapshot.debian.org` timestamp the image was built from (ADR-0003).
    #[serde(default)]
    pub debian_snapshot: Option<String>,
    pub artifacts: Vec<Artifact>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    /// File name in the release, e.g. `rootfs-2026.12.15-1-arm64.tar.zst`.
    pub name: String,
    /// `rootfs` (proot), `vmlinux`, `initrd`, `erofs` (AVF).
    pub kind: String,
    pub size: u64,
    /// Lower-case hex.
    pub sha256: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    #[error("bad public key: {0}")]
    BadPublicKey(String),
    #[error("bad signature file: {0}")]
    BadSignature(String),
    #[error("manifest signature does not verify: {0}")]
    SignatureMismatch(String),
    #[error("manifest is not valid: {0}")]
    BadManifest(String),
    #[error("{name}: expected {expected}, got {actual}")]
    ArtifactMismatch {
        name: String,
        expected: String,
        actual: String,
    },
    #[error("image version {0:?} is not a safe directory name")]
    BadVersion(String),
    #[error(transparent)]
    Extract(#[from] ExtractError),
    #[error("{path:?}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> ImageError + '_ {
    move |source| ImageError::Io {
        path: path.to_owned(),
        source,
    }
}

/// Verifies `manifest_bytes` against a minisign signature (`.minisig` file contents) and
/// public key (`.pub` file contents or the bare base64 key), then parses it.
pub fn verify_manifest(
    manifest_bytes: &[u8],
    signature: &str,
    public_key: &str,
) -> Result<Manifest, ImageError> {
    let key = public_key.trim();
    let pk = if key.contains('\n') {
        minisign_verify::PublicKey::decode(key)
    } else {
        minisign_verify::PublicKey::from_base64(key)
    }
    .map_err(|e| ImageError::BadPublicKey(e.to_string()))?;
    let sig = minisign_verify::Signature::decode(signature)
        .map_err(|e| ImageError::BadSignature(e.to_string()))?;
    // Pre-hashed signatures only (minisign's default since 0.8).
    pk.verify(manifest_bytes, &sig, false)
        .map_err(|e| ImageError::SignatureMismatch(e.to_string()))?;
    let m: Manifest = serde_json::from_slice(manifest_bytes)
        .map_err(|e| ImageError::BadManifest(e.to_string()))?;
    if m.schema != 1 {
        return Err(ImageError::BadManifest(format!(
            "unsupported schema {}",
            m.schema
        )));
    }
    check_version(&m.version)?;
    for a in &m.artifacts {
        let hex_ok = a.sha256.len() == 64
            && a.sha256
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !hex_ok || a.name.contains('/') || a.name.starts_with('.') {
            return Err(ImageError::BadManifest(format!("artifact {:?}", a.name)));
        }
    }
    Ok(m)
}

/// Streams `path` through SHA-256. Returns lower-case hex.
pub fn sha256_file(path: &Path) -> Result<String, ImageError> {
    let mut f = File::open(path).map_err(io_err(path))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(io_err(path))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Checks a downloaded artifact's size, then its hash, against the signed manifest.
pub fn verify_artifact(path: &Path, artifact: &Artifact) -> Result<(), ImageError> {
    let size = fs::metadata(path).map_err(io_err(path))?.len();
    if size != artifact.size {
        return Err(ImageError::ArtifactMismatch {
            name: artifact.name.clone(),
            expected: format!("{} bytes", artifact.size),
            actual: format!("{size} bytes"),
        });
    }
    let actual = sha256_file(path)?;
    if actual != artifact.sha256 {
        return Err(ImageError::ArtifactMismatch {
            name: artifact.name.clone(),
            expected: artifact.sha256.clone(),
            actual,
        });
    }
    Ok(())
}

fn check_version(v: &str) -> Result<(), ImageError> {
    let ok = !v.is_empty()
        && v.len() <= 64
        && !v.starts_with('.')
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if ok {
        Ok(())
    } else {
        Err(ImageError::BadVersion(v.to_owned()))
    }
}

/// Extracts a verified rootfs archive to `images_dir/<version>/rootfs` and points
/// `images_dir/current` at it. An existing install of the same version is replaced.
/// Returns the rootfs path and the extraction statistics.
pub fn install_rootfs(
    archive: &Path,
    images_dir: &Path,
    version: &str,
    progress: impl FnMut(u64),
) -> Result<(PathBuf, ExtractStats), ImageError> {
    check_version(version)?;
    fs::create_dir_all(images_dir).map_err(io_err(images_dir))?;
    let staging = images_dir.join(format!(".staging-{version}"));
    remove_tree(&staging)?;
    let stats = extract_archive(archive, &staging.join("rootfs"), progress)?;
    write_setid_list(&staging.join(SETID_LIST), &stats.setid)?;

    let final_dir = images_dir.join(version);
    if fs::symlink_metadata(&final_dir).is_ok() {
        let old = images_dir.join(format!(".old-{version}"));
        remove_tree(&old)?;
        fs::rename(&final_dir, &old).map_err(io_err(&final_dir))?;
        fs::rename(&staging, &final_dir).map_err(io_err(&staging))?;
        remove_tree(&old)?;
    } else {
        fs::rename(&staging, &final_dir).map_err(io_err(&staging))?;
    }
    set_current(images_dir, version)?;
    Ok((final_dir.join("rootfs"), stats))
}

/// Beside an installed version's `rootfs`: its setuid/setgid files, one `<octal mode> /path`
/// per line, for proot (`PROOT_BURROW_SETID_LIST`, patches/proot/0006; ADR-0011).
pub const SETID_LIST: &str = "setid.list";

fn write_setid_list(path: &Path, setid: &[(PathBuf, u32)]) -> Result<(), ImageError> {
    let mut text = String::new();
    for (rel, bits) in setid {
        let Some(p) = rel.to_str() else { continue };
        if p.contains('\n') {
            continue;
        }
        text.push_str(&format!("{bits:o} /{}\n", p.trim_start_matches("./")));
    }
    fs::write(path, text).map_err(io_err(path))
}

/// Atomically points `images_dir/current` at `version` (a relative symlink).
pub fn set_current(images_dir: &Path, version: &str) -> Result<(), ImageError> {
    check_version(version)?;
    let tmp = images_dir.join(".current.tmp");
    let _ = fs::remove_file(&tmp);
    symlink(version, &tmp).map_err(io_err(&tmp))?;
    let current = images_dir.join("current");
    fs::rename(&tmp, &current).map_err(io_err(&current))
}

/// The version `images_dir/current` points at, if any.
pub fn current_version(images_dir: &Path) -> Option<String> {
    let v = fs::read_link(images_dir.join("current")).ok()?;
    let v = v.to_str()?.to_owned();
    check_version(&v).ok()?;
    images_dir.join(&v).join("rootfs").is_dir().then_some(v)
}

/// Deletes every installed version except `current`, and leftovers of interrupted installs.
pub fn remove_stale(images_dir: &Path) -> Result<Vec<String>, ImageError> {
    let keep = current_version(images_dir);
    let mut removed = Vec::new();
    let Ok(rd) = fs::read_dir(images_dir) else {
        return Ok(removed);
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name == "current" || Some(&name) == keep.as_ref() || name == ".current.tmp" {
            continue;
        }
        remove_tree(&e.path())?;
        removed.push(name);
    }
    Ok(removed)
}

/// `rm -rf` that also handles the read-only files and directories an image contains.
fn remove_tree(path: &Path) -> Result<(), ImageError> {
    match fs::symlink_metadata(path) {
        Err(_) => Ok(()),
        Ok(m) if m.is_dir() => {
            use std::os::unix::fs::PermissionsExt;
            // Directories are always extracted owner-writable, but be robust to a guest
            // that chmod-ed one: make it writable before emptying it.
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
            for e in fs::read_dir(path).map_err(io_err(path))? {
                remove_tree(&e.map_err(io_err(path))?.path())?;
            }
            fs::remove_dir(path).map_err(io_err(path))
        }
        Ok(_) => fs::remove_file(path).map_err(io_err(path)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A throwaway key pair made for these tests with `minisign -G -W` (no password);
    // the secret key is not kept anywhere.
    const TEST_PK: &str = include_str!("../testdata/test.pub");
    const TEST_MANIFEST: &[u8] = include_bytes!("../testdata/manifest.json");
    const TEST_SIG: &str = include_str!("../testdata/manifest.json.minisig");

    #[test]
    fn verifies_signed_manifest() {
        let m = verify_manifest(TEST_MANIFEST, TEST_SIG, TEST_PK).unwrap();
        assert_eq!(m.version, "2026.12.15-test");
        assert_eq!(m.artifacts[0].kind, "rootfs");
        // The bare base64 key (as compiled into the app) works too.
        let b64 = TEST_PK.lines().nth(1).unwrap();
        verify_manifest(TEST_MANIFEST, TEST_SIG, b64).unwrap();
    }

    #[test]
    fn rejects_tampered_manifest() {
        let mut bad = TEST_MANIFEST.to_vec();
        let i = bad.iter().position(|&b| b == b'1').unwrap();
        bad[i] = b'2';
        assert!(matches!(
            verify_manifest(&bad, TEST_SIG, TEST_PK),
            Err(ImageError::SignatureMismatch(_))
        ));
    }

    #[test]
    fn rejects_wrong_key() {
        // A valid key that did not sign the manifest.
        let other = "RWQQqILFY+W9rc1AbfrpWPUjNbtpV5eVY+9P3x1gvy7fVAt32EL6kODM";
        let r = verify_manifest(TEST_MANIFEST, TEST_SIG, other);
        assert!(matches!(r, Err(ImageError::SignatureMismatch(_))), "{r:?}");
    }

    #[test]
    fn checks_artifacts() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a");
        fs::write(&f, b"hello").unwrap();
        let good = Artifact {
            name: "a".into(),
            kind: "rootfs".into(),
            size: 5,
            sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824".into(),
        };
        verify_artifact(&f, &good).unwrap();
        let wrong_size = Artifact {
            size: 6,
            ..good.clone()
        };
        assert!(verify_artifact(&f, &wrong_size).is_err());
        let wrong_hash = Artifact {
            sha256: "0".repeat(64),
            ..good
        };
        assert!(verify_artifact(&f, &wrong_hash).is_err());
    }

    #[test]
    fn install_writes_the_setid_list_beside_the_rootfs() {
        let d = tempfile::tempdir().unwrap();
        let images = d.path().join("images");
        let mut b = tar::Builder::new(Vec::new());
        for (path, mode) in [
            ("usr/bin/sudo", 0o4755),
            ("usr/bin/crontab", 0o2755),
            ("usr/bin/ls", 0o755),
        ] {
            let mut h = tar::Header::new_gnu();
            h.set_size(4);
            h.set_mode(mode);
            h.set_cksum();
            b.append_data(&mut h, path, &b"\x7fELF"[..]).unwrap();
        }
        let a = d.path().join("a.tar");
        fs::write(&a, b.into_inner().unwrap()).unwrap();
        let (root, stats) = install_rootfs(&a, &images, "1", |_| {}).unwrap();
        assert_eq!(stats.setid.len(), 2);
        let list = fs::read_to_string(root.parent().unwrap().join(SETID_LIST)).unwrap();
        assert_eq!(list, "4000 /usr/bin/sudo\n2000 /usr/bin/crontab\n");
    }

    #[test]
    fn installs_and_switches_atomically() {
        let d = tempfile::tempdir().unwrap();
        let images = d.path().join("images");
        let mk = |content: &[u8]| {
            let mut b = tar::Builder::new(Vec::new());
            let mut h = tar::Header::new_gnu();
            h.set_size(content.len() as u64);
            h.set_mode(0o755);
            h.set_cksum();
            b.append_data(&mut h, "usr/bin/hello", content).unwrap();
            let p = d.path().join(format!("{}.tar", content.len()));
            fs::write(&p, b.into_inner().unwrap()).unwrap();
            p
        };
        let a1 = mk(b"\x7fELFv1");
        let a2 = mk(b"\x7fELFv2-longer");
        let (root, stats) = install_rootfs(&a1, &images, "1", |_| {}).unwrap();
        assert_eq!(stats.elf_files, 1);
        assert_eq!(fs::read(root.join("usr/bin/hello")).unwrap(), b"\x7fELFv1");
        assert_eq!(current_version(&images).as_deref(), Some("1"));
        install_rootfs(&a2, &images, "2", |_| {}).unwrap();
        assert_eq!(current_version(&images).as_deref(), Some("2"));
        // Reinstalling the same version replaces it (read-only ELF files included).
        install_rootfs(&a1, &images, "2", |_| {}).unwrap();
        assert_eq!(
            fs::read(images.join("2/rootfs/usr/bin/hello")).unwrap(),
            b"\x7fELFv1"
        );
        assert_eq!(remove_stale(&images).unwrap(), vec!["1".to_owned()]);
        assert!(!images.join("1").exists());
        assert!(matches!(
            install_rootfs(&a1, &images, "../x", |_| {}),
            Err(ImageError::BadVersion(_))
        ));
    }
}
