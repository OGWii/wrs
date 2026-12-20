# Development results

## 2026-12-18 IOS58 v6176 controller and ownership research

Baseline eb91018f. See the [firmware trace](docs/research/ios58-v6176-controller-sync.md),
[ownership contract](docs/research/ios58-v6176-ownership.md) and
[open mouse review](docs/review/libusb.md). No production USB changes.
Host run `weetoolz-check-xzvscavv` passed 307 tests across ogc-usb-events,
ogc-usbstorage-lifecycle, ogc-asix, ogc-ethernet and xtask. The eight
transfer model tests include 3360 completion orders after acceptance.
Inventory run `weetoolz-check-kfxssmya` passed with 3883 entries.
The model requires separate controller and IOS evidence. Neither reply
proves the end of DMA. No PowerPC, Dolphin or physical run was attempted
for this research and host-test change. Independent review remains open.

## 2026-12-18 USB termination and AX88772 protocol

See the [transfer audit and hardware gates](docs/research/usb-termination.md).
At baseline 3e77169e with this change, tracked host run
`weetoolz-check-qp5hzzyi` passed 302 tests across ogc-asix, ogc-ethernet,
ogc-usb-events, ogc-usbstorage-lifecycle and xtask. The extended parser tests
cover all 2048 possible length fields. The new lifecycle tests model a
proposed contract. They cannot confirm IOS termination. Inventory check
`weetoolz-check-p5t_aj4e` passed with 3883 entries.

Agent report build `weetoolz-check-l5ep02xv` produced
`target/xtask/probes-agent/ax88772_probe.dol` with 714816 bytes and SHA-256
`f4da8ba5ba2d82c18dc3d11fee17bb581915c59e942faa614678b9315a275224`.
The probe enables page reports, the VI indicator and named USB steps.
This physical probe has no registered Dolphin scenario. No DOL ran.
Wii readiness, adapter presence and recovery qualification remain open.

## 2026-12-18 AX88772 discovery

The [source audit](docs/research/ax88772-audit.md) compares 87 first-party
functions. Host run `weetoolz-check-edszj6wu` passed 251 tests across
ogc-asix, ogc-ethernet, ogc-usb-events and xtask. This includes the V5 watch
policy tests for outstanding DMA and ambiguous close. The first test run
found an obsolete probe count. The expected lists now include the new DOL.

Run `weetoolz-check-49on94yk` built the agent report probe with
`cargo xtask build-ax88772-probe`. The output was
`target/xtask/probes-agent/ax88772_probe.dol`. Its SHA-256 was
`5fac23c9b64c6e600bd15f70e9cabde74b4100d275c4c81515b0f578708344a9`.
The build reported unused network startup items. No physical run, emulator
result, Wiiload report, bulk abort guarantee or supported adapter is claimed.

## 2026-12-17 physical Wii raw IPC vector preparation

