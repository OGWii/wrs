# Original Joy-Con on the Wii's built-in Bluetooth

The SDK owns Classic Bluetooth discovery, HCI/L2CAP and Nintendo HID
exchanges, pairing-material validation, reconnect, logical controller
grouping, player-slot policy, LEDs, and rumble. HBC calls these APIs, decides
when to show a scan or status, and binds normalized input to its menus.
Future saved pairing, reload, or cross-app reconnect should use SDK APIs.
Do not put keys in command-line arguments, logs, UI, or shared artifacts.

The explicit general scan can bring up original Joy-Con halves on a native
radio without SSP. That path verifies the selected peer's address and
left/right type, and waits for supported reporting and stick calibration
before publishing input. It does not count as an authenticated bond.

Hold **L + R** or **ZL + ZR** on opposite halves to combine connected
Joy-Cons. **SL + SR** returns to single mode. A joined pair exposes one
logical controller and one player number. The SDK keeps GameCube port
priority and synchronizes the steady Switch-family LEDs with the roster
used by the application.

## Launch with an existing pair

Before WPAD shutdown, call `ControllerManager::joycon_handoff` for a live
joined pair. Use `JoyConHandoff::append` with the destination image and
the launcher's bounded, double-NUL-terminated argument block. Use the
returned length only on success. Keep the original arguments on failure.
The SDK checks the receiver marker, available bytes and startup argument
count. The optional v1 argument contains the left and right addresses in
SDK byte order. It contains no Bluetooth keys, slot numbers or input state.

On first use, `enable_joycon_join_chord` reads this hint from the sheltered
startup arguments with `JoyConHandoff::receive`. Keep scanning normally.
The manager attempts each missing address once, then resumes general
discovery. An independently registered non-native peer can be paged
directly, including on the original adapter. With no record the original
adapter still requires matching inquiry; SSP adapters can page without
a cached clock. A hint never substitutes for authentication. A registered
Joy-Con waking the host may wait for the host to open HID even on an
inbound ACL. Wait for authentication and encryption before doing so,
and never reopen a control or interrupt channel already in progress. The pair resumes after both addresses and controller types match
live input. SL + SR cancels the pending pair.

Host tests cover the argument contract, reordered slots, single mode,
legacy inquiry filtering and failed first connections. On a Wii, launch
a compatible game from HBC with a joined pair. Check left and right
input, reverse the wake order, and repeat with one half asleep. Check
manual SYNC and scan recovery separately. Automatic wake and physical
reconnection remain unverified. The hint does not preserve an active link
or save a bond.

## Opt-in reconnect probe

`ogc-bt-sync/joycon-reconnect-probe` is off in normal builds. It attempts
a session-only bond after an explicit scan and keeps the negotiated key
in SDK memory. A later general scan that discovers the same Joy-Con
uses that key instead of starting manual pairing again. For both an
incoming and a Wii-initiated reconnect, the link must authenticate and
enable encryption before HID can open. A failed authentication does not
replace the saved key or fall back to manual pairing on that link.
There is no persistence to NAND or cross-app key handoff.

HBC uses the feature name `joycon-reconnect-probe`. A key collected from
the manual pairing exchange remains provisional even if the controller sends
input. The SDK marks it as a verified session bond only after the radio
acknowledges the key reply for the same peer and reports successful
authentication and encryption on that link. A failed wake leaves the
key provisional. The diagnostic reports both counts, never key bytes.
Verification does not save the bond to persistent storage. For the physical
wake test, let both controllers disconnect while HBC stays open, then
press a normal button on each without scanning. Check input before
selecting single or dual mode again.

### Controlled disconnect

In HBC, open HOME → Controllers → Wireless Controller Settings → Switch / Joy-Con.
In a reconnect probe build, select **Probe: Disconnect left Joy-Con** or the
right-side action. The SDK rejects the request unless exactly one connected
controller of that side has a session key candidate or a verified bond.
Wait for the adapter to
confirm disconnection. Press a normal button without a SYNC press or a scan.
The same action is available as `hbc-control.py joycon-disconnect left`.

