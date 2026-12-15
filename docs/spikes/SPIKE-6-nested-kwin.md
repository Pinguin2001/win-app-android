# SPIKE-6: nested KWin follows host resize, rotation and fractional scale

**Status:** GO **with KWin ≥ 6.7**. KWin 6.3 (Debian trixie) works only with integer scales. This affects open question O3; see [ADR-0003](../adr/0003-base-image-kwin-6.7.md) (proposed).

## Question
Does nested `kwin_wayland` follow the host's `xdg_toplevel` configure sizes (rotation, freeform resize) and honor a fractional host scale?

## Method
Desktop Linux, Docker:
1. A headless **sway** acts as the host compositor (`WLR_BACKENDS=headless`, pixman). It stands in for Burrow's compositor: same protocols, fullscreen toplevel, `wp_fractional_scale_v1`.
2. Nested `kwin_wayland` (`KWIN_COMPOSE=Q`, Tier S) runs as its client.
3. `swaymsg` resizes, rotates, switches to freeform and changes the scale. `wayland-info` (as a KWin client) and `kscreen-doctor` read KWin's output.

Scripts are in [`tests/spike6/`](../../tests/spike6/) for both trixie (KWin 6.3.6) and sid (KWin 6.7.4).

## Results
**KWin 6.3.6 (trixie)**
- **Size:** follows exactly. Tested 1920×1080, rotated 1080×1920, 2560×1600, freeform 1200×800 and 900×1000 ([screenshot](evidence/spike6/nested-kwin-freeform.png)).
- **Fractional host scale is not propagated.** KWin renders at the logical size, which the host would upscale and blur.
- Setting KWin's scale from the agent (`kscreen-doctor output.WL-0.scale.1.75`) works at first, but:
  - the next host resize loses it;
  - at fractional scales, KWin later **aborts**: `Buffer size (2450x1575) is not divisible by scale (2)`.
- **Integer** host scale 2 works perfectly, odd sizes included.

**KWin 6.7.4 (sid)** ([evidence](evidence/spike6/kwin-6.7-fractional.txt))
- S = 1.5, 1.75 and 2.25 all work **without `kscreen-doctor`**. KWin's nested backend uses `wp_fractional_scale_v1` + `wp_viewporter`.
- Logical size = physical / S, with ±1 px rounding, e.g. 2559 px instead of 2560.
- Rotation, freeform and odd logical sizes (801×533) all pass; KWin stays alive.

## Consequences for the spec
- §6.6 Scale: the host advertises `wp_fractional_scale_v1` and sends **logical** configure sizes, physical = logical × S.
  - KWin's buffer can be up to 1 px smaller than the surface. The host presents it 1:1, without resampling, and leaves the ≤ 1 px remainder transparent.
- On KWin < 6.7, round the scale to the nearest integer (≥ 1).
- §6.5 / O3: Debian trixie's KWin 6.3 means "integer scale only". Getting KWin ≥ 6.7 needs Debian testing, or a Burrow backport of KWin 6.7 to trixie.

## Decision
GO with KWin ≥ 6.7. The image base (testing vs trixie + backport) is the product owner's call (O3, ADR-0003).
