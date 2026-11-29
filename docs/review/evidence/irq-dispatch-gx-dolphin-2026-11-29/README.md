# Pending GX interrupt dispatch in Dolphin

Dolphin 2609a ran `cargo xtask dolphin-validate --probe video_probe` with a fresh DOL and a private profile. The video probe reported 434 passes and 6 failures. The pending GX token checks passed for both the public `dispatch_pending()` wrapper and the raw `k_irq_dispatch_pending()` dispatcher.

The probe disabled CPU interrupt delivery, submitted distinct draw-sync tokens, and confirmed that the Pixel Engine token cause became pending while the callback count stayed at zero. It then called the selected dispatcher before restoring interrupts. Each call returned true, invoked the registered callback once with the submitted token, and cleared the PE cause. Restoring normal delivery did not repeat the callback. A fresh token completed after restoration, and the original callback and IRQ source mask were restored.

DOL SHA-256: `6aa94c78c16c24855643df9ad80826d81a33e4108cb74336abc51f5c7e948b56`

The pinned C dispatcher in `../../../../C-sources/libogc/tuxedo/interrupt.c` selects one enabled cause in priority order and calls its registered handler. The GX token handler in `../../../../C-sources/libogc/libogc/gx.c` reads the PE token, calls the callback, then acknowledges the token cause. Rust follows the same route through `ogc_irq::dispatch_pending()` or `ogc_irq_sys::k_irq_dispatch_pending()`, and `ogc_gx::pe_token_interrupt` reads, calls, and acknowledges the token.

The six failures were five GX EFB/frame checks and the VI retrace timeout. They are outside the interrupt assertions. The run therefore verifies the pending-source setup and both dispatch paths even though the full video probe did not pass. Physical Wii interrupt timing and delivery remain unverified.

See `probe.log` for named assertions, `result.json` for probe outcome and DOL hash, `suite.json` for runner version and private profile, and `pages/` for captured probe output.
