# SPIKE-8: KWin GL under proot (Stages A and A.2 done on desktop), zero copy on Adreno 740 (Stage B)

**Status:**
- **Stage A and A.2 (overlay layers): GO on desktop.** The device run is pending (Tab S9 with Zink/Turnip at M5; Pixel 9 with llvmpipe at M3).
- **Stage B: OPEN, M5.**
  - Step 1 (Turnip over KGSL, KWin on Zink): **done** on the Tab S9 (run 12, ADR-0014).
  - Step 2 (a host AHB imported and rendered into by the guest): desktop round trip **works** with llvmpipe; device run 13 pending. Details below.
- Decision: [ADR-0005](../adr/0005-kwin-6.8-gl-without-render-node.md).

## Why this became urgent
KWin 6.8 removed QPainter compositing. Its nested Wayland backend only offers OpenGL, and only with a linux-dmabuf host and a DRM render node or `/dev/udmabuf`. Unpatched 6.8 therefore cannot run inside an app at all ([bake-off](BAKEOFF-base-image.md)). Route (a) from the M0 plan, the KWin patch, is now needed for every tier, not just G2.

## Stage A: surfaceless GL + damage-only readback (`patches/kwin/0001`), Stage A.2: shm overlay layers (`0002`)
- About 320 lines (0001) plus 110 lines (0002) on KWin 6.8.4. Enabled with `BURROW_KWIN_SURFACELESS=1`; overlays can be turned off with `BURROW_KWIN_SHM_OVERLAYS=0`. Details are in ADR-0005.
- Build and test: `ci/build-kwin.sh` (Arch x86_64, the same package set as the bake-off). The host is headless sway with the pixman renderer, so it offers no linux-dmabuf, like Burrow's compositor.

**Results (x86_64, evidence in [`evidence/bakeoff/`](evidence/bakeoff/), table in `summary.md`).** The KWin 6.8 columns include patch 0002 (overlay layers, on by default):

| | Debian KWin 6.7, QPainter (old Tier S) | KWin 6.8 patched, GL on llvmpipe | KWin 6.8 patched, GL on Zink → lavapipe |
|---|---|---|---|
| Starts and composites | yes | **yes** (device logged: `llvmpipe`) | **yes** (device logged: `zink Vulkan 1.4`) |
| Fractional scale 1.5 / 1.75, rotation, freeform | ok | **ok** | **ok** |
| Plasma start, native: CPU (median of 5) | 2.23 s | **2.11 s** | **2.02 s** |
| Plasma start, proot: CPU (median of 5) | 4.22 s | **4.16 s** | 4.11 s (2 of 5 runs hit the proot busy loop, finding 3) |
| Steady scrolling Konsole: KWin CPU (median of 3, % of a core) | 3.2 % | **1.4 %** | **1.2 %** |
| &nbsp;&nbsp;host CPU (sway, pixman) | 0.5 % | 1.7 % | 1.6 % |
| &nbsp;&nbsp;overlays off (`BURROW_KWIN_SHM_OVERLAYS=0`): KWin | — | 15.9 % (32 % before the repaint fix) | 19.9 % |
| &nbsp;&nbsp;overlays off: host | — | 0.4 % | 0.3 % |
| Same at scale 1.5: KWin | 4.8 % | **1.4 %** | — |
| &nbsp;&nbsp;host | 0.3 % | 3.0 % | — |

