//! proot invocation (SPEC §6.3): the argv and host environment of one guest command.
//!
//! The Android side passes a [`ProotSpec`] (as JSON over JNI) and starts the returned
//! [`HostCommand`] with `ProcessBuilder`. Nothing here touches the filesystem, so it is
//! unit-tested on desktop Linux.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// How guest ELF files get executable mappings (SPEC §6.3, SPIKE-1, ADR-0004).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExecStrategy {
    /// A: the loader and `ld.so` map files straight from the read-only rootfs.
    #[default]
    Direct,
    /// B: read-only opens of ELF files are served from sealed memfd copies.
    Memfd,
}

/// Who the guest command runs as. Both map to the single Android app uid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Identity {
    /// `-0`: fake root, for package management and the rescue shell.
    #[default]
    FakeRoot,
    /// `--change-id=uid:gid`: the desktop session's user (uid 1000).
    User { uid: u32, gid: u32 },
}

/// Everything needed to run one command in the guest. Host paths are absolute.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProotSpec {
    /// `nativeLibraryDir/libproot.so`.
    pub proot: String,
    /// `nativeLibraryDir/libproot-loader.so`.
    pub loader: String,
    /// proot's own scratch directory (`PROOT_TMP_DIR`).
    pub proot_tmp: String,
    pub rootfs: String,
    /// Host directory bound to `/home/user`, outside the rootfs so a base reinstall keeps it.
    pub home: Option<String>,
    /// Host directories bound to `/run` (and `/run/shm` to `/dev/shm`) and `/tmp`.
    pub run_dir: Option<String>,
    pub tmp_dir: Option<String>,
    /// Directory with the host-refreshed fake `/proc` files (M3).
    pub fake_proc: Option<String>,
    /// `/storage/emulated/0`, bound to `/mnt/android` only with all-files access.
    pub android_storage: Option<String>,
    pub identity: Identity,
    pub exec_strategy: ExecStrategy,
    /// `BURROW_SIGSYS_LOG=1`: log the first trap of each (syscall, executable).
    pub sigsys_log: bool,
    /// Guest working directory.
    pub workdir: String,
    /// Guest environment, merged over [`default_guest_env`].
    pub env: BTreeMap<String, String>,
    /// Guest command and arguments.
    pub command: Vec<String>,
}

/// The host process to start: `argv[0]` is proot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCommand {
    pub argv: Vec<String>,
    /// Host environment for proot. The caller clears the inherited environment first.
    pub env: BTreeMap<String, String>,
}

