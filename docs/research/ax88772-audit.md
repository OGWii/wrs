# AX88772 discovery and ownership audit

This update supersedes the approval and test order in [the design](ax88772.md).
Architectures A and D and the four crate boundaries are approved. Work packages 0–3
can proceed. Keep IP work on hold until physical raw frame tests pass. Test
removal and shutdown before IP. A working USB path must not require a stack.

## What releases a transfer buffer?

**VERIFIED in SDK source** Use the original request's terminal completion.
For a synchronous call, keep ownership with the calling worker through return.
For an accepted asynchronous request, keep the memory reserved through its
completion callback. Use a synchronized handoff after the last callback access.
Stop new submissions first. Track every request. A cancel callback, device
close, removal, deadline or new device generation cannot substitute for that
completion. Do not infer a byte count from success. Check the count before use.

All SDK line references below use baseline 5fdc4205. U means
`crates/services/ogc-usb-sys/src/lib.rs`. W means
`crates/services/ogc-usb-sys/src/v5_watch.rs`.

| Event | Evidence and decision |
|---|---|
| V5 request rejected | U 2822–2912 releases internal storage on submission error without invoking the data callback. Distinguish rejection from an accepted request that later fails. |
| Accepted control or bulk request | U 2562–2600, 2890–2912. The sync path calls the finish routine after IOCTLV. The async reply calls the same routine. It invalidates and copies input before the client callback and frees private storage afterwards. Wait for worker or callback quiescence before tearing down IPC. |
| V5 close | U 1891–1919 and `crates/services/ogc-usb-events/src/lib.rs` 223–232 remove registrations. The V5 branch does not issue an IOS close to abort bulk IN. Its notification is not a transfer reply. |
| Interrupt cancellation | U 4413–4508. Directional interrupt IN only. The data request must still complete. No verified bulk cancellation primitive was found. |
| Device change | U 1226–1258, 1314–1322, 1686–1744 and W 92–133, 236–258. A pending generation protects the watch buffer. Rejected submission or matching completion releases it. An ambiguous close quarantines it. This protection applies only to the watcher. |
| DMA location | `crates/services/ogc-usb-sys/src/v5_layout.rs` 8–22 checks the MEM2 range and 32-byte lines. U 2840–2866 can allocate a private transfer buffer. An outstanding read can still copy back into caller memory. Keep both lifetimes. |

**BLOCKED** No independent proof of IOS bulk abort or a maximum idle wait
exists here. A synchronous worker that never returns must retain its storage.
Do not start unbounded bulk reads in this discovery probe. A future shared
USB change must prevent new submissions during drain, distinguish transfers
from notifications, preserve storage on timeout and test callback races.
Do not add an ASIX-only cancellation mechanism.

**INFERRED** For the first controlled drain experiment, use a separate peer
that can send a known wake frame. Submit one read with retained storage. Stop
new work, trigger the event under test and log the request identity and reply.
If still pending, send the wake frame. A reply after the frame proves a
completed read only. It cannot prove that close cancelled the request. If no
reply arrives, keep storage and record a failed drain. Do not reload IOS.
Repeat with a silent peer, cable loss, unplug, completion before stop and
late completion. Require zero outstanding calls, joined workers, complete
callback handoff and intact guards before a separate reload trial.

## Reference and license audit

