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

## Opt-in reconnect probe

`ogc-bt-sync/joycon-reconnect-probe` is off in normal builds. It attempts
a session-only bond after an explicit scan and keeps the negotiated key
in SDK memory. An inbound reconnect using that bond must authenticate and
encrypt its link before input is accepted. A mismatched, rejected, or
timed-out exchange cannot create a session bond. The manual setup remains
the fallback. There is no persistence to NAND or cross-app key handoff.

HBC uses the feature name `joycon-reconnect-probe` and displays the
number of recorded session keys, not their contents. For the physical
wake test, let both controllers disconnect while HBC stays open, then
press a normal button on each without scanning. Check input before
selecting single or dual mode again.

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
