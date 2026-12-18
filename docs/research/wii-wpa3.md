# WPA3-Personal on the internal Wii radio

Research date 2026-12-18. SDK baseline a3aa269b3b70218db2a494890ad6f3d514728627.
This report covers an infrastructure station on an authorized 2.4 GHz
network. It excludes access point mode, Enterprise, vWii and persistent
firmware changes. No driver, dependency or hardware test was added.

## 1. Decision and evidence

**INFERRED.** Keep the original radio as a research candidate. Linux
has a Wii SDIO driver and a host implementation of the security functions.
A radio with a compatible MAC interface need not implement SAE itself.
No evidence reviewed establishes a fundamental requirement to change
the radio on a Wi-Fi equipped Wii.

**BLOCKED for implementation under stock IOS.** The documented station
profile has no SAE selection. No verified alternative gives Broadway
the required management traffic, protection controls and exclusive
ownership. Do not add a WPA3 option to the existing connection API.
A native driver with open radio firmware is the strongest alternative
for a separate laboratory test. Its compatibility with a normal IOS
application remains UNVERIFIED.

**UNVERIFIED on physical hardware.** No reviewed source demonstrates
SAE, required PMF and protected traffic together on an identified Wii
radio. No local Wii, AP or emulator test occurred. The Wii mini has no
original wireless interface to use.

VERIFIED identifies direct evidence of the specified type. A verified
source statement does not certify a physical console. INFERRED identifies
an engineering deduction. UNVERIFIED identifies a hypothesis or missing
measurement. BLOCKED identifies a missing prerequisite.

## 2. Hardware and memory