**VERIFIED source** [libwiieth](https://github.com/hotdog-face/libwiieth/tree/4e0d0c3d8697b648efd9571f82daea588b65a531)
was examined at 4e0d0c3d8697b648efd9571f82daea588b65a531.
The downloaded source archive SHA-256 was
`9c1ce095e34e4274833e2510aee05c00d31f0d936b8e8fe0175b616d09670e07`.

| Files | Finding and reuse decision |
|---|---|
| `LICENSE` 1–25 and `source/asix.c` 1–6 | MIT notice. The author cites Linux reset logic. Check the origin of any proposed code extraction against GPL sources before importing it. Keep the copyright and permission notice with substantial copies. |
| `source/netx.c`, `source/sys_arch.c`, `source/wiieth.c`, `source/wiieth_internal.h` | Each has an MIT notice. Adaptation is possible under those terms. No need to import the C runtime. |
| `include/wiieth.h`, `include/wiieth_asix.h`, `include/wiieth_netx.h` | Each declares MIT. Use as API references. |
| `source/port/lwipopts.h`, `source/port/arch/cc.h`, `source/port/arch/sys_arch.h` | Each declares MIT. These configure the C port. Exclude them from the Rust driver. |
| `Makefile` 1–25, `lwip/VERSION`, `lwip/COPYING` 1–14 | The library builds the driver, port and selected lwIP files with libogc and devkitPPC. The lwIP root terms require BSD notices and prohibit endorsement. Check individual notices before redistribution. |

All 201 bundled C and header files matched their same-path files under
[upstream lwIP src](https://github.com/lwip-tcpip/lwip/tree/STABLE-2_2_1_RELEASE/src)
byte for byte. This establishes provenance for those files. It does not
establish a uniform license for every optional header. No reference code,
examples, libraries or firmware were imported. The external Wii report in
`README.md` 52–66 remains **UNVERIFIED on our hardware**.

## Function comparison

The tables cover the four first-party C translation units in `source/`.
Numbers following names are source lines. Grouped rows list each function
that shares a decision. The bundled TCP/IP implementation is a separate
dependency. Its internal functions are outside the device driver comparison.

S means `crates/services/ogc-usb/src/lib.rs`. N means
`crates/services/ogc-network/src/lib.rs`. L means
`crates/core/ogc-lwp/src/lib.rs`. P means
`probes/ogc-system-probe/src/ax88772_probe.rs`. A means
`crates/services/ogc-asix/src/lib.rs`. E means
`crates/services/ogc-ethernet/src/lib.rs`. A, E and P are new in this change.
The C behavior is **VERIFIED in source**. The decisions are design guidance.

### asix.c

| Function | SDK comparison and decision |
|---|---|
| step 85 | Use P and ProbeLogger to preserve signed results by operation. |
| msleep 89 | Use worker timeouts. Never sleep in a completion callback. |
| ax_write 91 | S 462 write_ctrl_msg. Keep cache work in U. Require an approved command profile. |
| ax_read 101 | S 344 read_ctrl_msg. Confirm exact reply size before decoding. |
| asix_vendor 113 | No generic public command tunnel. Restrict the initial session to reviewed read requests. |
| asix_mdio_read 118 | No SDK ASIX equivalent. Serialize software MII, read, restore. Check every result. |
| mdio_write 128 | Same transaction boundary. Encode little-endian words. Restore even on error. |
| supported 139 | A is_candidate includes the four C IDs plus OEM pairs. It grants no write access. |
| asix_present 143 | Use the vendor-only snapshot and preserve errors. C combines missing and list failure. |
| asix_is_open 152 | Use an owned generation and explicit session state. |
| asix_mac 153 | Return a validated six-byte value through E. |
| asix_open 155–255 | C allocates IPC buffers, selects the first match, opens, reads descriptors, configures and resets. P inspects all candidates by V5 ID. S 51–117 supplies handle and descriptor APIs. U 1762–1778 attempts resume on open. P skips it. Reject missing bulk pairs. Never copy the C fallback endpoint numbers. |
| asix_link 257 | Read BMSR twice. Check both negotiated ability reads before interpreting speed and duplex. |
| asix_apply_link 267 | Update medium only after successful negotiation and check the write result. |
| asix_send 276 | A encode_classic and S 436. Validate frame and endpoint packet size. Reject short writes. |
| rx_loop 297 | A decode_classic and S 318. Retain incomplete bytes including missing odd padding. Consume only complete records. Keep USB lifetime outside the parser. |
| asix_start_rx 327 | One owned worker. Join it during shutdown. No worker in P. |
| asix_stats 335 | Keep counters and last error in session state. Do not issue fresh MII reads during teardown. |
| asix_close 352 | C locks control and TX, closes and polls rx_running until timeout. It documents no reopen. U 1891–1919 gives no equivalent bulk wake guarantee. Require terminal completion before reuse. |

### wiieth.c and netx.c

| Function | SDK comparison and decision |
|---|---|
| wiieth_set_log 24, wiieth_logf 28 | Use existing probe logging outside interrupt context. |
| wiieth_set_hostname 25 | Optional stack configuration. Defer. |
| wiieth_sniff_hook 26 | Use peer captures for verification. No public DMA buffer hook. |
| low_output 40, rx 47 | E try_send and receive replace pbuf coupling. Keep caller and USB storage separate. |
| nif_init 55 | E mac and mtu. Network flags belong to the future stack adapter. |
| link_watch 70 | E poll and link_up. Avoid an immortal link thread. |
| tcpip_ready 86 | No lwIP startup semaphore in the frame driver. |
| wiieth_present 88 | P vendor discovery. |
| wiieth_start 90, netx_init 16 | N 54–118 remains IOS only. Use explicit backend selection. Avoid implicit startup or fallback during ownership tests. |
| wiieth_ip 117, netx_gethostip 38 | N 130 returns the IOS address. Keep native addresses separate. |
| wiieth_gateway 122 | Future native routing state. No Ethernet equivalent. |
| wiieth_link 127 | E link_up independent of DHCP. |
| wiieth_stop 129 | The C wrapper only calls asix_close. Require full worker shutdown before reinitialization. |
| wiieth_status 136 | Separate link, address, lease and counters. |
| res 146 | N 126 converts IOS errors. Keep native error types separate. |
| wiieth_socket 148, netx_socket 40 | N 451 socket. Avoid descriptor range dispatch. |
| wiieth_bind 149, netx_bind 43 | N 488 bind. Keep backend ownership. |
| wiieth_listen 150, netx_listen 46 | N 500 listen. Preserve backlog semantics. |
| wiieth_accept 151, netx_accept 47 | N 511 accept. The child inherits its backend. |
| wiieth_connect 157, netx_connect 54 | N 538 connect. Keep timeout policy in the stack. |
| wiieth_send 158, netx_send 57 | N 570 send. Preserve partial stream writes. |
| wiieth_recv 159, netx_recv 63 | N 604 recv. Distinguish EOF and would-block. |
| wiieth_sendto 160, netx_sendto 60 | N 584 sendto. Preserve datagram boundaries. |
| wiieth_recvfrom 163, netx_recvfrom 66 | N 618 recvfrom. Bound source address copy. |
| wiieth_close 169, netx_close 73 | N 807 close. Release through the owning backend. |
| wiieth_get_nonblock 170, wiieth_set_nonblock 171, netx_fcntl 74 | N 1012 fcntl. Translate flags only in a future compatibility layer. |
| wiieth_set_timeout 176 | N 970 setsockopt. Use separate receive and send deadlines. |

### sys_arch.c

| Function | SDK comparison and decision |
|---|---|
| lwip_port_log 20, lwip_port_assert 28 | Use structured diagnostics. Treat failed invariants as errors. |
| sys_init 32, sys_now 34 | No separate OS port. Pass monotonic time to E poll. |
| sys_arch_protect 36, sys_arch_unprotect 41 | Avoid global IRQ masking. Use the existing USB callback synchronization. |
| timed_wait 44 | L 229–234 condition waits. Check the deadline after wake. |
| sys_sem_new 50, sys_sem_free 59, sys_sem_signal 67, sys_arch_sem_wait 74 | L 173–240 provides the mutex and condition pair for timed counting. L 280 provides a semaphore wait. |
| sys_mutex_new 91, sys_mutex_free 98, sys_mutex_lock 104, sys_mutex_unlock 105 | L 173–204 mutex handles. Avoid recursive locking with one control owner. |
| sys_mbox_new 107, sys_mbox_free 119 | L 300–366 message queues. Bound storage before starting I/O. |
| put 129, sys_mbox_post 134, sys_mbox_trypost 141 | L 325 send. Backpressure must preserve completion information. |
| sys_mbox_trypost_fromisr 149 | C delegates to the mutex path. Use atomic publication in callbacks. |
| sys_arch_mbox_fetch 150, sys_arch_mbox_tryfetch 170 | L 353 receive. Keep timeout and empty results distinct. |
| thread_tramp 184, sys_thread_new 190 | Use the SDK thread owner and join on stop. No C trampoline required. |

## Portable stack experiment

**VERIFIED build only** An isolated no_std library built with the prepared Wii
compiler and `targets/powerpc-nintendo-none.json`. The local cache provided
smoltcp 0.13.1. This differs from the 0.12.0 design reference. Disable default
features. Select medium-ethernet, proto-ipv4, socket-icmp, socket-udp,
socket-tcp, socket-dhcpv4 and socket-dns. The release LLVM constants for
`size_of` gave these values on the 32-bit big-endian target.

| Type | Bytes |
|---|---:|
| iface::Interface | 368 |
| iface::SocketStorage | 336 |
| socket::tcp::Socket | 312 |
| socket::udp::Socket | 76 |

SocketStorage already reserves space for a socket. Do not add its variant
size twice. These values exclude packet buffers, thread stacks and code.
No IP traffic, link test or complete memory budget was measured.
The offline dependency manifests declare 0BSD for smoltcp and managed,
MIT or Apache-2.0 for bitflags, cfg-if, hash32, heapless and stable_deref_trait,
and Unlicense or MIT for byteorder. Recheck the actual selected versions
before adoption. No stack dependency enters the SDK.

## Physical qualification addendum

**UNVERIFIED** Start with a marked TU2-ET100 and use an RVL-015 as a control.
Record the actual chip evidence and device version. Do not infer the revision
from the model label. Obtain an independent USB descriptor dump before testing.
Preserve a recovery and logging channel independent of the test adapter.
Follow the workspace hardware procedure. Do not start with a shared active
transfer. Repeat on each claimed OEM and revision combination.

Build with `cargo xtask build-ax88772-probe`. The existing system probe
package produces `target/xtask/probes-agent/ax88772_probe.dol`. It checks
the VEN snapshot and requests the descriptor tree by device ID. It does
not open or resume the adapter, submit chip commands or start bulk I/O.
It records every ID and checks candidate descriptors and one bulk pair.
A no-adapter control must fail the candidate check. An unavailable list must
report an error. Compare the endpoint fields with the independent dump.
U 2058–2129 exposes one interface per V5 configuration. A pass cannot
establish a unique interface on a composite device. The snapshot is not a
lease. Run this probe with serialized host startup and shutdown. If shutdown
fails, record the status and do not infer that reload is safe.

| Additional physical check | Preliminary pass condition |
|---|---|
| Remove USB during RX, TX and control | Record each submission and its matching completion. Reject late payloads. No guard damage or reuse during drain. |
| Remove the cable during TX | Record link loss separately from USB removal. Do not replay uncertain sends. Restore traffic after renegotiation. |
| Initialize and stop repeatedly | At least 20 cycles. Compare host, queue, worker, heap and slot totals after each drain. |
| Operate another USB device | Keep a HID stream and read-only storage operation active. Confirm continued reports and equal read hashes. Never close a borrowed host. |
| Detect leaks | Record baseline after warm-up, peak and post-drain allocation totals by pool. Require zero lost slots and no growth in live allocations. |
| Reload IOS | Only after confirmed termination. Verify zero outstanding transfers, no old callbacks and fresh enumeration after reload. |
| IOS networking active and inactive | Separate boots with IOS off, Wi-Fi active and wired active. Log conflicts and peer traffic. Stop on ambiguous ownership. Agent reporting can activate IOS networking. Use independent local evidence for the inactive case. |
| Raw bidirectional traffic | Before IP, run at least 30 minutes with sequenced peer frames. Reconcile counts, payload hashes, latency, drops, guards and peak allocation. Require no unexplained loss or corruption. |
| Reconnect | At least 20 physical disconnect and reconnect cycles. Require new enumeration, fresh traffic and balanced resources each time. |

Save the report, run identity, DOL hash, peer capture and failure details
for each run. Host tests and external reports cannot close these gates.
The original TCP endurance test still applies after IP work is authorized.
