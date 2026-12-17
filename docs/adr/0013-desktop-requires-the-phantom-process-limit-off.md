# ADR-0013: The proot desktop requires the phantom-process limit off

- Status: accepted (owner's decision, 2026-12-17)
- Supersedes: the detection requirement in SPEC §6.3 ("detect SIGKILLs of guest processes … then show the fix-it card")

## Context
Android 12+ kills "phantom" child processes of apps once there are more than 32 across all apps (and some for CPU use in the background). A Plasma session under proot has 15–17 guest processes on the Tab S9 (run 10: 17 at SessionReady, 15 at the freeze), up to about 40 with apps open. Other apps' children count against the same 32. When Android kills one, the guest process dies with SIGKILL and no explanation: KWin, plasmashell or an app just disappear.

The spec planned to detect such kills after the fact (a proot patch reporting SIGKILL deaths not requested by the guest) and then show the fix-it card. The owner chose prevention instead: do not start the desktop until the limit is off.

The limit is one global setting, `settings_enable_monitor_phantom_procs`. *Developer options → Disable child process restrictions* and `adb shell settings put global settings_enable_monitor_phantom_procs false` both set it to `false`. Apps can read it (`Settings.Global`) but cannot write it.

## Decision
- On the proot backend, *Start desktop* (and *Diagnose KWin*) is disabled while the limit is on (setting unset, which is Android's default, or anything but `false`/`0`). Home shows the fix-it card in its place: the Developer options route, the copyable adb command, and *Re-check*.
- The app follows the setting live: a `ContentObserver` on the setting, plus a re-read on resume and before each start. Turning it off from adb or Developer options enables the button at once.
- `BurrowRuntime.runDesktop` and `DisplayActivity` refuse to start a desktop while the limit is on (log line with the command), so no other entry point bypasses the gate.
- No kill detection is built. With the limit off Android does not kill the processes.
- The AVF backend is not gated: its guest processes are not app processes.
- Single test clients (M2), *Run hello* and the probes are not gated: they run one or two processes.

## Consequences
- A fresh device cannot start the desktop until the user changes a developer setting. Onboarding and Home both explain how. This is a one-time step per device that persists across reboots (Android may reset it on some OS updates; the gate then shows the card again).
- No false "Android killed your process" alarms from guest-side `kill -9`, and no proot patch for it.
- Kills for other reasons (low-memory killer, the app being killed) are not reported by this. App-kill recovery (SPEC §6.13) handles the latter.
- Instrumented tests that start the desktop need the setting off on the test device.