**VERIFIED documentation.** [WiiBrew hardware](https://wiibrew.org/wiki/Hardware)
lists the Mitsumi DWM-W004 and a Broadcom 4318 core.
[Module inventory](https://deviwiki.com/wiki/Mitsumi_Electric_DWM-W004)
lists BCM4318E and FCC ID EW4DWMW004. The suffix is a secondary
identification. [WiiBrew pinout](https://wiibrew.org/wiki/Hardware/802.11_Wireless)
and [Wii-Linux hardware](https://wiki.wii-linux.org/wiki/Wii) describe
an internal SDIO daughterboard. These sources support a BCM4318 family
identification. They do not identify the die in every console.

| Console and motherboard examples | Evidence and limit |
|---|---|
| RVL-001, RVL-CPU-01, 10, 20, 30 | Original family. Exact module and silicon per revision UNVERIFIED. |
| RVL-001, RVL-CPU-40, 50, 60 | Later boards. No verified revision to radio mapping. |
| RVL-101 Family Edition, RVK-CPU-01, 02 | Internal wireless family. Exact chip, suffix and core revision UNVERIFIED. |
| RVL-201 Wii mini, RVO family | Confirmed limitation. [Nintendo manual, p. 2](https://csassets.nintendo.com/noaext/image/private/t_KA_PDF/WiiMiniOpMn_RVO_en) excludes Wi-Fi. No host software can add a missing radio. |

[Board research](https://bitbuilt.net/forums/threads/shanks-wii-super-thread.66/)
reports several module variants. Its tentative USB description conflicts
with the pinout and operating system sources. Use SDIO. The table is
a sampling list, not a complete bill of materials. Record the radio
separately from the motherboard because a repair can change the module.

**VERIFIED Linux source.** All Linux paths below use
[Linux v6.12, adc218676eef25575469234709c2d87185ca223a](https://github.com/torvalds/linux/tree/adc218676eef25575469234709c2d87185ca223a).
B refers to [drivers/net/wireless/broadcom/b43](https://github.com/torvalds/linux/tree/adc218676eef25575469234709c2d87185ca223a/drivers/net/wireless/broadcom/b43).

- [arch/powerpc/boot/dts/wii.dts lines 140–154](https://github.com/torvalds/linux/blob/adc218676eef25575469234709c2d87185ca223a/arch/powerpc/boot/dts/wii.dts#L140-L154)
  assigns the SD card controller 0x0d070000 and interrupt 7. The radio
  controller has a separate 0x200-byte region at 0x0d080000 and PIC1
  interrupt 8. [mini irq.h lines 23–24](https://github.com/fail0verflow/mini/blob/fc1234b22df95948d463203823d9ccda9833065a/irq.h#L23-L24)
  also distinguishes them. Neither assignment grants a Broadway program
  direct access or interrupt delivery under IOS.
- include/linux/mmc/sdio_ids.h 56–57 and B/sdio.c 24–32, 62–89,
  93–151, 182–184 identify SDIO **02d0:044b**. The separate Broadcom
  identity **14e4:4318** selects a read-after-write quirk. These are
  different identifiers. Neither is a USB VID/PID. Linux sets a
  64-byte block size, registers Sonics Silicon Backplane (SSB) access
  and claims a function interrupt. B/main.c 2134–2135 handles this in
  process context. Check the actual bus width, clock and IRQ routing.
- drivers/ssb/sdio.c 59–93, 140 and 315–326 use a backplane window and
  FIFO reads. B/main.c 4919–4925 selects programmed I/O for SDIO.
  B/pio.c 123–176 configures queues. The radio has device registers,
  shared state and microcode. Do not treat a backplane window as a
  measure of radio RAM. Exact radio memory capacities remain UNVERIFIED.
  The host controller can still use DMA. drivers/mmc/host/sdhci-of-hlwd.c
  57–65 sets 32-bit DMA address and size quirks.
- Broadway runs at about 729 MHz. The console has 24 MiB MEM1 and
  64 MiB MEM2. IOS and the application use part of this memory. The
  radio supports 2.4 GHz 802.11b/g. A 5 GHz only network or an AP that
  excludes legacy stations cannot serve as a WPA3 test for this radio.

## 3. Original IOS and SDK boundary

**VERIFIED static data.** Read the original installed IOS58 v6176
content from the local Dolphin Wii title store. Used the title and
[TMD digest and record method](ios58-v6176-cancel.md#identify-the-firmware).
Checked sizes and TMD SHA-1. The offsets below are hexadecimal file
offsets of printable strings. These are data references. They do not
prove that a command is reachable. No Nintendo content was copied.

| Index | Bytes | SHA-256 | Evidence |
|---|---:|---|---|
| 6 | 172344 | e40000af5f10e99d41519524afffd3e70a4896488d78a77d18fbf41cafbc8aa1 | 28718 and 28740 name WD and USB Ethernet upper interfaces |
| 8 | 71844 | b44d2001dab83662db18412662fc99d360414e47b049c585c3ec2e6622f441cc | f1a8 names /dev/wl0. fb30 names /dev/net/wd/command. f69c concerns association. ffc0 lists station privacy modes. 10cbc concerns a WPA passphrase |
| 9 | 447920 | 94b88cc9691b139595443360e0a1471332fe29727d05b5ec9dabb3fd326b0b95 | 593c8, 59518–59534 and 59618–59634 name WPA, keys and association information. 6835c names WL devices. 6b1c4–6b1e4 concern the Broadcom SDIO host |
| 10 | 42572 | ce95bc49a7282c7b663cb1bf36a1e0fd12003ff6ad9d9d450f2841b6f9017e82 | 9308 names WD. 9674–96ac concern WPA and WPA2 PSK lengths. 99d4 names NCD |

**Confirmed interface limitation.** The WD station diagnostic lists
open, WEP40, WEP104, WPA-PSK with TKIP or AES and WPA2-PSK with AES.
[WD command documentation](https://wiibrew.org/wiki//dev/net/wd/command)
also lists no SAE selector. WPA2-PSK cannot encode an SAE exchange.
The same documentation leaves the low-level call 0x100c incomplete.
Send and receive command names do not establish arbitrary station
management frame access. A DS communication mode is insufficient evidence.

**INFERRED division of work.** NCD manages configuration and locks.
WD presents wireless control and connection events. WL handles Broadcom
SDIO access and has security and association controls. Radio microcode
must handle time-critical MAC operations such as immediate acknowledgements.
Linux demonstrates host processing of higher MAC functions. The exact
split of key derivation, handshake, filtering, counters, retries and
encryption between stock WL and microcode remains UNVERIFIED. Radio
microcode and the IOS WL executable are different components.

**VERIFIED SDK source.** [Original libogc wd.c](https://github.com/devkitPro/libogc/blob/635e9e02878dbdc11a5077089e973df33a93fea5/libogc/wd.c#L90-L140)
opens WD. In crates/services/ogc-wd/src/lib.rs 17–35 are command
constants. Lines 236–326 and 420–468 lock NCD, open WD, scan, close and
unlock. Lines 535–614 expose information and scan helpers.
probes/ogc-system-probe/src/wd_probe.rs 77–109 tests scan results.
An NCD lock does not establish an SDIO controller handoff.
[Wii-Linux boot notes](https://wiibrew.org/wiki/Wii-Linux) distinguish
the historical mini configuration from IOS. Never run two radio owners.

[Dolphin WD Command.cpp](https://github.com/dolphin-emu/dolphin/blob/932908ce7bd60f293e50e87c8648cb4a0742d598/Source/Core/Core/IOS/Network/WD/Command.cpp#L341-L396)
at 932908ce7bd60f293e50e87c8648cb4a0742d598 constructs a scan result.
Send-frame and CallWL enter the unimplemented case. An emulator scan
cannot certify a physical radio, frame control or security negotiation.

## 4. Independent implementations

- **VERIFIED source.** B/Kconfig 76–89 explicitly includes Wii SoftMAC
  SDIO. B/xmit.c 634–807 delivers received frames to mac80211.
  B/main.c 2704–2717 and b43_op_set_key at 4159–4200 permit software
  crypto when firmware lacks acceleration. Line 5581 advertises MFP.
  [Upstream change 75d057bda1fbca6ade21378aa45db712e5f7d962](https://github.com/torvalds/linux/commit/75d057bda1fbca6ade21378aa45db712e5f7d962)
  reports a tested WPA3 connection fix in b43. It does not identify
  the Wii or a BCM4318 test board.
- **Reported limitation on different silicon.** A [BCM4331 report](https://lkml.iu.edu/hypermail/linux/kernel/2610.2/03959.html)
  describes incorrect hardware protection for robust management frames.
  This is a patch report on another chip. Require peer acceptance of
  protected frames even when a driver reports PMF capability.
- **VERIFIED project documentation.** [Wii-Linux](https://wii-linux.org/)
  lists internal Wi-Fi. Its [distribution guide](https://wiki.wii-linux.org/wiki/Bootstrapping_a_Wii-Linux_Distro)
  calls for b43 and OpenFWWF. [Fedora](https://packages.fedoraproject.org/pkgs/b43-openfwwf/b43-openfwwf/index.html)
  includes 4318 in the supported list. This is the best available
  original-radio precedent. It does not verify WPA3 or stock IOS coexistence.
- [NetBSD if_bwi_sdio.c line 84](https://github.com/NetBSD/src/blob/fc42467f664b4c096d42e1fac9873d5acfed2b5f/sys/dev/sdmmc/if_bwi_sdio.c#L84)
  independently matches the Wii device. Linux brcmfmac/cfg80211.c
  2158–2172 and 2487–2494 uses firmware SAE offload on compatible
  FullMAC devices. Do not transfer that capability to a b43 device.

Use Linux and Dolphin as GPL references. Fedora lists OpenFWWF as
GPL-2.0-only. Check exact source, firmware build, distribution terms
and notices before shipping. Check individual hostap and NetBSD files
before reuse. No dependency, firmware distribution or code import is proposed.

## 5. WPA3-Personal compatibility matrix

**Documented protocol requirements.** Use a WPA3-Personal-only station
profile for the first test. See [Wi-Fi Alliance WPA3 v3.4, section 2, mirror](https://device.report/m/e25f59d0ecfe79a756e2baf504b39205b01de76ee96b32154a6700cbd6998047.pdf),
[Aruba SAE and H2E](https://arubanetworking.hpe.com/techdocs/aos/wifi-design-deploy/security/modes/wpa3-personal/)
and [wpa_supplicant configuration](https://android.googlesource.com/platform/external/wpa_supplicant_8/+/ab49c33aef291e4d9cabe9a16f535bca40569a10/wpa_supplicant/wpa_supplicant.conf)
451–471 and 1053–1055. This is an interoperability target. Certification
and other optional profiles require a separate review.

The Broadway column gives an engineering deduction. The last column
describes a requirement for the complete radio interface. None of these
end-to-end operations has passed a Wii WPA3 test.

| Function | Broadway can perform | Required interface or open condition |
|---|---|---|
| SAE authentication | Group 19 P-256, password element, commit, confirm, peer validation and PMK derivation | Exchange SAE authentication frames before association, or a verified equivalent external authentication API. Stock path UNVERIFIED. |
| Password element | Support Hash-to-Element (H2E), SHA-256, HMAC, KDF and HKDF for the selected suite. Review legacy hunting-and-pecking separately. | Select the correct method from AP capabilities and send matching RSN extension information. Test an H2E-only AP. |
| Management TX and RX | Encode and parse management bodies, status, retries and timeouts | Deliver required frame types and security fields intact. Supply TX status or equivalent. Firmware must not override or discard them. |
| Association | Choose SAE AKM 00-0F-AC:8, CCMP-128 and required PMF. Validate RSN information and negotiated capabilities. | Control association request elements and receive the response. A successful scan supplies only discovery data. |
| Four-way handshake | Process EAPOL-Key, derive PTK, check MIC and replay counter, unwrap key data and install GTK and IGTK | Pass EAPOL before authorizing IP. Disable conflicting automatic supplicant behavior or verify a complete offload. |
| AES-CCMP | AES-128 CCM in software for data and individually addressed robust management frames | Preserve the correct headers, packet numbers and tags, or verify hardware protection for each frame class. Avoid double encryption. |
| Protected management frames (PMF) | Check robust management frames, handle SA Query and apply group integrity with BIP-CMAC-128 for this profile | Deliver group integrity fields and unicast protection status. Reject invalid frames before changing link state. SAE frames precede key installation. |
| Key management | Separate PMK, PTK components, GTK and IGTK. Check key IDs, replace keys safely and erase retired material. Use AES key wrap and AES-CMAC where the negotiated suite requires them. | Provide reliable key installation and removal or raw protected traffic. Never reset live counters on a duplicate handshake message. |
| Replay protection | Keep per-key transmit counters, receive packet numbers by traffic class, group integrity counters and separate EAPOL replay state | Preserve counters and authenticated status across retries and rekey. One owner controls each counter. |
| Secure randomness | Run a reviewed cryptographic generator after secure initialization | **BLOCKED** until an entropy source, initialization and reseed policy are qualified. No verified SDK provider was found in the inspected core services. Never seed from time or MAC address alone. |

**VERIFIED code references.** All supplicant paths use
[Android hostap snapshot ab49c33aef291e4d9cabe9a16f535bca40569a10](https://android.googlesource.com/platform/external/wpa_supplicant_8/+/ab49c33aef291e4d9cabe9a16f535bca40569a10/).

- src/common/sae.c 26, 1096, 1347–1364, 2353 and 2394 provide group
  selection, password element preparation, commit and confirm operations.
  wpa_supplicant/sme.c 90, 304, 1269 and 1376–1470 handle station
  authentication and external authentication. src/crypto/random.c
  159–175 relies on the platform random source.
- src/rsn_supp/wpa.c 1221, 1365, 1667 and 2714 install PTK, GTK and
  IGTK and process handshake message three. These functions show that
  key handling remains necessary after SAE.
- Linux net/wireless/nl80211.c 11152–11156 and 12056–12057 expose
  PMF policy to cfg80211. net/mac80211/mlme.c 4304–4372 and 8432
  handle SAE. [net/mac80211/wpa.c](https://github.com/torvalds/linux/blob/adc218676eef25575469234709c2d87185ca223a/net/mac80211/wpa.c#L515-L580)
  515–580 and 929–970 check CCMP and AES-CMAC replay state. These
  are separate responsibilities. A complete Linux port is unnecessary.

## 6. Architecture and effort

**INFERRED estimates.** Assume one engineer with embedded Wi-Fi
experience, a qualified cryptographic library, authorized hardware and
one station profile. Estimates are engineering time after the relevant
prerequisites pass. They exclude certification, new radio firmware
development and an IOS replacement. Failure of a prerequisite can end
an option regardless of time spent.

| Architecture | Dependencies and limitations | Complexity and estimate |
|---|---|---|
| A. Existing IOS with host additions | Preserve IOS networking and USB. Need supported authentication exchange, association, key control, PMF and link events. WD profile alone fails this test. | Lowest integration cost. Allow 2–4 weeks to assess interfaces. No credible delivery estimate without access. |
| B. Native Rust driver with existing radio microcode | Need exclusive SDIO ownership, compatible microcode interface, SSB, calibration, PHY, MAC, interrupts, frame and key access. Stock WL cannot remain a competing owner. No verified reusable stock microcode ABI. | Very high. Roughly 6–12 engineer-months if a documented compatible interface exists. |
| C. Native Rust driver with OpenFWWF | Same host responsibilities as B. Verify exact core, image, initialization tables, calibration and legal distribution. Use reviewed host crypto if acceleration is absent. Preserve regulatory limits. | Very high. Roughly 8–16 engineer-months. Best independent laboratory precedent. IOS coexistence remains open. |

Prefer A only if the interface contract is demonstrated. Use an existing
Wii-Linux installation as a reference for C before committing to a Rust
driver. A separate boot environment may lose IOS USB services. If stock
IOS cannot release the radio while retaining USB, report that limitation
and stop the combined design. Do not silently replace IOS.

### Resource estimates and integration

- At 729 MHz the entire CPU provides about 583 cycles per payload byte
  at 10 Mbit/s aggregate, or 292 at 20 Mbit/s. A 25 percent CPU budget
  gives about 146 or 73 cycles per byte. Include frame copies, MAC work,
  authentication tags and interrupts. These are budgets, not benchmarks.
  Measure P-256 and H2E latency separately from sustained AES-CCM and
  CMAC costs. Check constant-time behavior on 32-bit big-endian PowerPC.
- With four data lines at 25 MHz the ideal SDIO ceiling would be
  100 Mbit/s. One line would give 25 Mbit/s. Both are hypothetical.
  Measure clock, width, transaction overhead, FIFO stalls and interrupt
  latency. The 54 Mbit/s 802.11g PHY rate is not application throughput.
- For initial sizing, 16 RX and 16 TX slots of 4096 bytes use 128 KiB.
  Allow a further 128–384 KiB for queues, crypto workspace, control
  frames and stacks. Start with a 32 KiB MEM1 hot-state budget within
  that allowance and place bulk storage in MEM2 only after access tests.
  Exclude code, firmware staging and IP. Measure high-water marks under
  simultaneous USB load. Exact free RAM and crypto footprint are unknown.
- Use bounded no_std storage. Handle interrupts briefly and move frame
  processing to a worker. Convert byte order per field. Validate lengths
  before access. Require 32-byte cache isolation for DMA and explicit
  completion, cache and callback evidence for each allocation. Reuse
  [ownership principles](../architecture/usb-transfer-ownership.md).
  SDIO requires its own proof. USB completion evidence cannot certify it.
- Keep wireless management separate from data. After authorization,
  convert between 802.11 payloads and Ethernet frames without FCS.
  Reuse crates/services/ogc-ethernet/src/lib.rs 4–17, EthernetDevice,
  for the data interface. Keep EAPOL and management inside the station
  service. Link loss must stop IP traffic. Retain IOS sockets, AX88772
  and optional native IP as separate options. A USB Wi-Fi adapter would
  need its own wireless driver. An Ethernet adapter cannot supply SAE.

## 7. Validation and implementation order

Use only an authorized console, a dedicated test AP and isolated lab
peers. Do not collect third-party traffic. Keep passwords and key data
out of logs. Follow the workspace recovery procedure before any test.
Do not change persistent firmware. No test below authorizes implementation.

1. **Inventory each specimen.** Record console model, board and module
   markings, SDIO ID, chip and core revision, firmware build and hash,
   boot environment and interrupt owner. Use existing trusted diagnostics.
   Mark unavailable fields unknown. Require repeatable identification.
2. **Establish a reference.** On a compatible existing Wii-Linux setup,
   record b43, firmware and supplicant versions. First verify ordinary
   connectivity with a separate WPA2 control profile. Then use a
   2.4 GHz WPA3-only AP with PMF required and legacy rates available.
   Require AP and station agreement on SAE, PMF and CCMP, a completed
   four-way handshake and two-way local traffic. A transition network
   or a ping alone cannot pass. Repeat with H2E required.
3. **Check protection.** Use authorized AP diagnostics and standard
   conformance fixtures. Verify protected unicast management traffic,
   group integrity, SA Query where applicable, rekey, replay rejection
   and disconnect. Require no fallback to PSK. Record only nonsecret
   status and counts. Separate a driver failure from an unsupported AP.
4. **Resolve stock access independently.** Review documented WD and WL
   contracts. Require evidence of each matrix operation or equivalent
   offload. Confirm a supported single-owner handoff and a safe return
   to IOS. If unavailable, keep ordinary IOS applications out of direct
   SDIO control. Do not send undocumented commands to a live console.
5. **Before approval**, qualify entropy, key lifetime, device ownership,
   regulatory settings, resource budgets, recovery and firmware licensing.
   If approved later, implement bounded transport and event handling
   first, then MAC control, reviewed SAE and key handling, PMF, data
   frames and finally optional IP. Test cryptographic implementations
   with published known-answer vectors before connection tests.
6. **Qualify coexistence.** Verify repeated startup, shutdown, AP loss,
   reconnect, traffic during USB storage reads and USB input, memory
   recovery and sustained bidirectional transfers. Measure CPU, latency,
   drops and queue exhaustion. Confirm normal IOS peripherals still
   work after exit. Repeat per module and firmware. A separate Linux
   success cannot certify this stage.

**Final assessment.** The most useful next observation is a verified
WPA3-only association with PMF on a physically identified Wii using an
existing driver. The separate SDK question is whether Broadway can obtain
the necessary radio controls while IOS continues to serve USB. Both
questions remain open. Retain the original hardware for testing. Keep
driver implementation on hold.
