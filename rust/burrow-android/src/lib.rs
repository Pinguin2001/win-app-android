//! `libburrow_host.so`: the JNI surface of Burrow's native code (SPEC §6.1, §8).
//!
//! Kept deliberately small: low-rate calls that pass JSON in and out, so the Kotlin side
//! stays thin and the logic stays in `burrow-runtime`, where it is unit-tested on desktop
//! Linux. High-rate paths (input, frames) will use shared buffers, not per-call JNI (M2+).
//!
//! Kotlin counterpart: `android/native/src/main/kotlin/dev/burrow/jni/BurrowNative.kt`.
//! Every function here is a `@JvmStatic external fun` of that object.

// JNI entry points must be exported unmangled, which Rust marks as an unsafe attribute.
// This crate is Burrow's FFI module, the one place that is allowed (CLAUDE.md).
#![allow(unsafe_code)]

pub mod cursor_wire;
#[cfg(target_os = "android")]
mod display;
pub mod input;
#[cfg(target_os = "android")]
mod ndk;
pub mod pacing;
pub mod pixels;
#[cfg(target_os = "android")]
mod presenter;
pub mod session;
pub mod swapchain;

use burrow_runtime::{image, proot::ProotSpec};
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JByteArray, JClass, JObject, JString};
use jni::{Env, EnvUnowned, JValue, jni_sig, jni_str};
use std::path::Path;

/// Errors cross into Java as `RuntimeException`s carrying this message.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct BridgeError(pub(crate) String);

impl From<jni::errors::Error> for BridgeError {
    fn from(e: jni::errors::Error) -> Self {
        Self(format!("JNI: {e}"))
    }
}

pub(crate) fn err(e: impl std::fmt::Display) -> BridgeError {
    BridgeError(e.to_string())
}

type Result<T> = std::result::Result<T, BridgeError>;

fn string_arg(env: &Env<'_>, s: &JString<'_>) -> Result<String> {
    Ok(s.try_to_string(env)?)
}

fn new_string<'l>(env: &mut Env<'l>, s: impl AsRef<str>) -> Result<JString<'l>> {
    Ok(env.new_string(s)?)
}

/// `BurrowNative.version(): String`: crate version, for the logs and the capability report.
// SAFETY: exported with the exact JNI name and signature of `BurrowNative.version`; the
// JVM passes a valid JNIEnv pointer, which `EnvUnowned` captures.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowNative_version<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
) -> JString<'l> {
    unowned
        .with_env(|env| new_string(env, env!("CARGO_PKG_VERSION")))
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowNative.prootCommand(specJson: String): String`: the argv and host environment
/// for one guest command (JSON `ProotSpec` in, JSON `HostCommand` out).
// SAFETY: as above, for `BurrowNative.prootCommand(String)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowNative_prootCommand<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    spec_json: JString<'l>,
) -> JString<'l> {
    unowned
        .with_env(|env| {
            let spec: ProotSpec =
                serde_json::from_str(&string_arg(env, &spec_json)?).map_err(err)?;
            let cmd = spec.build().map_err(err)?;
            new_string(env, serde_json::to_string(&cmd).map_err(err)?)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowNative.verifyManifest(manifest: ByteArray, signature: String, publicKey: String): String`:
/// checks the minisign signature and returns the manifest re-serialized as JSON.
// SAFETY: as above, for `BurrowNative.verifyManifest(byte[], String, String)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowNative_verifyManifest<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    manifest: JByteArray<'l>,
    signature: JString<'l>,
    public_key: JString<'l>,
) -> JString<'l> {
    unowned
        .with_env(|env| {
            let bytes = env.convert_byte_array(&manifest)?;
            let sig = string_arg(env, &signature)?;
            let pk = string_arg(env, &public_key)?;
            let m = image::verify_manifest(&bytes, &sig, &pk).map_err(err)?;
            new_string(env, serde_json::to_string(&m).map_err(err)?)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowNative.verifyArtifact(path: String, artifactJson: String)`: size + SHA-256 check
/// against one entry of a verified manifest. Throws on mismatch.
// SAFETY: as above, for `BurrowNative.verifyArtifact(String, String)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowNative_verifyArtifact<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    path: JString<'l>,
    artifact_json: JString<'l>,
) {
    unowned
        .with_env(|env| {
            let path = string_arg(env, &path)?;
            let artifact: image::Artifact =
                serde_json::from_str(&string_arg(env, &artifact_json)?).map_err(err)?;
            image::verify_artifact(Path::new(&path), &artifact).map_err(err)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowNative.installRootfs(archive: String, imagesDir: String, version: String,
/// progress: ProgressListener?): String`: extracts and switches `current`; returns
/// `{"rootfs": path, "files": n, ...}`. `progress.onProgress(bytesRead)` is called about
/// every 4 MiB of archive.
// SAFETY: as above, for `BurrowNative.installRootfs(String, String, String, ProgressListener)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowNative_installRootfs<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    archive: JString<'l>,
    images_dir: JString<'l>,
    version: JString<'l>,
    progress: JObject<'l>,
) -> JString<'l> {
    unowned
        .with_env(|env| {
            let archive = string_arg(env, &archive)?;
            let images_dir = string_arg(env, &images_dir)?;
            let version = string_arg(env, &version)?;
            let mut last = 0u64;
            let mut callback_error = None;
            let result = {
                let report = |n: u64| {
                    if progress.is_null() || callback_error.is_some() || n < last + (4 << 20) {
                        return;
                    }
                    last = n;
                    let r = env.call_method(
                        &progress,
                        jni_str!("onProgress"),
                        jni_sig!((bytes: jlong) -> void),
                        &[JValue::Long(n as i64)],
                    );
                    if let Err(e) = r {
                        callback_error = Some(e);
                    }
                };
                image::install_rootfs(
                    Path::new(&archive),
                    Path::new(&images_dir),
                    &version,
                    report,
                )
            };
            if let Some(e) = callback_error {
                return Err(e.into());
            }
            let (rootfs, s) = result.map_err(err)?;
            let out = serde_json::json!({
                "rootfs": rootfs,
                "files": s.files,
                "elfFiles": s.elf_files,
                "dirs": s.dirs,
                "symlinks": s.symlinks,
                "hardLinks": s.hard_links,
                "hardLinkCopies": s.hard_link_copies,
                "setidFiles": s.setid_files,
                "setidDropped": s.setid_dropped,
                "skippedSpecial": s.skipped_special,
                "bytes": s.bytes,
            });
            new_string(env, out.to_string())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowNative.currentImage(imagesDir: String): String?`: the installed version `current`
/// points at, or null.
// SAFETY: as above, for `BurrowNative.currentImage(String)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowNative_currentImage<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    images_dir: JString<'l>,
) -> JString<'l> {
    unowned
        .with_env(|env| {
            let dir = string_arg(env, &images_dir)?;
            match image::current_version(Path::new(&dir)) {
                Some(v) => new_string(env, v),
                None => Ok(JString::null()),
            }
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowNative.removeStaleImages(imagesDir: String): Int`: deletes non-current versions
/// and leftovers of interrupted installs; returns how many entries were removed.
// SAFETY: as above, for `BurrowNative.removeStaleImages(String)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowNative_removeStaleImages<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    images_dir: JString<'l>,
) -> i32 {
    unowned
        .with_env(|env| {
            let dir = string_arg(env, &images_dir)?;
            let removed = image::remove_stale(Path::new(&dir)).map_err(err)?;
            Ok::<_, BridgeError>(i32::try_from(removed.len()).unwrap_or(i32::MAX))
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}
