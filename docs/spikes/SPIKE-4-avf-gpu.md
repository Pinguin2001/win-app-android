# SPIKE-4: virtio-gpu / display for custom AVF VMs

**Status:** OPEN (allowed for M0). Deferred to M8.

## Question
Can a custom (non-protected) AVF VM get virtio-gpu, gfxstream or a cross-domain display?

## Method and status
- The SPIKE-3 probe dumps every `VirtualMachineConfig.Builder` and `VirtualMachineCustomImageConfig` method name, including hidden ones. Look for GPU or display setters (e.g. a `GpuConfig` / `DisplayConfig` builder) in the Pixel 9 JSON.
- An actual GPU boot needs the M8 VM image.

## Fallback (unchanged)
waypipe + Tier S inside the VM.
