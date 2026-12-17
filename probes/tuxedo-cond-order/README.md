# Native Tuxedo condition order probe

This emulator-only DOL puts a real one-tick timeout and an independent later
signal on the same native condition wait. Verify that the timeout returns
false, the mutex is reacquired, and the later signal does not rescue the
wait. A separate three-thread case verifies that releasing a contended
mutex lowers the owner's inherited priority without dispatching a ready
notifier before handoff and queue enrollment. Zero, ordinary timeout,
ordinary IRQ signal, and untimed wait are controls.

Build from this SDK checkout with the pinned nightly Rust toolchain and the
PowerPC powerpc-nintendo-none.json target. Link with
targets/powerpc-nintendo-none.ld and convert the linked ELF with
cargo xtask elf-to-dol. Use the gamecube Rust cfg for the GameCube
variant. Use a private NoGUI profile and a bounded host runner. Read the
single NATIVE_COND_ORDER OSReport summary and the boot console mode.
This probe does not include Wii reporting or recovery support. Do not send
its DOL to a physical console.
