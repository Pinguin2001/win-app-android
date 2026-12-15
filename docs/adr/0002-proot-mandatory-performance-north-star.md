# ADR-0002: proot is mandatory; performance and a thin layer are the north star; DeX-grade UX

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
The product owner will use Burrow on a **Samsung Galaxy Tab S9** (Snapdragon 8 Gen 2, Adreno 740), which is assumed to have no third-party AVF support, and on a **Pixel 9** (Tensor G4, Mali-G715). The stated goal is absolute performance through the thinnest possible layer, with a UX like Samsung's former "Linux on DeX": the whole desktop in one window.

## Decision
1. proot is a **mandatory, first-class** backend. The exec path is layered (Strategy A: direct mmap; Strategy B: memfd substitution), and "proot unsupported" is not an acceptable outcome.
2. Primary devices are the Tab S9 (proot + Turnip zero-copy GPU, DeX) and the Pixel 9 (AVF, with proot fully supported). Acceptance criteria are checked on both.
3. Thinness rule: every layer and copy needs a measured reason. Performance work is benchmark-gated (`burrow-bench`, SPEC §7).
4. Translation overhead is reduced in layers: fewer syscalls (pre-built caches), a faster proot (T0: canonicalization cache), and a seccomp-user-notification fast path (T1, spike-gated).
5. UX model: the whole Plasma desktop in one window (DeX, desktop windowing, external monitor). Per-app Android windows stay future work.
6. Milestones are reordered: zero-copy Adreno GPU (M5) and the proot fast path (M7) come before AVF (M8) and Mali GPU work (M9).

## Consequences
- More proot engineering: a patched proot with a SIGSYS handler, memfd exec, a canonicalization cache and a T1 translator.
- Strategy B can cost extra RAM; this is reported in the perf HUD and capability report.
- AVF remains valuable on the Pixel 9 but no longer blocks anything.
