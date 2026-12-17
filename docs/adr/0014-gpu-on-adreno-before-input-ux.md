# ADR-0014: GPU on Adreno (M5) before input and DeX UX (M4); G1 first, with Burrow's Mesa

- Status: accepted (owner's decisions, 2026-12-17)
- Amends: SPEC §11 (milestone order), §6.5 (Mesa), §6.7 (Tab S9 path), Appendix D

## Context
- M3 runs on the Tab S9 and the Pixel 9 in Tier S: KWin composites with GL on llvmpipe, and apps render on the CPU. The owner asked for "proper GPU acceleration on the Tab S9+" next.
- SPEC §11 puts M4 (input and DeX UX) before M5 (zero-copy GPU on Adreno), and CLAUDE.md keeps milestones in order unless decided otherwise. M3 still has open items: app-kill recovery and device acceptance (Konsole, Dolphin, System Settings, an Xwayland app, the overlay CPU numbers).
- The Tab S9 path in §6.7 has two steps:
  - **G1:** Turnip over KGSL, with Zink for GL. Frames still reach the host as shm.
  - **G2:** zero-copy AHBs, the KWin patch's Stage B.
- Debian's Mesa 26.2.8 (the snapshot's) builds Turnip for the `msm` kernel driver only (`freedreno-kmds` defaults to `['msm']`). Android exposes Adreno through KGSL (`/dev/kgsl-3d0`, which apps may open), so Debian's Turnip finds no GPU under proot.

## Decision
1. **Order:** M5 starts now, before M4 (owner: "GPU now, M4 after"). M3's remaining items continue alongside and are not dropped.
2. **Staging:** G1 first, then G2 (owner: "G1 first, then G2"). G1 gives a working accelerated session and a baseline before the zero-copy work.
3. **Burrow's Mesa:**
   - Debian's own `mesa` 26.2.8-2 source with one rules change, `-Dfreedreno-kmds=msm,kgsl`, built as `26.2.8-2+burrow1` by `rootfs/debian/build-mesa-deb.sh`. It is cached in CI like KWin.
   - It replaces the six Mesa packages the image installs (`mesa-libgallium`, `libgl1-mesa-dri`, `libegl-mesa0`, `libglx-mesa0`, `libgbm1`, `mesa-vulkan-drivers`).
   - It adds the marker `/usr/share/burrow/mesa-kgsl`.
   - arm64 full image only: the amd64 test images keep Debian's Mesa.
   - The build fails unless Turnip contains the KGSL backend.
   - Keeping Debian's whole configuration (not a trimmed driver list) keeps the packaging unchanged. A smaller build can come later if build time matters.
4. **Tier selection:**
   - The app asks for G1 (`BURROW_GPU_TIER=G1`) when the probe sees a Qualcomm GPU, `/dev/kgsl-3d0` opens, and the backend is proot.
   - Home → Graphics (Automatic, GPU, Software) overrides this; Software is the escape hatch if G1 misbehaves.
   - `session-start` uses G1 only if the marker exists, KGSL opens and `eglinfo` shows Zink running on Turnip. The check is cached per driver build (by the driver files' mtime and size). Otherwise it falls back to S and logs the reason (`burrow-session: graphics …`).
5. **G1 environment:**
   - `GALLIUM_DRIVER=zink`: KWin's surfaceless GL (ADR-0005), and GL apps through Zink.
   - `MESA_VK_WSI_DEBUG=sw`: Vulkan swapchains, including Zink's for GL windows, present through wl_shm, because the host offers no linux-dmabuf before G2.
   - Plasma's QtQuick stays on its software backend until SPIKE-7 measures whether GL-on-Zink with shm readback is faster for the shell.
6. The image gains `mesa-utils`, `vulkan-tools` and `glmark2-es2-wayland` for the check and for M5's acceptance (`glmark2-es2-wayland`, `vkcube`).

## Consequences
- M4 work (IME, clipboard, gestures, DeX shortcuts) waits.
- The first G1 device run tests several unknowns at once:
  - Turnip on the Tab S9's KGSL under proot (ioctls pass through unchanged);
  - Zink on Turnip for KWin;
  - the CPU readback cost.
- The fallback and the Software chip keep the desktop usable if any of these fail.
- Building Mesa adds about an hour to an uncached arm64 image build.
- Mesa is not yet in an apt repository of Burrow's. `apt upgrade` inside the guest keeps it, because the snapshot never offers a newer Debian Mesa.
- G2 (zero-copy) follows as SPEC §6.7 and SPIKE-8 Stage B describe.
