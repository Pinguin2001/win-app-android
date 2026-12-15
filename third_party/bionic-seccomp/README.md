# bionic seccomp inputs (vendored)

These are copies of Android's app seccomp policy inputs from AOSP `platform/bionic/libc` (Apache-2.0), one directory per API level:

| Dir | Branch |
|---|---|
| `35/` | `android15-release` |
| `36/` | `android16-release` |
| `main/` | `main` (as fetched 2026-12-15) |

Android's app filter allows `SYSCALLS.TXT − SECCOMP_BLOCKLIST_{APP,COMMON} + SECCOMP_ALLOWLIST_{APP,COMMON}` (see bionic `tools/genseccomp.py`). Every other syscall gets `SECCOMP_RET_TRAP` (SIGSYS).

`syscalls-<arch>.tsv` maps kernel syscall numbers to names. It comes from Linux 6.8 uapi headers, plus the unified numbers 462–469 (and x86_64 `uretprobe` 335) added by hand for kernels up to 6.17.

Refresh with `ci/fetch-bionic-seccomp.sh`. Consumed by `ci/gen-sigsys-policy.py`.
