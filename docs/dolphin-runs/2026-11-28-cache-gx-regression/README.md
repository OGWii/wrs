# Locked cache and GX regression checks

Dolphin 2609a ran the current bus and GX probes. The [compact result](result.json)
records the run identity and each DOL hash. The logs retain all named checks.

- The bus probe passed 79 checks. It waited for DMA to complete and compared
  all 15 lines with distinct source data. A second burst checked the flush
  separately. The queue was already empty before the flush, so pending
  queue depth remains open. The probe verified an empty queue after the
  flush and restored the saved state. [Bus log](bus_probe.log)
- The GX probe passed 119 checks. The failure review for revision
  `e16ea9f9` records CP control `0x12`, failed PE completion, and absent
  overflow. This run recorded CP control `0x13`, one breakpoint callback,
  successful PE completion after release, and one overflow in each pressure
  case. [GX review](../../review/libgx.md) · [GX log](gx_api_probe.log)

The physical Wii profile uses `--probe-features locked-cache-dma-probe --dev`
with the shared development wrapper. Physical execution requires the
recovery procedure in the workspace guide. There is no physical run for this
profile.
