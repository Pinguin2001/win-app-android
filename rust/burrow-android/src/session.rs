//! The guest session's host-side helpers (SPEC §6.3, §6.9), behind handles for Kotlin's
//! `BurrowSession`: the agent control socket (`burrow_proto::host::AgentLink`) and the fake
//! `/proc` refresher (`burrow_runtime::fakeproc`). Low-rate calls only: the app polls the
//! agent's state while the session starts and asks it to log out at stop.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use burrow_proto::Msg;
use burrow_proto::host::{AgentLink, AgentState};
use burrow_runtime::fakeproc::Refresher;
use jni::EnvUnowned;
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jdouble, jint, jlong};

enum Item {
    Agent(AgentLink),
    FakeProc(#[allow(dead_code)] Refresher),
}

static ITEMS: Mutex<Option<HashMap<i64, Item>>> = Mutex::new(None);
static NEXT: AtomicI64 = AtomicI64::new(1);

fn insert(item: Item) -> i64 {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut m) = ITEMS.lock() {
        m.get_or_insert_with(HashMap::new).insert(id, item);
    }
    id
}

fn with_agent<T>(id: i64, f: impl FnOnce(&AgentLink) -> T) -> Option<T> {
    match ITEMS.lock().ok()?.as_ref()?.get(&id)? {
        Item::Agent(link) => Some(f(link)),
        Item::FakeProc(_) => None,
    }
}

/// The agent's state as JSON for Kotlin (`AgentState` there).
pub fn state_json(s: &AgentState) -> String {
    serde_json::json!({
        "connected": s.connected,
        "agentVersion": s.agent_version,
        "refused": s.refused,
        "readyMs": s.ready_ms,
        "exited": s.exited,
    })
    .to_string()
}

pub fn listen(path: &Path, version: &str) -> std::io::Result<i64> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    AgentLink::listen(path, version, |_, _| {}).map(|l| insert(Item::Agent(l)))
}

pub fn fake_proc(dir: PathBuf, ncpu: u32, release: &str, uptime: f64) -> std::io::Result<i64> {
    Refresher::start(dir, ncpu, release, uptime, Duration::from_secs(2))
        .map(|r| insert(Item::FakeProc(r)))
}

/// Drops a handle: closes the agent socket, or stops the refresher.
pub fn close(id: i64) {
    let item = ITEMS.lock().ok().and_then(|mut m| m.as_mut()?.remove(&id));
    if let Some(Item::Agent(link)) = item {
        link.close();
    }
}

/// `BurrowSession.agentListen(path, version): Long`.
// SAFETY: exported with the exact JNI name and signature of `BurrowSession.agentListen`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowSession_agentListen<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    path: JString<'l>,
    version: JString<'l>,
) -> jlong {
    unowned
        .with_env(|env| -> Result<jlong, crate::BridgeError> {
            let path = path.try_to_string(env)?;
            let version = version.try_to_string(env)?;
            listen(Path::new(&path), &version).map_err(crate::err)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowSession.agentState(handle): String` (JSON; empty if the handle is gone).
// SAFETY: as above, for `BurrowSession.agentState(long)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowSession_agentState<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: jlong,
) -> JString<'l> {
    unowned
        .with_env(|env| {
            let json = with_agent(id, |l| state_json(&l.state())).unwrap_or_default();
            crate::new_string(env, json)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowSession.agentRequestStop(handle): Boolean`: asks the session to log out.
// SAFETY: as above, for `BurrowSession.agentRequestStop(long)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowSession_agentRequestStop<'l>(
    _unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: jlong,
) -> jboolean {
    with_agent(id, |l| l.request(Msg::RequestStop).is_ok()).unwrap_or(false)
}

/// `BurrowSession.fakeProcStart(dir, ncpu, kernelRelease, uptimeSeconds): Long`.
// SAFETY: as above, for `BurrowSession.fakeProcStart(String, int, String, double)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowSession_fakeProcStart<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    dir: JString<'l>,
    ncpu: jint,
    release: JString<'l>,
    uptime: jdouble,
) -> jlong {
    unowned
        .with_env(|env| -> Result<jlong, crate::BridgeError> {
            let dir = dir.try_to_string(env)?;
            let release = release.try_to_string(env)?;
            fake_proc(dir.into(), ncpu.max(1) as u32, &release, uptime).map_err(crate::err)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowSession.freeze(prootPid): Int` (SPEC §6.13): stops proot and every guest process
/// under it; returns how many guest processes were stopped, or -1.
// SAFETY: as above, for `BurrowSession.freeze(int)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowSession_freeze<'l>(
    _unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    pid: jint,
) -> jint {
    burrow_runtime::freeze::freeze(Path::new("/proc"), pid).map_or(-1, |n| n as jint)
}

/// `BurrowSession.thaw(prootPid): Int`: continues them; the count, or -1.
// SAFETY: as above, for `BurrowSession.thaw(int)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowSession_thaw<'l>(
    _unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    pid: jint,
) -> jint {
    burrow_runtime::freeze::thaw(Path::new("/proc"), pid).map_or(-1, |n| n as jint)
}

/// `BurrowSession.guestProcessCount(prootPid): Int`: the processes under proot.
// SAFETY: as above, for `BurrowSession.guestProcessCount(int)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowSession_guestProcessCount<'l>(
    _unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    pid: jint,
) -> jint {
    burrow_runtime::freeze::descendants(Path::new("/proc"), pid).len() as jint
}

/// `BurrowSession.close(handle)`.
// SAFETY: as above, for `BurrowSession.close(long)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowSession_close<'l>(
    _unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: jlong,
) {
    close(id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use burrow_proto::Envelope;
    use std::os::unix::net::UnixStream;

    #[test]
    fn agent_handle_reports_state_as_json_and_closes() {
        let dir = std::env::temp_dir().join(format!("burrow-session-{}", std::process::id()));
        let path = dir.join("burrow/control.sock");
        let id = listen(&path, "0.1.0").unwrap();
        let mut agent = UnixStream::connect(&path).unwrap();
        Envelope::read_from(&mut agent).unwrap().unwrap();
        Envelope::event(1, Msg::SessionReady { startup_ms: 1234 })
            .write_to(&mut agent)
            .unwrap();
        let mut json = String::new();
        for _ in 0..100 {
            json = with_agent(id, |l| state_json(&l.state())).unwrap();
            if json.contains("1234") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            json,
            r#"{"agentVersion":null,"connected":true,"exited":null,"readyMs":1234,"refused":false}"#
        );
        assert!(with_agent(id, |l| l.request(Msg::RequestStop).is_ok()).unwrap());
        close(id);
        assert!(with_agent(id, |_| ()).is_none());
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fake_proc_handle_writes_files_until_closed() {
        let dir = std::env::temp_dir().join(format!("burrow-fp-{}", std::process::id()));
        let id = fake_proc(dir.clone(), 8, "6.1", 100.0).unwrap();
        assert!(dir.join("stat").is_file() && dir.join("version").is_file());
        close(id);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
