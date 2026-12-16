# ADR-0008: Damage copies stay on the compositor thread (no presenter thread yet)

- Status: accepted (2026-12-16)
- Amends: SPEC §6.6 Threading

## Context
SPEC §6.6 planned two host threads: a compositor event-loop thread (Wayland, protocol
state, input) and a presenter thread (AHB copies and transactions). The M2 presenter
started with both on one thread, and CLAUDE.md rule 6 forbids a thread hop without a
measured reason. Runs 7 and 8 on the Galaxy Tab S9 (2800×1752, 120 Hz, scale 1.708)
measured the compositor thread per frame, with the AHB write split into release-fence
wait, lock, copy and unlock ([run 7](../spikes/evidence/m2/tab-s9-run7.txt),
[run 8](../spikes/evidence/m2/tab-s9-run8.txt),
[copy bench](../spikes/evidence/m2/tab-s9-run8-ahb.jsonl)):

| Tab S9, per frame (p50 / p95) | work (vsync → apply) | fence | lock | copy | unlock | fps |
|---|---|---|---|---|---|---|
| weston-simple-shm, run 8 | 1.7 / 2.0 ms | 9 / 13 µs | 147 / 220 µs | 930 / 1014 µs | 104 / 171 µs | 120 |
| foot typing, run 8 | 1.3 / 1.9 ms | 16 / 32 µs | 346 / 488 µs | 16 / 36 µs | 216 / 362 µs | as typed |
| foot full-screen scroll, run 8 | 4.2 / 6.4 ms | 27 / 51 µs | 354 / 487 µs | 2.2 / 4.1 ms | 281 / 476 µs | as scrolled |
| weston-simple-shm, run 7 (byte-wise swap) | 6.8 / 8.5 ms | (in copy) | (in copy) | 6.0 / 7.5 ms | (in copy) | 54–64 |

The release fence never blocks (≤ 51 µs). Lock and unlock cost µs in the isolated bench
and 0.1–0.5 ms in the app, where ADPF lets the CPU clock down because the work is far
below the 8.3 ms target. The word-wise (NEON) BGRA↔RGBA swap and the fence wait moved
out of the lock took weston-simple-shm from 54–64 fps with 4 vsyncs of latency to
120 fps with 2. Two copy threads were slower than one at every size in the bench.

## Decision
Keep the damage copies and transactions on the compositor thread. Revisit only with a
measurement that shows the thread missing its budget: work p95 above half the vsync
period during steady updates, or input dispatch delayed by copies. The frame stats in
logcat (`Burrow/compositor`) stay on so every device run reports these numbers.

## Consequences
- One thread fewer, no cross-thread handoff of shm content or buffer state.
- A full-screen damage at 120 Hz uses up to ~6 ms of the 8.3 ms budget on the Tab S9
  (scroll p95); with KWin (M3) full-screen damage is rarer (ABGR without swizzle,
  damage tracking, overlays for fast windows), and Stage B removes the copy.
- Typing latency in foot is 3 vsyncs instead of 2 because the panel drops its refresh
  rate when idle (SurfaceFlinger idle timer); that is a platform power policy, not
  thread load, and is looked at with KWin in M3.
