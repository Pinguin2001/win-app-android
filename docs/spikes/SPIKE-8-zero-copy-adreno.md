# SPIKE-8: KWin GL under proot (Stage A done on desktop), zero copy on Adreno 740 (Stage B)

**Status:**
- **Stage A: GO on desktop.** The device run is pending (Tab S9 with Zink/Turnip at M5; Pixel 9 with llvmpipe at M3).
- **Stage B: OPEN, M5.**
- Decision: [ADR-0005](../adr/0005-kwin-6.8-gl-without-render-node.md).

## Why this became urgent
KWin 6.8 removed QPainter compositing. Its nested Wayland backend only offers OpenGL, and only with a linux-dmabuf host and a DRM render node or `/dev/udmabuf`. Unpatched 6.8 therefore cannot run inside an app at all ([bake-off](BAKEOFF-base-image.md)). Route (a) from the M0 plan, the KWin patch, is now needed for every tier, not just G2.

## Stage A: surfaceless GL + damage-only readback (`patches/kwin/0001`)
- About 320 lines on KWin 6.8.4. Enabled with `BURROW_KWIN_SURFACELESS=1`. Details are in ADR-0005.
- Build and test: `ci/build-kwin.sh` (Arch x86_64, the same package set as the bake-off). The host is headless sway with the pixman renderer, so it offers no linux-dmabuf, like Burrow's compositor.

**Results (x86_64, evidence in [`evidence/bakeoff/`](evidence/bakeoff/), table in `summary.md`):**

| | Debian KWin 6.7, QPainter (old Tier S) | KWin 6.8 patched, GL on llvmpipe | KWin 6.8 patched, GL on Zink → lavapipe |
|---|---|---|---|
| Starts and composites | yes | **yes** (device logged: `llvmpipe`) | **yes** (device logged: `zink Vulkan 1.4`) |
| Fractional scale 1.5 / 1.75, rotation, freeform | ok | **ok** | **ok** |
| Plasma start, native: CPU (median of 5) | 2.23 s | **2.01 s** | 2.25 s |
| Plasma start, proot: CPU (median) | 4.22 s | 4.32 s (2 of 5 runs hit the proot busy loop, finding 3) | 4.37 s |
| Steady scrolling Konsole: KWin CPU (median of 3) | **3 %** of a core | 18 % (32 % before the repaint fix) | 20 % |

- CPU is the reliable metric here. Wall time to "quiet" is bimodal (1.4 s or about 4 s, depending on when Plasma's background work settles); see the raw lines.
- Startup costs the same in all three. Steady compositing on a CPU renderer costs about 6× QPainter's CPU. Per frame, the damaged area is uploaded, shaded and read back, where QPainter made one blit.
  - On the Tab S9, Zink runs on Turnip: the shading is on the GPU, and the readback remains on the CPU until Stage B.
  - On the Pixel 9 under proot (llvmpipe until M9), this is the cost to beat. Next lever: overlay layers (client shm buffers on host subsurfaces, composited by the hardware composer).

Screenshots:
- Konsole with Breeze decorations and shadows, composited by Zink and read back ([`konsole-kwin68-gl-zink.png`](evidence/bakeoff/konsole-kwin68-gl-zink.png));
- the full Plasma 6.8.4 desktop on llvmpipe ([`shot-arch-native-plasma-gl-llvmpipe.png`](evidence/bakeoff/shot-arch-native-plasma-gl-llvmpipe.png)).

**Findings while testing:**
1. **Stale QLockFiles hang plasmashell after a kill.** KUserFeedback's `~/.local/state/UserFeedback.org.kde.plasmashell.lock` survives a SIGKILL. When the next session reuses the recorded PID, QLockFile waits forever and plasmashell never maps a surface.
   - Android killing the app produces exactly this.
   - **Burrow's session-start MUST delete stale lock files** (M3, app-kill recovery). The harness does this now.
2. **Zink skips CPU Vulkan devices** unless `LIBGL_ALWAYS_SOFTWARE=1` is set. This only matters for the desktop test with lavapipe. On the Tab S9, `GALLIUM_DRIVER=zink` picks Turnip.
3. **Intermittent busy loop under proot with Plasma 6.8 (Arch).**
   - Some proot runs never go quiet: `proot`, `plasmashell` and `kded6` stay busy while `kwin_wayland` is idle. So this is not the compositor.
   - It was not seen with Debian's Plasma 6.7 under proot, nor natively.
   - The cause is not yet known. To investigate with the M1 proot work (`BURROW_SIGSYS_LOG` and a syscall trace of the looping tracee).
   - The harness now kills every process a run started, so one stuck run cannot skew the next.

## Stage B plan (M5)
1. Build Turnip over KGSL. Confirm `vkcube` under proot on the Tab S9, then the Stage A patch with `GALLIUM_DRIVER=zink`. Record frame CPU against llvmpipe.
2. Import a host-allocated linear AHB as a dmabuf (`VK_EXT_external_memory_dma_buf`), then as an EGLImage in Zink.
3. Add `burrow_hwbuffer_v1`. The readback swapchain's texture becomes an EGLImage on the host's AHB, the readback disappears, and the host calls `ASurfaceTransaction_setBuffer`.
4. UBWC layout if the bandwidth numbers justify it.
