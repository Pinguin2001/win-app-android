# SPIKE-3: AVF custom VM from a third-party app

**Status:** OPEN (allowed for M0). Feasibility is confirmed by prior art ([ADR-0001](../adr/0001-avf-requires-android-16.md)). The API-surface probe is ready and waits for the Pixel 9 run.

## Question
- Which exact API and configuration boots a Linux kernel + initrd + disk VM from a third-party app after `pm grant`?
- Which devices advertise support?

## Method
The spike APK's **AVF** probe records:
- whether `MANAGE_VIRTUAL_MACHINE` and `USE_CUSTOM_VIRTUAL_MACHINE` are granted (granted via adb, see [DEVICE-RUN.md](DEVICE-RUN.md) §3);
- `ro.boot.hypervisor.{vm.supported, protected_vm.supported, version}`;
- whether `/apex/com.android.virt` and the Linux Terminal app are present;
- whether `VirtualMachineManager` is available and its `getCapabilities()`;
- the public and hidden method lists of `VirtualMachineConfig.Builder`;
- whether `VirtualMachineCustomImageConfig` exists, and its methods.

## Results
None yet; there is no device in the cloud sandbox.

## Expected outcome and next step
- **Pixel 9:** non-protected VM supported, custom-image config available.
- **Tab S9:** AVF absent or not usable by third parties (SPEC §12).

The boot-to-vsock-`Hello` test needs the M8 VM image (kernel + initrd + EROFS). It is deferred to the start of M8, where SPIKE-3 closes. proot remains the default everywhere, so nothing before M8 depends on this.
