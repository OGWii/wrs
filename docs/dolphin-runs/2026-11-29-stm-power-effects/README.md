# STM power request effects in Dolphin

Run date: 2026-11-29 UTC. Emulator: Dolphin 2609a. Each run used
`cargo xtask dolphin-validate --probe stm_api_probe` and a fresh private copy of
the configured Dolphin NAND. No physical Wii was used. The C reference is
`C-sources/libogc/libogc/stm.c` at
`7d4b8b3e7b845516f0cc2a85274879ddd8cbf142`.

The probe builds one selected API per run. It writes an `STM_REQUEST_ISSUED`
marker before the call. The runner does not accept a zero return code or a
passing probe summary as proof of the requested system effect.

| API | DOL SHA-256 | Dolphin evidence | Result |
| --- | --- | --- | --- |
| `reboot_system` | `9766602b489d5a88ef1dcf6ca9f04813b209c6e38904201d73ee2531549ecb96` | Dolphin logged `IOCTL_STM_HOTRESET`; the same probe continued and printed its summary. No System Menu boot followed. | **Unverified.** Request accepted by the emulator IOS, reboot destination not observed. |
| `shutdown_to_standby` | `d09e54584ea76e1e04a3c22e3cd7f1caee60d870710e8d8e1f793965c07835a8` | Probe marker identifies standby; Dolphin logged its STM shutdown handler and exited with status 0 before the probe returned. | **Pass in Dolphin.** Emulator reached its shutdown state. |
| `shutdown_to_idle` | `728b8b9dacd14018d3afb99424e98ad6dadbe667e89ae42c9bd076e05083ad5f` | Probe marker identifies idle; Dolphin logged its STM shutdown handler and exited with status 0 before the probe returned. | **Pass in Dolphin.** Emulator reached its shutdown state. |
| `try_shutdown_to_standby` | `e3acc04cea77358083f510d972933525a9d14f1336719ca6ed7960785fe1f5b0` | Wrapper marker identifies standby; Dolphin logged its STM shutdown handler and exited with status 0. | **Pass in Dolphin.** Emulator reached its shutdown state. |
| `try_shutdown_to_idle` | `3e3813370609841b5d81631339512dfabfca532fe186c6fca0375a8ddc22bc2f` | Wrapper marker identifies idle; Dolphin logged its STM shutdown handler and exited with status 0. | **Pass in Dolphin.** Emulator reached its shutdown state. |

Dolphin uses one IOS log message for the idle and standby requests. The probe
marker records which public Rust API was selected. This confirms each API path
reached the emulator's modeled shutdown state. It does not show a physical Wii
power-state transition. Physical power behavior stays open.

The wrapper runs used `LIBOGC_DOLPHIN_STM_POWER_API=try-standby` and
`try-idle` with the same runner and fresh private NAND copies. Their reports
are `target/dolphin-validation/1795976540-e15c32665bea-11953` and
`target/dolphin-validation/1795976555-e15c32665bea-12080`. The saved probe
logs identify each selected public API. Each run used Dolphin 2609a and
required its shutdown log and a clean exit.

The reboot result stays open. The IOS log confirms the request, but that alone
does not prove a reboot. The runner now reports this as `unverified`; it needs
to observe a later System Menu boot before it can pass.

The diagnostic rerun used `LIBOGC_DOLPHIN_STM_POWER_API=reboot` with the same
Dolphin version and DOL hash. The only executable boot log was the initial
probe boot. The IOS log then recorded `IOCTL_STM_HOTRESET`, and the probe
reported a return value of 0 and completed its summary with 8 passes.
[Dolphin 2609a's STM hot reset handler](https://github.com/dolphin-emu/dolphin/blob/2609a/Source/Core/Core/IOS/STM/STM.cpp#L17-L43)
logs this request and returns without resetting the guest. Reboot effect
verification requires a backend that performs hot reset and a verified
destination boot image.

The Rust methods match the pinned C input words and ioctl numbers:

- `reboot_system`: ioctl `0x2001`, zero input word, 32-byte input and output.
- `shutdown_to_standby`: ioctl `0x2003`, zero input word, 32-byte input and output.
- `shutdown_to_idle`: ioctl `0x2004`, Hollywood-revision input word, 32-byte
  input and output.

These are functional Dolphin results only. They do not establish behavior on a
physical Wii.

## Saved evidence

- `reboot/probe.log`, `standby/probe.log`, and `idle/probe.log` record the
  selected API and probe output.
- The captured pages show the probe state before each request. The standby and
  idle requests stop the probe before it can save a final page.
- Full machine-generated Dolphin reports remain under
  `target/dolphin-validation/1795964803-69ca0f141533-98264`,
  `target/dolphin-validation/1795964824-69ca0f141533-98388`, and
  `target/dolphin-validation/1795964838-69ca0f141533-98484`.
