# SPIKE-5: 16 KB page size

**Status:** GO on ELF alignment (desktop scan). The 16 KB-kernel runtime check on the Pixel 9 is pending ([DEVICE-RUN.md](DEVICE-RUN.md) §5).

## Question
Do Debian arm64 binaries, and Burrow's own, load on 16 KB-page kernels under proot?

## Method
- [`ci/check-guest-elf-align.py`](../../ci/check-guest-elf-align.py) scans `.deb` files (or a root directory) for ELF64 `PT_LOAD` segments with `p_align < 0x4000`.
- It was run on the full arm64 dependency closure of [`rootfs/packages.txt`](../../rootfs/packages.txt): **991 packages, 575 MB** from Debian trixie.
- [`ci/check-elf-align.sh`](../../ci/check-elf-align.sh) does the same for the APK's `lib/` directory.

## Results
- **Guest:** 3054 ELF files, all `p_align = 0x10000` (64 KB); **0 offenders** ([evidence](evidence/spike5-elf-align.txt)).
- **APK:** 4 ELF files, all `0x4000`, 0 offenders: `libproot.so`, `libproot-loader.so`, `libunotif-bench.so`, androidx.
- proot's loader is linked with `-z max-page-size=16384`.

## Remaining device check
On the Pixel 9, boot with 16 KB pages (developer option) and run **Run all** in the spike APK. `unotif-bench probe` reports `kernel_page_size`.

Risk: proot or the loader may assume 4 KB internally, e.g. in stack or `brk` placement. If so, the fix goes into the loader patch set.

## Decision
GO. CI keeps both scanners: the image build fails on any `p_align < 0x4000`, the APK build on any `< 0x4000`.
