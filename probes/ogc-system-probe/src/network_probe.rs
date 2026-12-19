use core::ffi::c_void;
use core::mem::size_of;
use core::ptr::null_mut;

use crate::probe_support::ProbeLogger;

use ogc_network as network;
use tinysmb_sys as smb;

#[cfg(feature = "dolphin-automation")]
pub fn probe_smb_fixture(logger: &mut ProbeLogger) {
    if option_env!("LIBOGC_DOLPHIN_SMB_FIXTURE") != Some("1") {
        logger.note(
            "UNTESTED TinySMB connected operations: SMB fixture was not selected at build time",
        );
        return;
    }
    logger.section("TINYSMB CONNECTED FIXTURE");
    let network_status = network::init();
    logger.record("TinySMB fixture initializes network", network_status >= 0);
    if network_status < 0 {
        return;
    }
    let socket = lwip_sys::socket(
        lwip_sys::AF_INET,
        lwip_sys::SOCK_STREAM,
        lwip_sys::IPPROTO_IP,
    );
    if socket >= 0 {
        let mut nonblock = 1u32;
        let ioctl = unsafe {
            lwip_sys::ioctl(
                socket,
                lwip_sys::FIONBIO,
                (&mut nonblock as *mut u32).cast(),
            )
        };
        let mut address = lwip_sys::SockAddrIn {
            sin_len: core::mem::size_of::<lwip_sys::SockAddrIn>() as u8,
            sin_family: lwip_sys::AF_INET as u8,
            sin_port: 14445u16.to_be(),
            sin_addr: lwip_sys::InAddr {
                s_addr: u32::from_ne_bytes([127, 0, 0, 1]),
            },
            sin_zero: [0; 8],
        };
        let first = unsafe {
            lwip_sys::connect(
                socket,
                (&mut address as *mut lwip_sys::SockAddrIn).cast(),
                core::mem::size_of::<lwip_sys::SockAddrIn>() as _,
            )
        };
        let second = unsafe {
            lwip_sys::connect(
                socket,
                (&mut address as *mut lwip_sys::SockAddrIn).cast(),
                core::mem::size_of::<lwip_sys::SockAddrIn>() as _,
            )
        };
        logger.note_i32("TinySMB fixture direct nonblocking ioctl", ioctl);
        logger.note_i32("TinySMB fixture direct connect first", first);
        logger.note_i32("TinySMB fixture direct connect second", second);
        logger.record(
            "TinySMB fixture diagnostic socket closes",
            lwip_sys::close(socket) == 0,
        );
    } else {
        logger.record("TinySMB fixture diagnostic socket opens", false);
    }
    smb::set_dolphin_fixture_port(14445);
    let mut connection = 0;
    // SAFETY: All strings and the output handle remain live for the call.
    let connected = unsafe {
        smb::connect(
            &mut connection,
            c"probe".as_ptr(),
            c"probe".as_ptr(),
            c"OGC".as_ptr(),
            c"127.0.0.1".as_ptr(),
        )
    };
    logger.note_i32("TinySMB fixture connect result", connected);
    logger.record("TinySMB fixture connects", connected == smb::SMB_SUCCESS);
    if connected == smb::SMB_SUCCESS {
        const CONTENT: &[u8] = b"libogc-rs SMB probe\x00\x7f\xa5";
        // SAFETY: The file path and connection remain valid until cleanup.
        let file = unsafe {
            smb::open_file(
                c"probe-data.bin".as_ptr(),
                smb::SMB_OPEN_READWRITE,
                smb::SMB_OF_CREATE | smb::SMB_OF_TRUNCATE,
                connection,
            )
        };
        logger.record("TinySMB fixture creates a file", !file.is_null());
        if !file.is_null() {
            let mut observed = [0u8; CONTENT.len()];
            // SAFETY: Both buffers are live and the file remains open.
            let written =
                unsafe { smb::write_file(CONTENT.as_ptr().cast(), CONTENT.len(), 0, file) };
            let read =
                unsafe { smb::read_file(observed.as_mut_ptr().cast(), observed.len(), 0, file) };
            logger.note_i32("TinySMB fixture write result", written);
            logger.note_i32("TinySMB fixture read result", read);
            logger.record(
                "TinySMB fixture writes and reads known bytes",
                written == CONTENT.len() as i32
                    && read == CONTENT.len() as i32
                    && observed == CONTENT,
            );
            smb::close_file(file);
            let stale =
                unsafe { smb::read_file(observed.as_mut_ptr().cast(), observed.len(), 0, file) };
            logger.record(
                "TinySMB closed file handle is rejected",
                stale == smb::SMB_ERROR,
            );
        }
        let mut entry = smb::SmbDirEntry::default();
        // SAFETY: The search pattern and output entry are valid for each call.
        let search = unsafe {
            smb::find_first(
                c"probe-data.bin".as_ptr(),
                smb::SMB_SRCH_ARCHIVE,
                &mut entry,
                connection,
            )
        };
        logger.note_i32("TinySMB fixture search result", search);
        logger.record(
            "TinySMB search finds the archive file",
            search == smb::SMB_SUCCESS && entry.attributes & u32::from(smb::SMB_SRCH_ARCHIVE) != 0,
        );
        if search == smb::SMB_SUCCESS {
            let closed = unsafe { smb::find_close(&mut entry, connection) };
            logger.note_i32("TinySMB fixture search close result", closed);
            logger.record("TinySMB search closes", closed == smb::SMB_SUCCESS);
            logger.record(
                "TinySMB closed search handle is invalidated",
                entry.sid == 0,
            );
        }
        let removed = unsafe { smb::delete_file(c"probe-data.bin".as_ptr(), connection) };
        logger.record(
            "TinySMB fixture removes its file",
            removed == smb::SMB_SUCCESS,
        );
        let open_at_disconnect = unsafe {
            smb::open_file(
                c"open-at-disconnect.bin".as_ptr(),
                smb::SMB_OPEN_READWRITE,
                smb::SMB_OF_CREATE | smb::SMB_OF_TRUNCATE,
                connection,
            )
        };
        logger.record(
            "TinySMB opens a file before connection close",
            !open_at_disconnect.is_null(),
        );
        smb::close_connection(connection);
        let stale = unsafe { smb::path_info(c"probe-data.bin".as_ptr(), &mut entry, connection) };
        logger.record(
            "TinySMB closed connection handle is rejected",
            stale == smb::SMB_ERROR,
        );
        if !open_at_disconnect.is_null() {
            let mut byte = [0u8; 1];
            let stale_file = unsafe {
                smb::read_file(byte.as_mut_ptr().cast(), byte.len(), 0, open_at_disconnect)
            };
            logger.record(
                "TinySMB file from closed connection is rejected",
                stale_file == smb::SMB_ERROR,
            );
        }
        let mut fresh_connection = 0;
        let fresh = unsafe {
            smb::connect(
                &mut fresh_connection,
                c"probe".as_ptr(),
                c"probe".as_ptr(),
                c"OGC".as_ptr(),
                c"127.0.0.1".as_ptr(),
            )
        };
        logger.record("TinySMB reconnects after close", fresh == smb::SMB_SUCCESS);
        if fresh == smb::SMB_SUCCESS {
            let removed =
                unsafe { smb::delete_file(c"open-at-disconnect.bin".as_ptr(), fresh_connection) };
            logger.record(
                "TinySMB fresh connection removes prior file",
                removed == smb::SMB_SUCCESS,
            );
            smb::close_connection(fresh_connection);
        }
    }
    // SAFETY: The device name and credentials are static NUL-terminated data.
    let mounted = unsafe {
        smb::init_device(
            c"smbtest".as_ptr(),
            c"probe".as_ptr(),
            c"probe".as_ptr(),
            c"OGC".as_ptr(),
            c"127.0.0.1".as_ptr(),
        )
    };
    logger.record("TinySMB fixture mounts device", mounted);
    if mounted {
        probe_smb_search_flags(logger);
    }
    // SAFETY: The name remains valid and close_device accepts a C string.
    unsafe { smb::close_device(c"smbtest".as_ptr()) };
    let stale_device = unsafe { smb::check_connection(c"smbtest".as_ptr()) };
    logger.record(
        "TinySMB closed device is invalidated",
        mounted && !stale_device,
    );
    smb::set_dolphin_fixture_port(0);
    logger.record(
        "TinySMB fixture deinitializes network",
        network::deinit() >= 0,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_smb_search_flags(logger: &mut ProbeLogger) {
    use ogc_sysbase::{DirIter, Stat, device_op_tab, find_device};

    let path = c"smbtest:/flag-test";
    for (flags, expected, label) in [
        (0, 1, "TinySMB zero search flags return only the file"),
        (
            smb::SMB_SRCH_DIRECTORY,
            3,
            "TinySMB directory search flags return file and directory",
        ),
    ] {
        smb::set_search_flags(flags);
        let result = (|| {
            let table = device_op_tab(path)?;
            let ops = unsafe { table.as_ref()? };
            let (open, next, close) = (ops.diropen_r?, ops.dirnext_r?, ops.dirclose_r?);
            let mut state = [0u64; 1200];
            if ops.dir_state_size > core::mem::size_of_val(&state) {
                return Some(-2);
            }
            let mut iter = DirIter {
                device: find_device(path),
                dir_struct: state.as_mut_ptr().cast(),
            };
            let mut filename = [0u8; smb::SMB_MAXPATH];
            let mut stat = Stat::default();
            let mut found = 0;
            unsafe {
                if open(null_mut(), &mut iter, path.as_ptr()) != &mut iter {
                    return Some(-3);
                }
                for _ in 0..16 {
                    let next_result = next(
                        null_mut(),
                        &mut iter,
                        filename.as_mut_ptr().cast(),
                        core::ptr::from_mut(&mut stat).cast(),
                    );
                    if next_result != 0 {
                        logger.note_i32("TinySMB directory next result", next_result);
                        break;
                    }
                    let name = core::ffi::CStr::from_ptr(filename.as_ptr().cast()).to_bytes();
                    logger.note(core::str::from_utf8(name).unwrap_or("invalid SMB filename"));
                    match name {
                        b"." | b".." => (),
                        b"visible.txt" if found & 1 == 0 => found |= 1,
                        b"subdir" if found & 2 == 0 => found |= 2,
                        _ => found |= 4,
                    }
                }
                if close(null_mut(), &mut iter) != 0 {
                    return Some(-4);
                }
                Some(found)
            }
        })()
        .unwrap_or(-1);
        logger.note_i32("TinySMB search result mask", result);
        logger.record(label, result == expected);
    }
    smb::set_search_flags(smb::SMB_SRCH_DIRECTORY | smb::SMB_SRCH_READONLY);
}

#[path = "startup_ip_probe.rs"]
mod startup_ip_probe;

fn probe_dhcp_retry(logger: &mut ProbeLogger) {
    let (result, starts, queries, waits) = startup_ip_probe::dhcp_retry();
    logger.record(
        "DHCP starts sockets once and polls for an address",
        result == Ok(0xc0a8_0203u32 as i32) && (starts, queries, waits) == (1, 3, 2),
    );
    let observed = startup_ip_probe::timeout_observation(core::hint::black_box(-76));
    logger.record(
        "DHCP preserves transport errors and times out after 101 zero replies",
        observed
            == [
                (-116i32) as u32,
                (-116i32) as u32,
                (-76i32) as u32,
                (-116i32) as u32,
                101,
                100,
            ],
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_cancel_async_init(logger: &mut ProbeLogger) {
    use core::sync::atomic::{AtomicI32, Ordering};
    static RESULT: AtomicI32 = AtomicI32::new(i32::MAX);
    static NESTED: AtomicI32 = AtomicI32::new(i32::MAX);

    unsafe extern "C" fn callback(result: i32, _: *mut c_void) -> i32 {
        NESTED.store(ogc_network_sys::net_deinit(), Ordering::Release);
        RESULT.store(result, Ordering::Release);
        0
    }

    // No reference to a stack-local buffer escapes to the initializer.
    let start = unsafe { network::init_async(Some(callback), null_mut()) };
    let pending = start == 0 && network::init_in_flight();
    // Main (priority 64) immediately shuts down the pending worker (62).
    // Run under the emulator harness wall-clock limit to catch starvation.
    let stop = network::deinit();
    let result = RESULT.load(Ordering::Acquire);
    let nested = NESTED.load(Ordering::Acquire);
    let passed =
        pending && stop == 0 && result == -100 && nested == -16 && !network::init_in_flight();
    logger.record_with_detail(
        "Network shutdown lets the lower-priority initializer cancel",
        passed,
        &alloc::format!(
            "start={start}, pending={pending}, stop={stop}, callback={result}, nested={nested}"
        ),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_if_config_retry(logger: &mut ProbeLogger) {
    // On the first attempt the initializer still owns the startup call. The
    // caller has higher priority; a busy spin between attempts starves it.
    let start = unsafe { network::init_async(None, null_mut()) };
    let pending = start == 0 && network::init_in_flight();
    let result = unsafe { network::if_config(null_mut(), null_mut(), null_mut(), true, 1) };
    logger.record_with_detail(
        "DHCP retry sleeps so the pending initializer can finish",
        pending && result == 0 && !network::init_in_flight() && network::get_host_ip() != 0,
        &alloc::format!("start={start}, pending={pending}, if_config={result}"),
    );
}

pub fn run(logger: &mut ProbeLogger) {
    logger.section("NETWORK PROBE");

    probe_smb_invalid_arguments(logger);
    probe_cleanup_before_init(logger);
    probe_dhcp_retry(logger);
    #[cfg(feature = "dolphin-automation")]
    {
        probe_cancel_async_init(logger);
        probe_if_config_retry(logger);
    }

    let init_rc = network::init();
    logger.record("network init", init_rc >= 0);
    logger.note_i32("network init rc", init_rc);

    let status = network::get_status();
    logger.record("network status matches init", status == init_rc);
    logger.note_i32("network status", status);

    let mut mac = [0u8; 6];
    let mac_rc = unsafe { network::get_mac_address(mac.as_mut_ptr().cast()) };
    logger.record(
        "network mac nonzero",
        mac_rc >= 0 && mac.iter().any(|byte| *byte != 0),
    );
    logger.note_i32("network mac rc", mac_rc);

    let host_ip = network::get_host_ip();
    logger.record("network host ip nonzero", host_ip != 0);
    logger.note_hex32("network host ip", host_ip);

    let mut local_ip = [0u8; 16];
    let mut netmask = [0u8; 16];
    let mut gateway = [0u8; 16];
    logger.record(
        "network dhcp if_config",
        unsafe {
            network::if_config(
                local_ip.as_mut_ptr().cast(),
                netmask.as_mut_ptr().cast(),
                gateway.as_mut_ptr().cast(),
                true,
                1,
            )
        } >= 0,
    );

    let explicit_tcp =
        network::socket(network::PF_INET, network::SOCK_STREAM, network::IPPROTO_TCP);
    logger.note_i32("network explicit TCP protocol socket result", explicit_tcp);
    if explicit_tcp >= 0 {
        logger.record(
            "network explicit TCP protocol socket close",
            network::close(explicit_tcp) == 0,
        );
    } else {
        logger.note("network explicit TCP protocol socket did not open; inspect the result for platform support");
    }

    let socket = network::socket(network::PF_INET, network::SOCK_STREAM, network::IPPROTO_IP);
    logger.note_i32("network socket result", socket);
    logger.record("network socket open", socket >= 0);
    if socket >= 0 {
        logger.record("network socket close", network::close(socket) == 0);
    }

    let udp = network::socket(network::PF_INET, network::SOCK_DGRAM, network::IPPROTO_IP);
    logger.note_i32("network udp socket result", udp);
    logger.record("network udp socket open", udp >= 0);
    if udp >= 0 {
        logger.record("network shutdown accepted", network::shutdown(udp, 0) >= 0);
        logger.record("network udp socket close", network::close(udp) == 0);
    }

    probe_udp_transfers(logger);
    probe_socket_edges(logger);
    probe_short_wii_sockaddr(logger);
    probe_bind_error_parity(logger);
    probe_cleanup_cycle(logger);

    network::deinit();
    probe_wireless_scan(logger);
    network::wc24_cleanup();
}

pub(super) fn probe_smb_invalid_arguments(logger: &mut ProbeLogger) {
    logger.section("TINYSMB INVALID ARGUMENTS");
    let mut connection = 0;
    let mut entry = smb::SmbDirEntry::default();

    // SAFETY: Null path arguments are accepted as invalid-input probes. All
    // output pointers are valid. Each call fails before opening an SMB socket.
    unsafe {
        logger.record(
            "TinySMB device init rejects null name",
            !smb::init_device(
                core::ptr::null(),
                core::ptr::null(),
                core::ptr::null(),
                core::ptr::null(),
                core::ptr::null(),
            ),
        );
        logger.record(
            "TinySMB connection query rejects null name",
            !smb::check_connection(core::ptr::null()),
        );
        logger.record(
            "TinySMB init rejects missing credentials",
            !smb::init(
                core::ptr::null(),
                core::ptr::null(),
                core::ptr::null(),
                core::ptr::null(),
            ),
        );
        logger.record(
            "TinySMB connect rejects missing credentials",
            smb::connect(
                &mut connection,
                core::ptr::null(),
                core::ptr::null(),
                core::ptr::null(),
                core::ptr::null(),
            ) == smb::SMB_BAD_LOGINDATA,
        );
        logger.record(
            "TinySMB reconnect rejects an unknown handle",
            smb::reconnect(&mut connection, true) == smb::SMB_ERROR,
        );
        logger.record(
            "TinySMB path query rejects null path",
            smb::path_info(core::ptr::null(), &mut entry, 0) == smb::SMB_ERROR,
        );
        logger.record(
            "TinySMB first search rejects null path",
            smb::find_first(core::ptr::null(), 0, &mut entry, 0) == smb::SMB_ERROR,
        );
        logger.record(
            "TinySMB next search rejects unknown handle",
            smb::find_next(&mut entry, 0) == smb::SMB_ERROR,
        );
        logger.record(
            "TinySMB search close rejects unknown handle",
            smb::find_close(&mut entry, 0) == smb::SMB_ERROR,
        );
        logger.record(
            "TinySMB file open rejects null path",
            smb::open_file(core::ptr::null(), 0, 0, 0).is_null(),
        );
        logger.record(
            "TinySMB directory create rejects null path",
            smb::create_directory(core::ptr::null(), 0) == smb::SMB_ERROR,
        );
        logger.record(
            "TinySMB directory delete rejects null path",
            smb::delete_directory(core::ptr::null(), 0) == smb::SMB_ERROR,
        );
        logger.record(
            "TinySMB file delete rejects null path",
            smb::delete_file(core::ptr::null(), 0) == smb::SMB_ERROR,
        );
        logger.record(
            "TinySMB rename rejects null path",
            smb::rename(core::ptr::null(), core::ptr::null(), 0) == smb::SMB_ERROR,
        );
        logger.record(
            "TinySMB disk query rejects null output",
            smb::disk_information(core::ptr::null_mut(), 0) == smb::SMB_ERROR,
        );
    }
}

fn probe_udp_transfers(logger: &mut ProbeLogger) {
    logger.section("UDP LOOPBACK TRANSFERS");
    let sender = network::socket(network::PF_INET, network::SOCK_DGRAM, 0);
    let receiver = network::socket(network::PF_INET, network::SOCK_DGRAM, 0);
    logger.record("UDP transfer sockets open", sender >= 0 && receiver >= 0);
    if sender >= 0 && receiver >= 0 {
        exercise_udp_pair(logger, sender, receiver);
    }
    if receiver >= 0 {
        logger.record("UDP receiver closes", network::close(receiver) == 0);
    }
    if sender >= 0 {
        logger.record("UDP sender closes", network::close(sender) == 0);
    }
}

fn udp_readable(socket: i32) -> bool {
    let mut descriptor = [network::PollFd {
        fd: socket,
        events: network::POLLIN,
        revents: 0,
    }];
    network::poll_slice(&mut descriptor, 3000) == 1 && descriptor[0].revents & network::POLLIN != 0
}

fn probe_udp_select_sets(logger: &mut ProbeLogger, receiver: i32) {
    let mut read = network::FdSet::default();
    let mut write = network::FdSet::default();
    let fd = receiver as usize;
    network::fd_set(&mut read, fd);
    network::fd_set(&mut write, fd);
    let mut timeout = network::Timeval::default();
    // The queued datagram is still unread and the UDP socket is writable.
    let selected = unsafe {
        network::select(
            receiver + 1,
            &mut read,
            &mut write,
            null_mut(),
            &mut timeout,
        )
    };
    logger.record_with_detail(
        "Select counts one readable and writable socket twice",
        selected == 2 && network::fd_is_set(&read, fd) && network::fd_is_set(&write, fd),
        &alloc::format!("select={selected}"),
    );

    // A non-null but empty write set must not get new members.
    network::fd_zero(&mut write);
    let read_only = unsafe {
        network::select(
            receiver + 1,
            &mut read,
            &mut write,
            null_mut(),
            &mut timeout,
        )
    };
    logger.record(
        "Select reports only the requested sets",
        read_only == 1 && network::fd_is_set(&read, fd) && !network::fd_is_set(&write, fd),
    );
}

fn exercise_udp_pair(logger: &mut ProbeLogger, sender: i32, receiver: i32) {
    let bind = network::SockaddrIn {
        sin_len: size_of::<network::SockaddrIn>() as u8,
        sin_family: network::AF_INET as u8,
        sin_port: 0,
        sin_addr: network::InAddr {
            s_addr: u32::from_be_bytes([127, 0, 0, 1]),
        },
        sin_zero: [0; 8],
    };
    let sender_bind = network::bind_addr(sender, &bind);
    let receiver_bind = network::bind_addr(receiver, &bind);
    logger.record_with_detail(
        "UDP sockets bind loopback ephemeral ports",
        sender_bind == 0 && receiver_bind == 0,
        &alloc::format!("sender bind={sender_bind}, receiver bind={receiver_bind}"),
    );
    if sender_bind != 0 || receiver_bind != 0 {
        return;
    }
    let mut source = network::SockaddrIn::default();
    let mut destination = network::SockaddrIn::default();
    let source_result = network::getsockname_addr(sender, &mut source);
    let destination_result = network::getsockname_addr(receiver, &mut destination);
    let addresses_ok = source_result == 0
        && destination_result == 0
        && source.sin_port != 0
        && destination.sin_port != 0
        && source.sin_port != destination.sin_port
        && source.sin_addr.s_addr == bind.sin_addr.s_addr
        && destination.sin_addr.s_addr == bind.sin_addr.s_addr;
    logger.record("UDP addresses report distinct assigned ports", addresses_ok);
    if !addresses_ok {
        return;
    }
    const FIRST: &[u8] = &[0, 0xff, b'U', b'D', b'P', 0x80, 0x01, 0];
    const SECOND: &[u8] = b"second independent datagram";
    let sent_first = network::send_to_slice(sender, FIRST, 0, &destination);
    let sent_second = network::send_to_slice(sender, SECOND, 0, &destination);
    logger.record(
        "UDP sends complete datagrams",
        sent_first == FIRST.len() as i32 && sent_second == SECOND.len() as i32,
    );
    if sent_first != FIRST.len() as i32 || sent_second != SECOND.len() as i32 {
        return;
    }
    for (index, expected) in [FIRST, SECOND].iter().enumerate() {
        let ready = udp_readable(receiver);
        logger.record(
            if index == 0 {
                "UDP first datagram becomes readable"
            } else {
                "UDP second datagram becomes readable"
            },
            ready,
        );
        if !ready {
            return;
        }
        if index == 0 {
            probe_udp_select_sets(logger, receiver);
        }
        let mut bytes = [0xa5; 64];
        let mut peer = network::SockaddrIn::default();
        let count = network::recv_from_slice(receiver, &mut bytes, 0, &mut peer);
        logger.record(
            if index == 0 {
                "UDP first datagram bytes and sender match"
            } else {
                "UDP second datagram bytes and sender match"
            },
            count == expected.len() as i32
                && bytes[..expected.len()] == **expected
                && bytes[expected.len()..].iter().all(|byte| *byte == 0xa5)
                && peer.sin_family == network::AF_INET as u8
                && peer.sin_port == source.sin_port
                && peer.sin_addr.s_addr == source.sin_addr.s_addr,
        );
    }
    let mut empty = [network::PollFd {
        fd: receiver,
        events: network::POLLIN,
        revents: 0,
    }];
    logger.record(
        "UDP receive queue is empty after two packets",
        network::poll_slice(&mut empty, 0) == 0,
    );
    const REPLY: &[u8] = b"UDP reply\0\xff";
    let sent_reply = network::send_to_slice(receiver, REPLY, 0, &source);
    logger.record(
        "UDP reply sends complete bytes",
        sent_reply == REPLY.len() as i32,
    );
    if sent_reply != REPLY.len() as i32 || !udp_readable(sender) {
        logger.record("UDP reply becomes readable", false);
        return;
    }
    logger.record("UDP reply becomes readable", true);
    let mut bytes = [0xa5; 64];
    let mut peer = network::SockaddrIn::default();
    let count = network::recv_from_slice(sender, &mut bytes, 0, &mut peer);
    logger.record(
        "UDP reply bytes and sender match",
        count == REPLY.len() as i32
            && bytes[..REPLY.len()] == *REPLY
            && peer.sin_port == destination.sin_port
            && peer.sin_addr.s_addr == destination.sin_addr.s_addr,
    );
    probe_udp_large_datagrams(logger, sender, receiver, &source, &destination);
}

fn probe_udp_large_datagrams(
    logger: &mut ProbeLogger,
    sender: i32,
    receiver: i32,
    source: &network::SockaddrIn,
    destination: &network::SockaddrIn,
) {
    const LEN: usize = 4097;
    let payload = (0..LEN)
        .map(|i| (i % 251) as u8)
        .collect::<alloc::vec::Vec<_>>();
    let mut response = alloc::vec![0xa5; LEN + 1];
    let mut poll = [network::PollFd {
        fd: receiver,
        events: network::POLLIN,
        revents: 0,
    }];
    for connected in [false, true] {
        if connected && network::connect_addr(sender, destination) != 0 {
            logger.record("UDP large connected write stays in one datagram", false);
            return;
        }
        let sent = if connected {
            network::write_slice(sender, &payload)
        } else {
            network::send_to_slice(sender, &payload, 0, destination)
        };
        let mut peer = network::SockaddrIn::default();
        let received = if sent == LEN as i32 && udp_readable(receiver) {
            network::recv_from_slice(receiver, &mut response, 0, &mut peer)
        } else {
            -1
        };
        let empty = network::poll_slice(&mut poll, 0) == 0;
        let label = if connected {
            "UDP large connected write stays in one datagram"
        } else {
            "UDP large sendto stays in one datagram"
        };
        let passed = sent == LEN as i32
            && received == LEN as i32
            && response[..LEN] == payload
            && response[LEN] == 0xa5
            && peer.sin_port == source.sin_port
            && peer.sin_addr.s_addr == source.sin_addr.s_addr
            && empty;
        logger.record_with_detail(
            label,
            passed,
            &alloc::format!("send={sent}, receive={received}, queue_empty={empty}"),
        );
        if !passed {
            return;
        }
    }
    let oversized = alloc::vec![0; 32 * 1024 + 1];
    let rejected = network::write_slice(sender, &oversized);
    logger.record_with_detail(
        "UDP oversized datagram is rejected without sending fragments",
        rejected == -122 && network::poll_slice(&mut poll, 0) == 0,
        &alloc::format!("write={rejected}"),
    );
}

fn probe_wireless_scan(logger: &mut ProbeLogger) {
    let mut settings = ogc_wd::default_scan_parameters();
    let mut buffer = [0xa5; 256];

    for attempt in 1..=2 {
        let result = ogc_wd::scan_once_detailed_result(&mut settings, &mut buffer);
        let succeeded = result.is_ok();
        let count = u16::from_be_bytes([buffer[0], buffer[1]]) as usize;
        let results_valid = succeeded
            && buffer[..2] != [0xa5; 2]
            && count <= buffer.len().saturating_sub(2) / size_of::<ogc_wd::BssDescriptor>();
        logger.record(
            if attempt == 1 {
                "wireless scan succeeds on first attempt"
            } else {
                "wireless scan succeeds on second attempt"
            },
            succeeded,
        );
        logger.record(
            if attempt == 1 {
                "wireless scan result count is valid on first attempt"
            } else {
                "wireless scan result count is valid on second attempt"
            },
            results_valid,
        );
        logger.note_i32("wireless scan result count", count as i32);
        if let Err(failure) = result {
            logger.note_i32("wireless scan failure stage", failure.stage as i32);
            logger.note_i32("wireless scan failure code", failure.code);
        }
    }
}

fn probe_socket_edges(logger: &mut ProbeLogger) {
    let socket = network::socket(network::PF_INET, network::SOCK_STREAM, network::IPPROTO_IP);
    logger.record("network edge socket open", socket >= 0);
    if socket < 0 {
        return;
    }

    let addr = network::SockaddrIn {
        sin_len: size_of::<network::SockaddrIn>() as u8,
        sin_family: network::AF_INET as u8,
        sin_port: 0,
        sin_addr: network::InAddr {
            s_addr: network::INADDR_ANY,
        },
        sin_zero: [0; 8],
    };
    let bind_result = network::bind_addr(socket, &addr);
    logger.record_with_detail(
        "network bind ephemeral",
        bind_result == 0,
        &alloc::format!("bind result={bind_result}"),
    );
    if bind_result != 0 {
        logger.record(
            "network edge socket close after bind failure",
            network::close(socket) == 0,
        );
        return;
    }

    let mut local = network::SockaddrIn::default();
    logger.record(
        "network getsockname",
        network::getsockname_addr(socket, &mut local) == 0
            && local.sin_family == network::AF_INET as u8,
    );

    let requested_timeout = network::Timeval {
        tv_sec: 2,
        tv_usec: 25_000,
    };
    let (expected_buffer, expected_timeout) = socket_option_expectations(requested_timeout);
    logger.note(&alloc::format!(
        "socket readback expectation: RCVBUF={expected_buffer}, RCVTIMEO={expected_timeout:?}"
    ));
    for (label, level, name, requested, expected) in [
        (
            "network SO_REUSEADDR roundtrip",
            network::SOL_SOCKET,
            network::SO_REUSEADDR,
            1,
            1,
        ),
        (
            "network SO_RCVBUF roundtrip",
            network::SOL_SOCKET,
            network::SO_RCVBUF,
            16 * 1024,
            expected_buffer,
        ),
        (
            "network IP_TTL roundtrip",
            network::IPPROTO_IP,
            network::sys::IP_TTL,
            64,
            64,
        ),
        (
            "network TCP_NODELAY roundtrip",
            network::IPPROTO_TCP,
            network::TCP_NODELAY,
            1,
            1,
        ),
        (
            "network TCP_KEEPALIVE roundtrip",
            network::IPPROTO_TCP,
            network::TCP_KEEPALIVE,
            30,
            30,
        ),
    ] {
        check_i32_sockopt(logger, label, socket, level, name, requested, expected);
    }
    check_timeval_sockopt(logger, socket, requested_timeout, expected_timeout);

    let mut pollfd = [network::PollFd {
        fd: socket,
        events: network::POLLIN | network::POLLOUT,
        revents: 0,
    }];
    logger.record(
        "network poll local socket",
        network::poll_slice(&mut pollfd, 0) >= 0,
    );

    let mut opt_len = size_of::<i32>() as network::SockLenT;
    logger.record(
        "network getsockopt null rejected",
        unsafe {
            network::getsockopt(
                socket,
                network::SOL_SOCKET,
                network::SO_RCVBUF,
                null_mut::<c_void>(),
                &mut opt_len,
            )
        } == network::SOCKET_ERROR,
    );
    let readonly = 1_i32;
    let mut failed_output = 0x1234_5678i32;
    let mut failed_length = size_of::<i32>() as network::SockLenT;
    // SAFETY: The failed query still has valid, live output storage.
    let failed_get = unsafe {
        network::getsockopt(
            socket,
            network::SOL_SOCKET,
            0x7fff_ffff,
            (&mut failed_output as *mut i32).cast(),
            &mut failed_length,
        )
    };
    logger.record(
        "network failed getsockopt preserves caller output",
        failed_get == network::SOCKET_ERROR
            && failed_output == 0x1234_5678
            && failed_length == size_of::<i32>() as network::SockLenT,
    );
    logger.record(
        "network readonly sockopt rejected",
        unsafe {
            network::setsockopt(
                socket,
                network::SOL_SOCKET,
                network::SO_TYPE,
                (&readonly as *const i32).cast(),
                size_of::<i32>() as network::SockLenT,
            )
        } == network::SOCKET_ERROR,
    );

    logger.record("network edge socket close", network::close(socket) == 0);
    logger.record(
        "network double close rejected",
        network::close(socket) == network::SOCKET_ERROR,
    );
}

fn probe_bind_error_parity(logger: &mut ProbeLogger) {
    let first = network::socket(network::PF_INET, network::SOCK_STREAM, network::IPPROTO_IP);
    let second = network::socket(network::PF_INET, network::SOCK_STREAM, network::IPPROTO_IP);
    logger.record(
        "network bind conflict sockets open",
        first >= 0 && second >= 0,
    );
    if first < 0 || second < 0 {
        if first >= 0 {
            logger.record(
                "network bind conflict first socket close",
                network::close(first) == 0,
            );
        }
        if second >= 0 {
            logger.record(
                "network bind conflict second socket close",
                network::close(second) == 0,
            );
        }
        return;
    }

    let mut conflict_found = false;
    for port in 40_500u16..40_532 {
        let addr = network::SockaddrIn {
            sin_len: size_of::<network::SockaddrIn>() as u8,
            sin_family: network::AF_INET as u8,
            sin_port: port.to_be(),
            sin_addr: network::InAddr {
                s_addr: network::INADDR_ANY,
            },
            sin_zero: [0; 8],
        };
        if network::bind_addr(first, &addr) == 0 {
            let result = network::bind_addr(second, &addr);
            logger.note_i32("network bind conflict raw rc", result);
            logger.record(
                "network bind preserves address-in-use error",
                result == -112,
            );
            conflict_found = true;
            break;
        }
    }
    logger.record("network bind conflict port found", conflict_found);
    logger.record(
        "network bind conflict first socket close",
        network::close(first) == 0,
    );
    logger.record(
        "network bind conflict second socket close",
        network::close(second) == 0,
    );
    probe_libdb_bind_conflict(logger);
}

fn probe_libdb_bind_conflict(logger: &mut ProbeLogger) {
    let first = libdb_sys::tcpip_socket();
    let second = libdb_sys::tcpip_socket();
    logger.record(
        "libdb bind fixture sockets allocated",
        first >= 0 && second >= 0 && first != second,
    );
    if first >= 0 && second >= 0 && first != second {
        let mut addr = network::SockaddrIn {
            sin_len: size_of::<network::SockaddrIn>() as u8,
            sin_family: network::AF_INET as u8,
            sin_port: 40500u16.to_be(),
            sin_addr: network::InAddr {
                s_addr: network::INADDR_ANY,
            },
            sin_zero: [0; 8],
        };
        let mut len = size_of::<network::SockaddrIn>() as u32;
        // SAFETY: Both handles belong to libdb and the address remains live.
        let initial = unsafe {
            libdb_sys::tcpip_bind(
                first,
                (&mut addr as *mut network::SockaddrIn).cast(),
                &mut len,
            )
        };
        let conflict = unsafe {
            libdb_sys::tcpip_bind(
                second,
                (&mut addr as *mut network::SockaddrIn).cast(),
                &mut len,
            )
        };
        logger.note_i32("libdb initial bind rc", initial);
        logger.note_i32("libdb duplicate bind rc", conflict);
        logger.record("libdb first socket binds", initial == 0);
        logger.record("libdb duplicate bind returns ERR_USE", conflict == -10);
    }
    if second >= 0 {
        libdb_sys::tcpip_close(second);
    }
    if first >= 0 {
        libdb_sys::tcpip_close(first);
    }
    logger.note("libdb close has no return value; bound-state cleanup is not verified");
}

#[repr(C, align(4))]
struct WiiSockaddr8([u8; 8]);

fn probe_short_wii_sockaddr(logger: &mut ProbeLogger) {
    let bind_socket = network::socket(network::PF_INET, network::SOCK_STREAM, network::IPPROTO_IP);
    let connect_socket =
        network::socket(network::PF_INET, network::SOCK_STREAM, network::IPPROTO_IP);
    logger.record(
        "network short sockaddr sockets open",
        bind_socket >= 0 && connect_socket >= 0,
    );
    if bind_socket < 0 || connect_socket < 0 {
        if bind_socket >= 0 {
            logger.record(
                "network short sockaddr bind socket close",
                network::close(bind_socket) == 0,
            );
        }
        if connect_socket >= 0 {
            logger.record(
                "network short sockaddr connect socket close",
                network::close(connect_socket) == 0,
            );
        }
        return;
    }

    let mut bind_addr = WiiSockaddr8([0, network::AF_INET as u8, 0, 0, 127, 0, 0, 1]);
    let bind_result = unsafe {
        network::bind(
            bind_socket,
            bind_addr.0.as_mut_ptr().cast(),
            bind_addr.0.len() as network::SockLenT,
        )
    };
    logger.record(
        "network bind accepts eight-byte Wii sockaddr",
        bind_result == 0 && bind_addr.0[0] == 8,
    );
    logger.note_i32("network short sockaddr bind rc", bind_result);

    probe_compact_loopback_tcp(logger, bind_socket, bind_result);

    let mut connect_addr = WiiSockaddr8([0, network::AF_INET as u8, 0, 0, 0, 0, 0, 0]);
    let connect_result = unsafe {
        network::connect(
            connect_socket,
            connect_addr.0.as_mut_ptr().cast(),
            connect_addr.0.len() as network::SockLenT,
        )
    };
    logger.record(
        "network connect accepts eight-byte address and rejects port zero",
        connect_result == network::SOCKET_ERROR && connect_addr.0[0] == 8,
    );
    logger.note_i32("network short sockaddr connect rc", connect_result);

    logger.record(
        "network short sockaddr bind socket close",
        network::close(bind_socket) == 0,
    );
    logger.record(
        "network short sockaddr connect socket close",
        network::close(connect_socket) == 0,
    );
}

// Isolate address-size validation from the backend's policy for destination port zero.
fn probe_compact_loopback_tcp(logger: &mut ProbeLogger, listener: i32, bound: i32) {
    let mut local = network::SockaddrIn::default();
    let named = bound == 0 && network::getsockname_addr(listener, &mut local) == 0;
    let client = if named && local.sin_port != 0 && network::listen(listener, 1) == 0 {
        network::socket(network::PF_INET, network::SOCK_STREAM, network::IPPROTO_IP)
    } else {
        -1
    };
    let Some(raw) = network::socket_raw_fd(client) else {
        logger.record(
            "network eight-byte connect reaches loopback listener",
            false,
        );
        if client >= 0 {
            logger.record(
                "network eight-byte loopback client closes",
                network::close(client) == 0,
            );
        }
        return;
    };
    let [hi, lo] = local.sin_port.to_ne_bytes();
    let mut address = WiiSockaddr8([0, network::AF_INET as u8, hi, lo, 127, 0, 0, 1]);
    let original = address.0;
    let addr = address.0.as_mut_ptr().cast();
    // SAFETY: address is aligned, writable, and at least as large as each stated length.
    let raw_short = unsafe { network::sys::net_connect(raw, addr, 7) };
    let raw_unchanged = address.0 == original;
    let translated_short = unsafe { network::connect(client, addr, 7) };
    logger.record_with_detail(
        "network seven-byte connect preserves address and translates raw EINVAL",
        raw_short == -22
            && raw_unchanged
            && translated_short == network::SOCKET_ERROR
            && address.0 == original,
        &alloc::format!(
            "raw={raw_short} wrapper={translated_short} address={:02x?}",
            address.0
        ),
    );
    let connected = unsafe { network::connect(client, addr, 8) };
    let mut poll = [network::PollFd {
        fd: listener,
        events: network::POLLIN,
        revents: 0,
    }];
    let ready = connected == 0
        && network::poll_slice(&mut poll, 3000) == 1
        && poll[0].revents & network::POLLIN != 0;
    let mut peer = network::SockaddrIn::default();
    let accepted = if ready {
        network::accept_addr(listener, &mut peer)
    } else {
        -1
    };
    let mut actual = network::SockaddrIn::default();
    let good_peer = accepted >= 0
        && network::getsockname_addr(client, &mut actual) == 0
        && peer.sin_addr.s_addr == 0x7f00_0001
        && peer.sin_addr.s_addr == actual.sin_addr.s_addr
        && peer.sin_port != 0
        && peer.sin_port == actual.sin_port;
    logger.record_with_detail(
        "network eight-byte connect reaches loopback listener",
        connected == 0 && address.0[0] == 8 && address.0[1..] == original[1..] && good_peer,
        &alloc::format!(
            "wrapper={connected} address={:02x?} ready={ready} peer_port={} local_port={}",
            address.0,
            peer.sin_port,
            actual.sin_port
        ),
    );
    if accepted >= 0 {
        logger.record(
            "network eight-byte loopback accepted socket closes",
            network::close(accepted) == 0,
        );
    }
    logger.record(
        "network eight-byte loopback client closes",
        network::close(client) == 0,
    );
}

fn probe_cleanup_before_init(logger: &mut ProbeLogger) {
    network::deinit();
    let cleanup = network::wc24_cleanup();
    logger.note_i32("WC24 cleanup before init result", cleanup);
    logger.record("network cleanup before init", network::get_status() == -100);
}

fn probe_cleanup_cycle(logger: &mut ProbeLogger) {
    let socket = network::socket(network::PF_INET, network::SOCK_STREAM, network::IPPROTO_IP);
    logger.record("network cleanup socket open", socket >= 0);
    if socket < 0 {
        return;
    }

    network::wc24_cleanup();
    network::deinit();
    logger.record(
        "network cleanup invalidates open socket",
        network::close(socket) == network::SOCKET_ERROR,
    );

    network::wc24_cleanup();
    let reinit_rc = network::init();
    logger.record("network reinit after cleanup", reinit_rc >= 0);
    logger.note_i32("network reinit rc", reinit_rc);
    if reinit_rc >= 0 {
        let reopened = network::socket(network::PF_INET, network::SOCK_DGRAM, network::IPPROTO_IP);
        logger.record("network cleanup reinit socket open", reopened >= 0);
        if reopened >= 0 {
            logger.record(
                "network cleanup reinit socket close",
                network::close(reopened) == 0,
            );
        }
        network::deinit();
        network::wc24_cleanup();
    }
}

// Default to the original exact readback checks. A Dolphin-only build may
// supply independently measured native Linux values for the two host-dependent
// options. Never accept an arbitrary value observed from the guest itself.
fn socket_option_expectations(requested: network::Timeval) -> (i32, network::Timeval) {
    #[cfg(feature = "dolphin-automation")]
    match (
        option_env!("LIBOGC_DOLPHIN_EXPECT_RCVBUF"),
        option_env!("LIBOGC_DOLPHIN_EXPECT_RCVTIMEO_USEC"),
    ) {
        (Some(buffer), Some(usec)) => {
            let buffer = buffer.parse::<i32>().expect("native RCVBUF expectation");
            let usec = usec.parse::<i32>().expect("native RCVTIMEO expectation");
            assert!(buffer > 0 && (0..1_000_000).contains(&usec));
            return (
                buffer,
                network::Timeval {
                    tv_sec: requested.tv_sec,
                    tv_usec: usec,
                },
            );
        }
        (None, None) => {}
        _ => panic!("both native socket readback expectations are required"),
    }
    (16 * 1024, requested)
}

fn check_i32_sockopt(
    logger: &mut ProbeLogger,
    label: &str,
    socket: i32,
    level: u32,
    optname: u32,
    value: i32,
    expected: i32,
) {
    let mut out = i32::MIN;
    let mut out_len = size_of::<i32>() as network::SockLenT;
    let set = unsafe {
        network::setsockopt(
            socket,
            level,
            optname,
            (&value as *const i32).cast(),
            size_of::<i32>() as network::SockLenT,
        )
    };
    let get = if set == 0 {
        Some(unsafe {
            network::getsockopt(
                socket,
                level,
                optname,
                (&mut out as *mut i32).cast(),
                &mut out_len,
            )
        })
    } else {
        None
    };
    // BSD Boolean options return zero or nonzero, not a required 1.
    let value_matches = if (level == network::SOL_SOCKET && optname == network::SO_REUSEADDR)
        || (level == network::IPPROTO_TCP && optname == network::TCP_NODELAY)
    {
        (out != 0) == (expected != 0)
    } else {
        out == expected
    };
    if set != 0 || get != Some(0) {
        note_raw_option_failure(logger, label, level, optname, value, i32::MIN);
    }
    logger.record_with_detail(
        label,
        set == 0
            && get == Some(0)
            && value_matches
            && out_len == size_of::<i32>() as network::SockLenT,
        &alloc::format!(
            "set={set} get={get:?} requested={value} expected={expected} actual={out} len={out_len}"
        ),
    );
}

fn check_timeval_sockopt(
    logger: &mut ProbeLogger,
    socket: i32,
    value: network::Timeval,
    expected: network::Timeval,
) {
    let untouched = network::Timeval {
        tv_sec: i32::MIN,
        tv_usec: i32::MIN,
    };
    let mut out = untouched;
    let mut out_len = size_of::<network::Timeval>() as network::SockLenT;
    let set = unsafe {
        network::setsockopt(
            socket,
            network::SOL_SOCKET,
            network::SO_RCVTIMEO,
            (&value as *const network::Timeval).cast(),
            size_of::<network::Timeval>() as network::SockLenT,
        )
    };
    let get = if set == 0 {
        Some(unsafe {
            network::getsockopt(
                socket,
                network::SOL_SOCKET,
                network::SO_RCVTIMEO,
                (&mut out as *mut network::Timeval).cast(),
                &mut out_len,
            )
        })
    } else {
        None
    };
    if set != 0 || get != Some(0) {
        note_raw_option_failure(
            logger,
            "network SO_RCVTIMEO",
            network::SOL_SOCKET,
            network::SO_RCVTIMEO,
            value,
            untouched,
        );
    }
    logger.record_with_detail("network SO_RCVTIMEO roundtrip", set == 0 && get == Some(0) && out == expected && out_len == size_of::<network::Timeval>() as network::SockLenT,
        &alloc::format!("set={set} get={get:?} requested={value:?} expected={expected:?} actual={out:?} len={out_len}"));
}

// Test option errors against the real backend. Do not synthesize get/set
// success when IOS does not implement an option.
fn note_raw_option_failure<T: core::fmt::Debug>(
    logger: &mut ProbeLogger,
    label: &str,
    level: u32,
    optname: u32,
    requested: T,
    mut sentinel: T,
) {
    // The wrapper's socket remains untouched. Use a new unbound stream
    // socket to record raw option support, not the wrapper socket's state.
    let raw = network::sys::net_socket(network::PF_INET, network::SOCK_STREAM, network::IPPROTO_IP);
    if raw < 0 {
        logger.note(&alloc::format!(
            "{label} raw diagnostic socket failed: {raw}"
        ));
        return;
    }
    let capacity = size_of::<T>() as u32;
    let mut len = capacity;
    // SAFETY: These are the initialized i32 or Wii Timeval values used by
    // their corresponding option round-trip arguments.
    let (set, get) = unsafe {
        let set = network::sys::net_setsockopt(
            raw,
            level,
            optname,
            (&raw const requested).cast(),
            capacity,
        );
        let get =
            network::sys::net_getsockopt(raw, level, optname, (&raw mut sentinel).cast(), &mut len);
        (set, get)
    };
    let close = network::sys::net_close(raw);
    logger.note(&alloc::format!(
        "{label} raw diagnostics (fresh unbound socket): level={level:#x} option={optname:#x} size={capacity} set={set} get={get} length={len} output={sentinel:?} close={close}"
    ));
}
