# SPIKE-9: capturing system keyboard shortcuts (stock Android 16+, Pixel 9)

**Status:** test activity READY. **Device run pending** ([DEVICE-RUN.md](DEVICE-RUN.md) §4.3).

## Question
Which keys and combinations does a full-screen or freeform app receive on stock Android 16+? Meta, Alt+Tab, Alt+F4, Ctrl+Alt+T, Print Screen, F11, and the mouse back button. Which API, if any, captures the rest?

## Method
The spike APK's **Input & DeX lab** (`InputLabActivity`, plain `View`, no Compose input layer) logs every event that reaches the app:
- `dispatchKeyEvent` (it consumes the mouse BACK button so a right-click mapped to Back is visible as such);
- `dispatchKeyShortcutEvent`;
- generic, touch and captured-pointer motion, with tool type and buttons;
- pointer-capture changes;
- configuration, multi-window and top-resumed changes;
- `onCreate` count and recreation;
- Samsung DeX state.

The tester presses a fixed list of combinations; whatever is absent from the log was taken by the system.

## Results
None yet; this needs the Pixel 9 and the Tab S9 with a hardware keyboard.

## Open research item
Before M4, confirm from the platform documentation of the Android release then current whether a public "capture system shortcuts" API or permission exists for desktop-windowing apps. The lab log shows what the current release does by default. No API is assumed here.

## Fallback (unchanged)
Document remapping: XKB option such as CapsLock → Meta, plus the overlay "send combo" menu.
