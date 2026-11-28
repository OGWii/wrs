# IOS58 missing-ticket failed-launch probe retry

Date: 2026-11-27. This attempt prepared the existing `ios_reload_probe` for a
private NAND fixture with the IOS58 ticket removed. It did not run the DOL.

## Fixture

The fixture is `target/nand-ios58-no-ticket`, made as a copy-on-write copy of
the installed Dolphin NAND. The source NAND still has
`ticket/00000001/0000003a.tik`; its SHA-256 is
`c39f5787e63891eedef3d43c3ff1466e150669d55cf57e6a7d2ddd0788ea943a`.
That ticket is absent from the fixture. The IOS58 `title.tmd` and
`00000018.app` in the fixture match the source byte-for-byte. Their SHA-256
values are `010ade26a0d961f92039feeeb88cb715fa9ff69ea9c9569aaad271a512c4ceb7`
and `8a96a90404d390f97a3fa44248a60e74a7ae655237ce5173d5b4e83013f77421`.

This establishes only that the fixture omits the installed IOS58 ticket while
preserving the IOS58 TMD and content. The probe checks the active IOS first.
This is required because the missing ticket is for the active IOS58 title. It
does not prove that Dolphin ES returns an error for `ES_GetNumTicketViews`, or
that `reload_ios` takes its failed launch path.

## Build and runner result

The probe DOL was built with:

```sh
cargo xtask build-dol ogc-system-probe --bin ios_reload_probe \
  --probe-features ios-reload-probe,dolphin-automation \
  --output target/ios_reload_probe-missing-ticket.dol
```

Its SHA-256 is
`7fd08dcf38e17c2ced0c6bcce9565116c8109a85a9f58ec5075f46f08f0eb973`.

The runner command was:

```sh
cargo xtask dolphin-validate --probe ios_reload_probe \
  --dolphin /Applications/Dolphin.app/Contents/MacOS/Dolphin \
  --nand-dir target/nand-ios58-no-ticket \
  --artifact-dir docs/dolphin-runs/2026-11-27-ios58-missing-ticket-retry
```

The runner stopped before booting the DOL. Dolphin exited on its `--version`
check with `SIGABRT` and printed:
`Incompatible processor. This Qt build requires the following features: neon`.
That attempt has no probe result.

## Follow-up on 2026-11-28

Dolphin 2609a booted the same fixture. The standard probe recorded an
actual IOS reload result of `-4100` and failed its two success-path
assertions. The dedicated variant passed **27 checks with zero failures**.
It confirmed that the version stayed at IOS58, IPC reset was never reached,
ES could query the installed title count, STM closed and reopened, and IPC
opened and closed `/dev/fs` after the error. The first dedicated build
expected zero from `ogc_stm::init`. The public operation returns one on
success, which the final probe checks. [Probe log](missing-ticket.log) ·
[Run and fixture identities](result.json)

To reproduce, set `DOLPHIN_BIN` to the Dolphin executable and verify the
fixture against the recorded hashes. Then use the existing probe:

```sh
test ! -e target/nand-ios58-no-ticket/ticket/00000001/0000003a.tik &&
cargo xtask build-dol ogc-system-probe --bin ios_reload_probe \
  --probe-features ios-reload-missing-ticket-probe --no-dev \
  --output target/xtask/probes-dolphin/ios_reload_probe.dol &&
cargo xtask dolphin-validate --no-build --probe ios_reload_probe \
  --nand-dir target/nand-ios58-no-ticket --dolphin "$DOLPHIN_BIN"
```

This first variant covers recovery after an actual missing-ticket reload
error in Dolphin. The extension below checks pending request ownership.

## Pending requests across the real error

The extended run passed 48 checks. The normal NAND control passed 144 checks.

The extended probe holds a raw STM event request and a formatted USB ACL
receive across a second reload attempt. IOS again returns `-4100`. The two
original request records, callback reservations, and formatter storage
remain owned, and both callback counts stay at zero. Releasing the STM
hook completes the raw request once with result zero.

The first run showed that closing the USB descriptor returned zero while
the formatted request stayed pending. The final run verifies that behavior,
then loads IOS57 from the same private fixture. After IOS57 accepts the
handoff, the formatter callback runs once with `IPC_ENOENT`, and the
output canary remains intact. Request records, callback slots, and
formatter allocations return to their original counts.

The IOS57 ticket and TMD were present before the run. Its boot content
`shared1/0000005b.app` is 168,920 bytes, and SHA-1
`2d0239d07180ca98bf51f5f2de1aa9d13e96e5a8` matches the TMD.
See [pending request log](pending-requests.log) and the updated
[run identities](result.json).

An actual fresh `/dev/es` handshake failure and physical Wii behavior
remain open.