Wireless Settings also has a separate, session-only **Auto-disconnect** timer
for each Bluetooth Switch Pro or Joy-Con link. It starts at Never. A held
button or a calibrated stick deflection resets that link's timer; regularly
sent neutral packets do not. It disconnects the Bluetooth link, does not
change pairing, and is independent of the Wii Remote timer.

## Shared SDK pairing goal

Pair once, then let a compatible SDK app reconnect even if it starts
independently of HBC. Keep Nintendo's Wii Remote list unchanged. An
HBC-private NAND file can only support that title; it is not a
console-wide backend. Do not store raw keys on removable media or pass
them through app arguments.

The Wii Bluetooth adapter is a candidate, not a selected backend. A
single synthetic record survived a relaunch and a 60-second power
disconnect. The whole-table read stopped after seven records with no
matching completion. No real Joy-Con key was stored. Keep the synthetic
record and other pairings unchanged until the unaffected records can
be verified.

Physical run `1797017215-332184000` returned a matching readback for
the same live left Joy-Con connection, then acknowledged the key
reply and returned Authentication Complete `0x05`. It did not reach
encryption, and the SDK did not verify a bond. A stored-versus-extracted
key mismatch did not explain that result. The cause of the radio
authentication failure remains unknown.

The host regression for an outbound connection via general inquiry
checks reuse of a known Joy-Con's session key, a successful encrypted
path, and rejection of `0x05` without changing the key. The latest
physical run, `1797017826-262588000`, did not reach that case: the
initial scan and one retry did not capture a key. One-button wake
and cross-app authentication remain unverified.

## References and credit

Thanks to Alberto Mardegan (Mardy) for documenting how original Joy-Cons
can connect through the Wii's built-in Bluetooth radio. His April 2026
article, [Teaser: connecting Nintendo Switch controllers to the Wii](https://mardy.it/blog/2026/04/teaser-connecting-nintendo-switch-controllers-to-the-wii.html),
describes the approach and demonstrates original Joy-Cons and a Switch Pro
controller clone.

Companion repositories:

- [BtEmbedded](https://github.com/embedded-game-controller/bt-embedded):
  the Classic Bluetooth stack, including a Wii backend.
- [Embedded Game Controller](https://github.com/embedded-game-controller/embedded-game-controller):
  the controller library used in the demonstration.
- [EGC SDL test](https://github.com/embedded-game-controller/egc-sdl-test):
  the graphical controller visualizer used to test input.

These are technical references, not build or runtime dependencies of the
SDK. Mardegan's demonstration is separate from the SDK verification below.

## Verification

- Physical Wii, **BT trace 10 + Net**: wired GameCube on P1, original
  Joy-Con Pair on P2. DOL SHA-256:
  `c445898bfab34a737b1bbc395ae677e121e8dfb0a4d6f66b0ab8c89c7c2ab12c`.
- Physical Wii, **BT reconnect probe**: the user reported both halves
  connecting and switching from single to dual. Reconnect after sleep was
  still pending. DOL SHA-256:
  `5c3380dc70b93af27121cfc699b2bd65b0e68f3add36cf6a23e06daba64d3e99`.
- Host replay covers rejecting a mismatched peer, refusing input before
  encrypted reconnect, and shared slot/LED policy. It cannot test a radio.
  Dolphin verifies normal emulated GameCube/Wii Remote paths, not native
  Joy-Con wake. Xbox pairing is deferred; no Joy-Con 2 claim is made.

```sh
cargo test --locked -p ogc-bt-sync -p ogc-controller \
  --features ogc-bt-sync/joycon-reconnect-probe
```

### Optional controller appearance

After input becomes ready, the SDK may read the original Switch
controller's six body/button RGB bytes from SPI address `0x6050`. It
checks Device Info's type, peer address and SPI-color flag first; for
legacy Joy-Con setup it reuses the response already obtained during
setup. The reads never write to controller storage. Invalid, absent or
unsupported appearance replies do not block input or disconnect a device.
The WPAD getter checks the live link generation and handle. The manager
exports the two halves in physical left/right order for a joined pair.
See dekuNukem's Device Info and factory SPI notes for the field layout.