- CPU is the reliable metric here. Wall time to "quiet" is bimodal (1.4 s or about 4 s, depending on when Plasma's background work settles); see the raw lines.
- **Startup costs the same in all three.**
- **Steady compositing without overlays** costs about 5–6× QPainter's CPU on a CPU renderer. Per frame, the damaged area is uploaded, shaded and read back, where QPainter made one blit.
- **With overlay layers (Stage A.2, `patches/kwin/0002`)**, the scrolling window's own shm buffer goes to a host subsurface with the client's damage. KWin drops to about 1.3 %, below QPainter (3.2 %, 4.8 % at scale 1.5).
  - The host's share grows (0.4 → 1.7 %, 3.0 % at scale 1.5) because sway's pixman renderer now composites and, at 1.5, scales that window. On Android this is the hardware composer's job (one child `ASurfaceControl` per subsurface, SPEC §6.6), so the host CPU cost is the damage copy only.
  - Verified visually: the Konsole on its layer ([`steady-overlay-konsole-gl-zink.png`](evidence/bakeoff/steady-overlay-konsole-gl-zink.png)), the switch back to composited when scrolling stops, and scale 1.5, where the layer carries the client's native 1200×786 buffer 1:1 in device pixels.
  - Visible tradeoff: square window corners while on a layer (ADR-0005).
  - On the Tab S9, Zink runs on Turnip: the remaining non-overlay shading is on the GPU, and the readback remains on the CPU until Stage B.
- `ci/build-kwin.sh test` gates this: it fails unless overlays at least halve KWin's steady CPU on llvmpipe.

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

## Stage B step 2: a host buffer rendered into by the guest (M5)
- **Host** (`burrow-bench ahb-share`):
  - allocates an `AHardwareBuffer`: RGBA8, usage GPU colour output + sampled + composer overlay + rare CPU read/write. The CPU flags also keep Qualcomm's gralloc from choosing UBWC.
  - writes a per-pixel pattern into it.
  - gets the dmabuf fd: the NDK has no public `AHardwareBuffer_getNativeHandle`, so the host calls `AHardwareBuffer_sendHandleToUnixSocket` on a socketpair and takes the fds from its `SCM_RIGHTS` message. The flattened `GraphicBuffer` header and gralloc ints are logged for the layout.
  - offers the buffer to the guest over a Unix socket in the app's run directory (`burrow-proto::hwbuffer`: size, stride, `AB24`, linear modifier, pattern seed).
- **Guest** (`burrow-gpu-probe`, Rust, EGL/GLES via `dlopen`):
  - EGL surfaceless.
  - `eglCreateImageKHR(EGL_LINUX_DMA_BUF_EXT)` → texture → FBO.
  - reads 16 pattern pixels through the GPU, clears to a known colour and finishes.
- **Host check:** the host reads the colour back with the CPU.
- **Desktop** (Debian testing container, Burrow's Mesa, a file standing in for the dmabuf):
  - **llvmpipe: works.** Import 73 µs, 16 of 16 pattern pixels, the clear reaches the host's buffer, 65 ms round trip at 640×400.
  - Zink on lavapipe offers no `EGL_EXT_image_dma_buf_import`: lavapipe lacks the external-memory extensions Zink needs. So only the device can show Turnip's answer.
- **Device:** Home → *GPU buffer test* runs it with Zink (Turnip over KGSL), then llvmpipe, at 2800×1752. Results go to `m5-gpu-share.jsonl`.
- If Zink imports and renders, Stage B step 3 (`burrow_hwbuffer_v1` + KWin) follows. If not, the log says which step failed (no dma_buf import, import failed, not renderable, wrong pattern = layout), and that decides the fallback (Vulkan-level import, a GBM shim, or KGSL-specific import).

## Stage B plan (M5)
1. Build Turnip over KGSL. Confirm `vkcube` under proot on the Tab S9, then the Stage A patch with `GALLIUM_DRIVER=zink`. Record frame CPU against llvmpipe.
2. Import a host-allocated linear AHB as a dmabuf (`VK_EXT_external_memory_dma_buf`), then as an EGLImage in Zink.
3. Add `burrow_hwbuffer_v1`. The readback swapchain's texture becomes an EGLImage on the host's AHB, the readback disappears, and the host calls `ASurfaceTransaction_setBuffer`.
4. UBWC layout if the bandwidth numbers justify it.
