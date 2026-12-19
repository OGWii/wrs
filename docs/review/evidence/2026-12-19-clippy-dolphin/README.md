# Clippy release Dolphin checks

WRS base: `27357ec59c0d8266952d1a60d65c4980c4a6f55f`.
The tested source diff SHA-256 was
`6706e009e034eb2a19f3ca9aed7827daea740187d1e6923fb403973af674cf92`.
The diagnostic source below is not part of the production SDK build.
The emulator used private profiles. No physical Wii test ran.

## Rectangular Mii capture

The normal-mode [probe patch](mii-capture-probe.patch) extends the
[existing Mii probe](../../../../probes/ogc-system-probe/src/mii_probe.rs).
Apply it to a disposable SDK checkout. Copy the four tracked HBC test
assets below from HBC commit `79223e6dc9f9de996d68ba7981c7cd737e11db23`,
`tests/fixtures/`, to `probes/ogc-system-probe/test-data/mii-gfx/` in
that checkout. Do not add those assets to WRS.

| File | SHA-256 |
| --- | --- |
| `mii-body-synthetic.brres` | `f0067ac2d15746720a61e133e661e429ca3d0593d1758748d1b9463f06e41276` |
| `mii-face-synthetic.rfl` | `9c0bcb1e6e50c0d2f2cd0cf1d58f4771747cd3421879a3c6ba2998d6b9493e31` |
| `mii-fx-synthetic.breff` | `fcbc459e329c3c2ef8e7eb5f3efe1a497e5e72700633da0a40550df56d33c98d` |
| `mii-fx-synthetic.breft` | `50ee292b1e9472a76348a4ea58cc76e12a8662b68bef4aab42c0e33b939f1fdd` |

Run `cargo xtask dolphin-validate --probe mii_probe --dolphin "$DOLPHIN_NOGUI" --disable-wii-sd-card --artifact-dir "$WORK/mii"` in the scratch SDK.
Dolphin NoGUI 2609b-dirty, headless Metal: 33 passed, 0 failed and
four valid report pages. Both layouts drew model pixels with intact
trailing canaries: 64 × 48 had 81 opaque colored pixels (FNV-1a
`8a690464`); 48 × 64 had 156 (`99c2a832`). Zero width, zero height
and insufficient buffers were rejected without writes. This is not
an icon, GPU face-mask, or particle output pass.
Candidate DOL SHA-256:
`5fd152625a15696a5f6cb8cd0f5e3e6ec97eeb09f675de5a35f544831d3819eb`.

## ANSND parameter block and validation

Use the [probe source](ansnd-layout-ram.rs) and
[manifest](ansnd-layout-ram.Cargo.toml) as
`probes/ansnd-layout-ram/src/main.rs` and
`probes/ansnd-layout-ram/Cargo.toml` in a disposable SDK checkout.
Build with `cargo xtask build-dol ansnd-layout-ram --bin ansnd-layout-ram --manifest-path probes/ansnd-layout-ram/Cargo.toml --no-dev --output "$WORK/ansnd.dol"`.
Set `PYTHONPATH` to HBC's `tools/` at the revision given above. Use the
[runner](run-ansnd.py) with positional arguments: existing scratch work
directory (with a `tmp` folder), short scratch profile parent, SDK
checkout, NoGUI executable, and DOL. It checks the DOL against the
manifest and linked ELF before boot.

Both Wii PowerPC builds reached the completion marker and matched all
ten RAM words: 128-byte size and 32-byte alignment, big-endian
start/end/position/loop and gain fields, rejection of odd and truncated
address ranges and cross-console rate retarget, and address preservation
after a valid rate change. Candidate DOL SHA-256:
`f386ecd3de9f338ce8f2ddaba78109a01ae346443371ccd5b1212a3305273658`;
baseline DOL SHA-256:
`47d4dbd670c192594ea01a5ef2443d32b1a6fc4588807ed7e277644f96f40129`.
The hardware runtime uses the same routines through a narrower
module boundary. This probe does not start DSP or DMA playback.

## Other production checks

The guarded HBC `usb-controller-hotplug` case built against this WRS
source at HBC fixture revision
`79223e6dc9f9de996d68ba7981c7cd737e11db23`. It used the production
[USB hotplug fixture](../../../../crates/services/ogc-controller/src/usb_hotplug_probe.rs).
It verified failed-close ownership and retry, detach release, neutral
replug and browser input in private NoGUI Metal without USB passthrough.
DOL SHA-256:
`970d0700cfa9c826840542e5114331c86effbe5b25f8e6f1c7e2ea077cbcd450`.

The Wii `aesnd_native_probe` passed 106 checks, `lwp_probe` passed 301,
`gx_api_probe` passed 135, and `arena_probe` passed 17.
The GX and arena tests selected Metal in the scratch host runner.
These results do not replace real media, IOS DMA, physical HBC
recovery, or physical audio verification.

## Scope limits

A paired icon comparison replaced the entire candidate Mii crate with
the committed crate at `27357ec5`, leaving the platform and diagnostic
inputs unchanged. Both builds reproduced the two positive captures and
published an enabled 64 × 64 GPU mask. Both CPU- and GPU-mask icons
still read back transparent with the authored synthetic head fixture.
The result was identical to the committed crate, not a qualified icon
render or a demonstrated regression. Visible icon and particle output
remain separate evidence gaps.

Full physical recovery qualification is separate. The development
watchdog test used an installed HBC binary; its private Mac loopback
route could not reach the HBC receiver. This batch does not change
the development watchdog or installed HBC return path. No approval
for hardware upload is implied by these Dolphin checks.

### Network and readiness distinctions

The normal [startup IP probe](../../../../probes/startup-ip-ram/src/main.rs)
matched all 11 RAM words using scripted inputs. DOL SHA-256:
`4ccf2f38cb4fffc9c599ab42bc6f2c63fe982905b91a625091aa677e7231906a`.
It did not access live network services. In the broad network probe,
the same five unrelated assertions failed at the committed baseline
and in the candidate: four socket-option round trips and the port-zero
connect assertion. The tested startup and retry assertions passed.
The general probe on a firmware-only NAND retained three separate ES
catalog and identity failures; it was not counted as passing.

The candidate Wii `video_probe` passed all 444 checks, including exact
medium attenuation C coefficient bits, distance attenuation modes,
spotlight cutoff and modes, and unordered NaN propagation. The scratch
host runner selected Metal without changing the probe. Candidate DOL:
`1a6c7a7dc81e42632c775e77bdf392c15324ea4271cec3947dbe9f11e128a6a9`.
