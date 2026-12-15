# ADR-0003: The base image needs KWin ≥ 6.7 for fractional scaling

- **Status:** Accepted by the product owner (O3), 2026-12-15, at the start of M1.
- **Date:** 2026-12-15

## Context
SPIKE-6 ([report](../spikes/SPIKE-6-nested-kwin.md)) tested nested KWin under a host compositor that advertises a fractional scale.
- **KWin 6.3.6 (Debian 13 trixie)** follows size and rotation, but ignores the host's fractional scale. If the scale is forced from inside with `kscreen-doctor`, a later resize loses it, and KWin can abort ("Buffer size … is not divisible by scale"). Only integer scales are reliable.
- **KWin 6.7.4 (Debian sid)** handles 1.5, 1.75 and 2.25 natively through `wp_fractional_scale_v1` + `wp_viewporter`, across rotation and freeform resize.

Both primary devices want fractional scales:
- Tab S9, 2560×1600 at ~274 ppi: ~1.5–1.75;
- Pixel 9: ~2.6–2.75;
- DeX on an external monitor: often 1.25.

With integer scaling, the choice is between text far too small and too large, or host-side resampling. Resampling blurs and costs a GPU pass, which the thinness rule (§5 rule 5) forbids.

## Options
1. **Track Debian testing** ("forky", currently KWin 6.7) as the base. Snapshot it via `snapshot.debian.org` for reproducible builds.
   - Pro: no KWin packaging work; current Mesa and Qt.
   - Con: testing breaks now and then. Burrow must pin snapshots and test before moving the pin.
2. **trixie + a Burrow backport of KWin 6.7** and its KDE Frameworks/Plasma dependencies in Burrow's apt repo.
   - Pro: a stable base.
   - Con: in practice this means backporting most of Plasma 6.7, Frameworks and probably Qt. That is large and ongoing work.
3. **trixie with integer scaling only**, with fractional scale arriving in a later image.
   - Pro: least work.
   - Con: a visibly worse UX on both primary devices.

## Decision
**Option 1.** Build the base on a pinned Debian testing snapshot. The snapshot only moves after the devhost test and an on-device smoke test pass. The "edge" channel from §6.5 becomes the default; the stable channel is dropped until Debian 14 ships.

## Consequences
- SPEC §6.5, §8, §10.2 and O3 are updated (M1).
- Debian testing moves to KWin 6.8, which needs Burrow's KWin patch (ADR-0005). From M3, Burrow's apt repo ships the patched `kwin-wayland` for the pinned snapshot.
- `rootfs/build.sh` takes a snapshot timestamp. CI records it in `manifest.json`.
- SPIKE-5's alignment scan must be re-run on the testing closure in M1. It is cheap and scripted.
- The host compositor keeps an integer-scale code path for KWin < 6.7, which costs little and helps when testing images older than 6.7.
