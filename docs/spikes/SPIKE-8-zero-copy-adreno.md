# SPIKE-8: zero-copy KWin GL under proot on Adreno 740

**Status:** OPEN (allowed for M0). Starts with M5. Top performance item.

**Desktop finding relevant to the route choice (SPIKE-6 setup):** nested KWin 6.3 and 6.7 both pick QPainter when the host offers no `linux-dmabuf` plus DRM render node. This confirms that a proot G2 path needs either:
- (a) the `burrow_hwbuffer_v1` KWin patch, or
- (b) a GBM shim.

KWin 6.7's nested backend is the base for the patch, which is another reason to settle O3 on KWin ≥ 6.7 (ADR-0003).

**Plan (M5):**
1. Build Turnip over KGSL and confirm `vkcube` under proot on the Tab S9.
2. Import a host-allocated linear AHB as a dmabuf (`VK_EXT_external_memory_dma_buf`).
3. Prototype (a) and (b), and keep the smaller one.
4. Then the UBWC layout.
