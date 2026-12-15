# Progress

Status legend: ☐ not started · ◐ in progress · ☑ done (evidence linked) · ⧗ done, pending device check

## M0: Feasibility spikes
| Spike | Status | Report | Decision |
|---|---|---|---|
| SPIKE-1 proot exec strategy (A direct / B memfd) per primary device | ☐ | | proot is mandatory (ADR-0002); no NO-GO outcome |
| SPIKE-2 seccomp syscall gaps | ☐ | | Catch-all SIGSYS handler is mandatory (SPEC §6.3.1); spike fills the policy table |
| SPIKE-3 AVF custom VM from third-party app | ◐ | | Feasible on Android 16+ via `pm grant` (prior art from product owner, ADR-0001); confirm API surface on device |
| SPIKE-4 AVF virtio-gpu for custom VMs | ☐ | | |
| SPIKE-5 16 KB page size | ☐ | | |
| SPIKE-6 nested KWin resize/scale | ☐ | | |
| SPIKE-7 G1 vs S benchmark | ☐ | | |
| SPIKE-8 zero-copy KWin GL under proot (Tab S9, Adreno 740) | ☐ | | Top performance item |
| SPIKE-9 system shortcut capture (stock Android 16+) | ☐ | | |
| SPIKE-10 T1 seccomp user-notification translator | ☐ | | |
| SPIKE-11 Samsung DeX / One UI specifics (Tab S9) | ☐ | | |
| SPIKE-12 Venus AHB presentation on Mali (Pixel 9, proot) | ☐ | | |

## Primary devices
- P1: Samsung Galaxy Tab S9 series (Snapdragon 8 Gen 2, Adreno 740): proot, tablet mode and DeX
- P2: Google Pixel 9 series (Tensor G4, Mali-G715): AVF and proot

## M1–M11
See SPEC §11. Add each milestone's acceptance criteria here as checklist items when the milestone starts.

## Needs device check
_(Manual steps for a human to run on hardware, with expected results.)_
