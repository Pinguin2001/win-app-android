# SPIKE-7: G1 (GPU render + shm readback) vs Tier S

**Status:** OPEN (allowed for M0). Deferred to M5 (Tab S9) and M9 (Pixel 9).

This needs a Plasma session (M3) and Burrow's Mesa build (Turnip KGSL + Zink, M5) on the device. Nothing in M1–M4 depends on it, because Tier S is the baseline everywhere.

**Plan:** the §6.7 30-second tier microbenchmark (Konsole scroll, Dolphin resize, KWin overview) with `burrow-bench`, in S and G1, on both devices.
