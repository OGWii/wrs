# Portable controller protocols

`ogc-controller-protocol` is a dependency-free, allocation-free `no_std` crate.
It contains Nintendo Switch and original Joy-Con HID reports, calibration,
setup requests and packet handling, Switch Pro USB setup, Xbox Classic
Bluetooth reports, generic HID descriptor/input decoding, and Wii U GameCube
USB adapter reports. It also provides the normalized button and axis types
and the existing Switch, Xbox, and Pokkén report mappings.

`wiiuse-rs` remains the separately reusable `no_std` protocol crate for Wii
Remotes and their extensions. Its existing license and API are unchanged.
The new crate does not depend on it.

Broadway's `ogc-bt-sync` and `ogc-controller` keep their existing import
paths by re-exporting the protocol implementations. The Bluetooth host,
IOS USB and PAD polling, link-key storage, timers, player assignment, and
Joy-Con grip policy remain in their owning services. No platform should
read the in-memory layout of a Rust report across CPUs: map fields to an
explicit wire or C ABI at the platform boundary. Session keys must be
consumed by the transport owner, not logged or put in gamepad state.

For prior work on original Joy-Cons over the Wii's built-in Bluetooth, see
[References and credit](joycon-classic-pairing.md#references-and-credit).

## Starlet compile check

Use the workspace nightly and the custom big-endian ARM926EJ-S target:

```sh
cargo build -p ogc-controller-protocol -p wiiuse-rs \
  --target targets/armebv5te-nintendo-starlet.json \
  -Z json-target-spec -Z build-std=core,alloc \
  -Z build-std-features=compiler-builtins-mem
```

The target is a bare Rust library target. It does not install a Starlet
runtime or change Nintendont. Nintendont still needs an ARM transport
adapter and a tested C or shared-memory boundary before any GameCube game
can use these controllers. A successful compile is not a Bluetooth or
physical Wii test, and support for unimplemented controller transports
(such as BLE Xbox) is not implied.

## Verification scope

The four protocol/controller suites cover Nintendo setup and packet validation,
old and new Xbox report layouts, HID descriptor bounds, GameCube adapter
ports, and Wii Remote reports. A public API test exercises the shared
decoders without linking an IOS or USB backend. The ARM object headers
identify big-endian ARMv5TE and ARM926EJ-S. The HBC compatibility check
compiles a normal PowerPC DOL and exercises bare Wii Remote IR in Dolphin.
Neither check is physical hardware evidence. Independent source review
and an in-game Starlet transport test remain open.