A read-only /dev/es title-count probe ran on real Wii with the shared
synchronous and asynchronous IOS vector preparation. The
[live IPC evidence](docs/review/libipc-core.md#2026-12-17-physical-wii-read-only-vector-probe)
records the scoped transport pass and the separate final report interruption.

## 2026-12-16 physical Wii diagnostics

The [hardware ledger](docs/wii-std-hardware-test-ledger.md) records 66/66
std thread checks and 14/14 normal heartbeat checks. Only the heartbeat
run confirmed a normal return to a responsive HBC browser. The
[hardware queue](docs/wii-hardware-validation.md) starts with arena tests.

## 2026-12-16 xtask host test fixes

Run `xtfix.7lfPRT` passed all 227 xtask tests with no ignored tests.
The host runner now includes the Wii std collections adapter. Its five
standalone tests passed separately. The inventory test checks the reported
line against the current public `add_buffer` declaration. This resolves
both host test failures recorded in the LWP run below.

## 2026-12-16 LWP BSS workspace

Run `lwp-gNmu1C` used SDK d1f5276 plus the workspace and probe changes.
The isolated source archive had no Git metadata. The ELF storage symbol
was 524288 bytes and aligned to 32 bytes inside the DOL BSS range in
the release LWP build and both Dolphin builds. The normal LWP and Wii
std probe builds linked. The first normal launch provided no guest log.
The automation builds used fresh profiles and the NoGUI Null backend.

- `lwp_probe` passed 285 checks including the live workspace range.
- `wii_std_thread_probe` passed 66 checks with zero loader arguments.
- All 13 allocator tests passed. The SDK inventory check passed for 3869 entries.
- The xtask suite passed 225 tests. Two failures also reproduced on d1f5276.
  The standalone suite list omits the collections adapter. The audio method
  test expects add_buffer at line 640, but the method starts at line 661.

See [the system review](docs/review/libsystem.md) for remaining work.
No physical Wii tests ran.

## 2026-12-15: Stock channel import transport, local SDK 0b002278

The new `ogc-es` wrapper submits the ticket, TMD, encrypted payloads and
final status through the existing ES API. Only the stock adapter can open
a public session. Synthetic host vectors have no signing or write authority.

- Red: the host module did not compile before the session and request types
  existed. Green: five tests passed with
  `rustc --edition=2024 --test crates/core/ogc-es/src/import.rs -o "$TMPDIR/es-tests"`
  followed by `"$TMPDIR/es-tests"`. Cases include rejected identities,
  zero signature fields, byte counts, aligned copies, exact IOS handles,
  error injection at each step and cancellation failure.
- Nightly `cargo check --offline --locked -p ogc-es -Zjson-target-spec -Zbuild-std=core,alloc --target targets/powerpc-nintendo-none.json`
  and the equivalent `cargo clippy --no-deps` with `-- -D warnings` passed.
  The source audit passed. The completeness audit stopped at an existing
  stale evidence row for `ogc-exfat::is_readonly`. The recorded line is 327;
  the unmodified base source has the method at 374. A separate base-source
  overlay with only the ES changes hit the same blocker. The inventory is
  not refreshed. Independent review and probe evidence remain open.
- No ES write, emulator import, physical Wii test, publication or SDK pin
  change was performed. The host tests do not verify the production IOS
  response or persistence. Use an independently approved signed channel
  and an isolated target for acceptance. See `docs/review/libes.md`.

## 2026-12-15: Stock ordinary-channel removal wrapper

Local SDK base `0b0022782665d953051c5842f37585210c5785ea`. The current
ES overlay includes `src/lib.rs`, `src/import.rs` and `src/remove.rs` in
`crates/core/ogc-es`. No published dependency revision changed.

- Red: the standalone tests did not compile before the service and session
  types existed. A later caller-identity test failed to compile until the
  service contract included the current ES title. Green:
  `rustc --edition=2024 --test crates/core/ogc-es/src/remove.rs -o "$TMPDIR/removal"`
  then `"$TMPDIR/removal"` passed six removal checks and the five existing
  import checks. These are synthetic host transports, not IOS responses.
  Checks include protected or current titles, caller and count changes,
  foreign and device-bound tickets, order, terminal failures and a ticket
  reappearing after deletion.
- Nightly `cargo check --offline --locked -p ogc-es -Zjson-target-spec -Zbuild-std=core,alloc --target targets/powerpc-nintendo-none.json`
  and the equivalent `cargo clippy --no-deps` with `-- -D warnings` passed.
  `cargo xtask audit-source` passed. `cargo xtask check-inventory` and
  `cargo xtask audit-stubs` stopped at the existing stale
  `src/disc.rs:327 ogc-exfat::is_readonly` evidence. No inventory refresh.
- No IOS mutation, emulator run, physical Wii test, publication or pin
  update. Independent review and positive target evidence are open.
  See `docs/review/libes.md` for scope and safety differences.

## 2026-12-14: Wii std developer preview

The [developer preview](docs/wii-std-developer-preview.md) at SDK
`35b70339b06652286cc272e5eb489fdc669b19e6` built both application modes from a
locked standalone project with no Git repository. Both packages verified
their DOL, metadata, and build receipt before launch.

Exact packages ran through an installed Homebrew Channel fixture in
Dolphin 2609b. There were two launch and return cycles per case:

| Case | DOL SHA-256 | Observed result |
| --- | --- | --- |
| Default | `8ed7fa50b4ba0c9d5e761ba0d47e3edf200eee4385890e4a93184342bd39c9ef` | Worker output, exit 0, and return to an interactive channel. |
| SD | `8b8d6056a3ada34cf9f63a64b7f87c1156d6ffe7d62a8cf1cbb284871ff599a5` | Reopened file matched all 11 bytes. The app removed it, unmounted the image, exited 0, and returned. |
| Existing SD file | Same SD DOL | The app refused to overwrite the file, returned status 1 as expected, and returned to the channel. The original bytes remained intact. |

Every case tested a second launch of the same DOL. The package used the
current IOS for app startup. This does not verify application-requested IOS
reload or real-console launch, storage, or return. To reproduce, follow the
preview guide with its pinned toolchain and matching local test fixture.

## 2026-12-11: Joy-Con reconnect and shared adapter storage

These checks used local diagnostic builds with unpublished changes.
They did not add automatic Joy-Con reconnect to main.

- The physical first-handshake report in run `1796966757-868281000`
  recorded an inbound connection after SYNC disconnect. The Wii requested
  the central role and received a successful Role Change to central. ACL
  connection, local Authentication Requested, and Link Key Reply each
  succeeded. Authentication Complete then returned `0x05`. Input did not
  become ready. This is not a test of natural idle disconnect. Exact DOL:
  `c489b270a8f0800d723e6a9d823a3f2966f89d0b24c6c1cb3ff7b5ce64a85c3c`.
- The read-only HBC survey in run `1796967822-963020000` reported 16
  adapter slots, 10 occupied and readable. It did not modify any pairing.
  Exact DOL: `104ae63f44ec9e1aca4cc68a7566b0a2378aefd7d3fae13d754bf723b7d15444`.
- Two standalone read-only probes did not establish a valid baseline.
  Run `1796968618-492145000` received 10 one-record events but the final
  reply reported 31,744 records for the 16-slot adapter. Run
  `1796968739-923517000` timed out through the standalone transport.
  Neither progressed to a write or deletion.
- The same record audit in the normal HBC `WiiHidHost` service passed in
  run `1796968933-116586000`. It checked all 10 records and confirmed the
  synthetic address was unused. The matching network report and capture
  agreed. C HBC `1.16.1+3.gb6d3535` returned with Wiiload ready. Exact
  audit DOL: `2b1dcc0d5c4135bc404abcbe6ab6cd84ed0cc55203c8f88ac9db374af4188123`.

Host: 155 tests passed for the SDK diagnostic features. The guarded
synthetic retention policy passed three tests covering exact readback
and cleanup, refusal of unsafe records and full stores, and refusal to
report a write as safe if an existing entry changed. Dolphin 2609b
verified the watchdog return for the exact writer and reader builds.
[Dolphin's emulated HCI dispatcher](https://github.com/dolphin-emu/dolphin/blob/2609/Source/Core/Core/IOS/USB/Bluetooth/BTEmu.cpp#L896-L1052)
does not implement Write Stored Link Key, so it could not qualify
physical storage behavior.

No synthetic or real key was added to the Wii in these retention checks.
Adapter capacity is not proof of a safe write, cold-boot retention,
access from another app, or successful Joy-Con authentication. See the
[SDK pairing design notes](docs/joycon-classic-pairing.md#shared-sdk-pairing-goal).

## 2026-12-04: Physical startup failures and prepared diagnostics

The user reported the aggregate SD probe stopping at `PRE 5/7: configuration`
and supplied a photograph. Normal HBC-RS also produced a black screen. The
physical causes remain unknown. The probe's original per-stage IPC output
could retain an earlier open request after later operations had begun.

The probe now prints each configuration request and final return value.
Two focused host tests pass after a recorded failing regression. Strict host
xtask and PowerPC probe Clippy pass; formatting passes. The broader xtask
tests have 199 passes and two existing failures (GX evidence and probe count).
Inventory checks still fail on the stale GX entry. Dolphin 2609a passes
configuration startup with the original DOL and the diagnostic variant; both
35-second aggregate runs time out later and are not suite passes.

Normal SD diagnostic packages are prepared for the existing HBC-RS and
aggregate probe folders. No physical fix or recovery is claimed. See the
[failure and preparation record](docs/review/evidence/aggregate-config-stall-2026-12-04/report.md)
for the photo, build identities, limits and pending card copy.

## 2026-12-04: One aggregate probe app on SD

Built `ogc-system-probe` from revision
`234fe5af1ec2195c2a225376abf4875d0234a159` with `--no-dev` and the
`mounted-log` feature. Installed one app at `apps/ogc-system-probe` on the WII
card, with the Homebrew Channel name `libogc-rs Parity Probe`. The package
contains `boot.dol`, `meta.xml`, `README.txt` and `build.manifest.json`.
The DOL is 2,043,168 bytes with SHA-256
`0587a7e101378c24f7146b0f572eab6f8a2d9bb4381baf508d18e50d46b92f9e`.

The release build passed. The DOL matched its manifest; the metadata has
`no_ios_reload` and `ahb_access`. After flushing writes, all four card files
matched staged sizes and SHA-256 values. A local package copy is preserved
under ignored `backups/sd-system-probe-20261204T131552Z`. See the
[copy verification record](docs/sd-updates/2026-12-04-system-probe-20261204T131552Z/result.json).

This is the existing aggregate suite, not every focused parity case. It
enters controller collection after the aggregate summary and holds the final
screen. It does not automatically return to HBC. Mounted logging can limit
storage checks that require exclusive media access. No Dolphin or physical
Wii test ran for this package; the Wii was unavailable. No parity state was
promoted. The card remains mounted.

## 2026-12-04: HBC-RS SD application update

Built HBC-RS revision `ac90e651d53c335bfe739f60f1cede409b9b81e8` with SDK
revision `e66fdbaca69c986445529e1bf466ded40e676229` as a normal release DOL
without development hooks or optional features. Cargo added the current
`ogc-runtime` dependency to the HBC-RS lockfile. The existing HBC-RS packager
verified the application archive and launch metadata.

Updated `apps/hbc-rs/boot.dol` and `meta.xml` on the mounted WII FAT32 card.
The metadata bytes were unchanged. The DOL is 2,502,848 bytes with SHA-256
`ade55035b19941014b9b5f293839755a2cd7a6e6591599d5bf9e962ec560c758`.
The previous application folder and new build files are preserved in the
ignored `backups/sd-hbc-rs-20261204T131313Z` directory. Writes were flushed;
both destination files matched the staged sizes and SHA-256 values on read-back.
See the [update record](docs/sd-updates/2026-12-04-hbc-rs-20261204T131313Z/result.json).

No Dolphin test ran for this file update. No physical launch test ran because
the Wii was unavailable. The card remains mounted. Other applications were
not changed.

## 2026-12-04: ES title test prerequisite corrections

The [ES review](docs/review/libes.md#2026-11-29-title-and-content-operation-prerequisites)
now distinguishes content IDs from returned handles and encrypted transfer
bytes from installed plaintext. The source check used pinned libogc revision
`7d4b8b3e7b845516f0cc2a85274879ddd8cbf142`, the Rust ES wrappers, the existing
Dolphin runner, and Dolphin 2609a `TitleManagement.cpp`. The plan now includes
full content reimport after TMD submission, export status and padding rules,
the active-content cancellation limit, separate ticket deletion, and checks
before private NAND cleanup. The WAD review now separates missing reference
harness inputs from the identified ES candidate fixture.

This is a documentation correction from source inspection. No new Dolphin
case or physical Wii test ran. Successful title mutation, fixture acceptance
and caller permissions remain unverified.

Validation: `git diff --check` passed. `cargo xtask check-inventory` and
`cargo xtask audit-stubs` both failed with
`stale implementation evidence: src/lib.rs:5903 ogc-gx::set_tex_region_callback`.
The source-structure audit passed before the inventory failure. This change
does not modify that GX source or evidence entry. Host tests and Clippy were
not run for this documentation-only change.

## 2026-11-22: IPC formatter AES known-answer checks

Commit `324af80557f2b2115000219cbf2e096117ba989b` adds an independent
AES-128-CBC known-answer check to the formatter probe. The typed IPC call and
the sync and async formatted calls must all match the fixed NIST ciphertext
and final IV for 32-byte and 64-byte inputs. The async check also changes the
64-byte staged input tail, verifies the callback result against the changed
typed result, and requires the ciphertext to change.

The fresh [Dolphin batch report](docs/dolphin-runs/2026-11-22-ipc-format-aes-known-answer/batch-report.md)
records Dolphin 2609a passing 844 checks with no failures. The saved
[synchronous result page](docs/dolphin-runs/2026-11-22-ipc-format-aes-known-answer/runtime_probe/pages/page-019.png)
and [asynchronous result page](docs/dolphin-runs/2026-11-22-ipc-format-aes-known-answer/runtime_probe/pages/page-020.png)
show the AES assertions. This verifies emulator behavior only. Physical Wii
cache and DMA behavior remains open.

## 2026-11-22: IPC formatter probe mapping and workspace accounting

Commit `941a1269` adds an explicit mapping from the API coverage ID
`ipc-format-probe` to the Dolphin runner ID `runtime_probe` in
`config/probe-coverage.csv`. Evidence validation uses the bound API's coverage
ID and checks the mapping source, registered runner, contract identity, and
evidence identity. The API coverage ID and runner ID are not interchangeable.
Commit `26f6994c` makes the callback-less async workspace ledger require one
allocation and one free for each recorded `(pointer, size)` pair. Duplicate
and unmatched events fail.

The saved [formatter ledger run](docs/dolphin-runs/2026-11-22-ipc-format-ledger-v1/README.md)
contains an earlier Dolphin 2609a run with 830 passing probe checks. That run
used source revision `0d1b856f` with a dirty worktree; it predates the two
commits above and does not verify their final implementation. Verification of
the updated code passed `cargo test -p xtask` (139 tests), `cargo test`,
`cargo clippy --all-targets`, formatting, and a focused PowerPC build of
`runtime_probe`. The full probe-set build stopped because
`LIBOGC_MAD_PROBE_MP3` was not set. Dolphin was not available for a fresh run.
The focused formatter build does not require the MP3 fixture. Physical Wii
cache and DMA behavior remains open. The later fresh Dolphin run and its
results are recorded in the section above.

## 2026-11-21 locked-cache controls

The [cache batch](docs/dolphin-runs/2026-11-21-ogc-cache-lock-controls/README.md)
checks `lc_disable`, `lc_enable`, and `lc_flush_queue`. Dolphin 2609a passed
all 55 bus checks. The probe reads HID2 after disabling and enabling the
locked cache, checks that an initially empty queue remains empty after a
flush, and restores the saved HID2 value. The inventory fell from 190 to 187
unverified APIs. This verifies Dolphin's emulated register and queue behavior;
physical cache behavior remains untested.

## 2026-11-21 locked-cache allocation paths

The [allocation batch](docs/dolphin-runs/2026-11-21-ogc-cache-allocations-v3/README.md)
checks `lc_alloc_tags` with two adjacent tags, `lc_alloc_one_tag`, `lc_alloc`
with a two-line size, and `lc_alloc_no_invalidate`. The probe checks zeroed
lines and unchanged adjacent guard lines, then restores HID2 and its test
buffer. Dolphin passed 60 bus checks with no failures. The inventory fell from
188 to 184 unverified APIs. This verifies these allocation paths in Dolphin;
physical cache state and timing remain untested.

## 2026-11-21 cache evidence scope correction

A coverage review found that the earlier `lc_alloc_tags` evidence only calls
the function with a zero tag count. The inventory had treated this as evidence
for all allocation counts. Its evidence scope now records the zero-tag path
only, and the inventory leaves non-zero tag allocation unverified. This
correction changes the net unverified count after the cache controls batch from
187 to 188. The following allocation batch added checks for non-zero counts and
replaced the partial scope with full Dolphin evidence. A second review found
that the cache load and store probes only tested zero bytes, and that the queue
probes only tested an empty queue. Those five API entries now remain
unverified until non-zero transfers and pending-queue behavior are tested. The
current inventory has 189 unverified APIs.

## 2026-11-21 locked-cache DMA

The [DMA batch](docs/dolphin-runs/2026-11-21-ogc-cache-dma-v5/batch-report.md)
checks non-zero `lc_load_data`, `lc_store_data`, `lc_load_blocks`, and
`lc_store_blocks` transfers. A guard check first found that `lc_store_data`
changed the byte after its requested cache line. The cause was an inline
assembly temporary declared as `lateout`: the assembly writes it before it
has finished reading its inputs. The temporary now uses `out`, which prevents
it from sharing an input register. The same DMA probe then passed all 65 bus
checks, including guard checks and HID2 and buffer restoration. The inventory
fell from 189 to 185 unverified APIs. Dolphin validates the emulated transfer
paths; physical cache behavior remains untested.

## 2026-11-21 sysbase device helpers

The [sysbase batch](docs/dolphin-runs/2026-11-21-ogc-sysbase-device-helpers-v2/batch-report.md)
checks `DeviceFile::open_append`, `DeviceFile::open_truncate`,
`set_stdin_device`, and `restore_stdin_device`. Dolphin passed all 756 runtime
checks. A temporary devoptab recorded the exact append and truncate flags; the
stdin checks verified pointer replacement, successful restoration, and that a
stale expected pointer does not replace the current device. The temporary
device was removed at the end of the probe. The inventory fell from 185 to
181 unverified APIs. This checks the devoptab contract; real filesystem
behavior remains covered by the filesystem probes.

## 2026-11-21 inventory audit evidence caching

The inventory audit was taking longer than 60 seconds because it reparsed
shared probe files for each evidence row and searched the full evidence list
for every API. It now indexes evidence by API key, checks duplicates with a
set, and parses each evidence source once per audit. Before the change,
`cargo xtask check-inventory` timed out after 60 seconds. After the change it
passed in under one second and confirmed 3,375 current entries. The new cache
test and all 136 xtask tests passed. `cargo xtask check-group hardware` also
passed for the Wii runtime group. This changes the audit process only; it does
not change API classifications or Dolphin evidence.

## 2026-11-21 WPAD saved controller wipe

The [WPAD batch](docs/dolphin-runs/2026-11-21-wpad-wipe-saved-controllers-focused-v3/README.md)
seeds non-default controller and guest records in the private Dolphin NAND
copy, verifies that `wipe_saved_controllers` clears both records, and restores
the original records. Dolphin passed all 93 WPAD probe checks. The inventory
fell from 191 to 190 unverified APIs. This verifies the saved-configuration
path in Dolphin; physical Wii persistence remains untested.

## 2026-11-21 video default console initialization

The [video batch](docs/dolphin-runs/2026-11-21-video-console-init-focused-v2/README.md)
checks that `console_init` creates a usable console, reuses its framebuffer on
a repeated call, and restores the probe display. Dolphin passed all 751 runtime
checks. The inventory fell from 192 to 191 unverified APIs. Physical Wii
acceptance remains untested.

## 2026-11-21 video extended console initialization

The [video batch](docs/dolphin-runs/2026-11-21-video-console-init-ex-focused-v2/README.md)
initializes `console_init_ex` twice with the active video mode. It checks the
console layout, buffer reuse, retrace callback setup, and restoration to the
framebuffer console. Dolphin passed all 750 runtime checks. The inventory fell
from 193 to 192 unverified entries. This covers the valid initialized-console
path in Dolphin; physical Wii acceptance remains untested.

## 2026-11-21 video right framebuffer wrapper

The [video batch](docs/dolphin-runs/2026-11-21-video-right-framebuffer-focused-v2/README.md)
checks that `ogc-video::set_next_right_framebuffer` records the selected live
framebuffer and restores the prior snapshot value. Dolphin passed all 749
runtime checks. The unverified inventory fell from 194 to 193. This checks the
wrapper state and call path. It does not verify right-eye framebuffer latching
by VI hardware; `ogc-video-sys::set_next_right_framebuffer` remains open. The
global audit still reports 193 unverified APIs, so the batch helper's full
finish gate did not pass.

## 2026-11-20 System framebuffer null mode

The [framebuffer batch](docs/dolphin-runs/2026-11-20-system-null-framebuffer-retry/README.md)
checks that framebuffer allocation returns null and records zero bytes for a
null video mode. Dolphin passed all 647 runtime checks. The inventory fell
from 335 to 334 unverified entries. Allocation for a valid mode remains
untested.

## 2026-11-20 USB raw invalid-handle operations

The [USB batch](docs/dolphin-runs/2026-11-20-ogc-usb-raw-invalid-handle-ops/README.md)
checks six raw device control and configuration queries with handle `-1`.
Dolphin passed all 645 runtime probe checks. The inventory fell from 341 to
335 unverified entries. Successful calls on an open USB device remain
untested.

## 2026-11-20 Bluetooth PCB lifecycle

The [PCB batch](docs/dolphin-runs/2026-11-20-lwbt-pcb-lifecycle/README.md)
checks allocation, three field setters, freeing, and slot reuse.
Dolphin passed all 639 runtime probe checks. The inventory fell from 346 to
341 unverified entries. This does not verify a Bluetooth connection.

## 2026-11-20 Bluetooth link-key pointer guards

The [link-key batch](docs/dolphin-runs/2026-11-20-lwbt-link-key-invalid-pointers/README.md)
checks five raw key APIs with null addresses or output. Dolphin passed all
634 runtime probe checks. The inventory fell from 351 to 346 unverified
entries. Valid stored-key access remains untested.

## 2026-11-20 Bluetooth invalid PCB guards

The [Bluetooth batch](docs/dolphin-runs/2026-11-20-lwbt-invalid-pcb-guards/README.md)
checks seven raw connection and send APIs with a null PCB. Dolphin passed all
629 runtime probe checks. The inventory fell from 358 to 351 unverified
entries. Successful Bluetooth transport still needs device testing.

## 2026-11-20 ES invalid argument guards

The [ES batch](docs/dolphin-runs/2026-11-20-ogc-es-invalid-arguments/README.md)
checks four title launch and verification APIs with invalid arguments.
Dolphin passed all 622 runtime probe checks. The inventory fell from 362 to
358 unverified entries. Valid title launch and signature verification remain
untested.

## 2026-11-20 System performance monitor lifecycle

The [PMC batch](docs/dolphin-runs/2026-11-20-ogc-system-pmc-lifecycle/README.md)
checks start, dump, stop, reset, and the recorded snapshot. Dolphin passed all
618 runtime probe checks. The inventory fell from 367 to 362 unverified
entries. Counter values are Dolphin-only evidence.

## 2026-11-20 System protection call snapshot

The [system snapshot batch](docs/dolphin-runs/2026-11-20-ogc-system-protect-range-retry/README.md)
checks the protection call's recorded arguments and snapshot reread.
Dolphin passed all 614 runtime probe checks. The inventory fell from 369 to
367 unverified entries. Valid memory protection settings remain untested.

## 2026-11-20 USB wrapper errors for invalid handles

The [USB wrapper batch](docs/dolphin-runs/2026-11-20-ogc-usb-safe-result-wrappers-verified/README.md)
checks seven `ogc-usb` queries with an invalid handle. Dolphin passed all
607 runtime probe checks. The inventory fell from 381 to 374 unverified
entries. Successful queries on an open USB device still need verification.

## 2026-11-20 USB operations with invalid handles

The [USB operation batch](docs/dolphin-runs/2026-11-20-ogc-usb-invalid-handle-operations-retry/README.md)
checks five safe configuration and device control calls with handle `-1`.
Dolphin passed all 612 runtime probe checks. The inventory fell from 374 to
369 unverified entries. Successful operations on an open USB device remain
untested.

## 2026-11-20 USB system invalid-pointer guards

The [USB system batch](docs/dolphin-runs/2026-11-20-ogc-usb-sys-invalid-descriptors-retry/README.md)
checks 11 public `ogc-usb-sys` APIs with rejected null pointers and buffers.
Dolphin passed all 600 runtime probe checks. The inventory fell from 392 to
381 unverified entries. Successful USB device traffic remains untested.

## 2026-11-20 System hardware snapshots and hooks

The [system API batch](docs/dolphin-runs/2026-11-20-ogc-system-sys-hardware-snapshots/README.md)
checks seven read-only system queries and reset-debug-hook replacement.
Dolphin passed all 589 runtime probe checks. The inventory fell from 399 to
392 unverified entries. Reset and title-launch operations remain untested.

## 2026-11-20 Shared scheduler contracts

The [scheduler batch](docs/dolphin-runs/2026-11-20-ogc-runtime-scheduler-contracts-audited/README.md)
checks eight `ogc-runtime` scheduler APIs through the LWP driver adapters.
Dolphin passed all 258 LWP probe checks. The inventory fell from 407 to 399
unverified entries. This run covers scheduler contracts and does not prove
physical Wii timing.

## 2026-11-20 STM lifecycle and LED APIs

The [STM API batch](docs/dolphin-runs/2026-11-20-ogc-stm-led-apis-retry/README.md)
checks four public `ogc-stm` APIs. Dolphin passed all eight probe checks. The
inventory fell from 411 to 407 unverified entries. A separate attempt hung
while closing the STM interface in Dolphin; close and shutdown APIs remain
unverified.

## 2026-11-20 GX public APIs

The [GX API batch](docs/dolphin-runs/2026-11-20-ogc-gx-api-focused-run4/README.md)
checks 13 public `ogc-gx` APIs with a focused Dolphin probe. Dolphin passed all
22 probe checks. The inventory fell from 424 to 411 unverified entries. The
broader video probe still has five EFB failures; this focused run does not cover
those checks or physical Wii behavior.

## 2026-11-20 Wireless driver APIs

The [wireless driver batch](docs/dolphin-runs/2026-11-20-ogc-wd-direct-apis/README.md)
checks 13 public APIs for driver lock and lifecycle results, six scan paths,
driver information, and RSSI bucket boundaries. Dolphin passed all 17 probe
checks. The inventory fell from 437 to 424 unverified entries. Real Wii wireless
hardware and networks remain open.

## 2026-11-20 Video console and query APIs

The [video batch](docs/dolphin-runs/2026-11-20-ogc-video-core-final-verified-v2/README.md)
checks four public APIs: console clearing, RGBA image-size rejection, current
scan-line queries, and next-field queries. Dolphin passed all 582 runtime checks
and all four selected API checks. The inventory fell from 441 to 437 unverified
entries. Successful image drawing and physical video behavior remain open.

## 2026-11-20 TinySMB invalid inputs

The [TinySMB batch](docs/dolphin-runs/2026-11-20-tinysmb-invalid-inputs-final/README.md)
checks 15 public APIs with invalid inputs that return before an SMB session
opens. Dolphin passed 19 checks. The inventory fell from 456 to 441 unverified
entries. It also stopped counting 21 crate-private backend functions as public
APIs and removed two evidence rows that matched unrelated network calls.
Successful SMB sessions, file I/O, directory operations, and server
interoperability remain open.

## 2026-11-20 Cache safe ranges

The [cache batch](docs/dolphin-runs/2026-11-20-cache-safe-ranges/README.md)
checks six cache APIs with aligned ranges, zero-length transfers, and the
maximum locked-cache queue depth. Dolphin passed 36 checks. The audit reports
474 unverified APIs. Cache mode changes, nonzero locked-cache transfers, and
physical hardware timing remain open.

## 2026-11-20 WPAD public lifecycle

The [WPAD lifecycle batch](docs/dolphin-runs/2026-11-20-wpad-public-lifecycle/README.md)
checks seven public APIs for lifecycle state, shutdown, no-controller output,
and invalid channel behavior. Dolphin passed 43 checks. The inventory fell from
512 to 480 unverified entries. It now excludes 26 crate-private PowerPC backend
functions that are not public APIs. Connected Wii Remote traffic, pairing, and
physical Wii behavior remain open.

## 2026-11-20 USB sys transfer errors

The [USB sys batch](docs/dolphin-runs/2026-11-20-usb-sys-transfer-errors-verified/README.md)
checks 14 direct sys transfer calls with an unavailable device descriptor. Dolphin
passed 49 checks. The inventory audit reduced the unverified count from 528 to
512. Two earlier USB evidence rows also passed the refreshed audit. Successful
USB device traffic and physical Wii behavior remain open.

## 2026-11-20 Bluetooth asynchronous requests

The [Bluetooth async batch](docs/dolphin-runs/2026-11-20-bt-async-requests-verified/README.md)
checks 14 APIs for transfer and command request results, callback completion,
and close result mapping. Dolphin passed 578 checks. The audit reports 526 of
3,430 APIs as unverified. Successful adapter traffic and physical Wii behavior
remain open.

## 2026-11-20 Bluetooth synchronous transport

The [Bluetooth transport batch](docs/dolphin-runs/2026-11-20-bt-transport-sync-final/README.md)
checks 23 synchronous transport, HCI, and L2CAP methods with an invalid
descriptor. Dolphin passed 573 checks. The audit reports 540 of 3,430 APIs as
unverified. Asynchronous completion and physical Wii behavior remain open.

## 2026-11-20 Bluetooth protocol guards

The [Bluetooth protocol batch](docs/dolphin-runs/2026-11-20-bt-protocol-calls-final/README.md)
checks disabled search and report calls, idle timer behavior, and malformed ACL
accounting. Dolphin passed 569 checks. That audit reported 563 of 3,430 APIs
as unverified, down from 568 in the prior audit. Adapter I/O,
connected links, valid ACL traffic, and physical hardware remain open.

## 2026-11-20 LWP driver deferred callbacks

The [driver deferred batch](docs/dolphin-runs/2026-11-20-lwp-driver-deferred/README.md)
checks seven APIs. Dolphin passed 250 LWP checks. The completeness audit
reports 568 unverified APIs. Queue saturation and physical Wii timing
remain open.

## 2026-11-20: Read-only exFAT

Dolphin 2609a passed 27 checks on each 64 MiB sector-zero and MBR image, and
13 checks on the 8 GiB image. The exFAT probe used the Wii SD driver. It
recorded no write calls, and all three image hashes matched after the run.
The existing FAT SD probe passed 45 checks. See the
[exFAT evidence](docs/dolphin-runs/2026-11-20-exfat-read-only/README.md) and
[crate decision](docs/exfat.md).


## 2026-11-20 PAD sampling callback

The [PAD sampling batch](docs/dolphin-runs/2026-11-20-pad-sampling/README.md)
checks callback delivery, replacement, and removal. Dolphin passed 35 checks.
The completeness audit reports 575 unverified APIs and no unverified entries
in `ogc-input-sys`. Physical Wii behavior remains open.

## 2026-11-20 PAD origin bytes

The [PAD origin batch](docs/dolphin-runs/2026-11-20-pad-origin/README.md)
checks calibration bytes and invalid inputs. Dolphin passed 19 checks. The
completeness audit reports 576 unverified APIs. Real-controller calibration
and physical Wii behavior remain open.

## 2026-11-19 PAD reset and recalibration

The [PAD reset batch](docs/dolphin-runs/2026-11-19-pad-sys-reset/README.md)
checks four low-level APIs with deterministic SI fixtures. Dolphin passed
67 checks. The completeness audit reports 577 unverified APIs. Real
controller calibration and physical Wii behavior remain open.

## 2026-11-19 PAD low-level state

The [PAD state batch](docs/dolphin-runs/2026-11-19-pad-low-level-state-wait/README.md)
checks 11 APIs with a scripted controller. Dolphin passed 34 checks. The
completeness audit reports 581 unverified APIs. Physical motor behavior,
reset races, and physical Wii operation remain open.

## 2026-11-19 PAD low-level accessors

The [PAD accessor batch](docs/dolphin-runs/2026-11-19-pad-sys-accessors/README.md)
checks nine APIs against raw samples. Dolphin passed 28 checks. The
completeness audit reports 592 unverified APIs. Physical controllers and
nonzero trigger and substick input remain open.

## 2026-11-19 Tuxedo queue wake and thread reuse

The [queue batch](docs/dolphin-runs/2026-11-19-tuxedo-queue-fixed/README.md)
checks four APIs and a completed-thread join fix. Dolphin passed 246 LWP
checks. The completeness audit reports 601 unverified APIs. Cancellation
races and physical Wii scheduling remain open.

## 2026-11-19 Tuxedo thread lifecycle

The [thread lifecycle batch](docs/dolphin-runs/2026-11-19-tuxedo-thread-list-audited/README.md)
checks 15 APIs with one suspended worker. Dolphin passed 242 checks. The
completeness audit reports 605 unverified APIs. Priority contention and
physical Wii timing remain open.

## 2026-11-19 Tuxedo condition wake

The [condition wake batch](docs/dolphin-runs/2026-11-19-tuxedo-condition-wake/README.md)
checks wait, signal, and broadcast with two workers. Dolphin passed 238
checks. The completeness audit reports 620 unverified APIs. Wake races and
physical Wii timing remain open.

## 2026-11-19 Tuxedo mutexes and condition timeouts

The [Tuxedo batch](docs/dolphin-runs/2026-11-19-tuxedo-mutex-timeouts/README.md)
checks 12 APIs in Dolphin. All 235 LWP probe checks passed. The completeness
audit reports 623 unverified APIs. Contention, signaled waits, and physical
Wii scheduling remain open.

## 2026-11-19 GX light commands and pixel state

The [GX light and pixel batch](docs/dolphin-runs/2026-11-19-gx-light-state/README.md)
checks four APIs against fixed command bytes and pixel-engine registers.
Dolphin Metal passed 377 checks. The completeness audit reports 635
unverified APIs. Light rendering and physical Wii behavior remain open.

## 2026-11-19 GX metrics

The [GX metric batch](docs/dolphin-runs/2026-11-19-gx-metric-final/README.md)
checks six APIs against command bytes and stable registers. Dolphin Metal
passed 373 checks. The completeness audit reports 639 unverified APIs.
Counter progression and physical Wii behavior remain open.

## 2026-11-19 GX thread and status

The [GX thread and status batch](docs/dolphin-runs/2026-11-19-gx-thread-status-fixed/README.md)
checks five APIs with one thread and an idle FIFO. Dolphin Metal passed 366
checks. The completeness audit reports 645 unverified APIs. Contention,
nonzero overflow, and physical Wii behavior remain open.

## 2026-11-19 GX frame commands

The [frame command batch](docs/dolphin-runs/2026-11-19-gx-frame-commands/README.md)
checks six APIs with XFB pixel values, EFB clearing, progress callbacks, and
finish interrupts. Dolphin Metal passed 363 checks. The completeness audit
reports 650 unverified APIs. Other display modes and physical Wii behavior
remain open.

## 2026-11-19 GX frame lifecycle

The [frame lifecycle batch](docs/dolphin-runs/2026-11-19-gx-frame-lifecycle-final/README.md)
checks black display initialization and white EFB-to-XFB presentation. Dolphin
Metal passed 360 checks with XFB copies to RAM enabled. The completeness audit
now reports 656 unverified APIs. Physical Wii behavior remains open.

## 2026-11-19 Dolphin API evidence

Use the [generated inventory](docs/generated/implementation-status.md) for
current counts. These reports describe the checks run on each recorded
build. The [hardware register](docs/hardware-api-validation.csv) tracks
physical Wii results.

The audit of this snapshot found 658 of 3,390 public API entries without
exact evidence. The source audit passed. The six DSP task entries now
reference `bus-probe`, which runs the DSP task checks.

| Area | Saved reports |
| --- | --- |
| ES metadata and NAND queries | [Public layouts](docs/dolphin-runs/2026-11-19-es-layout/batch-report.md), [certificate chain](docs/dolphin-runs/2026-11-19-es-certificate-chain/batch-report.md), [catalog paths](docs/dolphin-runs/2026-11-19-es-catalog-paths/batch-report.md), [device identity](docs/dolphin-runs/2026-11-19-es-device-identity/batch-report.md), [disc TMD and ticket views](docs/dolphin-runs/2026-11-19-es-disc-views/batch-report.md), [consumption](docs/dolphin-runs/2026-11-19-es-consumption/batch-report.md) |
| ES content and crypto | [Invalid content arguments](docs/dolphin-runs/2026-11-19-es-content-invalid/batch-report.md), [content open, read, seek, and close](docs/dolphin-runs/2026-11-19-es-open-content/batch-report.md), [certificate output and crypto arguments](docs/dolphin-runs/2026-11-19-es-crypto-inputs/batch-report.md), [AES-CBC vector and IV updates](docs/dolphin-runs/2026-11-19-es-crypto-vector/README.md) |
| LWP | [Runtime status and reports](docs/lwp-runtime.md#status) |
| IOS, IPC, and SRAM | [IOS versions](docs/dolphin-runs/2026-11-19-ios-versions/batch-report.md), [IPC buffer bounds](docs/dolphin-runs/2026-11-19-ipc-bounds/batch-report.md), [file reads and seek](docs/dolphin-runs/2026-11-19-ipc-file-reads-audited/batch-report.md), [file writes and async operations](docs/dolphin-runs/2026-11-19-ipc-file-cycle/batch-report.md), [ioctl and vector requests](docs/dolphin-runs/2026-11-19-ipc-ioctl/batch-report.md), [SRAM setters](docs/dolphin-runs/2026-11-19-sram-setters/batch-report.md) |
| GX and video | [Display copy command encoding](docs/dolphin-runs/2026-11-19-gx-display-copy-metal/README.md), [active FIFOs](docs/dolphin-runs/2026-11-19-gx-active-fifos/README.md), [breakpoint callback registration](docs/dolphin-runs/2026-11-19-gx-break-callback/batch-report.md), [VI layout and scan](docs/dolphin-runs/2026-11-19-vi-layout-and-scan/README.md), [video registers and retrace](docs/dolphin-runs/2026-11-19-video-registers/batch-report.md), [framebuffer updates](docs/dolphin-runs/2026-11-19-video-updates-final/batch-report.md) |
| PAD, SI, and controller scans | [PAD state](docs/dolphin-runs/2026-11-19-pad-state-evidence/batch-report.md), [PAD accessors](docs/dolphin-runs/2026-11-19-pad-accessors-final/batch-report.md), [SI polling](docs/dolphin-runs/2026-11-19-si-polling/batch-report.md), [SI handlers and transfer](docs/dolphin-runs/2026-11-19-si-handlers-transfer/batch-report.md), [SI sampling](docs/dolphin-runs/2026-11-19-si-sampling/batch-report.md), [scripted controller scans](docs/dolphin-runs/2026-11-19-controller-scan-modes/batch-report.md) |
| Bluetooth and WPAD | [Idle host](docs/dolphin-runs/2026-11-19-bt-idle-host/batch-report.md), [transport metadata](docs/dolphin-runs/2026-11-19-bt-transport-metadata-final/batch-report.md), [WPAD Bluetooth helpers](docs/dolphin-runs/2026-11-19-wpad-bluetooth-audited/batch-report.md), [invalid WPAD queries](docs/dolphin-runs/2026-11-19-wpad-invalid-verified/batch-report.md), [invalid WPAD commands](docs/dolphin-runs/2026-11-19-wpad-invalid-commands/batch-report.md), [speaker encoding](docs/dolphin-runs/2026-11-19-wpad-speaker-encoding/README.md) |
| USB | [Controller ownership](docs/dolphin-runs/2026-11-19-controller-usb-ownership/batch-report.md), [HID descriptor policy](docs/dolphin-runs/2026-11-19-usb-hid-policy-evidence/batch-report.md), [invalid arguments](docs/dolphin-runs/2026-11-19-usb-invalid-arguments-final/batch-report.md), [unavailable transfers](docs/dolphin-runs/2026-11-19-usb-unavailable-transfers/batch-report.md) |

The ES content probe opened system menu content in the private Dolphin NAND
and checked bytes after a seek. Active-title success, populated consumption
records, and disc media still need test results. The GX display-copy checks
compare command bytes and line counts. The Metal run passed all 351 checks.
The OpenGL run passed the new checks and failed three existing EFB checks.
The cause of those failures remains open.

## 2026-11-17: Raw UDP loopback

Two instrumented Dolphin 2609a OpenGL runs passed 187 checks. An earlier run
failed a combined recvfrom comparison for an unknown reason. The
[report](docs/dolphin-runs/2026-11-17-raw-udp-repeat/README.md) records the
failure, the passing checks, and limits. Physical Wii remains untested.

## 2026-11-17: Raw IPv4 values

Dolphin 2609a with OpenGL passed 175 checks with zero failures. The probe checks
IPv4 packing, octets, masks, and selected parsing. See the
[report](docs/dolphin-runs/2026-11-17-ipv4-values/README.md) for evidence and
limits. Packet transport and physical Wii remain untested by these checks.

## 2026-11-17: Raw system alarms

Dolphin 2609a with OpenGL passed 165 checks with zero failures. The probe checks
raw alarm callbacks, cancellation, removal, and state. See the
[report](docs/dolphin-runs/2026-11-17-alarms-raw/README.md) for evidence and
limits. Physical Wii remains untested.

## 2026-11-17: Raw SRAM getters and setters

Dolphin 2609a with OpenGL passed 18 checks with zero failures. The probe checks
raw standard and extended SRAM values and restores the saved snapshots. See
the [report](docs/dolphin-runs/2026-11-17-sram-raw/README.md) for evidence and
limits. Physical Wii remains untested.

## 2026-11-17: Raw and C ABI arena operations

Dolphin 2609a with OpenGL passed 13 checks with zero failures. The probe checks
raw MEM1 and MEM2 bounds and allocation, and the MEM2 C ABI entry points.
See the [report](docs/dolphin-runs/2026-11-17-arena-raw/README.md) for the
evidence and limits. Physical Wii remains untested.

## 2026-11-17: GX texture region callback

Dolphin 2609a with Metal passed 338 checks with zero failures. The probe checks
texture callback arguments, region words, and replacement. See the
[report](docs/dolphin-runs/2026-11-17-gx-tex-region-callback/README.md) for
evidence and limits. Physical Wii remains untested.

## 2026-11-17: GX TLUT callback and load commands

Dolphin 2609a with Metal passed 335 checks with zero failures. The probe checks
TLUT callback handling, region updates, and load command words. See the
[report](docs/dolphin-runs/2026-11-17-gx-tlut-load/README.md) for evidence and
limits. Physical Wii remains untested.

## 2026-11-17: GX texture preload commands

Dolphin 2609a with Metal passed 332 checks with zero failures. The probe checks
base and mip-level preload command words and null arguments. The
[report](docs/dolphin-runs/2026-11-17-gx-texture-preload-fixed/README.md)
records the initial probe error, evidence, and limits. Physical Wii remains
untested.

## 2026-11-16: GX texture region invalidation

Dolphin 2609a with Metal passed 329 checks with zero failures after the mipmap
flag fix. The [report](docs/dolphin-runs/2026-11-16-gx-region-fixed/README.md)
records the failing run, passing command checks, and limits. Physical Wii
remains untested.

## 2026-11-16: GX preloaded texture commands

Dolphin 2609a with Metal passed 325 checks with zero failures. The probe checks
preloaded texture and region command words and invalid arguments. See the
[report](docs/dolphin-runs/2026-11-16-gx-preloaded-commands/README.md) for the
evidence and limits. Physical Wii remains untested.

## 2026-11-16: GX TEV order and automatic texture scale

Dolphin 2609a with Metal passed 323 checks with zero failures after the TEV
order register and automatic scale fixes. The [report](docs/dolphin-runs/2026-11-16-gx-tev-order-preloaded/README.md)
links the failed traces and records selected cases and limits. Physical Wii
remains untested.

## 2026-11-16: GX pixel format and TEV default commands

Dolphin 2609a with Metal passed 317 checks with zero failures. The probe checks
selected pixel format and TEV default command words. See the
[report](docs/dolphin-runs/2026-11-16-gx-pixel-tev/README.md) for evidence and
limits. Rendered effects and physical Wii remain untested.

## 2026-11-16: GX texture generator commands

Dolphin 2609a with Metal passed 313 checks with zero failures. The probe checks
texture generator and matrix-index command words. See the
[report](docs/dolphin-runs/2026-11-16-gx-texgen/README.md) for evidence and
limits. Rendered texture coordinates and physical Wii remain untested.

## 2026-11-16: GX fog commands

Dolphin 2609a with Metal passed 312 checks with zero failures. The probe checks
fog coefficients and range adjustment command words. See the
[report](docs/dolphin-runs/2026-11-16-gx-fog/README.md) for evidence and limits.
Rendered fog and physical Wii remain untested.

## 2026-11-16: GX generation mode commands

Dolphin 2609a with Metal passed 307 checks with zero failures. The probe checks
cull, co-planar, stage-count, and texture-offset command words. See the
[report](docs/dolphin-runs/2026-11-16-gx-generation-mode/README.md) for evidence
and limits. Physical Wii remains untested.

## 2026-11-16: GX lighting channel commands

Dolphin 2609a with Metal passed 303 checks with zero failures. The probe
checks ambient color, material color, and lighting control command words.
See the [report](docs/dolphin-runs/2026-11-16-gx-lighting-channels/README.md)
for evidence and limits. Physical Wii remains untested.

## 2026-11-16: GX vertex format commands

Dolphin 2609a with Metal passed 302 checks with zero failures. The probe
checks deferred vertex-format CP words and list termination. See the
[report](docs/dolphin-runs/2026-11-16-gx-vertex-format/README.md) for evidence
and limits. Physical Wii remains untested.

## 2026-11-16: GX pixel-engine control commands

Dolphin 2609a with Metal passed 301 checks with zero failures. The probe
checks alpha, dither, and depth-location command words. See the [report](docs/dolphin-runs/2026-11-16-gx-pe-control/README.md)
for evidence and limits. Physical Wii remains untested.

## 2026-11-16: GX vertex array commands

Dolphin 2609a with Metal passed 298 checks with zero failures. The probe
checks vertex array and primitive command bytes. See the [report](docs/dolphin-runs/2026-11-16-gx-vertex-array/README.md)
for evidence and limits. Physical Wii remains untested.

## 2026-11-16: System SRAM locks

Dolphin 2609a with OpenGL passed 159 checks with zero failures. The probe
checks standard and extended SRAM lock exclusion and release. See the
[report](docs/dolphin-runs/2026-11-16-sram-locks/README.md) for evidence and
limits. Physical Wii remains untested.

## 2026-11-16: System alarm callbacks

Dolphin 2609a with OpenGL passed 154 checks with zero failures. The probe
checks one-shot and periodic alarms, cancellation, and removal. See the
[report](docs/dolphin-runs/2026-11-16-system-alarms/README.md) for evidence
and limits. Physical Wii remains untested.

## 2026-11-16: GX indirect texture matrix and tile

Dolphin 2609a with Metal passed 294 checks with zero failures. The probe
checks matrix and tile command words. See the [report](docs/dolphin-runs/2026-11-16-gx-indirect-matrix/README.md)
for evidence and limits. Physical Wii remains untested.

## 2026-11-16: GX indirect TEV helpers

Dolphin 2609a with Metal passed 291 checks with zero failures. The probe
checks bump, repeat, and warp command words. See the [report](docs/dolphin-runs/2026-11-16-gx-indirect-helpers/README.md)
for evidence and limits. Physical Wii remains untested.

## 2026-11-16: GX indirect texture scale and order

Dolphin 2609a with Metal passed 287 checks with zero failures. The probe
checks indirect scale and order command words. See the [report](docs/dolphin-runs/2026-11-16-gx-indirect-scale/README.md)
for evidence and limits. Physical Wii remains untested.

## 2026-11-16: GX indirect TEV commands

Dolphin 2609a with Metal passed 285 checks with zero failures. The probe
checks indirect and direct TEV command words. See the [report](docs/dolphin-runs/2026-11-16-gx-indirect-tev/README.md)
for evidence and limits. Physical Wii remains untested.

## 2026-11-16: System SRAM getters

Dolphin 2609a with OpenGL passed 149 checks with zero failures. The probe
checks seven getters against fixed SRAM buffer values and restores the buffer.
See the [report](docs/dolphin-runs/2026-11-16-sram-getters/README.md) for
evidence and limits. Physical Wii remains untested.

## 2026-11-16: Wii text configuration values

Dolphin 2609a with OpenGL passed 141 checks with zero failures. The probe
checks region, area, and video against an independent IOS file read. See the
[report](docs/dolphin-runs/2026-11-16-conf-text/README.md) for evidence and
limits. Physical Wii remains untested.

## 2026-11-16: Controller configuration records

Dolphin 2609a with OpenGL passed 137 checks with zero failures. The probe
checks registered and guest records, count limits, and in-memory restoration.
See the [report](docs/dolphin-runs/2026-11-16-conf-pads/README.md) for
evidence and limits. Physical Wii remains untested.

## 2026-11-16: Typed Wii configuration values

Dolphin 2609a with OpenGL passed 129 checks with zero failures. The probe
checks typed in-memory settings, nickname behavior, and parental error paths.
See the [report](docs/dolphin-runs/2026-11-16-conf-typed/README.md) for
evidence and limits. Physical Wii remains untested.

## 2026-11-16: Wii configuration values

Dolphin 2609a with OpenGL passed 120 checks with zero failures. The probe
checks configuration byte access, errors, nine getters, and in-memory
restoration. See the [report](docs/dolphin-runs/2026-11-16-conf-values/README.md)
for the earlier failed run and limits. Physical Wii remains untested.

## 2026-11-16: GX TEV selectors

Dolphin 2609a with Metal passed 283 checks with zero failures. The probe
checks constant selector and swap command words. The first run failed due to
uncleared shared selector fields. See the [report](docs/dolphin-runs/2026-11-16-gx-tev-selectors-final/README.md)
for both runs and their limits. Physical Wii remains untested.

## 2026-11-16: GX completion callbacks

Dolphin 2609a with Metal passed 281 checks with zero failures. The new
probe checks finish and token callbacks and completed-event waits. The runner
now enables EFB copies to RAM; the earlier texture-copy byte check passes with
the standard wrapper. See the [report](docs/dolphin-runs/2026-11-16-gx-completion/README.md)
for evidence and limits. Physical Wii remains untested.

## 2026-11-16: GX EFB texture copy

Dolphin 2609a with Metal and EFB copies to RAM enabled passed 277 checks.
The probe checks copied RGBA8 bytes and rendered pixels. The default-mode run
failed its byte check. See the [report](docs/dolphin-runs/2026-11-16-gx-texture-copy-ram/README.md)
for both runs and their limits. Physical Wii remains untested.

## 2026-11-16: GX texture coordinate commands

Dolphin 2609a with Metal passed 273 checks with zero failures. The new
checks cover manual texture scale, wrap, and bias command words. See the
[report](docs/dolphin-runs/2026-11-16-gx-texcoord-scale/README.md) for evidence
and limits. Physical Wii remains untested.

## 2026-11-16: GX TEV combiner commands

Dolphin 2609a with Metal passed 271 checks with zero failures. The new
check covers four TEV input and operation command words. See the [report](docs/dolphin-runs/2026-11-16-gx-tev-combiner/README.md)
for evidence and limits. Physical Wii remains untested.

## 2026-11-16: GX vertex descriptors

Dolphin 2609a with Metal passed 270 checks with zero failures. The new
checks cover descriptor state and list behavior. See the [report](docs/dolphin-runs/2026-11-16-gx-vertex-descriptors/README.md)
for evidence and limits. Physical Wii remains untested.

## 2026-11-16: GX textured rectangle

Dolphin 2609a with Metal passed 266 checks with zero failures. The new
probe checks two tiled RGBA8 textures with fixed EFB pixel values and checks
invalid inputs. See the [report](docs/dolphin-runs/2026-11-16-gx-textured-render/README.md)
for the run, logs, identities, and limits. Physical Wii remains untested.

## 2026-11-15: GX EFB color and depth checks

The rebuilt `video_probe` passed 67 checks with zero failures in Dolphin
2609a on macOS with Metal. Six captured pages were valid. New checks cover
`poke_argb`, `peek_argb`, `poke_z`, `peek_z`, and `poke_alpha_read` with fixed
color and depth values at distinct X/Y coordinates, replacement, and alpha
read mode changes. The runner now enables CPU EFB access explicitly.

With the same DOL and CPU access enabled, OpenGL passed 65 checks and failed
two depth-related checks. Those failures remain open. Earlier failed runs are
retained. See the [EFB report](docs/dolphin-runs/2026-11-15-gx-efb-metal/README.md)
for commands, hashes, logs, screenshots, and the controlled backend comparison.
This is Dolphin evidence only; physical Wii behavior remains untested.

## 2026-11-03: Wii FAT file and path probe

`wii_std_fs_probe` passed 99 checks in Dolphin 2609a on the private virtual
Wii SD card. It checked directory and path operations, file I/O, metadata,
attributes, timestamps, read-only access, remount persistence, and cleanup.
The DOL SHA-256 is
`51d1dc129173a4c427340fad52540bcb36f4fdd4fc05efddaa3c394e82ed226f`. This
does not validate physical Wii SD, USB, or GameCube card behavior. See
[`docs/dolphin-runs/2026-11-03-wii-std-fs-storage/README.md`](docs/dolphin-runs/2026-11-03-wii-std-fs-storage/README.md).

## 2026-11-03: storage runtime probe follow-up

The `runtime_probe` passed 63 checks in Dolphin 2609a with no failures. Its
new `get_stats_async` check confirms that the closed ISFS service returns
`ISFS_EINVAL`, preserves all seven output fields, and does not call the
callback. The controlled ISO image also passed both C and Rust file-operation
checks. This does not prove successful NAND operations or physical disc
behavior. See
[`docs/dolphin-runs/2026-11-03-isfs-get-stats-async-pass/README.md`](docs/dolphin-runs/2026-11-03-isfs-get-stats-async-pass/README.md).

## 2026-11-03: ISFS rename result and cleanup checks

The updated `runtime_probe` checks that sync and async rename results match
the file state. Dolphin 2609a returned `ISFS_EINVAL` for both calls. The source
files remained, destination paths stayed absent, and cleanup checks passed.
The full probe reported 87 passes and 1 failure. `format_async` removed its
marker file and directory, but its callback did not complete, so the final IOS
result remains unknown. The DOL SHA-256 is
`e6cd69a135e2fd730cb2bacda1de473e3ee54b71cc389c1a091e7fb1de6c06dd`. This
does not prove successful rename or physical Wii NAND behavior. See the
[run report](docs/dolphin-runs/2026-11-03-isfs-rename-state/README.md).

## 2026-11-03: ISO9660 file runtime probe

The earlier runtime probe passed 62 checks in Dolphin 2609a with no failures. Its
controlled in-memory image verified file lookup, open, read, seek, close,
stat, and root-directory change through both the C ISO mount and Rust
filesystem mount. The probe found and verified fixes for the devoptab device
name and valid negative pointer-shaped open results. This does not test a
physical disc or drive. See
[`docs/dolphin-runs/2026-11-03-iso9660-file-runtime-pass/README.md`](docs/dolphin-runs/2026-11-03-iso9660-file-runtime-pass/README.md).

## 2026-11-03: storage inventory and host-test audit

The media-aware `storage_probe` run passed in Dolphin 2609a with 97 checks and
0 failures. It captured 10 pages and no video frames. The private Dolphin
profile had no GameCube card image and no USB storage device. The probe checked
the expected no-card async mount result, verified the USB no-device result,
skipped operations that require those devices, and exercised the virtual Wii
SD path. This run does not verify card saves, USB transfers, disc reads, or
physical hardware. See
[`docs/dolphin-runs/2026-11-03-storage-probe-media-aware/README.md`](docs/dolphin-runs/2026-11-03-storage-probe-media-aware/README.md).

`cargo xtask check-inventory` passed and confirmed 3,387 API entries. The
current crate-role data places 15 runtime crates in the storage build group.
The generated API inventory has 604 entries in 14 of those packages, with no
entry classified `unverified` for implementation evidence. This count proves
source-evidence mapping only. It does not prove runtime behavior. The CARD and
DI runtime checks remain open; see the storage verification groups in
`docs/milestone2-storage.md`.

`cargo test -p ogc-card-metadata` passed 17 tests. `cargo test
-p ogc-usbstorage-lifecycle` passed 21 tests. These host tests check shared
CARD metadata and USB lifecycle logic. They do not exercise the target-only
storage backends or physical devices.

The `xtask` test harness now imports the exact `ogc-fat` shared source modules
for file transfer, media presence, rename transactions, sector caching, and
timestamps. This runs their existing tests on the host without copying the
logic or compiling the Wii-only backends. `cargo test --manifest-path
xtask/Cargo.toml --bin xtask` passed 107 tests, including 28 FAT shared-logic
tests. These results do not verify FAT device I/O or media behavior.

`LIBOGC_MAD_REFERENCE_MP3=[libogc-rs fixtures]/libmad-stereo-mpeg1.mp3
cargo xtask test-host` passed all 28 host-capable packages, the standalone
Rust suites, and the Python suites. The fixture SHA-256 is
`c1f5d2789060c3e3e1527ebd08c4a7777fb0ca55f4f46da720c919e518b9ae73`. The
first run stopped because this fixture variable was unset. The next run
reached the Python network tests but sandbox rules denied a loopback bind. The
final run used the approved local socket access and passed. This host suite
does not verify Wii IOS or physical storage devices.

The DI no-disc `dvd_probe` now compares the C ABI wrappers with the paired
Rust APIs for drive identification, support, disc ID, cover status,
configuration, copyright, disc key, physical data, BCA, and report-key calls.
The final Dolphin 2609a run passed 119 checks with 0 failures. It had no disc,
so it does not validate data reads from physical media. Two consecutive
`DI_GetError` calls returned different non-sentinel values, while both
returned success; the probe checks each call and does not require the values
to match. See
[`docs/dolphin-runs/2026-11-03-di-wrapper-parity-final/README.md`](docs/dolphin-runs/2026-11-03-di-wrapper-parity-final/README.md).

`cargo xtask check-group storage` passed for all 15 Wii runtime crates.
Clippy passed with warnings denied for the two host-testable packages:
`cargo clippy -p ogc-card-metadata -p ogc-usbstorage-lifecycle --all-targets
-- -D warnings`.

The combined command `cargo test -p ogc-card-metadata -p ogc-fat -p
ogc-filesystem -p iso9660 -p ogc-usbstorage-lifecycle` failed before tests ran.
Cargo attempted to build target-only Wii dependencies for the host, which
stopped at their PowerPC target guards. This result does not invalidate the
two separately passing host-test suites.

The latest storage probe DOL build did not run in Dolphin. Dolphin 2609a
aborted on `--version` before launch; the crash report records `SIGABRT` in
Qt's `qDetectCpuFeatures` initializer. The two CARD launch attempts and their
DOL identities are recorded in `docs/dolphin-runs/2026-11-03-storage-api-audit/`
and `docs/dolphin-runs/2026-11-03-storage-card-inventory-zero/`. No new
Dolphin or hardware result was collected in this audit. Diagnostic retries
with the offscreen Qt platform did not start: the bundle has only the Cocoa
platform plugin. The ARM64 retry still reported the missing `neon` feature.
The x86_64 retry still failed to connect to the macOS pasteboard. Launching
the app through LaunchServices also returned `kLSNoExecutableErr` even though
the signed app bundle and its executable are present. These checks do not
provide runtime evidence.

## 2026-11-03: FAT SD API probe and devoptab fix

The focused `fat_sd_probe` passed all 21 checks in Dolphin 2609a. It mounted
the private virtual FAT32 SD image, checked the SD insertion and mount state,
compared the C and Rust volume labels, created and removed a temporary file,
checked file seek and truncate results, set and restored a DOS attribute, and
checked the C FAT init, mount, and unmount exports. Both GameCube SD Gecko FAT
mount calls returned `DeviceUnavailable` because this Dolphin setup has no EXI
SD adapter. That result checks the no-device path. It does not verify a
physical SD Gecko, non-virtual Wii SD transport, or disk persistence outside
the private profile.

The probe found that the FAT devoptab stored the colon-terminated lookup key
(`sd:`) as its registered device name. `FindDevice("sd:")` expects the bare
name (`sd`), so both `fatInit` and `fatInitDefault` returned false even though
the mount remained online. The mount now keeps a bare devoptab name and a
separate colon-terminated lookup key. The probe checked direct path lookup and
both init exports after this change.

The repository base was `caeaa31`; the run used a dirty worktree containing
the FAT fix and probe. The DOL SHA-256 was
`2a93ae09e5b67fdfbc1735456edf9d152cc9a9b354277c059c89597ad628ce43`.
The command was `cargo xtask dolphin-validate --no-build --probe fat_sd_probe
--artifact-dir docs/dolphin-runs/2026-11-03-fat-sd-final --dolphin
[Dolphin executable]`. See the
[report](docs/dolphin-runs/2026-11-03-fat-sd-final/suite.json) and
[probe log](docs/dolphin-runs/2026-11-03-fat-sd-final/fat_sd_probe/probe.log).
The two physical GameCube SD Gecko mount checks remain open in the
[hardware register](docs/hardware-api-validation.csv).

## 2026-11-03: Wii SD interface probe

The focused `wiisd_probe` calls the registered Wii SD interface callbacks for
startup, insertion state, sector-zero reads, zero-sector writes, and shutdown.
Dolphin 2609a passed all 9 checks with no failures. The runner used a private
profile with its virtual Wii SD card enabled. The zero-sector write uses an
unaligned buffer so the callback skips the data-command loop; it sends no data
command and leaves the buffer unchanged. This does not test a non-zero sector
write or physical Wii SD hardware. The repository base was `609c0ae`; the DOL
was built with the probe changes in a dirty worktree. Its SHA-256 was
`7d95e5e9446de29913a52d140570ad59a1af543072fe46dbca72374f31297439`.
The command was `cargo xtask dolphin-validate --no-build --probe wiisd_probe
--artifact-dir docs/dolphin-runs/2026-11-03-wiisd --dolphin
[Dolphin executable]`. See the
[report](docs/dolphin-runs/2026-11-03-wiisd/suite.json) and
[probe log](docs/dolphin-runs/2026-11-03-wiisd/wiisd_probe/probe.log).
Physical Wii SD startup and read behavior remain open in the
[hardware register](docs/hardware-api-validation.csv).

## 2026-11-03: Wii SD virtual-card write round trip

The Dolphin-only section in `wiisd_probe` now writes a known pattern to sector
zero of the runner's private virtual SD card, reads it back, restores the
original sector, and verifies the restored bytes. Dolphin 2609a passed 12
checks with no failures. The DOL SHA-256 is
`dd4be0b0ec2ec7b88d2637685b5e7e7bc4cd5a6b3a4f413a38afb2c07c6959a8`.
This run verifies the emulated write path and restoration only. It does not
prove physical SD transport or physical-card data integrity. See the
[Dolphin report](docs/dolphin-runs/2026-11-03-wiisd-write-roundtrip/README.md).

## 2026-11-03: Wii SD transfer and no-card probes

The focused `wiisd_probe` passed 15 checks in Dolphin 2609a with the virtual
Wii SD card enabled. It wrote and read back nine sectors through the
unaligned-buffer bounce path, then restored and verified the original data.
A separate run with the virtual card disabled passed 10 checks: reads and
writes failed, read data stayed unchanged, and shutdown/restart kept the
interface closed. These runs verify Dolphin behavior only. See the
[multi-sector report](docs/dolphin-runs/2026-11-03-wiisd-multisector/README.md)
and [no-card report](docs/dolphin-runs/2026-11-03-wiisd-no-card/README.md).
The [Wii SD API audit](docs/dolphin-runs/2026-11-03-ogc-wiisd-api-audit.md)
maps all five public APIs to the saved runs and records that the no-card
summary has no raw per-check log.

## 2026-11-03: ISO9660 C ABI probe update

The runtime probe now calls the exported `ISO9660_Mount`,
`ISO9660_GetVolumeLabel`, and `ISO9660_Unmount` functions directly. It checks
null arguments, rejected media reads, the fixed volume-label bytes, and
unmount cleanup. Dolphin 2609a passed all 41 runtime-probe checks, including
five ISO9660 checks, with no failures. The runner used a private profile and a
copy of the Wii NAND. The run command was `cargo xtask dolphin-validate
--no-build --probe runtime_probe --artifact-dir
docs/dolphin-runs/2026-11-03-iso9660-c-abi --dolphin
[Dolphin executable]`. The DOL SHA-256 was
`141586a156931ad96fe445c125dd1dd7f68011c5a6b8e25f2b3acbae2dac8b02`; the
source revision was `982b3f4`. The run used the Intel Dolphin slice because
the native slice stopped at Qt's NEON check. The temporary launcher used for
the run is archived as [dolphin-intel-wrapper.sh](docs/dolphin-runs/2026-11-03-iso9660-c-abi/dolphin-intel-wrapper.sh).
See the
[report](docs/dolphin-runs/2026-11-03-iso9660-c-abi/suite.json) and
[probe log](docs/dolphin-runs/2026-11-03-iso9660-c-abi/runtime_probe/probe.log).
The disc interface reads a controlled in-memory ISO image. This checks the
production mount code and C ABI, but it does not test a physical optical drive.
The build used `cargo xtask build-dol ogc-system-probe --bin runtime_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/runtime_probe.dol` with the external fixture paths
recorded in `docs/dependencies.md`. The fixture was
`[libmad-rs source]/test-data/layer3/libmad-stereo-mpeg1.mp3`
(SHA-256 `c1f5d2789060c3e3e1527ebd08c4a7777fb0ca55f4f46da720c919e518b9ae73`).

## 2026-11-03: USB storage facade no-device checks

The focused USB storage DOL passed 28 checks in Dolphin 2609a. Seventeen
`ogc-usbstorage` APIs now have direct evidence: no-device initialization and
cleanup, raw-to-safe error mapping, null-handle rejection, default flush, and
the DVD query. Failed open returned `-6` and left the handle closed with no
buffers. The probe made no sector writes. The DOL SHA-256 was
`fbe8aabb289e0de13037dced3d3f702644bbefde651beea3a8fc86eafdc601dd`. The run
used source revision `4ecca92` plus the probe changes in this batch, a private
Dolphin profile, and a copy of the Wii NAND. See the
[report](docs/dolphin-runs/2026-11-03-usbstorage-facade-final/suite.json) and
[probe log](docs/dolphin-runs/2026-11-03-usbstorage-facade-final/usbstorage_capacity_probe/probe.log).
This run did not have a physical USB storage device. It does not test a live
USB transport. `flush` and `try_flush` remain open because their contract needs
a valid mounted handle. Build with `cargo xtask build-dol ogc-system-probe
--bin usbstorage_capacity_probe --probe-features dolphin-automation --no-dev
--output target/xtask/probes-dolphin/usbstorage_capacity_probe.dol` and the
fixture variables recorded in `docs/dependencies.md`. Run with `cargo xtask
dolphin-validate --no-build --probe usbstorage_capacity_probe --artifact-dir
docs/dolphin-runs/2026-11-03-usbstorage-facade-final --dolphin
docs/dolphin-runs/2026-11-03-iso9660-c-abi/dolphin-intel-wrapper.sh`.

## 2026-11-02: AESND voice controls and cycle checks

The focused AESND DOL ran in Dolphin 2609a with a private profile and copied
NAND. It reported 100 passes and no failures. The DOL SHA-256 was
`f1a880317ff563bb70dba052105ec862e4d104402ebe67a1ecd72a6e7d16992c`.
The build used revision `479981a` and the probe changes in this batch. See the
[report](docs/dolphin-runs/2026-11-02-aesnd-delay-drain/suite.json). HBC was
not under test.

The probe checks buffer replacement, mute, format, frequency, delay, loop, and
stream behavior through wrapper and backend calls where applicable. It checks
PCM output, silence, callbacks, and playback duration. The private DSP cycle
methods are checked using the same source compiled into the DOL; that check
does not observe the live callback's internal state. All 23 remaining AESND
inventory entries now have accepted evidence. A separate application build has
played audible sound effects on Wii hardware; the individual API checks in this
audio batch use Dolphin or host tests and have not run on Wii hardware.

Two earlier runs failed both delay checks. The diagnostic run recorded one
matching output buffer during each early window. The final run drains four
frames before measuring; its following twelve-frame window had zero matches,
and matching output arrived later. The failed reports remain in
`docs/dolphin-runs/2026-11-02-aesnd-timing` and
`docs/dolphin-runs/2026-11-02-aesnd-delay-diagnostic`.

Build with `cargo xtask build-dol ogc-system-probe --bin aesnd_native_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/aesnd_native_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe aesnd_native_probe --timeout-seconds 180
--artifact-dir docs/dolphin-runs/2026-11-02-aesnd-delay-drain`.

## 2026-11-02: AESND wrapper and callback checks

The AESND native DOL ran in Dolphin 2609a with a private profile and copied
NAND. It reported 85 passes and no failures. The DOL SHA-256 was
`20dfd70155a9b52bfcbb00ce90af817fa3b685970f57f4d3c229871bf0920339`.
The build used revision `677d38f` and the AESND probe changes in this batch.
The [report](docs/dolphin-runs/2026-11-02-aesnd-callbacks/suite.json) and
probe log record the run. HBC was not under test.

The checks cover callback registration and delivery, known DSP output, wrapper
volume, stop, voice slot reuse, DSP usage, and owned buffer replacement. They
add evidence for 22 inventory entries. Seven `aesnd` and 16 `aesnd-sys`
entries remain unverified. The run does not prove physical Wii audio or every
setter and error path. The full probe build required an unavailable libmad
fixture; the focused AESND DOL was built separately and run with `--no-build`.

Build with `cargo xtask build-dol ogc-system-probe --bin aesnd_native_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/aesnd_native_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe aesnd_native_probe --artifact-dir
docs/dolphin-runs/2026-11-02-aesnd-callbacks`.

## 2026-11-02: UI canvas clipping checks

Host tests exercise the production clipped canvas for fill and text calls,
including partial overlap, no overlap, and backend errors. The UI inventory
now has evidence for all 66 entries. The GX rendering backend still needs
pixel evidence. An experimental video probe in Dolphin 2609a reported 52
passes and one failure: both rendered pixels and a control EFB poke read back
as black. The DOL SHA-256 was
`e01937c69728e569e1602d7f9e251f002c4b3a117a8334dafdb08cc8ac1f03a6`.
The [report](docs/dolphin-runs/2026-11-02-ui-canvas-poke/suite.json) records
the run. The exploratory probe and runner changes were not retained. This
result does not establish whether GX drawing or Dolphin EFB readback failed.
Physical Wii drawing remains untested.

## 2026-11-02: UI canvas evidence review

The existing [Dolphin video run](docs/dolphin-runs/2026-11-02-gx-texconv/video_probe/probe.log)
passed the GX canvas dimension and validation check. It calls `from_video_mode`,
`new`, and `size`; the evidence registry now records those calls. At that time the two Canvas
drawing trait methods remained unverified. A new Dolphin attempt stopped before
the probe: Dolphin aborted during its version check and reported that its Qt
build requires NEON. The drawing behavior and physical Wii behavior remain open.

## 2026-11-02: GX RGB565 conversion in Dolphin

The video probe checks two RGB565 tiles using fixed expected bytes, the
1024-byte source stride, partial dimensions, a negative width, and output
sentinels. The DOL ran in Dolphin 2609a with 52 passes and no failures. Its
SHA-256 was `f26d092530bf92f317f1444fdef380f4d377bdae8120de2e307e533279053374`.
The build used revision `fde546b` and the probe change in this batch. The
runner used a private profile and copied Wii NAND. HBC was not under test.
The [report](docs/dolphin-runs/2026-11-02-gx-texconv/suite.json) records the
run. Texture rendering and physical Wii behavior remain untested.

Build with `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir
docs/dolphin-runs/2026-11-02-gx-texconv`.

## 2026-11-02: GX texture buffer sizes in Dolphin

The video probe checks fixed texture sizes for I4, I8, RGB565, and RGBA8
across tile boundaries and mip levels. The DOL ran in Dolphin 2609a with 51
passes and no failures. Its SHA-256 was
`55c45b38c6cc9137babb5333a4d537af414605b1564f64d63eede345a9c00924`.
The build used revision `8860d0e` and the probe change in this batch. The
runner used a private profile and copied Wii NAND. HBC was not under test.
The [report](docs/dolphin-runs/2026-11-02-gx-texture-sizes/suite.json)
records the run. These checks do not establish texture rendering or physical
Wii behavior.

Build with `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir
docs/dolphin-runs/2026-11-02-gx-texture-sizes`.

## 2026-11-02: GX perspective fog table in Dolphin

The video probe checks ten fixed perspective fog adjustment values and the
null input handling. The DOL ran in Dolphin 2609a with 50 passes and no
failures. Its SHA-256 was
`fa5b0236ab1b8c3afae18ae01bd9f3c1f44ebc274ac854f924450eacca112518`.
The build used revision `1541644` and the probe change in this batch. The
runner used a private profile and copied Wii NAND. HBC was not under test.
The [report](docs/dolphin-runs/2026-11-02-gx-fog-perspective/suite.json)
records the run. Fog rendering and physical Wii behavior remain untested.

Build with `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir
docs/dolphin-runs/2026-11-02-gx-fog-perspective`.

## 2026-11-02: GX fog adjustment table in Dolphin

The video probe checks ten fixed orthographic fog adjustment values and
verifies that zero width leaves the table unchanged. The DOL ran in Dolphin
2609a with 49 passes and no failures. Its SHA-256 was
`fbe17609fccbf7b711f56ceff9803f3e929168c0e3a964022b417e73f27c61be`.
The build used revision `ce2ef2c` and the probe change in this batch. The
runner used a private profile and copied Wii NAND. HBC was not under test.
The [report](docs/dolphin-runs/2026-11-02-gx-fog/suite.json) records the run.
The check examines the table. Fog rendering and physical Wii behavior remain
untested.

Build with `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir
docs/dolphin-runs/2026-11-02-gx-fog`.

## 2026-11-02: Wii-target probe Clippy cleanup

The Wii-target `ogc-system-probe` library and its dependencies passed Clippy
with `-D warnings` and the `dolphin-automation` feature. The host default
packages also passed Clippy with `-D warnings`, formatting, and their tests.
The USB lifecycle host suite passed 21 tests. The source audit passed with
three existing tracked debt entries. The completeness audit reported 2,218
APIs without accepted exact evidence.

The cleanup changes two Rust API signatures. USB bulk `begin` now returns
`PendingCompletion` instead of `()` for a pending completion. Diagnostic
`SiFaultStep::new` now accepts the payload length and bytes as a tuple.
Callers must update these arguments and error types. Other changes preserve
the control flow and the arena probe's direct evidence calls.

The [arena probe](docs/dolphin-runs/2026-11-02-arena-lint/suite.json) ran in
Dolphin 2609a with 11 passes and no failures. Its DOL SHA-256 was
`ca62557b6ae49e513070be93d8b3608d28975a6171b921e412685ab17b3e24f4`.
The [PAD state probe](docs/dolphin-runs/2026-11-02-pad-clippy/suite.json) ran
with 61 passes and no failures. Its DOL SHA-256 was
`c2f87f0666893db690bb499ae4c590e64a8fa98887a6db7217a0b29c8c4a55ea`.
Both used private profiles, copied Wii NAND, revision `14400cd`, and the
uncommitted changes in this batch. HBC was not under test. These runs do not
establish physical Wii behavior.

## 2026-11-02: GX spotlight modes in Dolphin

The video probe checks the cosine, cosine-squared, sharp, and two ring
spotlight modes at 90 degrees against fixed coefficients. The DOL ran in
Dolphin 2609a with 48 passes and no failures. Its SHA-256 was
`47f48cf99d9423d530d3c5250f6a5a19624114a1777216312761c61e42ce832a`.
The build used revision `cdf9fc1` and the probe change in this batch. The
runner used a private profile and copied Wii NAND. HBC was not under test.
The [report](docs/dolphin-runs/2026-11-02-gx-spot-modes/suite.json) records
the run. The checks inspect an in-memory light object. Rendered lighting and
physical Wii behavior remain untested.

Build with `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir
docs/dolphin-runs/2026-11-02-gx-spot-modes`.

## 2026-11-02: GX overscan and probe lint

The video probe checks interlaced and progressive overscan, in-place output,
preservation of sample data, and rejection of zero source height. The DOL ran
in Dolphin 2609a with 47 passes and no failures. The final DOL SHA-256 was
`1293f7dbff4bfb958d1c5ab3aefa13c97d877134d0334c887e8f1e6852a05a3c`.
The build used revision `9c7a3cd` and the probe changes in this batch. The
runner used a private profile and copied Wii NAND. HBC was not under test.
See the [report](docs/dolphin-runs/2026-11-02-gx-overscan-lint/suite.json).
The earlier [run](docs/dolphin-runs/2026-11-02-gx-overscan/suite.json) also
passed. Physical Wii behavior remains untested.

Build with `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir
docs/dolphin-runs/2026-11-02-gx-overscan-lint`.

## 2026-11-02: GX specular light in Dolphin

The video probe checks explicit and computed specular directions and the
zero half-angle case. The DOL ran in Dolphin 2609a with 46 passes and no
failures. Its SHA-256 was
`62e88fbcda7bbb4319ae1a1f442e47ae99b7aa72276b7c1623d80c522fc993c5`.
The build used revision `1702da0` and the probe change in this batch. The
runner used a private profile and copied Wii NAND. HBC was not under test.
The [report](docs/dolphin-runs/2026-11-02-gx-specular/suite.json) records the
run. The checks inspect an in-memory object. Rendered lighting and physical
Wii behavior remain untested.

Build with `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir
docs/dolphin-runs/2026-11-02-gx-specular`.

## 2026-11-02: GX light attenuation in Dolphin

The video probe checks gentle, medium, and steep distance attenuation,
invalid distance, and flat spotlight cutoff and rejection. It checks an
in-memory light object. Rendered lighting and physical Wii behavior remain
untested. The DOL ran in Dolphin 2609a with 45 passes and no failures. Its
SHA-256 was `3aec8348add7ed5dab7bf90e47d8265e0b284e03b965e956f74c402c25c4caab`.
The build used revision `d287dd8` and the probe change in this batch. The
runner used a private profile and a copy of the configured Wii NAND. HBC was
not under test. The [report](docs/dolphin-runs/2026-11-02-gx-falloff/suite.json)
records the configuration and result.

Build with `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir
docs/dolphin-runs/2026-11-02-gx-falloff`.

## 2026-11-02: GX light object in Dolphin

The video probe checks light position, negated direction, color, and both
attenuation coefficient groups. It verifies that updating attenuation preserves
position and direction. The DOL ran in Dolphin 2609a with 43 passes and no
failures. Its SHA-256 was
`fdad8f4853efe8d69e0c28808b11da4cd72aa85d821f00a5a97c6423206a376d`.
The build used revision `0109bb9` and the uncommitted probe change in this
batch. The runner used a private profile and a copy of the configured Wii
NAND. HBC was not under test. The [report](docs/dolphin-runs/2026-11-02-gx-light/suite.json)
contains the run configuration and results. These checks inspect an in-memory
object. Rendered lighting and physical Wii behavior remain untested.

Build with `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir
docs/dolphin-runs/2026-11-02-gx-light`.

## 2026-11-02: GX texture regions and palette in Dolphin

The video probe checks cache and preload region fields against the C packed
layout, preservation of reserved bytes, palette region fields, and palette
format masking. Before the fix, three checks failed: cache region layout,
preload region layout, and palette format masking. The [before report](docs/dolphin-runs/2026-11-02-gx-regions-before/suite.json)
records 39 passes and three failures; DOL SHA-256
`de5c6711341fdbb9f5739713e6c93f63dcd8d21f705c27d535a2c125bb8e16b3`.

The production GX code now writes the two cache flags at their C byte offsets,
preserves the adjacent size and reserved fields, and masks the palette format
to two bits. The [after report](docs/dolphin-runs/2026-11-02-gx-regions-after/suite.json)
records 42 passes and no failures; DOL SHA-256
`95d2e8dbcab4164bc21df982130e57ce408ae391cbdd263d2afca3564f68b844`.
The final capture was inspected. Both DOLs used Dolphin 2609a, a private
profile, a copy of the configured Wii NAND, and revision `75d7f06` with the
uncommitted changes in this batch. HBC was not under test. Transcripts,
transport data, logs, and captures are retained with the reports. The copied
profiles remain local. The checks inspect descriptors and do not establish
texture transfer or physical Wii behavior.

Build each DOL with `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run with `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir <run-directory>`.
`cargo test --manifest-path tests/ogc-gx-host-tests/Cargo.toml` passed five
host tests after the fix. The evidence registry records the five directly
called region and palette APIs.
`cargo xtask check-group hardware` also passed target compilation for six
hardware packages; compilation is not target execution.
The source audit passed with three existing tracked debt entries. The
completeness audit reported 2,230 APIs without accepted exact evidence.

## 2026-11-02: GX indexed textures and LOD in Dolphin

The video probe checks both indexed texture initializers, palette selection,
grouped level-of-detail initialization, edge LOD, and LOD bias. It verifies
fixed register words from the C field layout, including minimum and maximum
LOD clamps. The six directly called APIs are in the evidence registry. The
probe inspects in-memory descriptors; it does not submit texture data to GX or
verify rendered output.

The DOL ran in Dolphin 2609a with 38 passes and no failures. Its SHA-256 was
`2901bee5ff5feb70cdaff1e6ed79ffaec5ec1433c19c7c15412fa33efcb84d4c`.
The build used revision `3c1946f` and the uncommitted video probe change in
this batch. The runner used a private profile and a copy of the configured Wii
NAND. HBC was not under test. The [report](docs/dolphin-runs/2026-11-02-gx-indexed/suite.json),
[transcript](docs/dolphin-runs/2026-11-02-gx-indexed/video_probe/probe.log),
transport data, logs, and captures record the run. The final capture was
inspected and shows the passing summary. The copied profile remains local.

Build: `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run: `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir
docs/dolphin-runs/2026-11-02-gx-indexed`. The checks do not establish physical
Wii behavior or texture rendering.
The source audit passed with three existing tracked debt entries. The
completeness audit reported 2,235 APIs without accepted exact evidence.

## 2026-11-02: GX texture descriptor queries in Dolphin

The video probe checks image and user-data pointers, mipmap state, filters,
level of detail, and the individual and grouped descriptor queries. The
three new texture checks passed in each run. They use aligned in-memory image
buffers and do not submit the images to GX; they do not establish rendered
texture or physical Wii behavior. Twelve directly called APIs were added to
the evidence registry.

The overall video probe did not pass: each run reported 35 passes and one
failure, `video framebuffer register readback`. The [first run](docs/dolphin-runs/2026-11-02-gx-texture/suite.json)
and [repeat](docs/dolphin-runs/2026-11-02-gx-texture-repeat/suite.json) used
the same DOL, SHA-256 `32e2f8f21fe7830690d01a43184a4cea510c27202fa89a859de00c8b1756819e`.
The [diagnostic run](docs/dolphin-runs/2026-11-02-gx-texture-diagnostic/suite.json)
used DOL SHA-256 `c99f42af1d207b98b4c3b202ef253455f8ad9f8f43dade5438c34145a7c9b174`.
The diagnostic build added register logging only. All runs used Dolphin 2609a,
private profiles, a copy of the configured Wii NAND, and revision `151cc35`
with the uncommitted video probe changes in this batch. HBC was not under test.
The diagnostic final capture was inspected and shows the failed summary.

In the diagnostic run the expected framebuffer was `0x809712a0`; the top VI
registers were `0x0084:0x52a0`. The page-capture marker identifies its buffer
as `0x808452a0`, whose physical address matches those register values. The
page logger changed the displayed framebuffer at a page boundary between
video initialization and the readback. The capture code now restores the
framebuffer that was displayed before capture. The same video probe then
passed all 36 checks, including the framebuffer readback, with DOL SHA-256
`c722130242fd2ae15786bd636d3f6cfd310cb0af2e2b95d8f9bb03e4ebb7eb42`;
see the [passing report](docs/dolphin-runs/2026-11-02-gx-texture-restored/suite.json).
The shared capture path also passed the runtime probe with 40 checks; its DOL
SHA-256 was `9aa2607e86666a50d4cf2f98bc446b858be34e0b97757fcab6c037fb6e6c3b87`.
See its [report](docs/dolphin-runs/2026-11-02-page-capture-runtime/suite.json).
The passing video capture was inspected. These runs verify the reported paths
in Dolphin, not every page-capture state or physical Wii behavior.
Reports, transcripts, transport bytes, logs, and captures are retained in the
three run directories. The copied profiles remain local.

Build: `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Each run used `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir <run-directory>`.
The source audit passed with three existing tracked debt entries. The
completeness audit reported 2,241 APIs without accepted exact evidence.

## 2026-11-02: GX FIFO metadata in Dolphin

The video probe now verifies the FIFO base, size, initial count, high and low
watermarks, and rejection of a short FIFO initialization. It checks the
watermark bytes against the C `__gxfifo` layout and verifies that adjacent
fields remain unchanged. It also reads both values of the wrap flag from an
isolated FIFO object. The flag is set in the object for that check; this does
not establish that graphics hardware produced a FIFO wrap. The evidence
registry records the four directly called APIs.

The DOL ran in Dolphin 2609a with 33 passes and no failures. Its SHA-256 was
`f2a235b588e78a96633edc299925bc5e915fe323e5ad20000d50781baa16cb56`.
The build used revision `2e492ee` and the uncommitted video probe change in
this batch. The runner used a private profile and a copy of the configured Wii
NAND. HBC was not under test. The [report](docs/dolphin-runs/2026-11-02-gx-fifo/suite.json),
[transcript](docs/dolphin-runs/2026-11-02-gx-fifo/video_probe/probe.log),
transport data, logs, and captures record the run. The final capture was
inspected and shows the passing summary. The copied profile remains local.

Build: `cargo xtask build-dol ogc-system-probe --bin video_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/video_probe.dol`. Run: `cargo xtask
dolphin-validate --no-build --probe video_probe --artifact-dir
docs/dolphin-runs/2026-11-02-gx-fifo`. The checks do not establish physical
Wii behavior or hardware FIFO wrap and watermark interrupt behavior.
The source audit passed with three existing tracked debt entries. The
completeness audit reported 2,253 APIs without accepted exact evidence.

## 2026-11-02: HCI event parsing in Dolphin

The runtime probe calls the HCI event parser with fixed command completion,
command status, connection, disconnection, unknown, and malformed event
packets. It verifies decoded fields, declared-length truncation, and the
handling of extra bytes. The evidence registry records this exact parser API.

The DOL ran in Dolphin 2609a with 40 passes and no failures. Its SHA-256 was
`aa5c564f7f472f8f24128e132ccdd7ac44440a859f5be2d17ae1c4d1e08660e0`.
The build used revision `a2da667` and the uncommitted runtime probe changes in
this batch. The runner used a private profile and a copy of the configured Wii
NAND. HBC was not under test. The [report](docs/dolphin-runs/2026-11-02-hci-events/suite.json),
[transcript](docs/dolphin-runs/2026-11-02-hci-events/runtime_probe/probe.log),
transport data, logs, and captures record the run. The final capture was
inspected and shows the passing summary. The copied profile remains local.

Build: `cargo xtask build-dol ogc-system-probe --bin runtime_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/runtime_probe.dol`. Run: `cargo xtask
dolphin-validate --no-build --probe runtime_probe --artifact-dir
docs/dolphin-runs/2026-11-02-hci-events`. These checks do not exercise a
Bluetooth transport or establish physical Wii or controller behavior.
The source audit passed with three existing tracked debt entries. The
completeness audit reported 2,257 APIs without accepted exact evidence.

## 2026-11-02: Bluetooth packet parsing in Dolphin

The runtime probe now calls the ACL, L2CAP packet, L2CAP signal, signal
payload, signal iterator, and HIDP parsers with independent fixed bytes. It
checks decoded fields, every truncated header and payload prefix, an empty
HIDP packet, two consecutive signals, and preservation of the iterator input
after an error. The evidence registry records these six exact APIs. It also
records five response and reject builders that the existing probe directly
checks with fixed output bytes, short buffers, and invalid handles.

The DOL ran in Dolphin 2609a with 37 passes and no failures. Its SHA-256 was
`f7308607ad258fd8f07869970d3a9ad43cc5eb0dd8a8e19de5e4f5adb5bc98b0`.
The build used revision `f5de973` and the uncommitted runtime probe change in
this batch. The runner used a private profile and a copy of the configured Wii
NAND. HBC was not under test. The [report](docs/dolphin-runs/2026-11-02-bt-parser/suite.json),
[transcript](docs/dolphin-runs/2026-11-02-bt-parser/runtime_probe/probe.log),
transport bytes, logs, and captures record the run. The final capture was
inspected and shows the passing summary. The copied profile remains local.

Build: `cargo xtask build-dol ogc-system-probe --bin runtime_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/runtime_probe.dol`. Run: `cargo xtask
dolphin-validate --no-build --probe runtime_probe --artifact-dir
docs/dolphin-runs/2026-11-02-bt-parser`. These packet checks do not exercise a
Bluetooth transport or establish physical Wii or controller behavior.
The source audit passed with three existing tracked debt entries. The
completeness audit reported 2,258 APIs without accepted exact evidence.

## 2026-11-02: Memory-card metadata helpers in Dolphin

The bus probe calls the eight `ogc-card-sys` banner, icon format, icon speed,
and icon and comment address helpers directly. It checks fixed bit patterns,
preservation of adjacent fields, the first and last icon, an out-of-range
index, null inputs, and distinct address values. It uses an in-memory
`CardStat` and does not write to a memory card. The evidence registry records
the exact calls; it does not establish card persistence or physical hardware
behavior.

The DOL ran in Dolphin 2609a with 16 passes and no failures. Its SHA-256 was
`e66ac5f9bee92668b05dcc6285e362250ccd95c4f8298047628d565a38964f36`.
The build used revision `97eadf3` and the uncommitted bus probe change in this
batch. The runner used a private profile and a copy of the configured Wii
NAND. HBC was not under test. The [report](docs/dolphin-runs/2026-11-02-card-metadata/suite.json),
[transcript](docs/dolphin-runs/2026-11-02-card-metadata/bus_probe/probe.log),
transport bytes, logs, and page captures record the run. The final capture was
inspected and shows the passing summary. The private profile remains local.

Build: `cargo xtask build-dol ogc-system-probe --bin bus_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/bus_probe.dol`. Run: `cargo xtask dolphin-validate
--no-build --probe bus_probe --artifact-dir
docs/dolphin-runs/2026-11-02-card-metadata`.
The refreshed inventory reports 2,269 entries without accepted exact API
evidence. The source audit passed with three existing tracked debt entries;
the completeness audit failed on those 2,269 entries.

## 2026-11-02: Arena boundary and allocation probes in Dolphin

The arena probe now tests `get_arena1_lo`, `get_arena1_hi`,
`get_arena2_lo`, and `get_arena2_hi` after changing both bounds within the
original free arena. It checks the reported size and restores both bounds
before it checks them again. It also calls `alloc_arena1_mem_lo` and
`alloc_arena2_mem_lo` with two alignments, including a 0x31-byte allocation
whose end requires alignment. The expected addresses are calculated without
the production allocation helper. These six exact APIs now have entries in
the evidence registry. The existing host evidence for the setter and size
APIs remains in that registry.

The focused DOL ran in Dolphin 2609a with 11 passes and no failures. Its
SHA-256 was `17f56683c8b0cd05bc1d55ecc496257f51d535efcc25c79741b5c910aa565de0`.
The build used revision `5a19cba` and the uncommitted arena probe change in
this batch. It used a private profile and a copy of the configured Wii NAND;
HBC was not under test. The [suite report](docs/dolphin-runs/2026-11-02-arena-bounds/suite.json),
[transcript](docs/dolphin-runs/2026-11-02-arena-bounds/arena_probe/probe.log),
transport bytes, logs, and page captures record the result. The final captured
page was inspected and shows the passing summary. The copied profile is local.

Build: `cargo xtask build-dol ogc-system-probe --bin arena_probe
--probe-features dolphin-automation --no-dev --output
target/xtask/probes-dolphin/arena_probe.dol`. Run: `cargo xtask dolphin-validate
--no-build --probe arena_probe --artifact-dir
docs/dolphin-runs/2026-11-02-arena-bounds`. The Dolphin run does not establish
physical Wii behavior or allocation behavior outside the cases in this probe.
The refreshed inventory has 2,277 entries without accepted exact API evidence;
the six entries in this batch were previously unverified.

## 2026-11-02: Dolphin API probe baseline and arena checks

The registered Dolphin suite ran 30 probes from revision
`8de76a4cc4a340cf436feeb6a56a6db47ef5f4c7`, using Dolphin 2609a. It
reported 23 passes, five probe failures, one timeout, and one crash. The
[suite report](docs/dolphin-runs/2026-11-02-baseline/suite.json) records each
DOL SHA-256, command arguments, result, and evidence path. The runner used
private profiles, copies of the configured Wii NAND, USB Gecko logging, and
emulated SD media. HBC was not under test. The baseline DOLs were built before
the arena probe change in this batch.

The failed probes were `libmad_probe` (PCM checksums and probe logging/timing),
`callback_probe` (power callback dispatch), `network_probe` (socket opens),
`font_probe` (second initialization), and `storage_probe` (argument handoff,
USB media, and SD file operations). `sound_probe` timed out after audio
register and timing failures; `debugger_probe` crashed. See the individual
results, transcripts, transport data, Dolphin logs, and page captures under
the suite directory. These failures remain open; they do not identify a cause
on their own. The private profiles and writable SD images remain local and are
not tracked. The final storage and Wii std filesystem SD image SHA-256 values
were `e519dc22ae640559de7109bccedb9b5755c28304a4c8f6d756096741e8ebfc56`
and `b433d515edae3b200ffe51729a91a0faaa6e496e7e5cc63e3a753adc2f664ebb`,
respectively.

The arena probe now checks both reported arena sizes against the captured
bounds and calculates allocation expectations independently of the production
allocation helper. The updated DOL ran with nine passes and no failures; its
SHA-256 was `e93fe21ee54889af8a7f891f430011339337fb4bd23565627a7f877d3c5648c3`.
See its [suite report](docs/dolphin-runs/2026-11-02-arena/suite.json) and
[transcript](docs/dolphin-runs/2026-11-02-arena/arena_probe/probe.log).

Builds used the reference MP3 fixture at
`[libmad-rs source]/test-data/layer3/libmad-stereo-mpeg1.mp3`,
SHA-256 `c1f5d2789060c3e3e1527ebd08c4a7777fb0ca55f4f46da720c919e518b9ae73`,
for both fixture variables. The baseline command was `cargo xtask
dolphin-validate --no-build --artifact-dir docs/dolphin-runs/2026-11-02-baseline`
after `cargo xtask dolphin-validate` built the automation DOLs. The focused
command was `cargo xtask dolphin-validate --no-build --probe arena_probe
--artifact-dir docs/dolphin-runs/2026-11-02-arena` after a focused automation
build. The reports retain the absolute paths used in the runs.

`cargo xtask verify-complete` passed its host tests, inventory and source
checks, then failed the completeness gate with 2,283 unverified API entries.
The source audit also reports three existing tracked audit-debt entries. A
Dolphin result does not establish physical Wii behavior, and the suite does
not exercise every public API.

## 2026-10-29: ISO 9660 and SHA runtime probe in Dolphin

- Command: `LIBOGC_MAD_PROBE_MP3=<fixture> LIBOGC_MAD_REFERENCE_MP3=<fixture> cargo xtask dolphin-validate --probe runtime_probe --artifact-dir [workspace temp]/libogc-runtime-iso-20261029`.
- Fixture: `[libmad-rs source]/test-data/layer3/libmad-stereo-mpeg1.mp3`, SHA-256 `c1f5d2789060c3e3e1527ebd08c4a7777fb0ca55f4f46da720c919e518b9ae73`.
- Dolphin 2609a used a private profile and a copy of the configured Wii NAND. The runner used the OpenGL backend and USB Gecko TCP logging. HBC was not under test.
- The DOL ran. Its SHA-256 was `3a9dcf92e146dead0b5d61a9bcb12fe8e84a563ed6f7fb03bdf9461ef814fb00`. The build used revision `3c8ac8237c86f4c57c66e9623821558669862e74` and the uncommitted ISO probe and ELF test changes in this commit.
- The SHA context check and all four ISO 9660 checks passed. ISO used a controlled read-only medium and the production mount API. This does not validate a physical drive.
- The overall probe failed: 17 checks passed and two failed. The PowerPC timebase did not advance between consecutive reads; STM LED mode returned `-4`. These failures need separate investigation.
- The retained [probe log](docs/review/evidence/runtime-iso-20261029/probe.log) and [suite report](docs/review/evidence/runtime-iso-20261029/suite.json) identify the checks and configuration. The full temporary run directory contains screenshots and Dolphin logs.

The `cargo xtask audit-stubs` completeness audit failed with 2,400 API entries marked unverified. The inventory itself was current. These existing repository-wide findings remain open; this run did not suppress them.

## 2026-10-29: Controller model host tests

`cargo test -p ogc-controller` passed 78 unit tests and 12 integration tests.
The new checks exercise button masks, snapshot capacity, player assignment,
and held, pressed, and released button aggregation. The inventory records
18 directly exercised APIs as protocol evidence. These tests exercise the
production model on the host; they do not validate a physical controller or
Wii transport.

## 2026-10-29: Controller transitions and HID host tests

`cargo test -p ogc-controller` passed 80 unit tests and 12 integration tests.
New checks validate empty model values and transition identities across a
disconnect and reconnect. Existing tests exercise raw button transitions and
the production HID parser, decoding, report sizes, and application types.
The evidence registry records 14 directly exercised APIs. These host results
do not establish real controller, USB, Bluetooth, or Wii behavior.

## 2026-10-29: Xbox report and Bluetooth stage host tests

`cargo test -p ogc-controller` passed 82 unit tests and 12 integration tests.
New tests check invalid Xbox report lengths, fixed axis and trigger endpoints,
and the text for each Bluetooth lifecycle stage. The inventory records the
two directly exercised APIs. These host tests do not verify a physical Xbox
controller or Bluetooth transport.

## 2026-10-29: Switch HID and USB event host tests

`cargo test -p ogc-usb-events -p ogc-bt-sync` passed 9 USB event tests
and 103 Bluetooth tests. New fixed-byte checks cover Switch HIDP output, input
headers, and standard reports. The silent stop test checks that pending
callbacks do not survive a restart. Four API entries have host test evidence.
These results do not validate a physical controller or USB/Bluetooth transport.

## 2026-10-29: USB event failure and WPAD button packing

`cargo test -p wiiuse-rs -p ogc-usb-events` passed 53 Wiiuse tests and
10 USB event tests. The USB test checks that stale and oversized events
leave registrations intact until the current generation completes them.
The WPAD test checks fixed Classic and Wii U Pro button masks. The shared
production logic ran on the host; no physical controller or USB transport
was tested. The evidence registry records `wpad_buttons` for this host test.

## 2026-10-29: libmad ABI helper host tests

`cargo test --manifest-path tests/mad-sys-host-tests/Cargo.toml` passed nine
tests. The host package includes the production ABI, bit, fixed-point, timer,
and error source files directly. It checks fixed bit and checksum values,
fixed-point arithmetic, timer arithmetic, and error codes. The inventory
records host evidence for 26 directly called helpers. This does not validate
the PowerPC ABI layout, MP3 decoding, audio output, or physical hardware.

## 2026-10-29: Expanded libmad host checks

The host package now includes all production libmad ABI modules.
`cargo test --manifest-path tests/mad-sys-host-tests/Cargo.toml` passed 30
tests. New checks cover stream synchronization and synthesis initialization
and mute state. Existing tests cover a fixed Layer I frame, synchronous
decoder callbacks, and synthesis. The inventory records 12 additional APIs.
This result does not verify the PowerPC ABI or physical audio output.

## 2026-10-30: libmad header and lifecycle host checks

The libmad ABI host package passed 35 tests. New checks cover a fixed MPEG
header and truncated input, frame and stream allocation cleanup, timer text,
and the sync-only decoder message error. Seven API evidence entries were
added. Decoder message exchange remains unsupported and is not marked as
implemented. These tests do not establish PowerPC ABI or audio hardware behavior.

## 2026-10-30: Runtime probe and UI API checks

Dolphin 2609a ran the runtime probe in a private profile with a copied NAND.
The command was `cargo xtask dolphin-validate --probe runtime_probe --artifact-dir
[workspace temp]/libogc-runtime-final-20261030`, with both libmad fixture
variables set to the fixture recorded above. The DOL SHA-256 was
`8b5e5e4f7f7655ab6a1e60ec6b7a0d3bf41a096423c6a0271ebf519634f3cdc0`.
The source revision was `72a34b2d965cf43b8bcca25f5760162bcc9d51da`, with
uncommitted probe and UI changes. The probe passed 19 checks and failed zero.
The adjacent timebase reads were equal; bounded polling measured two ticks.
STM LED mode returned zero. The old probe repeated pre-main, which closes IOS
descriptors and can invalidate STM state. The revised probe uses initialized
services and requires a successful LED result. These results do not prove Wii
hardware behavior. HBC was not under test. See the [run evidence](docs/review/evidence/runtime-20261030/suite.json)
and [probe log](docs/review/evidence/runtime-20261030/probe.log).

The UI host suite passed 35 tests with controller input enabled. New tests
check layout bounds, rectangle edges, colors, text, visibility, enabled state,
and invalid widget IDs. Five deliberate faults caused the relevant tests to
fail before the production source was restored. The host suite, UI clippy,
and formatting checks passed. The completeness audit reports 2,298 unverified
API entries; physical hardware tests and the remaining API checks are open.

## 2026-10-30: UI target adapter checks

The runtime probe ran in Dolphin 2609a with a private profile and copied NAND.
The probe passed 21 checks, including PAD edge, reset, and reconnect checks
and WPAD button, pointer, invalid viewport, and error checks using controlled
samples. The DOL SHA-256 was
`15df0c5195aa8760868801cf5c1b0da7c9ae9d767bd8f783a78c69ed92b795ac`.
See [the probe log](docs/review/evidence/ui-adapters-20261030/probe.log) and
[run report](docs/review/evidence/ui-adapters-20261030/suite.json). This run
does not validate physical controller input. The GX canvas check was added
to the UI input probe and its DOL built, but it has not run in Dolphin or on
hardware. The UI input probe is not registered with the Dolphin runner.
The UI host suite passed 35 tests. Formatting and UI clippy passed. The source
audit passed; the completeness audit reports 2,294 unverified entries.

## 2026-10-30: AESND owned buffer and handle checks

The runtime probe ran in Dolphin 2609a with a private profile and copied NAND.
It passed 23 checks and failed none. The new checks use production AESND APIs
to check independent byte values, copies after source mutation, lengths and
32-byte alignment at cache-line boundaries. They also check null and non-null
voice handle pointer round trips without dereferencing the pointer. The DOL
SHA-256 was `37bca7057551179581b58f9c0a3912c417808e9a92c525232f4c93084d0805f4`.
See the [probe log](docs/review/evidence/audio-buffer-20261030/probe.log)
and [run report](docs/review/evidence/audio-buffer-20261030/suite.json).
These checks do not establish DSP cache visibility, audio playback, or physical
Wii behavior. HBC was not under test. The completeness inventory reports 2,287
unverified entries.

## 2026-10-30: L2CAP packet construction in Dolphin

The runtime probe passed 27 checks in Dolphin 2609a, including fixed-byte
checks for connection and configuration requests, MTU options, data framing,
invalid handles, and a short buffer. The DOL SHA-256 was
`65987c7045a554df3b0e6e9c5ab129072f220910f502834a75cc145c19595b01`.
See the [probe log](docs/review/evidence/l2cap-runtime-20261030/probe.log) and
[run report](docs/review/evidence/l2cap-runtime-20261030/suite.json). These
checks do not establish Bluetooth transport or physical controller behavior.
The Bluetooth host suite passed 103 tests; clippy and formatting passed.
The completeness audit remains open with 2,283 unverified entries.

## 2026-11-02: Low-level audio register probe

`audio_sys_probe` called all 22 previously unverified `ogc-audio-sys` APIs
directly. Dolphin 2609a passed 11 checks with zero failures. The checks covered
AI initialization and callback stack storage, AI volume, sample rates, stream
trigger and play state, stream counter reset, DMA address and length
readback, DMA enable and stop, and callback registration and removal. The DMA
address check uses the hardware-visible 29-bit bus address, which omits the
cached-memory prefix from the CPU pointer. The final DOL SHA-256 is
`95c6874a3d5484780822dc953a2765efdec34dc53b0ff769b35254fba653a4aa`.
See [the passing suite](docs/dolphin-runs/2026-11-02-audio-sys-final/suite.json)
and [probe log](docs/dolphin-runs/2026-11-02-audio-sys-final/audio_sys_probe/probe.log).

Dolphin did not advance the DMA byte count or dispatch the AI callbacks, so
callback delivery remains open for a real-Wii probe. The failed exploratory
runs are retained at
[the invalid-address/full sound run](docs/dolphin-runs/2026-11-02-audio-sys/suite.json),
[the focused callback run](docs/dolphin-runs/2026-11-02-audio-sys-callbacks/suite.json),
and [the aligned-buffer run](docs/dolphin-runs/2026-11-02-audio-sys-valid-dma/suite.json).
The [bus-address diagnostic run](docs/dolphin-runs/2026-11-02-audio-sys-focused/suite.json)
also records the first address mismatch.
The full sound run also stalled later during ASND startup, outside this focused
probe. These results do not prove physical Wii behavior. The wider audio group
remains open. `cargo xtask check-group audio`, PowerPC Clippy with warnings
denied for `ogc-audio-sys` and the probe library, host Clippy with warnings
denied for the audio libmad host harness, `cargo fmt --all -- --check`,
`cargo xtask audit-source`, and the generated inventory check passed. The
general host Clippy attempt was not applicable because runtime dependencies
reject non-PowerPC builds.

## 2026-11-02: ASND raw voice and timing probe

`asnd_sys_probe` called the 20 open `asnd-sys` APIs directly. Dolphin 2609a
passed 16 checks and failed none. The checks covered fixed note-frequency and
time values, owned buffer reads, finite and infinite voice setup, busy queue
rejection, pointer retention, pitch and volume requests, voice timers, owned
voice accessors, and voice cleanup. The DOL SHA-256 is
`4720835054ef41480b696a5559c1f57a2eae89419a7ec7c02891353259523266`.
See [the suite report](docs/dolphin-runs/2026-11-02-asnd-sys-initial/suite.json)
and [probe log](docs/dolphin-runs/2026-11-02-asnd-sys-initial/asnd_sys_probe/probe.log).
The probe did not establish callback cadence or audible output on a physical
Wii. The inventory now has 104 open entries across the eight wider audio
packages. The Wii audio group remains open.

## 2026-11-02: libmad unsupported message result

The `decoder_message` entry now points to its existing production-source host
test. The test passes for a null decoder and a valid decoder: both return the
documented unsupported result, and the message bytes and length stay unchanged.
`cargo test --manifest-path tests/mad-sys-host-tests/Cargo.toml` passed all 35
tests. This verifies the sync-only unsupported result; it does not verify
asynchronous message exchange. The older `libmad_probe` Dolphin checksum and
timing failures remain open and need their own diagnosis. The inventory now
has 103 open entries across the eight wider audio packages.

## 2026-11-02: ModPlay state API probe

The Dolphin `modplay_probe` now calls all 24 open `modplay-capi` state APIs
directly. It uses a fixed 2,112-byte caller-owned MOD image and checks ABI
layout, parsed pattern values, SFX channel setup, note routing, volume bounds,
supported and rejected rates, mono/stereo state, silent paused output, mixer
timing, worker start, callback progress, pause/resume, stop, and unload.
Dolphin 2609a passed 27 checks with zero failures on the current source tree.
The DOL SHA-256 is
`4eb58b203e15485c65e34aacfe68a0a64a4ceb72af0353da20853ac9af3938eb`.
See [the current suite](docs/dolphin-runs/2026-11-02-modplay-state-current/suite.json)
and [probe log](docs/dolphin-runs/2026-11-02-modplay-state-current/modplay_probe/probe.log).
The earlier final run remains at
[its suite](docs/dolphin-runs/2026-11-02-modplay-state-final/suite.json).
Two earlier failures exposed errors in the new probe's expected channel index
and callback setup. Their reports remain at
[the first run](docs/dolphin-runs/2026-11-02-modplay-state/suite.json) and
[the diagnostic run](docs/dolphin-runs/2026-11-02-modplay-state-diagnostic/suite.json).
The inventory now has 79 open entries across the eight wider audio packages.

## 2026-11-02: libmad Dolphin checksum diagnosis

The earlier focused `libmad_probe` used host `FPM_DEFAULT` checksums in a
PowerPC build. Two Dolphin reports returned the same PowerPC hashes:
`0x5a848a33` at full rate and `0xc89b5e9a` at half rate. The C reference selects
`FPM_PPC` in `C-sources/libogc/libmad/global.h`; its multiply and scale path
matches the Rust PowerPC `i64` product shifted by 28 bits in
`vendor/libmad-rs/src/fixed.rs`. The probe now checks the PowerPC hashes. This
diagnosis uses source comparison and repeatable target output; it does not
claim a separate C DOL comparison. Earlier failures remain in the
[diagnostic suite](docs/dolphin-runs/2026-11-02-libmad-init-diagnostic/suite.json)
and [probe log](docs/dolphin-runs/2026-11-02-libmad-init-diagnostic/libmad_probe/probe.log).
After a Clippy cleanup, the final probe passed 11 checks and zero failures in
Dolphin 2609a. Its DOL SHA-256 is
`6353a1b9cb993e1d1547cbea98b8037358a4d6bd4fb4015e51a8fed294201c41`. See the
[passing suite](docs/dolphin-runs/2026-11-02-mad-ppc-profile-final/suite.json)
and [probe log](docs/dolphin-runs/2026-11-02-mad-ppc-profile-final/libmad_probe/probe.log).

## 2026-11-02: MP3 volume and speed output probe

The MP3 probe chains the ASND DMA callback and measures actual DMA samples.
Direct full volume and alias volume clamp produced nonzero PCM energy; alias
mute produced zero energy. Normal speed and 1.4x speed produced different
nonzero PCM hashes. Dolphin 2609a passed 19 checks with zero failures. The DOL
SHA-256 is `a812a8c8c30bf6361031d85b7d7e8c3ca127610f8d65324625b8ce612586eb3c`.
See the [suite](docs/dolphin-runs/2026-11-02-mp3-speed-capture-final/suite.json)
and [probe log](docs/dolphin-runs/2026-11-02-mp3-speed-capture-final/mp3player_probe/probe.log).
No physical Wii run was made.

## 2026-11-02: DSP task scheduler probe

The bus probe now uses the AESND DSP mixer fixture and its required mailbox
handoff to exercise `add_task`, `cancel_task`, and `assert_task` through the
direct APIs and wrappers. It verifies task boot, init and done callbacks,
cancellation flags, and task removal. `assert_task` checks the empty-queue
result; active-task preemption remains untested. The first run timed out because
the earlier DSP register checks had consumed the boot mailbox. The final probe
resets the DSP and waits until the boot message is ready without reading it.
Dolphin 2609a passed 32 checks with zero failures. The task microcode and DRAM
buffers are 32-byte aligned. The final DOL SHA-256 is
`2cd036f50c2b265c8e16c80d79e537bb0e134c62ccce63a72e25d241fc536a55`. See the
[suite](docs/dolphin-runs/2026-11-02-dsp-task-scheduler-final/suite.json) and
[probe log](docs/dolphin-runs/2026-11-02-dsp-task-scheduler-final/bus_probe/probe.log).
The initial timeout is retained in
`docs/dolphin-runs/2026-11-02-dsp-task-scheduler/`. User callback delivery
after `assert_int` and physical Wii DSP shutdown remain unverified.

The regenerated inventory contains zero unverified entries in the ten audio
packages. `cargo xtask check-inventory`, `cargo xtask check-group audio`,
`cargo xtask audit-source`, and `cargo fmt --all -- --check` passed. The full
`cargo xtask test-host` suite passed with the required local socket permission.
PowerPC Clippy with warnings denied passed for the `bus_probe` binary. Dolphin
does not verify DSP callback delivery after `assert_int`; physical Wii shutdown
and callback delivery remain outside this evidence.

## 2026-11-03: CARD probe return and EXI address

The C `CARD_Probe` calls `EXI_Probe` and returns its device-presence value.
The Rust facade now forwards that value. CARD register access uses the same
console detection as the EXI driver. A Wii-mode Dolphin run passed the new
return-value check but failed four asynchronous mount checks with a busy
submission. See the [diagnostic](docs/dolphin-runs/2026-11-03-card-probe-parity/README.md).
GameCube mode also reached the probe but did not complete its summary. CARD
mounting and persistence remain open on both paths.

## 2026-11-03: CARD probe status and mount diagnostic

The CARD probe no longer changes the recorded operation status when it returns
a device result, matching the C `CARD_ProbeEx` control flow. Dolphin accepted
the later asynchronous mount in Wii and GameCube modes; both completed with a
no-card result. The Wii probe passed 112 checks. The GameCube run did not reach
its final summary. Card save and persistence checks remain open. See the
[diagnostic report](docs/dolphin-runs/2026-11-03-card-probe-status/README.md).

## 2026-11-03: CARD EXI presence diagnostic

Both Dolphin modes reported the EXI external-device presence bit before the
CARD probe, while the extended probe returned busy and mount completed with no
card. The GameCube run also reported an external interrupt bit. The next
investigation is the EXI probe and device ID transaction. Save persistence and
physical hardware remain unverified. See the
[EXI diagnostic](docs/dolphin-runs/2026-11-03-card-exi-diagnostic/README.md).

## 2026-11-03: CARD save roundtrip in Dolphin

CARD immediate transfers now wait for completion and send longer commands in
pieces. The probe waits for card detection and uses a full sector for writes.
The Wii-mode probe passed 151 checks, including save data and deletion after
remount. The final GameCube probe passed 91 checks, including the save and
remount checks. Physical hardware, card formatting, and removal remain unverified.
See the [run report](docs/dolphin-runs/2026-11-03-card-save-roundtrip/README.md).

## 2026-11-03: CARD raw read and write

The storage probe now calls the raw CARD read and write APIs with an aligned
buffer and compares the bytes read after clearing that buffer. Dolphin passed
152 Wii-mode checks and 92 GameCube-mode checks, including save cleanup and
remount. Physical card behavior remains open. See the
[raw roundtrip report](docs/dolphin-runs/2026-11-03-card-raw-roundtrip/README.md).

## 2026-11-03: DI raw read error checks

The direct DI probe checks that a misaligned read preserves its output and
that a read after close reports the missing descriptor. Dolphin passed 120
checks. Successful reads with a disc and physical Wii behavior remain open.
See the [DI report](docs/dolphin-runs/2026-11-03-di-raw-errors/README.md).

## 2026-11-03: FAT file and mount checks

The focused FAT SD probe passed 39 checks in Dolphin. It checked direct file
create, open, read, write, and length operations, including read-only rejection,
temporary file removal, and a configured mount and unmount. See the
[FAT report](docs/dolphin-runs/2026-11-03-fat-direct-file/README.md). Physical
SD and USB devices remain unverified by this run.

## 2026-11-03: USB storage direct errors

The USB storage probe directly checks facade and system open, close, read, and
write errors without a device. Dolphin passed 49 checks, including unchanged
read-buffer bytes and failed-open cleanup. See the
[USB report](docs/dolphin-runs/2026-11-03-usb-direct-errors/README.md).
Successful USB media transfers and physical device behavior remain open.

## 2026-11-03: USB inquiry error checks

The USB storage probe calls the Rust inquiry API directly and checks null and
unavailable LUN errors without changing the failed-open handle. Dolphin passed
50 checks. Successful inquiry and physical USB behavior remain open. See the
[inquiry report](docs/dolphin-runs/2026-11-03-usb-inquiry-direct/README.md).

## 2026-11-03: CARD close and persistence checks

The CARD probe records the created entry's close result and compares all 512
bytes read after remount. Dolphin passed 93 GameCube-mode checks and 153
Wii-mode checks, including deletion and free-block recovery. Physical card
behavior remains open. See the [run report](docs/dolphin-runs/2026-11-03-card-close-persistence/README.md).

## 2026-11-03: Dolphin blank page audit

An audit found 137 identical green and black screenshots with no readable text.
They do not support visual claims. The Dolphin runner now rejects that blank
page pattern. A diagnostic run detected the pattern on its first page. See the
[audit and file list](docs/review/evidence/screenshot-audit-2026-11-03/README.md).

## 2026-11-03: Console scroll capture

Console scrolling now copies uncached framebuffer rows with aligned word
accesses. The USB storage probe passed 50 checks in Dolphin with five captured
pages and the blank-page check enabled. Its first page contains readable
startup text. See the [run report](docs/dolphin-runs/2026-11-03-console-scroll/README.md).
Physical Wii video behavior remains unverified.

## 2026-11-03: Storage probes with readable page captures

After the console scroll fix, five Dolphin storage probes passed with the
blank-page check enabled. Their first and summary captures were inspected and
contain readable text. See the [run report](docs/dolphin-runs/2026-11-03-storage-readable-pages/README.md)
for counts, logs, captures, and limits. Physical storage remains unverified.

## 2026-11-03: FAT read-only mount

The FAT SD probe now checks that a read-only mount rejects file creation and
leaves the path absent. Dolphin passed 40 checks and unmounted the volume. See
the [run report](docs/dolphin-runs/2026-11-03-fat-readonly-mount/README.md).
Physical media behavior remains unverified.

## 2026-11-03: ISFS async format callback

With a longer bounded wait, Dolphin received the async format callback with
status 0 and verified marker removal after restarting the ISFS service. The
runtime probe passed 88 checks. The prior timeout and physical Wii limit remain
documented in the [run report](docs/dolphin-runs/2026-11-03-isfs-format-async-bounded/README.md).

## 2026-11-03: SD Gecko setter API audit

The SD Gecko probe now calls the C speed and page-size setters on valid slot A,
checks the saved settings through the getters, and restores the original
settings. The final Dolphin run passed 45 checks with no failures. The first
run had one failed assertion because the page-size setter returns a negative
CMD16 result for the absent adapter, not the invalid-drive sentinel. The probe
now checks the negative backend result and passes. The audit maps all 44
`ogc-gcsd` inventory APIs to probe checks. Dolphin has no EXI SD Gecko adapter,
so card metadata, successful CMD16, sector transfers, and physical callback
delivery remain unverified. A fresh post-build rerun stopped at Dolphin's
version preflight with a Qt `neon` processor error, before the DOL ran; the
cause is unknown. See the [per-API audit](docs/dolphin-runs/2026-11-03-ogc-gcsd-api-audit.md),
[final run report](docs/dolphin-runs/2026-11-03-gcsd-setter-api-final/suite.json),
[initial assertion failure](docs/dolphin-runs/2026-11-03-gcsd-setter-api/suite.json),
and [preflight failure record](docs/dolphin-runs/2026-11-03-gcsd-setter-api-reviewed/README.md).

## 2026-11-03: DI legacy descriptor checks

The DI no-disc probe now checks the exported `di_fd` value after Rust and C
initialization and after close. The updated Wii `dvd_probe` DOL built with
SHA-256 `e8ad73da79f591faec307d6afcff4b2a415ef68f45fc9e889f8a733a1e6f6ea3`.
It has no new Dolphin result: the installed Dolphin executable exits with
`SIGABRT` on its `--version` preflight before any probe starts. See the
[DI API audit](docs/dolphin-runs/2026-11-03-ogc-di-api-audit.md), which records
the direct checks and the current emulator limit.

## 2026-11-03: DI asynchronous media reads

The direct-media probe now submits Rust `read_dvd_async` and C
`DI_ReadDVDAsync` requests when it verifies the `TST1TS` ID and sector payload.
It checks callback completion, callback user-data identity, and returned
bytes. The saved synthetic-disc run did not expose that image through `/dev/di`,
so it does not prove this path. The updated Wii `dvd_probe` DOL built from the
prepared PowerPC sysroot with SHA-256
`a90c41cdcc835cf9564dd4b278d6a23b3a36a6dfbb4f65ddc34217a936118d25`. It has
not run: Dolphin still fails during its version preflight, and a supported
direct-DI media setup is needed. See the [DI API audit](docs/dolphin-runs/2026-11-03-ogc-di-api-audit.md)
and [synthetic-media report](docs/dolphin-runs/2026-11-03-di-synthetic-media/README.md).

## 2026-11-03: CARD raw async transfer checks

The GameCube CARD probe submits raw sys `write_async` and `read_async` calls
on the test save. It checks callback completion, status, readback bytes, and
restoration before cleanup. It also updates and restores file status and
attributes through raw sys async APIs. The probe creates and deletes separate
temporary files through raw sys file and directory-entry async calls. It
reopens the directory entry through raw `open_entry` and checks that it
resolves to the created file. The probe checks callback, handle, close, and
removal results. The updated `card_probe` DOL built with SHA-256
`b2dfc0a68d69651c7c6dba4323d2ddb70cf17a1afe8661e3fa7f95fec8aa8e72`. These
checks await Dolphin because the installed executable aborts on its version
preflight. The [CARD API audit](docs/dolphin-runs/2026-11-03-ogc-card-api-audit.md)
maps the direct checks to the Rust sys wrappers and Wii backend entries.

## 2026-11-03: CARD async format probe

The private-card format probe now runs a second cycle through raw sys
`format_async`. It creates and closes a marker file, submits the format call,
checks callback completion and status, then unmounts and remounts the card to
check marker removal and free space. Failure paths try to remove the marker
when the asynchronous operation did not complete. The changed source has not
produced a new DOL: the aggregate build needs the external reference MP3
fixture, and the direct target build needs an uncached Rust source dependency
while network access is unavailable. The installed Dolphin executable also
aborts during its version preflight, before a DOL can run. The
[CARD API audit](docs/dolphin-runs/2026-11-03-ogc-card-api-audit.md) records
these limits and the previous synchronous format runs.

## 2026-11-03: CARD mounted query checks

The GameCube CARD probe now checks the raw sys and facade geometry queries,
free-block count, and serial number against each other on mounted media. It
also checks raw `get_status` and `get_status_ex` results for the created `SAVE`
file and compares the file name, IDs, and length. The GameCube `card_probe` DOL
built with the prepared PowerPC sysroot and `gamecube` cfg. Its SHA-256 is
`adf14800b143535d14cbc99452060111e2482e7f060f8560e91e737a31e6de9b`. The
target build and DOL conversion passed. The DOL has not run: Dolphin still
aborts during its version preflight. The current saved CARD run predates these
checks, so the new assertions have no runtime result. See the [CARD API
audit](docs/dolphin-runs/2026-11-03-ogc-card-api-audit.md).

## 2026-11-03: CARD API evidence audit

The CARD audit maps all 209 inventory rows for `ogc-card`, `ogc-card-sys`,
and `ogc-card-metadata` to their probe or test source. Saved Dolphin runs cover
invalid-channel checks, save persistence and transfers, mount and unmount,
format, and metadata bit helpers. The audit marks raw sys success paths and
media hotplug paths that remain open. The probe adds a valid directory scan
with `find_first` and `find_next`. It also reads, changes, verifies, and restores
the save attributes. The updated GameCube DOL built with SHA-256
`5e63d14e37a430221bbe84ba741afa0462322a061c1e00562ed7320361915ad7`. Both new
checks await a Dolphin run. `cargo test -p ogc-card-metadata` passed 18 tests.
`cargo test -p ogc-card --lib` could not build because its dependencies require
the PowerPC target. A fresh Dolphin preflight failed in both arm64 and x86_64
modes before any DOL ran. See the [CARD API audit](docs/dolphin-runs/2026-11-03-ogc-card-api-audit.md)
and [Dolphin preflight record](docs/dolphin-runs/2026-11-03-card-api-audit-preflight.md).

## 2026-11-03: Storage probe extensions

New checks now cover storage edge paths. DVD reads a full known sector
asynchronously from offset `0x2000`; it also reads the payload sector and the
following zero-filled sector with both synchronous and asynchronous two-sector
requests. The probe checks callbacks, transfer lengths, and every byte. USB
checks live closed handles in the safe facade and C ABI after absent-device
opens. It checks LUN rejection, output preservation, close, flush, reset,
suspend, and start-stop behavior. A null-handle C ABI read also checks that the
caller buffer stays unchanged. SD Gecko checks that a documented null buffer
free does not damage the buffer pool, and that Rust and C APIs reject drive
numbers below and above the valid range while preserving invalid-transfer
buffers. CARD checks positive raw and facade media probes and compares both
`probe_ex` outputs to detected geometry. It also requests one block beyond
reported free space, checks
`CARD_ERROR_INSSPACE`, confirms output and free-space preservation, and checks
that no directory entry remains. It also checks synchronous `create_entry`
and `delete_entry`, plus facade `create` and `delete`. The checks cover handle
close, reopen, status, entry absence, and free-space restoration. CARD checks
use private names and skip a lifecycle if its name already exists.
The inventory checker now accepts an exact public facade call as evidence for
its internal backend entry. This supports SD Gecko mappings where the backend
function name differs from the public API name.

`cargo fmt --all --check`, `git diff --check`, and the full
`cargo xtask build-dolphin-probes` passed. The build used the configured MP3
probe and reference fixtures. A separate build with the prepared PowerPC
sysroot and `gamecube` cfg built and converted the GameCube `card_probe` DOL.
The fresh DOL SHA-256 values are:

- Wii `dvd_probe`: `f2e9d6838a54021cd2fefc61639d01fdb5e6a99859e0acfbcd5e2c98953b1eee`
- `usbstorage_capacity_probe`: `62187ea1bb7f87c243e51db3fa9ef97cafb1af2ff6be1e6dd7e9b60bfdd87817`
- `fat_sd_probe`: `74d5b711abac355a06a8be396ef53fb0bf4fa758b44576553ed9c89dcd4ccb4c`
- GameCube `card_probe`: `d851aa51879ed77ab7efcd36eec89eb0cd77e17914abf265ae6c4c9f30a3a526`

These changed probe checks have source and build evidence only. They do not
have new Dolphin results because the installed Dolphin executable fails its
version preflight before a DOL starts. Existing saved Dolphin logs still prove
the earlier checks described in the individual [DVD](docs/dolphin-runs/2026-11-03-ogc-dvd-api-audit.md),
[USB](docs/dolphin-runs/2026-11-03-ogc-usbstorage-api-audit.md),
[SD Gecko](docs/dolphin-runs/2026-11-03-ogc-gcsd-api-audit.md), and
[CARD](docs/dolphin-runs/2026-11-03-ogc-card-api-audit.md) API audits. Real
USB media, SD Gecko protocol and media I/O, physical CARD behavior, valid Wii
partition operations, and direct DI media reads remain open.

## 2026-11-03: Storage probes run in Dolphin

The existing `cargo xtask dolphin-validate` runner completed the GameCube
CARD, Wii storage, FAT/SD, no-disc DVD, and no-device USB probes with 811
passes and no failures. The CARD, SD Gecko invalid-drive, and USB closed-handle
checks added after the earlier preflight failure now have Dolphin results.
The previous preflight failure occurred in a restricted environment; the
installed Dolphin 2609a executable launched when that restriction was removed.
The run used private profile, NAND, and card copies. Disc reads, USB media,
SD Gecko media, card format, and hotplug were not tested in this run. See the
[run report](docs/dolphin-runs/2026-11-03-storage-unrestricted/README.md) and
its individual probe logs.

## 2026-11-03: Confirm the virtual Wii SD setup

The existing Dolphin runner passed `wiisd_probe` with 15 checks and no
failures. The probe detected the virtual card and verified one-sector and
nine-sector write, readback, and restoration. The prior FAT SD run also
mounted the virtual card and passed file operations. The HBC setup uses Wii SD
folder sync; the probe runner uses its own private virtual SD profile. See the
[setup confirmation](docs/dolphin-runs/2026-11-03-wiisd-setup-confirm/README.md).
USB storage, EXI SD Gecko, and optical media each need their own device or
fixture for positive I/O checks.

## 2026-11-03: Synthetic DVD and USB fixture images

The new DVD fixture generator creates the `TST1TS` header and deterministic
payload expected by `dvd_probe`. The existing Dolphin runner detected it and
passed the sector-zero, offset-sector, and synchronous/asynchronous two-sector
read checks. The full probe reported 35 passes and four failures: DVD mount and
three direct DI media checks. The image has no signed partition. The
[fixture run](docs/dolphin-runs/2026-11-03-synthetic-dvd-fixture/README.md)
retains the full result and log.

The macOS USB fixture generator creates a raw MBR/FAT16 image. macOS mounted a
generated image, wrote a test file, detached it, and read the file after a
reattach. The image has not been attached to Dolphin as a Wii USB mass-storage
device. The current runner has no disk-image-backed USB option; USB probe
success paths remain open.

## 2026-11-04: Dolphin USB passthrough read attempt

The dedicated USB probe enumerated the selected `14cd:1212` device through
Dolphin 2609a. Opening it returned `-5`; Dolphin logged an interface-claim
failure and `LIBUSB_ERROR_NOT_FOUND`. The sector read was not reached. The
probe's explicit reset and suspend cycles were disabled for the automation
run. The Mac volume was unmounted for the attempts and remounted afterward.
See the [USB read report](docs/dolphin-runs/2026-11-04-usb-passthrough-read/README.md).

The USB interface-claim failure was reproduced directly with the host libusb
C API after unmounting the volume: the kernel driver remained active and
claim returned `LIBUSB_ERROR_ACCESS`. This isolates the failure before Rust
storage commands. The compared C and Rust vendor-device open preflights use
the same best-effort resume policy. Host USB capture requires additional
macOS privilege or authorization and re-enumerates the device; no capture
or driver detach was attempted. The volume was remounted. See the USB read
report's follow-up isolation section.

An authorized USB capture diagnostic for the confirmed CAPTURES drive was
blocked before helper entry by macOS code-signing validation: an ad-hoc binary
with the restricted capture entitlement was rejected. The exit handler
remounted the drive. No detach or storage command was observed. `sudo -n`
requires a password. The host capture and Dolphin sector read remain open; see
the USB passthrough read report.

## 2026-11-04: Custom Dolphin USB capture build

A separate Dolphin build now has an opt-in macOS libusb auto-detach change for
one selected VID/PID. The build completed and started; a non-administrator
Dolphin probe confirmed that the opt-in path was enabled but still could not
claim the flash drive. No sector read was reached. The volume was remounted.
The patch, build identity, logs, and privilege and recovery limits are recorded
in the [custom Dolphin report](docs/dolphin-runs/2026-11-04-usb-custom-dolphin/README.md).

## 2026-11-15: GX display-list API validation

The Metal Dolphin 2609a `video_probe` run passed 77 checks with zero failures
and seven valid captured pages. Ten new checks cover six production APIs:
`begin_disp_list`, `end_disp_list`, `call_disp_list`, `set_draw_sync`,
`get_draw_sync`, and `tex_mode_sync`. The checks verify exact command bytes,
zero padding, buffer guards, two GPU replay tokens, capture without execution,
overflow rejection, and FIFO use after overflow. No production GX code changed.
This is Dolphin evidence. Texture sync is checked for command encoding only;
rendered geometry and physical Wii behavior remain open. See the
[display-list report](docs/dolphin-runs/2026-11-15-gx-display-list/README.md)
for run identity, logs, screenshots, commands, and limits.

## 2026-11-15: GX viewport, scissor, and projection command validation

The Metal Dolphin 2609a `video_probe` run passed 89 checks with zero failures
and eight valid captured pages. Twelve new checks call `set_viewport`,
`set_viewport_jitter`, `set_scissor`, `set_scissor_box_offset`, and
`load_projection_mtx`. Fixed command bytes check nonzero origins, reversed
depth, both jitter fields, scissor boundary cases, signed offsets, and both
projection types. The shared check verifies padded size, zero padding,
untouched storage, and an unchanged GPU token. The initial run failed all
12 new checks because the helper incorrectly expected extra flush bytes;
that run is retained. The corrected helper passed the same cases. No
production GX code changed. These results cover Dolphin command encoding;
rendered clipping, projected geometry, and physical Wii behavior remain
open. See the [transform command report](docs/dolphin-runs/2026-11-15-gx-transform-commands/README.md)
for commands, source and DOL identities, logs, screenshots, and limits.

## 2026-11-15: GX matrix-loading API validation

The Metal Dolphin 2609a `video_probe` run passed 107 checks with zero failures
and ten valid captured pages. Eighteen new checks call seven position, normal,
and texture matrix APIs, including immediate and indexed forms. Fixed headers
and IEEE-754 words check source indices, destination slots, memory banks,
transfer counts, row order, omitted normal translation, and both texture
matrix formats. The shared capture check also verifies padding and guards.
No production GX or runner code changed. This is Dolphin command-encoding
evidence. The captured indexed commands are not replayed, so indexed fetches,
rendered transforms, and physical Wii behavior remain open. See the
[matrix-loading report](docs/dolphin-runs/2026-11-15-gx-matrix-loads/README.md)
for commands, source and DOL identities, logs, screenshots, and limits.

## 2026-11-15: Signed GX vertex capture defect and fix

Dolphin confirmed that ten signed position, normal, and texture-coordinate
writers bypassed display-list capture. A new probe reported 107 prior passes
and ten zero-capture failures; ten signed-value cases did not run after those
failures. The fix reuses the existing byte/halfword pipe writers with
same-width unsigned casts. With identical probe source, the corrected DOL
passed 127 checks with zero failures and eleven valid captured pages. Checks
cover zero capture, signed limits or minus one, exact byte order and width,
padding, guards, and an unchanged GPU token. The failed and final runs are
retained. Rendered signed geometry and physical Wii behavior remain open.
See the [signed vertex report](docs/dolphin-runs/2026-11-15-gx-signed-vertices/README.md)
for commands, identities, logs, screenshots, and limits.

## 2026-11-15: GX color and vertex-index API validation

The Metal Dolphin 2609a `video_probe` passed 155 checks with zero failures
and twelve valid captured pages. Twenty-eight new checks call fourteen
color and vertex-index APIs. Fixed bytes verify channel order, packed color
width/order, normalized float conversion, and 8-/16-bit index values. The
shared capture check also verifies padding, guards, and an unchanged GPU
token. Both the initial function-pointer probe and final explicit-call probe
passed. No production or runner code changed. These results cover capture
and encoding; indexed array reads, rendered colors, and physical Wii behavior
remain open. See the [color and index report](docs/dolphin-runs/2026-11-15-gx-colors-indices/README.md)
for commands, source and DOL identities, logs, screenshots, and limits.

## 2026-11-15: GX float and unsigned vertex-data API validation

The Metal Dolphin 2609a `video_probe` passed 181 checks with zero failures
and fourteen valid captured pages. Twenty-six new checks call thirteen
position, normal, and texture-coordinate APIs. Fixed bytes verify float
values and negative zero, unsigned high-bit/maximum values, channel order,
and data width. The shared capture check also verifies padding, guards,
and an unchanged GPU token. No production or runner code changed. These
results cover capture and encoding; rendered geometry and physical Wii
behavior remain open. See the [float and unsigned vertex report](docs/dolphin-runs/2026-11-15-gx-float-unsigned-vertices/README.md)
for commands, source and DOL identities, logs, screenshots, and limits.

## 2026-11-15: GX TEV color, alpha, fog, and clip commands

The Metal Dolphin 2609a `video_probe` passed 196 checks with zero failures
and fifteen valid captured pages. Fifteen new checks call seven production
APIs: the four TEV color setters, `set_alpha_compare`, `set_fog_color`, and
`set_clip_mode`. Fixed command words check register IDs, signed eleven-bit
fields, constant-color bank selection, three repeated BG writes, alpha
comparison fields, RGB-only fog color, and XF clip values. The shared capture
check verifies padding, guards, and an unchanged GPU token. No production or
runner code changed. Rendered TEV/alpha/fog/clip effects and physical Wii
behavior remain open. See the [TEV command report](docs/dolphin-runs/2026-11-15-gx-tev-colors/README.md)
for commands, identities, logs, screenshots, and limits.

## 2026-11-15: GX copy and depth command API validation

The Metal Dolphin 2609a `video_probe` passed 213 checks with zero failures
and seventeen valid captured pages. Seventeen new checks call five APIs:
`set_copy_clear`, `set_copy_filter`, `set_field_mask`, `clear_bounding_box`,
and `set_z_texture`. Fixed register words check color/depth packing, all
filter enable combinations, sample/coefficient masks, null-table rejection,
independent field bits, repeated bounding-box reset, and Z-texture formats
and operations. The shared BP helper now supports the six-word filter
sequence. No production or runner code changed. Results cover command
encoding; rendered copy/depth effects, bounding-box readback, and physical
Wii behavior remain open. See the [copy and depth report](docs/dolphin-runs/2026-11-15-gx-copy-depth/README.md)
for commands, source/DOL identities, logs, screenshots, and limits.

## 2026-11-15: GX depth-mode command validation

Dolphin 2609a on Metal passed 216 checks with zero failures. Three new
checks call `set_z_mode` and verify the exact disabled, maximum comparison,
and restored setting command words. This covers command encoding; depth
comparison effects and physical Wii behavior remain open. See the
[depth-mode report](docs/dolphin-runs/2026-11-15-gx-depth-mode/README.md)
for the run and its limits.

## 2026-11-15: GX cache command validation

Dolphin 2609a on Metal passed 223 checks with zero failures. Seven new checks
cover `inv_vtx_cache`, `invalidate_tex_all`, and `invalidate_texture_cache`.
They check exact captured commands and a subsequent GPU completion token.
The first two runs failed four checks because the probe expected the mask
before initialization. A trace captured the actual words, and the expected
post-initialization mask was corrected against the C initialization. Those
runs remain saved. Rendered cache effects and physical Wii behavior remain
open. See the [cache report](docs/dolphin-runs/2026-11-15-gx-cache-commands/README.md).

## 2026-11-15/16: GX line, point, and field-mode validation

Dolphin 2609a on Metal passed 232 checks with zero failures. New checks cover
`set_line_width`, `set_point_size`, and `set_field_mode`. Two earlier runs
failed the field checks: trace showed `0x0f0000ff` where the initialized
current mask was `0x0f000000`. The fix uses the current mask at both flush
points. The final run checks both zero and nonzero masks, restores test state,
and passes. The failed and passing runs remain saved. Rendered effects and
physical Wii behavior remain open. See the [field-mode report](docs/dolphin-runs/2026-11-15-gx-line-point-field/README.md)
for commands, hashes, logs, and limits.

## 2026-11-16: GX pixel-engine register readback

Dolphin 2609a on Metal passed 250 checks with zero failures. Eighteen new
checks call seven PE configuration APIs and read back their registers. They
cover alpha mode and destination alpha, color/alpha updates, dithering,
blend/logic/subtract fields, the C `GX_PokeZMode` update-bit behavior, and
restoration of all four saved registers. No production GX code changed.
Effects on rendered pixels and physical Wii behavior remain open. See the
[pixel-engine report](docs/dolphin-runs/2026-11-16-gx-pe-registers/README.md)
for commands, hashes, logs, screenshots, and limits.

## 2026-11-16: GX solid rectangle rendered-pixel validation

Dolphin 2609a on Metal passed 260 checks with zero failures. The new probe
checks EFB pixels after solid pipeline setup and rectangle drawing, with a
changed-combiner precondition, disabled color writes, disabled and enabled
blending, and scissor clipping. It adds direct evidence for
`configure_solid_2d`, `draw_solid_rect`, `set_color_update`, and
`set_blend_mode`. The sample uses RGB8, three coordinates, and full-alpha
readback; other formats and physical Wii behavior remain open. No production
GX code changed. See the [solid-render report](docs/dolphin-runs/2026-11-16-gx-solid-render/README.md)
for commands, identities, logs, screenshots, and limits.

## 2026-11-17: Raw TCP loopback

Dolphin passed 201 checks. The probe checks six raw socket APIs with a local
TCP connection, including options, flags, accept, and write shutdown. Two
earlier protocol 6 socket attempts failed; their cause is unknown. The passing
run uses protocol 0. See the [TCP report](docs/dolphin-runs/2026-11-17-raw-tcp-default/README.md)
for evidence and limits.

## 2026-11-17: TCP network wrappers

Dolphin passed 219 checks. The probe checks 18 network APIs with local TCP
connections, payloads, socket flags, handle lookup, and cleanup. See the
[TCP wrapper report](docs/dolphin-runs/2026-11-17-network-tcp-wrappers-final/README.md)
for evidence and limits.

## 2026-11-17: LWP synchronization ABI

Dolphin passed 172 checks. New checks cover 19 synchronization and queue APIs,
including a timed wait, semaphore values, and message order. See the
[LWP report](docs/dolphin-runs/2026-11-17-lwp-sync-abi/README.md) for evidence
and limits.

## 2026-11-17: LWP thread ABI

Dolphin passed 186 checks. New checks cover nine thread APIs with a gated
worker. An earlier continuous-yield test timed out for an unknown reason.
See the [thread report](docs/dolphin-runs/2026-11-17-lwp-thread-abi-gated/README.md)
for evidence and limits.

## 2026-11-17: LWP condition signal and broadcast

Dolphin passed 214 checks. The probe checks five condition APIs with two
waiting workers. See the [condition report](docs/dolphin-runs/2026-11-17-lwp-cond-broadcast/README.md)
for evidence and limits.

## 2026-11-17: Raw video API checks

The new Dolphin checks passed for 13 APIs. The full video suite and the
unchanged control each failed three GX EFB checks for an unknown reason. See
the [video report](docs/dolphin-runs/2026-11-17-raw-video/README.md) for
evidence and limits.

## 2026-11-17: GX backend comparison

The same video DOL passed all 349 checks on Metal. On OpenGL it had three
GX EFB failures; the cause remains open. See the [comparison](docs/dolphin-runs/2026-11-17-gx-metal-comparison/README.md).

## 2026-11-17: Raw ES catalog

Ten ES API checks passed in Dolphin. Two earlier runs failed a data-directory
terminator expectation. A revised check records Dolphin’s unterminated bytes;
that API remains unverified. See the [ES report](docs/dolphin-runs/2026-11-17-raw-es-catalog-final/README.md)
for evidence and limits.

## 2026-11-17: Raw ES TMD and ticket views

Dolphin passed 235 checks. New checks cover five raw ES APIs with a stored
TMD and ticket view. See the [ES view report](docs/dolphin-runs/2026-11-17-raw-es-views/README.md)
for evidence and limits.

## 2026-11-17: ES stored and shared content

The probe checks three ES APIs against the Dolphin NAND fixture. The supplied
TMD list call returned an error and preserved its output buffer. See the
[ES content report](docs/dolphin-runs/2026-11-17-raw-es-stored-final/README.md).

## 2026-11-17: IPv4 and descriptor-set helpers

Dolphin passed 249 checks. Twelve network APIs gained direct evidence.
See the [network report](docs/dolphin-runs/2026-11-17-network-ipv4-fdset/README.md).

## 2026-11-17: TCP readiness and socket lifecycle

Dolphin passed 260 checks. Six network APIs gained direct evidence.
See the [TCP report](docs/dolphin-runs/2026-11-17-tcp-socket-readiness-final/README.md).

## 2026-11-27 System Menu relaunch handoff

The [Dolphin report](docs/dolphin-runs/2026-11-27-stock-menu-relaunch/README.md)
records successful foreground and background handoffs through all four C and
Rust IPC reboot APIs. The temporary System Menu fixture was checked against its
TMD before use: boot content index 8, size 3,867,904, matching SHA-1
`26116613f624061ba99c8d1a299aaa6efa85670d`. The runner confirmed the selected
API and mode, IOS title launch, and execution at the destination in each fresh
Dolphin profile. Physical Wii IPC cache and DMA checks remain open.

## Reconciliation follow-up (2026-12-16 UTC)

The shared IPC buffer reserves full 32-byte cache lines. Copy the payload
with from_slice to calculate alignment for a new allocation. The allocation
offset is specific to the address. The standalone DMA suite passed 8 tests.
The offline PowerPC check passed for ogc-ipc, ogc-controller and
ogc-usbstorage-sys with nightly-2026-10-05. The role check covered 106
packages. The regenerated inventory passed with 3869 entries. Moved line
references retain their previous evidence scope. No guest or hardware
checks ran in this follow-up. Independent review remains open.

### 2026-12-16: Shared Mii SDK and front SD write protection

The local SDK Mii host and C differential checks passed; the revised
Dolphin probe passed 24 checks and five focused HBC scenarios passed in
Dolphin. The front SD lock guard passed the host status tests and Wii
target checks. In the tested OHBC WAD, a locked FAT card stayed readable
and rejected a disposable file write. The exFAT install stopped before
making changes on the locked card; the specific cause and the previously
failed update remain open. The signed app ZIP transactions are not
included in this integration. See [Mii SDK](docs/mii-sdk.md) and the
[hardware register](docs/hardware-api-validation.csv).

## 2026-12-19: ANSND local migration

Ported the source-built ANSND crate from the local qualification branch
(bc32e4a9), its DSP terminal-mail scheduler fix (c8bc0a16), and the matching
GameCube clock support (23c7e5c1) onto WRS main at 9f705a3e. The crate source,
assembler, and preserved historical parity tracker are under
[crates/media/ansnd](crates/media/ansnd/README.md). The pure scheduler and
clock checks are in the new task_mail.rs and dsp_rate.rs modules.

Offline results for this migrated tree: 43 ANSND host tests, 2 assembler
tests, and 6 isolated scheduler/clock tests passed. Separate nightly Wii
and GameCube PowerPC library type checks passed. The generated API
inventory is current. No DOL, Dolphin audio output, or physical output
was tested. The changed audio-clock and scheduler behavior stays open in
the evidence ledger pending independent review and runtime validation.

## 2026-12-19: AESND DSP callback metric order

The [headless Dolphin report](docs/review/libaesnd.md#2026-12-19-aesnd-dsp-callback-metric-order)
records two expected callback-order failures on original WRS and 106
passes on the corrected candidate. No physical Wii run. The release gate
remains open.

## 2026-12-19: Clippy repairs and AESND Wii timing verification

The local repair restores probe selection, checks Hello Wii with its locked
manifest, and selects the `wrs` package for GameCube. It keeps Wii-only
MEM2 and Wi-Fi code out of GameCube builds. The offline host suite passed
1,521 Rust tests and 33 Python tests; five Rust and two Python tests did not
run. The API inventory is current at 4,282 entries.

The complete strict Clippy run passed in a diagnostic checkout with three
temporary USB enum lint exceptions. The source audit rejected those
exceptions. The local repair does not contain them. The strict lint run
still reports three size differences: `Mounted` in `ogc-blockfs` and
`UsbHotplugOperation` and `UsbHotplugResult` in `ogc-controller`.
Keep USB ownership allocation-free. Verify any layout change with the
hotplug and mount lifecycle probes before release. The local checkout
has the same 13 pre-existing audit findings. Workspace formatting
still reports 405 pre-existing differences across 53 files.

The [Wii timing and callback order rerun](docs/review/libaesnd.md#2026-12-19-wii-timing-vector-and-callback-order-rerun)
passed 106 checks in Dolphin on the local repair. The C arithmetic oracle
also ran in GameCube mode on the host; the WRS GameCube runtime proof
and all physical checks remain open. No commit or push was made.

## 2026-12-19: Allocation-free USB layout checks

Strict `cargo xtask clippy` passed on host, Wii, and GameCube with
no new lint suppressions. The host suite passed 1,526 Rust tests
and 33 Python tests; 5 Rust and two Python tests did not run.
The API inventory is current at 4,282 entries. Five host mount checks
passed. The Wii mount probe compiled and linked, and the synthetic
hotplug retry and browser path passed in Dolphin. See the
[USB layout checks](docs/review/libusb.md#2026-12-19-allocation-free-usb-layout-checks).

Release stays open: the existing source audit reports 13 findings,
workspace formatting remains open, and real FAT/exFAT and controller
USB coverage has not run. No commit or push was made. Do not start the
next parity batch before verification of the push.

## 2026-12-19: Release audit repairs

The local cleanup removes 12 of the 13 source-audit findings and passes
workspace formatting. It does not add any warning suppression.
The combined source passed strict Clippy on host, Wii, and GameCube;
1,528 Rust host tests and 33 Python tests passed, with five Rust and two
Python tests skipped. The API inventory remains current at 4,282 entries.
The complete build-source diff before these report edits had SHA-256
`d0165345314256132c6ec99213bf7af8a3c73dc1bde27d170fc6d356e8446acd` at WRS base `27357ec59c0d8266952d1a60d65c4980c4a6f55f`.

See the [startup IP result](docs/review/libnetwork.md#2026-12-19-standalone-startup-ip-policy-in-dolphin)
and the scoped [watchdog cases](docs/review/libsystem.md#2026-12-19-development-watchdog-caller-stub-recovery).
The Mii capture attempt ran both baseline and repaired implementations.
Full-frame output matched, but the fixture did not demonstrate visible
icon or particle output in either build. This is not a graphics release pass.

The remaining source-audit finding is the existing suppression on public
`mii_capture`. Its eight-argument signature fails strict Clippy without
that suppression. The signature is unchanged pending an API decision.
Full HBC recovery and real USB verification also remain open. No commit,
push, physical run, or next parity batch.

## 2026-12-19: Remove the final WRS Clippy suppression

`mii_capture` now takes `(width, height)` in place of two positional
arguments. This is a Rust source API change; see the
[migration guide](docs/mii-sdk.md#migrate-full-frame-captures). It keeps
the capture behavior and does not change a C ABI. The HBC Reborn
reference at `b6d3535c8d98a2ec9aad5c66926db688ca6c0595` retains its
positional C signature.

The WRS snapshot at `27357ec59c0d8266952d1a60d65c4980c4a6f55f` plus
working-diff SHA-256
`2a2e4c8bce8e1433cad33026eed8a629795c080ed26230cca04fb9f2ab802363`
passed workspace formatting, strict host/Wii/GameCube Clippy, the
source audit, dependency and role checks, and the current 4,282-entry
API inventory check. Host tests: 1,528 Rust and 33 Python passed, with
five Rust tests ignored and two Python tests skipped. These counts do
not include a physical run. The separately packaged vendored decoder
was not changed.

The [normal loader-exit controls](docs/review/libsystem.md#2026-12-19-normal-wii-exit-path-controls-in-dolphin)
passed twice; the normal read-only USB mount probe built but did not
run on a drive. The development recovery probe executed the restored
stub and entered the installed HBC title, but host upload readiness
was not verified in the isolated emulator setup. Do not use this as
hardware recovery approval. No commit, push, physical run, or next
parity batch.

## 2026-12-19: Dolphin release gate for the Clippy batch

The [Dolphin release report](docs/review/evidence/2026-12-19-clippy-dolphin/README.md)
records normal-mode passes for rectangular Mii capture, synthetic USB
hotplug, AESND, ANSND parameter layout, startup IP, LWP, arena, and GX
including the candidate video light-falloff checks. The broad network
and synthetic Mii icon diagnostics reproduced their failing cases on
the committed control; they were not marked as passing. Physical Wii,
real USB and full physical HBC recovery remain separate and have not
been verified. No new parity batch was started.

## 2026-12-19: AESND timing arithmetic on Wii and GameCube

AESND timing now matches the pinned C unsigned conversion, return
narrowing, and usage rounding. See the [timing evidence](docs/review/evidence/2026-12-19-aesnd-metrics/README.md)
for both no-development-mode Dolphin targets, controlled C vectors,
and the measured GameCube baseline differences. Wii passed 121 checks.
GameCube matched 32 timing and usage fields across 16 vectors.
The independent review confirmed the patch leaves initialization and
callback order unchanged. Physical hardware did not run. The separate
question of preserving the previous measurement across reset and
re-init remains open.

## 2026-12-19: AESND retains elapsed time across re-init

The [reset and re-init report](docs/review/evidence/2026-12-19-aesnd-retention/README.md)
records the pinned C lifetime of the last completed measurement.
WRS preserves raw elapsed ticks under the existing state lock but
does not keep stale task flags. Wii Dolphin passed 126 checks;
GameCube Dolphin passed all 14. Matching baseline probes reproduced
the re-init loss. Both candidates cleared the metric on an eligible,
unpaused callback with no voices. No physical hardware ran.

## 2026-12-19: ANSND published active voice count

The [ANSND count report](docs/review/evidence/2026-12-19-ansnd-active-count/README.md)
records 10 Wii and 14 GameCube Dolphin checks for the production API.
Paused and delayed RUNNING voices counted; stopped voices did not.
The measured count agrees with the C predicate for synchronized
voices. Rust's publication, ownership and error rules remain distinct
from the C getter lifecycle. No runtime code changed, no pending
mail fault was injected, and no physical hardware ran.

## 2026-12-19: ANSND ADPCM frame addressing

The [ADPCM evidence](docs/review/evidence/2026-12-19-ansnd-adpcm-addresses/README.md)
records 37 Wii and 37 GameCube Dolphin address/codec checks and the
separate Wii playback control (1,440 exact PCM samples). C-equivalent
nibble 18 can admit the first sample from the next frame. WRS uses
nibble 15 for a complete 14-sample frame and emitted no PCM sample
from the next frame in the Wii test. Valid translated loop addresses and predictor histories
were checked separately. The bounds and runtime implementation were
not changed. No native C executable or physical hardware ran.

## 2026-12-19: ANSND voice slot allocation

The [allocation evidence](docs/review/evidence/2026-12-19-ansnd-allocation/README.md)
records all 58 Wii and 112 GameCube Dolphin fields. For an initialized
pool, the order and exhaustion match pinned C. The Rust pool retains
retiring slots until completion, and allocates the lowest free slot
again with clean configuration. The Rust error API and detached
lifecycle remain distinct. No production behavior or physical
hardware changed.

## 2026-12-19: ANSND audio attachment

The [attach report](docs/review/evidence/2026-12-19-ansnd-attach/README.md)
records 19 Wii and 27 GameCube private Dolphin LLE checks.
Cold attach left DMA off. A valid duplicate returned Busy
without replacing the callbacks or rate, and both consoles
accepted a new attachment after retirement. The Rust split
startup model remains distinct from the C lifecycle. No
production implementation changed and no physical hardware ran.

## 2026-12-19: ANSND default attachment

The [default attachment report](docs/review/evidence/2026-12-19-ansnd-attach-default/README.md)
records 25 Wii and 23 GameCube private Dolphin LLE checks. Both
consoles switched from 32 to 48 kHz, held DMA off until explicitly
started, and used the registered postmix callback rather than
the earlier explicit callback. Retirement stopped DMA and kept
the callback registered until cleared. No runtime implementation
changed, and no physical hardware was used.

## 2026-12-19: ANSND registered attachment

The [registered attachment report](docs/review/evidence/2026-12-19-ansnd-attach-registered/README.md)
records 35 Wii and 28 GameCube private Dolphin LLE checks.
`attach_registered` applies the caller-selected rate, leaves DMA
off until explicit startup, and uses the callback registered before
that attachment. Replacing registration after retirement changed the
next callback. On GameCube the empty registration kept both previous
callbacks quiet while voice callbacks continued. No runtime
implementation changed, and no physical hardware was used.

## 2026-12-19: ANSND bundled DSP layout

The [bundled layout report](docs/review/evidence/2026-12-19-ansnd-bundled-layout/README.md)
records 24 Wii layout fields and 18 groups of GameCube checks in
private Dolphin. The aligned resident 1,184-byte mixer matched the
recorded upstream digest on both consoles. The probes verified
address mapping, range limits and overlap rejection without
attaching a DSP task. No production implementation changed and no
physical hardware was used.

## 2026-12-19: ANSND DSP cold startup

The [DSP startup report](docs/review/evidence/2026-12-19-ansnd-dsp-startup/README.md)
records five Wii and three GameCube LLE Dolphin handshakes that match
the pinned C startup protocol. The DSP consumed all five ordered
mailbox words and issued the restart request. Production callbacks
independently identified the work area and both output banks.
The normal probes also passed 35 Wii and 28 GameCube guest fields.
No production code changed. Native C playback comparison, emulator
timeout injection and physical hardware verification stay open.

## 2026-12-19: ANSND completed PCM banks

The [PCM parity probe](probes/ansnd-pcm-parity/README.md) compared the
pinned native C and Rust implementations with the same signed mono
48 kHz input. Wii and GameCube Dolphin each matched all 2,880 bytes
in three consecutive completed banks. Each comparison checked six
independent right/left sample values. C exposed three silent
callbacks before the first retained bank; Rust exposed none.
This fixture does not close general mixer, resampling, or physical
audio parity. No production implementation changed.

## 2026-12-19: ANSND half-rate resampling

The [24 kHz input probe](probes/ansnd-pcm-parity/README.md#24-khz-input)
used the same signed PCM input and nominal 48 kHz output as the
unity fixture. Wii and GameCube Dolphin each matched all 2,880
retained bytes against the pinned native C driver. The six signed
sample values checked independently on each console matched their
expected values. The unity regression reproduced its retained
digest on both consoles. No production implementation changed.
Other resampling ratios and physical hardware remain open.

## 2026-12-19: ANSND two-voice clipping

The [clipping fixture](probes/ansnd-pcm-parity/README.md#two-voice-clipping)
starts two full-gain voices in one DSP cycle. Wii and GameCube
Dolphin each matched all 2,880 retained PCM bytes against pinned
native C. Both signed saturation rails and both unsaturated
control values matched the independent expected values on each
channel. The unity and half-rate single-voice regressions passed.
No production code changed or physical hardware ran.

## 2026-12-19: ANSND three-voice mix order

The [voice-order fixtures](probes/ansnd-pcm-parity/README.md#three-voice-mix-order)
used two copies of a waveform and one inverted copy, starting
all three full-gain voices in one cycle. On both Wii and GameCube,
putting the inverted copy in slot 2 clipped the intermediate sum;
putting it in slot 1 did not. Rust matched all 2,880 C bytes per
order per console and the independent signed expectations on both
channels. Unity, half-rate and two-voice clipping digests stayed
unchanged. No production code changed or physical hardware ran.
Mixing with unequal per-voice gains remains open.

## 2026-12-19: ANSND unequal voice and channel gains

The [unequal-gain fixture](probes/ansnd-pcm-parity/README.md#unequal-voice-and-channel-gains)
starts two distinct 48 kHz waveforms with different per-voice
and per-channel gains in one cycle. Rust matched all 2,880 native
C bytes on Wii and GameCube. The left channel clipped where
expected without clipping the right; the right alone cancelled
on two plateaus. Six pairs of signed sample values matched exactly.
Earlier unity, half-rate, two-voice clip and three-voice order
digests stayed unchanged. No production code changed or physical
hardware ran. Looping playback remains open.

## 2026-12-19: ANSND looped PCM

The [loop fixture](probes/ansnd-pcm-parity/README.md#looped-mono-pcm)
starts at source frame 17 and wraps from frame 225 to frame 53.
Wii and GameCube Dolphin LLE matched pinned C for all 2,880
bytes, including three wraps. The independent oracle checked
all 720 right/left sample pairs without a phase adjustment.
Earlier retained PCM digests stayed unchanged. No production
code changed or physical hardware ran. Explicit stop-looping
and ADPCM looping remain open.

## 2026-12-19: ANSND stop-looping and tail completion

The [loop-exit fixture](probes/ansnd-pcm-parity/README.md#stop-looping-and-play-the-tail)
compared native C and Rust at the same live DSP cursor with no
PCM shifting. On Wii and GameCube Dolphin LLE, each matched all
1,200 stereo frames, continued through source frame 457, reported
one finished event, and retained the following silent bank.
The native command was queued from retained postmix ordinal 0;
Rust submitted before preparing the same cursor after retaining
two banks. An earlier Rust trigger exited a loop sooner, so
callback timing is not qualified. No production code changed
and no physical hardware ran.

## 2026-12-19: ANSND decoded mono ADPCM

The [ADPCM fixture](probes/ansnd-pcm-parity/README.md#decoded-mono-adpcm)
used signed nibbles, four block scales, predictor 0, and zero
history. Wii and GameCube Dolphin LLE matched pinned C on all
2,880 output bytes, including all 720 stereo frames checked
independently against the integer decoder. C and Rust program
different logical end addresses; the mapped guard and capture
before the end leave natural completion unverified. No production
code changed and no physical hardware ran.

## 2026-12-19: ANSND ADPCM end and completion

The [ADPCM natural-end fixture](probes/ansnd-pcm-parity/README.md#adpcm-natural-end-approved-boundary-difference)
matched all 504 declared frames on Wii and GameCube Dolphin LLE.
Pinned C played one guard sample at output frame 504, then went
silent. Rust was silent starting at frame 504. Each guest reported
exactly one completion. C and Rust reported completion at
different retained-bank counts; callback timing remains open.

Approved difference: keep Rust's declared playback boundary.
The normal comparison rejects the mismatch. The scoped exception
check requires the exact guard sample only from pinned C and
validates all 960 frames from each guest. The Rust tracer still
shows a lookahead into the deliberately mapped guard header.
General guard-backing validation and physical output remain open.
No production code changed.

## 2026-12-20: ANSND ADPCM mapped guard and Wii probe

ADPCM ending on a complete 14-sample codec block now requires one
complete initialized guard block in the mapped backing. The
production layout check validates the full span before publishing
a voice or a stream refill. Logical sample bytes, decoded count,
and the approved end nibble are unchanged. Callers of
`Samples::resident_bytes` must keep this span mapped through release
and handle platform transport alignment separately.

The standalone [ADPCM guard probe](probes/ansnd-adpcm-guard/README.md)
checks missing, short and out-of-range backing before attachment.
The guarded playback checks four consecutive output banks, counts
one completion, and presents the result only after retirement.
The normal DOL and result screen are verified in private LLE.
No physical Wii or GameCube ran; independent recovery for a later
physical run must still be qualified.

## 2026-12-20: ANSND ADPCM stream refill

The [stream fixture](probes/ansnd-pcm-parity/README.md#adpcm-stream-refill-approved-boundary-difference)
matched all 504 declared frames of chunk A against pinned C on
Wii and GameCube Dolphin LLE. Both published exactly one refill,
loaded the declared nonzero history, and produced the expected
alternating samples from chunk B. Native C emitted one guard
sample at the handoff before starting B. Rust starts B immediately
after A's declared samples. This is an approved boundary difference;
strict raw comparison still rejects it. Callback timing, empty
refills and physical output remain open. No production code changed.

## 2026-12-20: ANSND ADPCM starvation and late data

The [starvation fixture](probes/ansnd-pcm-parity/README.md#adpcm-stream-starvation-late-data-does-not-restart-playback)
made the guarded successor available only after a real FINISHED
event. Wii and GameCube Dolphin LLE recorded three empty requests,
one FINISHED, and no later requests or playback of the successor
on either backend. Both matched the declared 504-frame body.
C repeated the known extra guard sample; Rust remained within
the declared length. The scoped approved difference leaves the
strict raw mismatch visible and checks every retained sample.
Callback ordinals differ and are reported separately. No runtime
implementation changed and no physical hardware ran.

## 2026-12-20: ANSND explicit ADPCM restart

The [restart fixture](probes/ansnd-pcm-parity/README.md#adpcm-explicit-restart-with-fresh-history)
kept the same allocation and installed a fresh resident ADPCM
image only after FINISHED and a quiet interval. Wii and GameCube
Dolphin LLE verified both completions and the fresh B predictor
and history. The original same-request-ordinal runs start B at
different times. At an intentionally matched DSP preparation
phase, the only differences were C's two known extra guard
samples, one past each declared count. The approved check keeps
both raw timelines and strict comparison still fails at the
guard frames. No callback timing or physical parity is claimed.
No production implementation changed.

## 2026-12-20: ANSND ADPCM repeated loop history

The [ADPCM loop fixture](probes/ansnd-pcm-parity/README.md#adpcm-looping-restores-decoder-history)
matched all 720 stereo frames and ten independently expected
history resets in Wii and GameCube Dolphin LLE. The native last
included sample and Rust exclusive endpoint program the same DSP
boundary. Both guests continued playing without a FINISHED
event. No exception was needed, no production implementation
changed, and no physical hardware ran.

## 2026-12-20: ANSND ADPCM loop exit with live history

The [ADPCM loop-exit fixture](probes/ansnd-pcm-parity/README.md#adpcm-exit-preserves-live-decoder-history)
matched the C and Rust stop commands at the same live playback
position. Both Wii and GameCube Dolphin LLE played the full tail
with preserved decoder history, reported FINISHED once, and
went silent. Strict comparison differs only at the same known
C extra guard sample after the declared end. The approved check
validates both complete untrimmed captures and preserves the raw
callback ordinals separately. No production code changed or
physical hardware ran.

## 2026-12-20: ANSND ADPCM half-rate resampling

The [half-rate ADPCM fixture](probes/ansnd-pcm-parity/README.md#adpcm-half-rate-resampling)
matched all 720 stereo frames against pinned C in both Wii and
GameCube Dolphin LLE. The traces confirmed each platform's rate
step and the decoded sample sequence through three consecutive
active banks. Neither platform needed an exception. The check
does not exercise natural termination at half rate. No
production code changed and no physical hardware ran.

## 2026-12-20: ANSND ADPCM half-rate natural termination

The [natural-end fixture](probes/ansnd-pcm-parity/README.md#adpcm-half-rate-natural-end)
confirmed one FINISHED and a quiet fourth bank in both Wii and
GameCube Dolphin LLE. Both DSP traces matched the 252 declared
decoded inputs. Pinned C read one extra guard sample, whose
effect spans eight output frames after filtering. Rust retains
its declared source boundary. This is the same approved native
count overrun; strict raw comparison remains a mismatch.
The check retains both complete captures and records the raw
callback ordinals separately. No production code changed or
physical hardware ran.

## 2026-12-20: ANSND 32 kHz PCM resampling

The [32 kHz PCM fixture](probes/ansnd-pcm-parity/README.md#32-khz-pcm-input)
matched all 720 stereo frames against pinned C on each of Wii
and GameCube Dolphin LLE. All four independent signed gain
checks matched exactly. No exception was needed. This does
not cover natural termination or callback timing. No
production implementation changed or physical hardware ran.

## 2026-12-20: ANSND 96 kHz PCM downsampling

The [96 kHz PCM fixture](probes/ansnd-pcm-parity/README.md#96-khz-pcm-input)
matched all 720 stereo frames against pinned C within Wii and
GameCube Dolphin LLE. Both DSPs used sinc downsampling and the
traces confirmed the source reads through the third bank.
No exception was needed. Natural termination and callback
timing are outside this check. No production implementation
changed or physical hardware ran.

## 2026-12-20: ANSND signed stereo PCM channel routing

The [stereo PCM fixture](probes/ansnd-pcm-parity/README.md#stereo-pcm-channel-routing)
matched all 720 stereo frames against pinned C in Wii and
GameCube Dolphin LLE. Independent checks confirmed the
left/right input mapping, the unequal gains, and exact
silence on the channel driven with zero at four plateaus.
No exception was needed. No production implementation
changed and no physical hardware ran.

## 2026-12-20: ANSND signed 8-bit mono PCM decoding

The [8-bit mono fixture](probes/ansnd-pcm-parity/README.md#signed-8-bit-mono-pcm)
matched all 720 stereo frames against pinned C in Wii and
GameCube Dolphin LLE. The DSP trace confirmed byte-addressed
reads and signed expansion of the input, and all six gain
checks matched exactly. No exception was needed. No production
implementation changed and no physical hardware ran.

## 2026-12-20: ANSND signed 8-bit stereo PCM

The [stereo8 fixture](probes/ansnd-pcm-parity/README.md#signed-8-bit-stereo-pcm)
matched pinned C across all 720 stereo output frames on Wii and
GameCube Dolphin LLE. The trace verified interleaved signed byte
decoding and separate channel gains. All six checks were exact,
including four silent-channel checks. No production code changed
and no physical hardware ran.

## 2026-12-20: ANSND subcycle PCM playback delay

The [2,500 µs delay fixture](probes/ansnd-pcm-parity/README.md#delayed-pcm-onset-within-one-output-bank)
matched all 720 frames against pinned C on Wii and GameCube
Dolphin LLE. The delayed right voice began at frame 120
relative to the undelayed left marker, with no early source
reads. Longer delays and hardware timing remain open. No
production implementation changed and no physical hardware ran.

## 2026-12-20: ANSND multi-buffer PCM playback delay

The [12,500 µs delay fixture](probes/ansnd-pcm-parity/README.md#delayed-pcm-onset-across-output-banks)
found the pinned C onset at frame 360 on both Wii and GameCube
Dolphin LLE. The previous Rust onset was frame 600. WRS now
applies C's initial full-cycle delay step once on the first
running prepare after a successful stopped-to-running start.
The new strict check matches all four raw banks without phase
normalization or an exception. The earlier 2,500 µs case still
starts at frame 120. Host tests cover the one-shot behavior
and selected rounding boundaries; physical output remains open.

## 2026-12-20: ANSND PCM pause and resume position

The [pause/resume fixture](probes/ansnd-pcm-parity/README.md#pcm-pause-and-resume-holds-the-playback-position)
matched all six raw banks against pinned C on Wii and GameCube
Dolphin LLE. Both held the paused voice at source sample 720
for two banks and resumed from it, with a continuous left
marker and no paused right reads. No exception or production
change was needed. No physical hardware ran.

## 2026-12-20: ANSND live PCM gain and playback position

The [live gain fixture](probes/ansnd-pcm-parity/README.md#live-pcm-gain-changes-without-resetting-the-cursor)
matched all 1,200 frames against pinned C on Wii and GameCube
Dolphin LLE. The right gain changed at source sample 720
without a restart or skip; the other voice was unchanged.
No exception or production change was needed. No physical
hardware ran.
