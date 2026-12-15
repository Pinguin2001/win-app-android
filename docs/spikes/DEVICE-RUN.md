# M0 device run: Galaxy Tab S9 and Pixel 9

The spike APK (`dev.burrow.spikes`, "Burrow spikes") runs the on-device part of SPIKE-1, 2, 3/4, 5, 9, 10 and 11, and exports one JSON file per device. About 10 minutes per device.

## 1. Get the APK
Either use the APK attached to the M0 hand-off, or build it:

```bash
# needs: Android SDK + NDK r30 (ANDROID_HOME), aarch64-linux-gnu-gcc, docker, gawk
native/build-spike-artifacts.sh
cd android && ./gradlew :spikes:assembleDebug
# → android/spikes/build/outputs/apk/debug/spikes-debug.apk
```

## 2. Install
```bash
adb install -r spikes-debug.apk
```
**Samsung:** if the install or adb is blocked, turn off **Auto Blocker** (Settings → Security and privacy → Auto Blocker) for the duration of the test.

## 3. Optional: AVF permissions (Pixel 9 only, Android 16+)
```bash
adb shell pm grant dev.burrow.spikes android.permission.MANAGE_VIRTUAL_MACHINE
adb shell pm grant dev.burrow.spikes android.permission.USE_CUSTOM_VIRTUAL_MACHINE
```
Run this on the Tab S9 too: a failed grant is itself a result. Note the error text.

## 4. Run the probes
1. Open **Burrow spikes** and tap **Run all**. Keep the screen on and the app in front. It extracts a ~150 MB test rootfs, then runs the exec, SIGSYS, T1 and AVF probes (2–5 minutes).
2. In a second terminal, capture SELinux denials while it runs:
   ```bash
   adb logcat -c && adb logcat | grep -E "avc: denied|dev.burrow.spikes" > burrow-logcat-$(adb shell getprop ro.product.model | tr -d '\r ').txt
   ```
3. Tap **Input & DeX lab** and try each of the following, in this order:
   - Type on the hardware keyboard: letters, **Meta/Windows**, **Alt+Tab**, **Alt+F4**, **Ctrl+Alt+T**, **Print Screen**, **F11**.
   - Mouse: left, **right**, middle, back/forward buttons, wheel, horizontal wheel.
   - Touchpad (keyboard cover or Bluetooth): two- and three-finger swipes, pinch.
   - S Pen (Tab S9): hover, draw, button, eraser end if present.
   - Tap **Capture pointer**, move the mouse, press **Release** (or Esc).
   - Resize the window (freeform / DeX), rotate the tablet.
   - **Tab S9 only:** with the lab open, turn **DeX on** (quick settings), use it there, then turn DeX **off**. Repeat once.
   - Then tap **Copy log** (it is also included in the export).
4. Back on the main screen, tap **Save JSON**. The file lands in **Download/burrow-spikes-<model>-<time>.json**.

## 5. Optional: 16 KB page size (Pixel 9, SPIKE-5)
Developer options → **Boot with 16 KB page size** → reboot, run **Run all** again, **Save JSON**, then switch back to 4 KB.

## 6. Hand back
For each device, attach:
- the JSON file(s) from Download;
- the `burrow-logcat-*.txt` file;
- notes on anything visible: did right-click ever navigate back? Did the lab restart when DeX was toggled?

```bash
adb pull /sdcard/Download/ . && ls burrow-spikes-*.json
```
