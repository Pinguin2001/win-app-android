# ADR-0001: The AVF backend requires Android 16+; proot keeps minSdk 35

> **Amended by [ADR-0007](0007-android-17-minimum-no-gles-presenter.md):** `minSdk` is now 37 (Android 17) for the whole app.

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
The product owner provided prior art: a third-party app boots custom AVF virtual machines. Its documented requirements are Android 16 or later, an arm64 processor, device support for custom AVF VMs, and a one-time grant over adb:

```
adb shell pm grant <app-id> android.permission.MANAGE_VIRTUAL_MACHINE
adb shell pm grant <app-id> android.permission.USE_CUSTOM_VIRTUAL_MACHINE
```

## Decision
- `minSdk` stays **35**, so the proot backend still covers Android 15 devices.
- The AVF backend is gated at runtime on `Build.VERSION.SDK_INT >= 36`, the permissions being granted, and a successful test boot. On older devices it is hidden from the UI and the capability probe skips it.
- Onboarding shows the adb commands with Burrow's real application ID and a *Re-check* button.
- SPIKE-3 changes from "is it possible?" to "which exact API surface and configuration do we use?".

## Consequences
- Android 15 devices get proot only.
- If SPIKE-1 (proot exec) ever fails, Burrow would become Android 16+ only. That change would need a new ADR that raises `minSdk`.
