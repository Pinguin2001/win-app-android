# ADR-0009: Debug builds install dev images from a file (SHA-256, no signature)

- Status: accepted (2026-12-16)
- Amends: SPEC §6.14 (image signature rule), §6.5; decides O4 (§13)

## Context
SPEC §6.14 requires images to be minisign-verified before extraction. During M3 the full
Plasma image changes with every guest-side commit (burrow-agent, `session-start`, defaults).
It is built on GitHub Actions arm64 runners (`rootfs.yml`), and only the owner holds the
signing key. Signing and publishing every dev build to the `images` release would either put
the key into routine CI runs or block device testing on the owner. The owner chose the
"debug sideload" route when M3 started.

## Decision
- **Debug builds only** offer Home → *Install image from file*. The person picks either the
  zip GitHub gives for the `rootfs-full-arm64` artifact or a bare `rootfs-*.tar.zst`.
- A zip must carry `SHA256SUMS` (written by `rootfs.yml`) or `manifest.json` naming the
  tarball's SHA-256. A mismatch rejects the image, and the copy is deleted.
- A bare tarball is installed with its SHA-256 logged, for comparison with the CI log.
- The version is `dev-<sha256 prefix>`. Installation uses the same extractor as signed images
  (path traversal rejection, links, modes).
- Branch pushes that touch the image or the guest side build an unsigned full arm64 image as a
  7-day artifact. Tags and manual publishing runs still sign the image and publish it.
- Release builds never offer this path. `BurrowRuntime.installImageFile` refuses it there
  (`BuildConfig.DEBUG` of the runtime library is false in release).
- O4: the full image's default apps stay Konsole, Dolphin, Kate and System Settings. There is
  no browser (it would add ~250 MB).

## Consequences
- A debug build trusts any image the person picks: a hash only proves integrity against the
  zip it came in. That is acceptable for a developer build on the owner's devices. Release
  users still get signed images only.
- Dev images need no secret in CI, so forks and branches can produce them.
