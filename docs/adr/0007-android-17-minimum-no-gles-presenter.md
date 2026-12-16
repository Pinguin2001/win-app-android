# ADR-0007: Android 17 (API 37) minimum; no GLES fallback presenter

- **Status:** Accepted
- **Date:** 2026-12-16
- **Amends:** ADR-0001 (`minSdk` 35 → 37)

## Context
SPEC §4 set `minSdk` 35 (Android 15) so the proot backend could reach Android 15 devices, and
§6.6 required a GLES fallback presenter for devices where `ASurfaceControl` is missing or fails.

The project owner runs Android 17 on every device (Galaxy Tab S9, Pixel 9) and does not intend
to support older releases. `ASurfaceControl`, `AHardwareBuffer` and Choreographer vsync
callbacks are platform APIs since API 29–33, so every device at the new minimum has them; the
M2 presenter works on the Tab S9 (runs 4–6, one SurfaceFlinger layer per client surface).

## Decision
1. **`minSdk` = 37 (Android 17)** in every module; `targetSdk` stays 37. Native code is built
   against NDK API 37 (`cargo ndk -P 37`, libxkbcommon, proot).
2. **No GLES fallback presenter.** `ASurfaceControl` is the only presenter. The
   `debug.burrow.presenter=gles` switch is dropped from SPEC §6.6, and the M2 scope no longer
   lists it.
3. Code paths for API < 37 are removed (e.g. the AVF probe's Android 16 check).

## Consequences
- Android 15 and 16 devices cannot install Burrow. AVF still needs its own device support and
  `adb pm grant` (ADR-0001), but no longer an OS-version check.
- One presenter to maintain and measure. If a device's `ASurfaceControl` misbehaves, it is
  handled as a bug in that presenter (or a new ADR), not by a second renderer.
- The seccomp policy that matters is API 37's (`gen-sigsys-policy.py` already covers `main`);
  the API 35/36 lists stay in the tooling as history.
