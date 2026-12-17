# SDK source parity, 2026-12-16

Reviewed behavior against the local C libogc source. These are scoped SDK
fixes, not changes to the HBC, Nintendont, or YAWM applications.

- **GX spotlight angle.** C `GX_InitLightSpot` computes the degree-to-radian
  conversion with a double-precision Pi, then rounds to a float. Rust now
  rounds at the same point. The GX host suite passed nine tests. At 88
  degrees, an extracted C reference and the Rust conversion replay matched
  the tested flat-spot coefficient bit for bit. This is not a physical
  graphics result.
- **ISO9660 directory change.** C `_ISO9660_chdir_r` returns `ENOENT`
  when its directory cannot be read. Rust could report success without
  reading the root. A standalone Dolphin fixture first reproduced success
  on a failed read, then verified `ENOENT` and recovery with the same
  synthetic image after the fix. Existing non-directory and pointer
  checks remain in place. The in-tree runtime probe has a corresponding
  regression. No optical drive was tested.
- **WPAD speaker streams.** C `WPAD_SendStreamData` returns `NOT_READY`
  before initialization and after shutdown. For a valid channel with no
  speaker to service, it returns success without transferring a stream.
  Rust now reproduces these valid-input results and still rejects null
  or empty input. A private Dolphin guest checked the valid request before
  initialization, with an empty channel after initialization, and after
  shutdown. Actual audio on a physical Wii Remote was not tested.

## Next runtime contract

C allocates the embedded alarm timer when `SYS_CreateAlarm` succeeds
(`lwpcompat/lwpc_alarm.c` and `tuxedo/tick.c`). Rust can allocate timer
storage later when the alarm is first armed. Audit the ownership and
cleanup states before changing allocation. Test successful creation,
allocation failure injection before arm, one-shot and periodic arming,
cancel and re-arm, and safe removal. This is an open parity finding,
not included in this patch.
