# ADR-0006: Strategy A is the supported exec path; Strategy B becomes optional

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
SPEC §6.3 made Strategy B (memfd substitution, ADR-0004) the "guaranteed fallback", and the M1 acceptance required `exec-probe` to pass with **both** strategies on both primary devices.

The first M1 runs on the Galaxy Tab S9 ([run 1](../spikes/evidence/m1/tab-s9-run1.txt), [run 2](../spikes/evidence/m1/tab-s9-run2.txt)) found:
- **Strategy A works:** dynamic linking, `dlopen`, fork+exec, executable mappings of rootfs files; `hello` in 23 ms.
- **Strategy B does not:** proot's loader exits with 182 (`FATAL`) within 12–21 ms and prints nothing. It works on desktop Linux (`ci/exec-sim.sh`, `ci/proot-hello-sim.sh`). The cause on the device is unknown. Candidates: the tracee opening `/proc/<proot>/fd/<n>`, or an SELinux denial on executable memfd mappings.

B exists only for a device or Android release that forbids A. The project owner chose to get A running well on the Tab S9 first and to do the Pixel 9 afterwards, rather than spend M1 on a fallback that no primary device needs yet.

## Decision
1. **Strategy A is the supported path.** The per-device probe still selects A when it passes, otherwise B (unchanged).
2. **Strategy B is optional.** It stays in the code (`patches/proot/0002`), is still probed and reported, and a failing B adds a proot trace (`exec-probe-trace`). It no longer gates any acceptance criterion or the instrumented test.
3. **Reopen B** as soon as any device fails Strategy A (the Pixel 9 run included), or an Android release restricts executable mappings of app data files. Until then, a device where both A and B fail is reported as "exec blocked" with the probe output, instead of being claimed as supported.

## Consequences
- SPEC §6.3 no longer calls B "guaranteed"; the M1 acceptance asks for the device's selected strategy only. `ProotOnDeviceTest` no longer asserts B.
- The SPEC's "never proot unsupported" rule holds only for devices where A or B works, which today means the Tab S9. This risk is accepted until the Pixel 9 run.
- No runtime cost: the probe already ran both strategies, and the selection logic does not change.