/// Fake `/proc` files the host keeps current (Android hides the real ones from apps).
pub const FAKE_PROC_FILES: [&str; 5] = ["stat", "loadavg", "uptime", "version", "vmstat"];

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SpecError {
    #[error("{0} must be an absolute host path")]
    NotAbsolute(&'static str),
    #[error("{0} must not be empty")]
    Empty(&'static str),
    #[error("environment variable name {0:?} is invalid")]
    BadEnvName(String),
}

/// Guest environment every command gets (SPEC Appendix D, the parts that are not session-specific).
pub fn default_guest_env(identity: Identity) -> BTreeMap<String, String> {
    let home = match identity {
        Identity::FakeRoot => "/root",
        Identity::User { .. } => "/home/user",
    };
    [
        (
            "PATH",
            "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        ),
        ("HOME", home),
        ("LANG", "C.UTF-8"),
        ("TMPDIR", "/tmp"),
        // rseq is blocked by Android's filter (SPIKE-2): avoids a trap per thread.
        ("GLIBC_TUNABLES", "glibc.pthread.rseq=0"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect()
}

fn require_abs(name: &'static str, value: &str) -> Result<(), SpecError> {
    if value.is_empty() {
        Err(SpecError::Empty(name))
    } else if !value.starts_with('/') {
        Err(SpecError::NotAbsolute(name))
    } else {
        Ok(())
    }
}

fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

impl ProotSpec {
    /// Builds the proot command line:
    /// `proot --kill-on-exit --link2symlink --sysvipc (-0 | --change-id=U:G) -r ROOTFS -w DIR
    ///  -b ... /usr/bin/env -i K=V... COMMAND...`
    pub fn build(&self) -> Result<HostCommand, SpecError> {
        require_abs("proot", &self.proot)?;
        require_abs("loader", &self.loader)?;
        require_abs("prootTmp", &self.proot_tmp)?;
        require_abs("rootfs", &self.rootfs)?;
        for (name, path) in [
            ("home", &self.home),
            ("runDir", &self.run_dir),
            ("tmpDir", &self.tmp_dir),
            ("fakeProc", &self.fake_proc),
            ("androidStorage", &self.android_storage),
        ] {
            if let Some(p) = path {
                require_abs(name, p)?;
            }
        }
        if self.command.is_empty() {
            return Err(SpecError::Empty("command"));
        }

        let mut argv: Vec<String> = vec![
            self.proot.clone(),
            "--kill-on-exit".into(),
            "--link2symlink".into(),
            // Mandatory: Android blocks the SysV IPC syscalls (SPIKE-2).
            "--sysvipc".into(),
        ];
        match self.identity {
            Identity::FakeRoot => argv.push("-0".into()),
            Identity::User { uid, gid } => argv.push(format!("--change-id={uid}:{gid}")),
        }
        let workdir = if self.workdir.is_empty() {
            default_guest_env(self.identity)["HOME"].clone()
        } else {
            self.workdir.clone()
        };
        argv.extend(["-r".into(), self.rootfs.clone(), "-w".into(), workdir]);

        let mut bind = |host: &str, guest: Option<&str>| {
            argv.push("-b".into());
            argv.push(match guest {
                Some(g) => format!("{host}:{g}"),
                None => host.to_owned(),
            });
        };
        bind("/dev", None);
        bind("/proc", None);
        bind("/sys", None);
        if let Some(dir) = &self.fake_proc {
            for f in FAKE_PROC_FILES {
                bind(&format!("{dir}/{f}"), Some(&format!("/proc/{f}")));
            }
        }
        if let Some(home) = &self.home {
            bind(home, Some("/home/user"));
        }
        if let Some(run) = &self.run_dir {
            bind(run, Some("/run"));
            bind(&format!("{run}/shm"), Some("/dev/shm"));
        }
        if let Some(tmp) = &self.tmp_dir {
            bind(tmp, Some("/tmp"));
        }
        if let Some(storage) = &self.android_storage {
            bind(storage, Some("/mnt/android"));
        }

        let mut guest_env = default_guest_env(self.identity);
        for (k, v) in &self.env {
            if !valid_env_name(k) {
                return Err(SpecError::BadEnvName(k.clone()));
            }
            guest_env.insert(k.clone(), v.clone());
        }
        argv.push("/usr/bin/env".into());
        argv.push("-i".into());
        argv.extend(guest_env.iter().map(|(k, v)| format!("{k}={v}")));
        argv.extend(self.command.iter().cloned());

        let mut env = BTreeMap::new();
        env.insert("PROOT_LOADER".to_owned(), self.loader.clone());
        env.insert("PROOT_TMP_DIR".to_owned(), self.proot_tmp.clone());
        // The app process (ART) blocks SIGPIPE, SIGQUIT and SIGUSR1 and its children inherit
        // that mask: proot clears it before starting the guest (patches/proot/0004).
        env.insert("PROOT_BURROW_RESET_SIGNALS".to_owned(), "1".to_owned());
        // The image's setuid/setgid files (sudo), which Android does not keep on app data
        // (patches/proot/0006, ADR-0011). Written beside the rootfs at install.
        if let Some(list) = Path::new(&self.rootfs)
            .parent()
            .map(|d| d.join(crate::image::SETID_LIST))
            .filter(|l| l.is_file())
        {
            env.insert(
                "PROOT_BURROW_SETID_LIST".to_owned(),
                list.to_string_lossy().into_owned(),
            );
        }
        if self.exec_strategy == ExecStrategy::Memfd {
            env.insert("PROOT_BURROW_EXEC_MEMFD".to_owned(), "1".to_owned());
        }
        if self.sigsys_log {
            env.insert("BURROW_SIGSYS_LOG".to_owned(), "1".to_owned());
        }
        Ok(HostCommand { argv, env })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn spec() -> ProotSpec {
        ProotSpec {
            proot: "/data/app/lib/libproot.so".into(),
            loader: "/data/app/lib/libproot-loader.so".into(),
            proot_tmp: "/data/data/x/cache/proot".into(),
            rootfs: "/data/data/x/files/images/current/rootfs".into(),
            command: vec!["/bin/bash".into(), "-lc".into(), "uname -a".into()],
            ..Default::default()
        }
    }

    #[test]
    fn setid_list_beside_the_rootfs_goes_to_proot() {
        let d = tempfile::tempdir().unwrap();
        let mut s = spec();
        s.rootfs = d.path().join("rootfs").to_str().unwrap().into();
        assert!(
            !s.build()
                .unwrap()
                .env
                .contains_key("PROOT_BURROW_SETID_LIST")
        );
        fs::write(d.path().join("setid.list"), "4000 /usr/bin/sudo\n").unwrap();
        let list = d.path().join("setid.list").to_str().unwrap().to_owned();
        assert_eq!(s.build().unwrap().env["PROOT_BURROW_SETID_LIST"], list);
    }

    #[test]
    fn minimal_command() {
        let c = spec().build().unwrap();
        assert_eq!(
            c.argv[..11],
            [
                "/data/app/lib/libproot.so",
                "--kill-on-exit",
                "--link2symlink",
                "--sysvipc",
                "-0",
                "-r",
                "/data/data/x/files/images/current/rootfs",
                "-w",
                "/root",
                "-b",
                "/dev",
            ]
        );
        let env_at = c.argv.iter().position(|a| a == "/usr/bin/env").unwrap();
        assert_eq!(c.argv[env_at + 1], "-i");
        assert!(
            c.argv
                .contains(&"GLIBC_TUNABLES=glibc.pthread.rseq=0".to_owned())
        );
        assert!(c.argv.contains(&"HOME=/root".to_owned()));
        assert_eq!(c.argv[c.argv.len() - 3..], ["/bin/bash", "-lc", "uname -a"]);
        assert_eq!(c.env["PROOT_LOADER"], "/data/app/lib/libproot-loader.so");
        assert_eq!(c.env["PROOT_BURROW_RESET_SIGNALS"], "1");
        assert!(!c.env.contains_key("PROOT_BURROW_EXEC_MEMFD"));
    }

    #[test]
    fn session_command() {
        let mut s = spec();
        s.identity = Identity::User {
            uid: 1000,
            gid: 1000,
        };
        s.exec_strategy = ExecStrategy::Memfd;
        s.sigsys_log = true;
        s.home = Some("/f/home".into());
        s.run_dir = Some("/f/run".into());
        s.tmp_dir = Some("/f/tmp".into());
        s.fake_proc = Some("/f/fake-proc".into());
        s.android_storage = Some("/storage/emulated/0".into());
        s.env.insert("LANG".into(), "de_DE.UTF-8".into());
        let c = s.build().unwrap();
        let a = c.argv.join(" ");
        assert!(a.contains("--change-id=1000:1000 -r"));
        assert!(!c.argv.contains(&"-0".to_owned()));
        assert!(a.contains("-w /home/user"));
        assert!(a.contains("-b /f/fake-proc/stat:/proc/stat"));
        assert!(a.contains("-b /f/fake-proc/vmstat:/proc/vmstat"));
        assert!(a.contains("-b /f/home:/home/user"));
        assert!(a.contains("-b /f/run:/run -b /f/run/shm:/dev/shm -b /f/tmp:/tmp"));
        assert!(a.contains("-b /storage/emulated/0:/mnt/android"));
        assert!(a.contains("LANG=de_DE.UTF-8"));
        assert!(!a.contains("LANG=C.UTF-8"));
        assert_eq!(c.env["PROOT_BURROW_EXEC_MEMFD"], "1");
        assert_eq!(c.env["BURROW_SIGSYS_LOG"], "1");
    }

    #[test]
    fn rejects_bad_specs() {
        let mut s = spec();
        s.rootfs = "relative/rootfs".into();
        assert_eq!(s.build(), Err(SpecError::NotAbsolute("rootfs")));
        let mut s = spec();
        s.command.clear();
        assert_eq!(s.build(), Err(SpecError::Empty("command")));
        let mut s = spec();
        s.env.insert("A=B".into(), "x".into());
        assert_eq!(s.build(), Err(SpecError::BadEnvName("A=B".into())));
        let mut s = spec();
        s.home = Some("home".into());
        assert_eq!(s.build(), Err(SpecError::NotAbsolute("home")));
    }

    /// Contract with the Kotlin side: `ProotSpec.toJson()` produces exactly this file
    /// (android/runtime ProotSpecJsonTest checks the other direction).
    #[test]
    fn parses_the_kotlin_contract_fixture() {
        let s: ProotSpec =
            serde_json::from_str(include_str!("../testdata/proot-spec.json")).unwrap();
        assert_eq!(
            s.identity,
            Identity::User {
                uid: 1000,
                gid: 1000
            }
        );
        assert_eq!(s.exec_strategy, ExecStrategy::Memfd);
        assert!(s.sigsys_log);
        assert_eq!(s.env["LANG"], "de_DE.UTF-8");
        let c = s.build().unwrap();
        assert!(c.argv.contains(&"--change-id=1000:1000".to_owned()));
    }

    #[test]
    fn json_round_trip_uses_camel_case() {
        let mut s = spec();
        s.identity = Identity::User {
            uid: 1000,
            gid: 1000,
        };
        let j = serde_json::to_string(&s).unwrap();
        assert!(j.contains("\"prootTmp\""));
        assert!(j.contains("\"execStrategy\":\"Direct\""));
        assert_eq!(serde_json::from_str::<ProotSpec>(&j).unwrap(), s);
        // Missing fields take defaults, so the Kotlin side can send only what it sets.
        let minimal: ProotSpec =
            serde_json::from_str(r#"{"rootfs":"/r","command":["/bin/true"]}"#).unwrap();
        assert_eq!(minimal.identity, Identity::FakeRoot);
    }
}
