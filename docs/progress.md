# Progress

Status legend: ☐ not started · ◐ in progress · ☑ done (evidence linked) · ⧗ done, pending device check

## M0: Feasibility spikes
| Spike | Status | Report | Decision |
|---|---|---|---|
| SPIKE-1 proot exec at current targetSdk | ☐ | | Uncertain; see fallback chain in SPEC §12 |
| SPIKE-2 seccomp syscall gaps | ☐ | | Catch-all SIGSYS handler is mandatory (SPEC §6.3.1); spike fills the policy table |
| SPIKE-3 AVF custom VM from third-party app | ◐ | | Feasible on Android 16+ via `pm grant` (prior art from product owner, ADR-0001); confirm API surface on device |
| SPIKE-4 AVF virtio-gpu for custom VMs | ☐ | | |
| SPIKE-5 16 KB page size | ☐ | | |
| SPIKE-6 nested KWin resize/scale | ☐ | | |
| SPIKE-7 G1 vs S benchmark | ☐ | | |
| SPIKE-8 zero-copy KWin GL under proot | ☐ | | |
| SPIKE-9 system shortcut capture | ☐ | | |

## M1–M9
See SPEC §11. Add each milestone's acceptance criteria here as checklist items when the milestone starts.

## Needs device check
_(Manual steps for a human to run on hardware, with expected results.)_
