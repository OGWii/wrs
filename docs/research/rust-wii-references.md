# WP14. Independent Rust Wii references

**VERIFIED source only.** Use [Luma](https://github.com/rust-wii/luma)
as an external comparison. Main revision 8389ec7d58de229c39ac5749da273ad128c815d6
has an MIT license with copyright 2020 Grand Star. Keep the notice for
applicable copies. Individual file origins, pull request contributions
and dependency licenses require review before reuse. No source was imported.

| Revision | Luma source | SDK decision |
|---|---|---|
| main above | luma_core/asm/cache.S 51–84 | An unaligned start adds 32 before rounding. Offset 1 and length 1 select two lines. Test exact intersection independently. |
| main above | luma_core/src/allocate.rs 9–27 | The slice path reads uninitialized storage and copies into a second allocation. The array box loses the requested layout. Retain the SDK backing vector and its allocation layout. |
| main above | linker.ld 100–104 and luma_runtime/src/lib.rs 39–61 | Heap size subtracts stack size from 24 MiB. Check the absolute end against reserved regions before any adaptation. |
| PR 22 5df190f1b788f1495e891c7a29414d81e976ffef | luma_core/src/ios.rs 91–146, 215–225 | Separate acknowledgement and reply loops. Box reconstruction precedes identity validation. Both IOCTL buffers are shared slices. Retain SDK in-flight checks and exclusive outputs. |
| PR 23 0bada0ed71e3c54021717dea04f8ae82ed182752 | luma_core/src/sysconf.rs 148–175 | Compare aspect ratio, scan and refresh settings with SDK fixtures. No pairing lifetime evidence. |
| PR 34 f5db3b410de9c64ba0f3a73903d8f86c58afe562 | luma_core/src/pad.rs 24–68 and serial_interface.rs 59–74, 115–135 | Compare button masks and channel length encoding before changing controller support. |
| PR 9 f8ac1dd67ef2b48de10eff4667ab366683112a9c | luma_core/src/exi/usb_gecko.rs 21, 77, 95 | EXI diagnostic transport. No IOS USB termination evidence. |
| PR 29 765893fc8e68cdced14b3c7a8193f0506a1f1d43 | src/bin/vi-draw.rs 32–90 | Compare pixel pair order with SDK framebuffer tests before reuse. |

**UNVERIFIED.** No build, physical test or complete peripheral parity
review of these revisions. No Luma dependency is needed. For original
libogc, libwiieth, Linux, FreeBSD and ASIX use the pinned revisions,
file references and license decisions in the [Ethernet study](ax88772.md)
and the [function comparison](ax88772-audit.md).
