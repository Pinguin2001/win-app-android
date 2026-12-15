# SPIKE-11: Samsung DeX / One UI specifics (Tab S9)

**Status:** test activity READY. **Device run pending** ([DEVICE-RUN.md](DEVICE-RUN.md) §4.3).

## Questions and how the APK answers them
| Question | Instrument |
|---|---|
| DeX detection | `Configuration.semDesktopModeEnabled == SEM_DESKTOP_MODE_ENABLED` by reflection, logged on every config change ("n/a" on non-Samsung) |
| Keep-alive on DeX on/off | Manifest meta-data `com.samsung.android.keepalive.density` and `com.samsung.android.multidisplay.keep_process_alive` (candidates from community documentation, **unverified**), plus broad `configChanges`. The lab logs `createCount` and whether the activity was recreated |
| Meta-key capture in DeX | Key log (Meta, Alt+Tab, …), as for SPIKE-9 |
| Right-click as Back | Key log: a mouse right-click arriving as `KEYCODE_BACK` with `SOURCE_MOUSE` is recorded and consumed |
| Freeform resize events | `onConfigurationChanged` sizes and multi-window state during a drag-resize |
| Sleeping apps / battery and FGS | Out of scope for the lab. Checked in M3 with the real `SessionService` |

## Results
None yet; this needs the Tab S9 in tablet mode and in DeX.

## Decision
None until the device log arrives. The M4 DeX acceptance criteria depend on it.
