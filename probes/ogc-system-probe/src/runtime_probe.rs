use core::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use ogc_aes_sys as aes;
use ogc_conf as conf;
use ogc_es as es;
#[cfg(feature = "dolphin-automation")]
use ogc_es_sys as raw_es;
use ogc_filesystem as filesystem;
use ogc_ios as ios;
use ogc_lwp::sys as lwp;
use ogc_network_sys as raw_network;
use ogc_sha as sha;
use ogc_stm as stm;
use ogc_sysbase as sysbase;
use ogc_system as system;
#[cfg(feature = "dolphin-automation")]
use ogc_system_sys as raw_system;

use crate::probe_support::ProbeLogger;

#[cfg(feature = "dolphin-automation")]
static ALARM_COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static ALARM_ID: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static ALARM_ARG: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static mut SYSBASE_DEFAULT_PROBE_DEVICE: core::mem::MaybeUninit<sysbase::Devoptab> =
    core::mem::MaybeUninit::uninit();
static BT_RAW_ASYNC_RESULT: AtomicI32 = AtomicI32::new(i32::MAX);
static BT_RAW_ASYNC_COMPLETIONS: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);
static BT_OWNED_ASYNC_RESULT: AtomicI32 = AtomicI32::new(i32::MAX);
static BT_OWNED_ASYNC_COMPLETIONS: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);

#[cfg(feature = "dolphin-automation")]
static SI_WIRELESS_GET_CHANNEL: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(u32::MAX);
#[cfg(feature = "dolphin-automation")]
static SI_WIRELESS_SET_CHANNEL: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(u32::MAX);
#[cfg(feature = "dolphin-automation")]
static SI_WIRELESS_SET_ID: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(u32::MAX);
#[cfg(feature = "dolphin-automation")]
static SI_WIRELESS_SET_CALLS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static SI_TYPE_CALLBACK_COUNT: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static SI_TYPE_CALLBACK_CHANNEL: AtomicI32 = AtomicI32::new(-1);
#[cfg(feature = "dolphin-automation")]
static SI_TYPE_CALLBACK_VALUE: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static USB_CHANGE_CALLBACK_COUNT: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static USB_CHANGE_CALLBACK_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);
#[cfg(feature = "dolphin-automation")]
static USB_CHANGE_CALLBACK_USERDATA: core::sync::atomic::AtomicUsize =
    core::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "dolphin-automation")]
static USB_CHANGE_USERDATA_TOKEN: u8 = 0;
#[cfg(feature = "dolphin-automation")]
static USB_REMOVAL_CALLBACK_COUNT: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static USB_REMOVAL_CALLBACK_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);
#[cfg(feature = "dolphin-automation")]
static USB_REMOVAL_CALLBACK_USERDATA: core::sync::atomic::AtomicUsize =
    core::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "dolphin-automation")]
static USB_REMOVAL_USERDATA_TOKEN: u8 = 0;

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn probe_si_type_callback(chan: i32, value: u32) {
    SI_TYPE_CALLBACK_CHANNEL.store(chan, Ordering::Release);
    SI_TYPE_CALLBACK_VALUE.store(value, Ordering::Release);
    SI_TYPE_CALLBACK_COUNT.fetch_add(1, Ordering::Release);
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn probe_usb_change_callback(
    result: i32,
    userdata: *mut core::ffi::c_void,
) -> i32 {
    USB_CHANGE_CALLBACK_RESULT.store(result, Ordering::Release);
    USB_CHANGE_CALLBACK_USERDATA.store(userdata as usize, Ordering::Release);
    USB_CHANGE_CALLBACK_COUNT.fetch_add(1, Ordering::AcqRel);
    result
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn probe_usb_removal_callback(
    result: i32,
    userdata: *mut core::ffi::c_void,
) -> i32 {
    USB_REMOVAL_CALLBACK_RESULT.store(result, Ordering::Release);
    USB_REMOVAL_CALLBACK_USERDATA.store(userdata as usize, Ordering::Release);
    USB_REMOVAL_CALLBACK_COUNT.fetch_add(1, Ordering::AcqRel);
    result
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn probe_si_wireless_id_getter(chan: u32) -> u16 {
    SI_WIRELESS_GET_CHANNEL.store(chan, Ordering::Release);
    unsafe { raw_system::sys_get_wireless_id(chan) }
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn probe_si_wireless_id_setter(chan: u32, id: u16) {
    if SI_WIRELESS_SET_CALLS.fetch_add(1, Ordering::AcqRel) == 0 {
        SI_WIRELESS_SET_CHANNEL.store(chan, Ordering::Release);
        SI_WIRELESS_SET_ID.store(u32::from(id), Ordering::Release);
    }
    unsafe { raw_system::sys_set_wireless_id(chan, id) };
}

#[cfg(feature = "dolphin-automation")]
struct FormatAsyncProbeSlot {
    completions: core::sync::atomic::AtomicU32,
    result: AtomicI32,
    userdata: core::sync::atomic::AtomicUsize,
    output_matches: AtomicBool,
    output: core::sync::atomic::AtomicUsize,
    expected_scalar: core::sync::atomic::AtomicU32,
    is_buffer: bool,
}

#[cfg(feature = "dolphin-automation")]
impl FormatAsyncProbeSlot {
    const fn new(is_buffer: bool) -> Self {
        Self {
            completions: core::sync::atomic::AtomicU32::new(0),
            result: AtomicI32::new(i32::MIN),
            userdata: core::sync::atomic::AtomicUsize::new(0),
            output_matches: AtomicBool::new(false),
            output: core::sync::atomic::AtomicUsize::new(0),
            expected_scalar: core::sync::atomic::AtomicU32::new(u32::MAX),
            is_buffer,
        }
    }

    fn reset(&self, output: *mut u8, expected_scalar: u32) {
        self.completions.store(0, Ordering::Release);
        self.result.store(i32::MIN, Ordering::Release);
        self.userdata.store(0, Ordering::Release);
        self.output_matches.store(false, Ordering::Release);
        self.output.store(output as usize, Ordering::Release);
        self.expected_scalar
            .store(expected_scalar, Ordering::Release);
    }
}

#[cfg(feature = "dolphin-automation")]
static FORMAT_ASYNC_SLOT_SCALAR: FormatAsyncProbeSlot = FormatAsyncProbeSlot::new(false);
#[cfg(feature = "dolphin-automation")]
static FORMAT_ASYNC_SLOT_BUFFER: FormatAsyncProbeSlot = FormatAsyncProbeSlot::new(true);

#[cfg(feature = "dolphin-automation")]
struct FormatAesAsyncSlot {
    completions: core::sync::atomic::AtomicU32,
    userdata: core::sync::atomic::AtomicUsize,
    result: AtomicI32,
    output_matches: AtomicBool,
    output: core::sync::atomic::AtomicUsize,
    expected_output: core::sync::atomic::AtomicUsize,
    iv: core::sync::atomic::AtomicUsize,
    expected_iv: core::sync::atomic::AtomicUsize,
    length: core::sync::atomic::AtomicUsize,
}

#[cfg(feature = "dolphin-automation")]
struct FormatControlledCompletionSlot {
    output: core::sync::atomic::AtomicUsize,
    length: core::sync::atomic::AtomicUsize,
    seed: core::sync::atomic::AtomicU32,
    userdata: core::sync::atomic::AtomicUsize,
    result: AtomicI32,
    completions: core::sync::atomic::AtomicU32,
    output_matches: AtomicBool,
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn format_controlled_completed(
    result: i32,
    userdata: *mut core::ffi::c_void,
) -> i32 {
    let Some(slot) = (unsafe { userdata.cast::<FormatControlledCompletionSlot>().as_ref() }) else {
        return 0;
    };
    let output = slot.output.load(Ordering::Acquire) as *const u8;
    let length = slot.length.load(Ordering::Acquire);
    let seed = slot.seed.load(Ordering::Acquire) as u8;
    let matches = !output.is_null()
        && unsafe {
            core::slice::from_raw_parts(output, length)
                .iter()
                .enumerate()
                .all(|(index, byte)| *byte == seed.wrapping_add(index as u8))
        };
    slot.userdata.store(userdata as usize, Ordering::Release);
    slot.result.store(result, Ordering::Release);
    slot.output_matches.store(matches, Ordering::Release);
    slot.completions.fetch_add(1, Ordering::AcqRel);
    0
}

#[cfg(feature = "dolphin-automation")]
impl FormatAesAsyncSlot {
    const fn new() -> Self {
        Self {
            completions: core::sync::atomic::AtomicU32::new(0),
            userdata: core::sync::atomic::AtomicUsize::new(0),
            result: AtomicI32::new(i32::MIN),
            output_matches: AtomicBool::new(false),
            output: core::sync::atomic::AtomicUsize::new(0),
            expected_output: core::sync::atomic::AtomicUsize::new(0),
            iv: core::sync::atomic::AtomicUsize::new(0),
            expected_iv: core::sync::atomic::AtomicUsize::new(0),
            length: core::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn prepare(
        &self,
        output: *const u8,
        expected_output: *const u8,
        iv: *const u8,
        expected_iv: *const u8,
        length: usize,
    ) {
        self.completions.store(0, Ordering::Release);
        self.userdata.store(0, Ordering::Release);
        self.result.store(i32::MIN, Ordering::Release);
        self.output_matches.store(false, Ordering::Release);
        self.output.store(output as usize, Ordering::Release);
        self.expected_output
            .store(expected_output as usize, Ordering::Release);
        self.iv.store(iv as usize, Ordering::Release);
        self.expected_iv
            .store(expected_iv as usize, Ordering::Release);
        self.length.store(length, Ordering::Release);
    }
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn format_aes_completed(result: i32, userdata: *mut core::ffi::c_void) -> i32 {
    let Some(slot) = (unsafe { userdata.cast::<FormatAesAsyncSlot>().as_ref() }) else {
        return 0;
    };
    let length = slot.length.load(Ordering::Acquire);
    let output = slot.output.load(Ordering::Acquire) as *const u8;
    let expected_output = slot.expected_output.load(Ordering::Acquire) as *const u8;
    let iv = slot.iv.load(Ordering::Acquire) as *const u8;
    let expected_iv = slot.expected_iv.load(Ordering::Acquire) as *const u8;
    let matches = !output.is_null()
        && !expected_output.is_null()
        && !iv.is_null()
        && !expected_iv.is_null()
        && unsafe {
            core::slice::from_raw_parts(output, length)
                == core::slice::from_raw_parts(expected_output, length)
                && core::slice::from_raw_parts(iv, 16)
                    == core::slice::from_raw_parts(expected_iv, 16)
        };
    slot.output_matches.store(matches, Ordering::Release);
    slot.userdata.store(userdata as usize, Ordering::Release);
    slot.result.store(result, Ordering::Release);
    slot.completions.fetch_add(1, Ordering::AcqRel);
    0
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn format_concurrent_completed(
    result: i32,
    userdata: *mut core::ffi::c_void,
) -> i32 {
    let Some(slot) = (unsafe { userdata.cast::<FormatAsyncProbeSlot>().as_ref() }) else {
        return 0;
    };
    let output = slot.output.load(Ordering::Acquire) as *const u8;
    let matches = if output.is_null() {
        false
    } else if slot.is_buffer {
        (unsafe { core::slice::from_raw_parts(output, 29) }) == b"/title/00000001/00000002/data"
            && unsafe { output.add(29).read() } == 0xff
    } else {
        u32::from_be_bytes(
            unsafe { core::slice::from_raw_parts(output, 4) }
                .try_into()
                .unwrap(),
        ) == slot.expected_scalar.load(Ordering::Acquire)
    };
    slot.userdata.store(userdata as usize, Ordering::Release);
    slot.output_matches.store(matches, Ordering::Release);
    slot.result.store(result, Ordering::Release);
    slot.completions.fetch_add(1, Ordering::AcqRel);
    0
}

#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_FIRST_COMPLETIONS: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_SECOND_COMPLETIONS: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_FIRST_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_SECOND_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_SECOND_SUBMISSION: AtomicI32 = AtomicI32::new(i32::MIN);
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_USERDATA_OK: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_FIRST_OUTPUT_OK: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_SECOND_OUTPUT_OK: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_REJECT_SECOND: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_FD: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(-1);
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_HEAP: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(-1);
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_EXPECTED: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(u32::MAX);
#[cfg(feature = "dolphin-automation")]
static mut FORMAT_REENTRY_FIRST_OUTPUT: u32 = u32::MAX;
#[cfg(feature = "dolphin-automation")]
static mut FORMAT_REENTRY_SECOND_OUTPUT: u32 = u32::MAX;
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_FIRST_USERDATA: u8 = 0x41;
#[cfg(feature = "dolphin-automation")]
static FORMAT_REENTRY_SECOND_USERDATA: u8 = 0x42;

#[cfg(feature = "dolphin-automation")]
static FORMAT_CHAIN_USERDATA: [u8; 3] = [1, 2, 3];
#[cfg(feature = "dolphin-automation")]
static FORMAT_CHAIN_COUNTS: [core::sync::atomic::AtomicU32; 3] =
    [const { core::sync::atomic::AtomicU32::new(0) }; 3];
#[cfg(feature = "dolphin-automation")]
static FORMAT_CHAIN_RESULTS: [AtomicI32; 3] = [const { AtomicI32::new(i32::MIN) }; 3];
#[cfg(feature = "dolphin-automation")]
static FORMAT_CHAIN_SUBMISSIONS: [AtomicI32; 3] = [const { AtomicI32::new(i32::MIN) }; 3];
#[cfg(feature = "dolphin-automation")]
static FORMAT_CHAIN_CHECKS: [AtomicBool; 3] = [const { AtomicBool::new(false) }; 3];
#[cfg(feature = "dolphin-automation")]
static mut FORMAT_CHAIN_OUTPUTS: [[u32; 3]; 3] = [[0xa5a5_a5a5, u32::MAX, 0x5a5a_5a5a]; 3];

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn format_chain_completed(result: i32, userdata: *mut core::ffi::c_void) -> i32 {
    let base = FORMAT_CHAIN_USERDATA.as_ptr() as usize;
    let Some(index) = (userdata as usize)
        .checked_sub(base)
        .filter(|index| *index < 3)
    else {
        return 0;
    };
    let outputs = core::ptr::addr_of!(FORMAT_CHAIN_OUTPUTS).cast::<[u32; 3]>();
    let expected = FORMAT_REENTRY_EXPECTED.load(Ordering::Acquire);
    let valid = (0..=index)
        .all(|i| unsafe { outputs.add(i).read() } == [0xa5a5_a5a5, expected, 0x5a5a_5a5a]);
    FORMAT_CHAIN_CHECKS[index].store(valid, Ordering::Release);
    FORMAT_CHAIN_RESULTS[index].store(result, Ordering::Release);
    FORMAT_CHAIN_COUNTS[index].fetch_add(1, Ordering::AcqRel);
    if index < 2 {
        let next = index + 1;
        let next_output = unsafe {
            core::ptr::addr_of_mut!(FORMAT_CHAIN_OUTPUTS)
                .cast::<[u32; 3]>()
                .add(next)
                .cast::<u32>()
                .add(1)
        };
        let submission = unsafe {
            IOS_IoctlvFormatAsync(
                ogc_ipc::IPC_HEAP,
                FORMAT_REENTRY_FD.load(Ordering::Acquire),
                0x0e,
                Some(format_chain_completed),
                FORMAT_CHAIN_USERDATA.as_ptr().add(next).cast_mut().cast(),
                c":i".as_ptr(),
                next_output,
            )
        };
        FORMAT_CHAIN_SUBMISSIONS[next].store(submission, Ordering::Release);
    }
    0
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" {
    fn IOS_IoctlvFormatAsync(
        heap: i32,
        fd: i32,
        ioctl: i32,
        callback: Option<unsafe extern "C" fn(i32, *mut core::ffi::c_void) -> i32>,
        user_data: *mut core::ffi::c_void,
        format: *const core::ffi::c_char,
        ...
    ) -> i32;
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn format_reentry_second_completed(
    result: i32,
    userdata: *mut core::ffi::c_void,
) -> i32 {
    let expected_userdata = core::ptr::addr_of!(FORMAT_REENTRY_SECOND_USERDATA)
        .cast_mut()
        .cast();
    let output = core::ptr::addr_of!(FORMAT_REENTRY_SECOND_OUTPUT);
    FORMAT_REENTRY_USERDATA_OK.fetch_and(userdata == expected_userdata, Ordering::AcqRel);
    FORMAT_REENTRY_SECOND_OUTPUT_OK.store(
        unsafe { output.read() } == FORMAT_REENTRY_EXPECTED.load(Ordering::Acquire),
        Ordering::Release,
    );
    FORMAT_REENTRY_SECOND_RESULT.store(result, Ordering::Release);
    FORMAT_REENTRY_SECOND_COMPLETIONS.fetch_add(1, Ordering::AcqRel);
    0
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn format_reentry_first_completed(
    result: i32,
    userdata: *mut core::ffi::c_void,
) -> i32 {
    let expected_userdata = core::ptr::addr_of!(FORMAT_REENTRY_FIRST_USERDATA)
        .cast_mut()
        .cast();
    let output = core::ptr::addr_of!(FORMAT_REENTRY_FIRST_OUTPUT);
    FORMAT_REENTRY_USERDATA_OK.store(userdata == expected_userdata, Ordering::Release);
    FORMAT_REENTRY_FIRST_OUTPUT_OK.store(
        unsafe { output.read() } == FORMAT_REENTRY_EXPECTED.load(Ordering::Acquire),
        Ordering::Release,
    );
    FORMAT_REENTRY_FIRST_RESULT.store(result, Ordering::Release);
    FORMAT_REENTRY_FIRST_COMPLETIONS.fetch_add(1, Ordering::AcqRel);

    let second_output = core::ptr::addr_of_mut!(FORMAT_REENTRY_SECOND_OUTPUT);
    unsafe { second_output.write(u32::MAX) };
    let second_userdata = core::ptr::addr_of!(FORMAT_REENTRY_SECOND_USERDATA)
        .cast_mut()
        .cast();
    if FORMAT_REENTRY_REJECT_SECOND.swap(false, Ordering::AcqRel) {
        ogc_ipc::FORMAT_PROBE_FAIL_ASYNC_SUBMISSION.store(true, Ordering::Release);
    }
    let submission = unsafe {
        IOS_IoctlvFormatAsync(
            FORMAT_REENTRY_HEAP.load(Ordering::Acquire),
            FORMAT_REENTRY_FD.load(Ordering::Acquire),
            0x0e,
            Some(format_reentry_second_completed),
            second_userdata,
            c":i".as_ptr(),
            second_output,
        )
    };
    FORMAT_REENTRY_SECOND_SUBMISSION.store(submission, Ordering::Release);
    0
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn probe_alarm_callback(id: system::SysWd, arg: *mut core::ffi::c_void) {
    ALARM_ID.store(id, Ordering::Relaxed);
    ALARM_ARG.store(arg as usize as u32, Ordering::Relaxed);
    ALARM_COUNT.fetch_add(1, Ordering::Release);
}

#[repr(align(16))]
struct Align16([u8; 16]);

fn probe_inet_addr(logger: &mut ProbeLogger) {
    let parse = |text: &'static [u8]| unsafe { ogc_network_sys::inet_addr(text.as_ptr().cast()) };
    logger.record(
        "inet_addr dotted decimal",
        parse(b"192.0.2.17\0") == 0xc000_0211,
    );
    logger.record(
        "inet_addr abbreviated hexadecimal",
        parse(b"0xc0.0x000211\0") == 0xc000_0211,
    );
    logger.record(
        "inet_addr rejects overflow",
        parse(b"256.0.2.17\0") == u32::MAX,
    );
    logger.record(
        "inet_addr rejects invalid octal",
        parse(b"192.0.02.08\0") == u32::MAX,
    );
}

pub fn run(logger: &mut ProbeLogger) {
    logger.section("RUNTIME PROBE");

    probe_cast_gqr(logger);
    probe_socket_address_layout(logger);
    probe_network_error_conversion(logger);
    let monotonic = ogc_system::clock_resolution(ogc_system::ClockKind::Monotonic);
    let realtime = ogc_system::clock_resolution(ogc_system::ClockKind::Realtime);
    logger.record(
        "Nominal realtime and monotonic resolutions are one timebase tick",
        monotonic == realtime
            && monotonic.as_nanos() == if cfg!(gamecube) { 24 } else { 16 },
    );
    probe_inet_addr(logger);
    let mut address_buffer = [0; ogc_network::INET_ADDRSTRLEN];
    logger.record(
        "Public no_std IPv4 conversion distinguishes valid broadcast and invalid input",
        ogc_network::inet_aton(c"255.255.255.255") == Some([255; 4])
            && ogc_network::inet_aton(c"invalid").is_none()
            && ogc_network::inet_pton(ogc_network::AF_INET, c"001.2.3.4") == Ok(Some([1, 2, 3, 4]))
            && ogc_network::inet_ntop(
                ogc_network::AF_INET,
                [1, 2, 3, 4],
                &mut address_buffer,
            ) == Ok(c"1.2.3.4")
            && ogc_network::inet_ntoa([255; 4]).as_c_str() == c"255.255.255.255",
    );
    probe_ipv4_values(logger);
    probe_lwp_message_queue(logger);
    probe_lwp_sync_handles(logger);
    probe_lwp_condition_wait(logger);
    probe_lwp_driver_objects(logger);
    probe_lwp_driver_mutex_cond(logger);
    probe_lwp_sys_resources(logger);
    probe_lwp_sleep_ticks(logger);
    probe_lwp_driver_resources(logger);
    probe_lwp_thread_handle(logger);
    probe_lwp_detach(logger);
    probe_lwp_sys_detach(logger);
    probe_lwp_suspend_resume(logger);
    probe_lwp_driver_suspend(logger);
    probe_lwp_driver_thread_metadata(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_lwp_workspace_thread_lifecycle(logger);
    probe_lwp_queue_wake(logger);
    probe_lwp_driver_queue_wake(logger);
    probe_lwp_sys_queue_wake(logger);
    probe_lwp_abi_queue_wake(logger);
    probe_controller_slots(logger);
    probe_pad_clamp(logger);
    probe_pad_status_decode(logger);
    probe_controller_usb_ownership(logger);
    probe_owned_audio_buffer(logger);
    probe_l2cap_packets(logger);
    probe_l2cap_parsers(logger);
    probe_hci_events(logger);
    probe_bt_device_classes(logger);
    probe_bt_input_queue(logger);
    probe_bt_discovery_values(logger);
    probe_bt_transport_metadata(logger);
    probe_bt_transport_error_paths(logger);
    probe_bt_async_request_paths(logger);
    probe_bt_l2cap_state(logger);
    probe_bt_host_startup(logger);
    probe_bt_unavailable_protocol_calls(logger);
    probe_bt_opcode_and_disconnected(logger);
    probe_bt_key_requests(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_lwbt_invalid_pcbs(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_lwbt_invalid_key_pointers(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_lwbt_pcb_lifecycle(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_lwbt_closed_adapter(logger);
    probe_system_runtime_state(logger);
    probe_wiilaunch_error_codes(logger);
    probe_system_startup_status(logger);
    probe_system_framebuffer_status(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_raw_snapshots(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_framebuffer_null_mode(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_sram_lock_lifecycle(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_font_snapshot(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_callbacks(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_reset_registration(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_api_batch(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_es_argument_guard_lifecycle(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_protect_range_snapshot(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_sys_argv_contracts(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_wrapper_contracts(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_pmc_lifecycle(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_usb_api_batch(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_usb_lifecycle(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_usb_sys_lifecycle(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_usb_mouse_lifecycle(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_usb_safe_result_wrappers(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_usb_invalid_handle_operations(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_usb_raw_invalid_handle_operations(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_usb_sys_invalid_handle_operations(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_usb_sys_control_async_invalid_handles(logger);
    probe_video_queries(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_video_sys_queries(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_video_register_checks(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_video_framebuffer_updates(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_video_console_init_ex(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_video_console_init(logger);
    probe_video_console_state(logger);
    probe_wd_information_elements(logger);
    probe_wd_scan_defaults(logger);
    probe_ipc_heap_handles(logger);
    probe_ipc_path_limits(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_ipc_format_bridge(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_ipc_buffer_bounds(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_ipc_file_reads(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_ipc_ioctl_file_stats(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_ipc_ioctlv_mac(logger);
    probe_device_registry(logger);
    probe_sysbase_device_helpers(logger);
    probe_sysbase_errno(logger);
    probe_irq_handler_registry(logger);
    probe_irq_raw_handler_registry(logger);
    probe_irq_delivery_state(logger);
    probe_irq_mask_state(logger);
    probe_irq_dispatch_pending(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_exi_locking(logger);
    probe_exi_raw_lock_queue(logger);
    probe_exi_selection(logger);
    probe_exi_callback_registry(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_exi_invalid_channels(logger);
    probe_exi_immediate_write(logger);
    probe_exi_dma_write(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_exi_reset(logger);
    probe_si_queries(logger);
    probe_si_raw_queries(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_si_polling_registers(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_si_polling_handlers_and_transfer(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_si_wireless_id_completion(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_si_sampling_rates(logger);
    probe_ui_adapters(logger);
    probe_system(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_alarm_workspace_pressure(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_alarms(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_raw_system_alarms(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_sram_getters(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_sram_locks(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_extended_sram_getters(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_system_sram_setters(logger);
    probe_ios_stm(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_ios_version_queries(logger);
    probe_conf(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_conf_fixture(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_conf_typed_values(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_conf_pad_records(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_conf_text_settings(logger);
    probe_es(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_es_closed_service(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_raw_es_catalog(logger);
    probe_crypto(logger);
    probe_iso9660(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_raw_udp(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_async_network_init(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_owned_udp_service(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_owned_tcp_service(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_raw_tcp(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_network_tcp(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_network_udp(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_network_attach_active(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_network_wc24_cleanup(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_lwip_network_descriptor(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_debugger_network_lifecycle(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_raw_video_setup(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_sysbase_default_device(logger);
}

fn probe_cast_gqr(logger: &mut ProbeLogger) {
    macro_rules! read_gqr {
        ($register:literal) => {{
            let value: u32;
            unsafe {
                core::arch::asm!(
                    concat!("mfspr {value}, ", stringify!($register)),
                    value = out(reg) value,
                    options(nomem, nostack, preserves_flags)
                );
            }
            value
        }};
    }
    macro_rules! write_gqr {
        ($register:literal, $value:expr) => {{
            let value: u32 = $value;
            unsafe {
                core::arch::asm!(
                    concat!("mtspr ", stringify!($register), ", {value}"),
                    value = in(reg) value,
                    options(nomem, nostack, preserves_flags)
                );
            }
        }};
    }

    let original = [
        read_gqr!(914),
        read_gqr!(915),
        read_gqr!(916),
        read_gqr!(917),
        read_gqr!(918),
        read_gqr!(919),
    ];
    ogc::cast::init();
    let initialized = [
        read_gqr!(914),
        read_gqr!(915),
        read_gqr!(916),
        read_gqr!(917),
    ];
    logger.record(
        "CAST init sets GQR2 through GQR5 to libogc defaults",
        initialized == [0x0004_0004, 0x0005_0005, 0x0006_0006, 0x0007_0007],
    );

    ogc::cast::set_gqr6(ogc::cast::GQR_TYPE_U16, -1);
    ogc::cast::set_gqr7(ogc::cast::GQR_TYPE_S8, 65);
    logger.record(
        "CAST GQR setters mask signed scale to six bits",
        read_gqr!(918) == 0x3f05_3f05 && read_gqr!(919) == 0x0106_0106,
    );

    ogc::cast::set_gqr2(ogc::cast::GQR_TYPE_U8, 0);
    ogc::cast::set_gqr3(ogc::cast::GQR_TYPE_U16, 0);
    ogc::cast::set_gqr4(ogc::cast::GQR_TYPE_S8, 0);
    ogc::cast::set_gqr5(ogc::cast::GQR_TYPE_S16, 0);
    let (source_u8, source_u16, source_s8, source_s16) = (128u8, 1024u16, -32i8, -512i16);
    let mut float_u8 = 0.0f32;
    let mut float_u16 = 0.0f32;
    let mut float_s8 = 0.0f32;
    let mut float_s16 = 0.0f32;
    unsafe {
        ogc::cast::castu8f32(&source_u8, &mut float_u8);
        ogc::cast::castu16f32(&source_u16, &mut float_u16);
        ogc::cast::casts8f32(&source_s8, &mut float_s8);
        ogc::cast::casts16f32(&source_s16, &mut float_s16);
    }
    logger.record(
        "CAST integer loads use unsigned and signed widths",
        [float_u8, float_u16, float_s8, float_s16] == [128.0, 1024.0, -32.0, -512.0],
    );

    let (source_float_u8, source_float_u16, source_float_s8, source_float_s16) =
        (200.0f32, 2000.0f32, -12.0f32, -1200.0f32);
    let mut output_u8 = 0u8;
    let mut output_u16 = 0u16;
    let mut output_s8 = 0i8;
    let mut output_s16 = 0i16;
    unsafe {
        ogc::cast::castf32u8(&source_float_u8, &mut output_u8);
        ogc::cast::castf32u16(&source_float_u16, &mut output_u16);
        ogc::cast::castf32s8(&source_float_s8, &mut output_s8);
        ogc::cast::castf32s16(&source_float_s16, &mut output_s16);
    }
    logger.record(
        "CAST integer stores use unsigned and signed widths",
        output_u8 == 200 && output_u16 == 2000 && output_s8 == -12 && output_s16 == -1200,
    );

    write_gqr!(914, original[0]);
    write_gqr!(915, original[1]);
    write_gqr!(916, original[2]);
    write_gqr!(917, original[3]);
    write_gqr!(918, original[4]);
    write_gqr!(919, original[5]);
}

fn probe_ipc_path_limits(logger: &mut ProbeLogger) {
    use ogc_ipc as ipc;

    static CALLBACK_CALLED: AtomicBool = AtomicBool::new(false);
    unsafe extern "C" fn unexpected_callback(_: i32, _: *mut core::ffi::c_void) -> i32 {
        CALLBACK_CALLED.store(true, Ordering::Release);
        0
    }

    let mut longest = [b'a'; 64];
    longest[0] = b'/';
    longest[63] = 0;
    let mut oversized = [b'a'; 65];
    oversized[0] = b'/';
    oversized[64] = 0;
    let valid = core::ffi::CStr::from_bytes_with_nul(&longest).unwrap();
    let invalid = core::ffi::CStr::from_bytes_with_nul(&oversized).unwrap();
    CALLBACK_CALLED.store(false, Ordering::Release);
    logger.record(
        "IPC path validation accepts 63 bytes and rejects 64 bytes",
        ipc::validate_path(valid).is_ok() && ipc::validate_path(invalid) == Err(ipc::IPC_EINVAL),
    );
    logger.record(
        "IPC async open rejects oversized path before submission",
        ipc::open_file_async(
            invalid,
            ipc::IPC_OPEN_NONE,
            Some(unexpected_callback),
            core::ptr::null_mut(),
        ) == ipc::IPC_EINVAL
            && !CALLBACK_CALLED.load(Ordering::Acquire),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_ipc_format_bridge(logger: &mut ProbeLogger) {
    use core::ffi::c_void;
    use ogc_ipc as ipc;

    fn probe_hash(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ *byte as u64).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }

    fn workspace_round_trip(
        snapshot: &ipc::FormatProbeSnapshot,
        pointer: usize,
        size: usize,
    ) -> bool {
        let events = &snapshot.workspace_events[..snapshot.workspace_event_count as usize];
        let alloc = ipc::FORMAT_PROBE_WORKSPACE_ALLOC;
        let free = ipc::FORMAT_PROBE_WORKSPACE_FREE;
        events.iter().all(|event| {
            (event.kind == alloc || event.kind == free)
                && events
                    .iter()
                    .filter(|other| {
                        other.kind == alloc
                            && other.pointer == event.pointer
                            && other.size == event.size
                    })
                    .count()
                    == 1
                && events
                    .iter()
                    .filter(|other| {
                        other.kind == free
                            && other.pointer == event.pointer
                            && other.size == event.size
                    })
                    .count()
                    == 1
        }) && events
            .iter()
            .filter(|event| event.kind == alloc && event.pointer == pointer && event.size == size)
            .count()
            == 1
    }

    fn workspace_event_ledger_balanced(events: &[lwp::WorkspaceProbeEvent]) -> bool {
        !events.is_empty()
            && events.iter().all(|event| {
                (event.kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
                    || event.kind == ipc::FORMAT_PROBE_WORKSPACE_FREE)
                    && events
                        .iter()
                        .filter(|other| {
                            other.kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
                                && other.pointer == event.pointer
                                && other.size == event.size
                        })
                        .count()
                        == 1
                    && events
                        .iter()
                        .filter(|other| {
                            other.kind == ipc::FORMAT_PROBE_WORKSPACE_FREE
                                && other.pointer == event.pointer
                                && other.size == event.size
                        })
                        .count()
                        == 1
            })
    }

    fn current_workspace_ledger_balanced(min_allocations: usize) -> bool {
        let count = lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire);
        if count > lwp::WORKSPACE_PROBE_CAPACITY {
            return false;
        }
        let mut events = [lwp::WorkspaceProbeEvent::default(); lwp::WORKSPACE_PROBE_CAPACITY];
        for (index, event) in events.iter_mut().take(count).enumerate() {
            let Some(slot) = lwp::WORKSPACE_PROBE_EVENTS.get(index) else {
                return false;
            };
            *event = lwp::WorkspaceProbeEvent {
                kind: slot.kind.load(Ordering::Acquire),
                pointer: slot.pointer.load(Ordering::Relaxed),
                size: slot.size.load(Ordering::Relaxed),
            };
        }
        if count < min_allocations.saturating_mul(2) {
            return false;
        }
        let mut active = [false; lwp::WORKSPACE_PROBE_CAPACITY];
        for (index, event) in events.iter().take(count).enumerate() {
            if event.kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC {
                if events.iter().take(index).enumerate().any(|(prior, other)| {
                    other.pointer == event.pointer && other.size == event.size && active[prior]
                }) {
                    return false;
                }
                active[index] = true;
            } else if event.kind == ipc::FORMAT_PROBE_WORKSPACE_FREE {
                let Some(allocation) = events
                    .iter()
                    .take(index)
                    .enumerate()
                    .rev()
                    .find(|(prior, other)| {
                        active[*prior]
                            && other.kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
                            && other.pointer == event.pointer
                            && other.size == event.size
                    })
                    .map(|(prior, _)| prior)
                else {
                    return false;
                };
                active[allocation] = false;
            } else {
                return false;
            }
        }
        active.iter().all(|outstanding| !outstanding)
    }

    fn workspace_oom_ledger_complete(
        events: &[lwp::WorkspaceProbeEvent],
        format_state_failure_index: usize,
    ) -> bool {
        if events.is_empty() || format_state_failure_index >= events.len() {
            return false;
        }
        let state_failure = events[format_state_failure_index];
        if state_failure.kind != ipc::FORMAT_PROBE_WORKSPACE_ALLOC
            || state_failure.pointer != 0
            || state_failure.size == 0
        {
            return false;
        }
        let mut active = [false; lwp::WORKSPACE_PROBE_CAPACITY];
        if events.len() > active.len() {
            return false;
        }
        for (index, event) in events.iter().enumerate() {
            match (event.kind, event.pointer) {
                (ipc::FORMAT_PROBE_WORKSPACE_ALLOC, 0) if event.size != 0 => {}
                (ipc::FORMAT_PROBE_WORKSPACE_ALLOC, _) if event.pointer != 0 => {
                    if events[..index]
                        .iter()
                        .enumerate()
                        .any(|(prior, other)| active[prior] && other.pointer == event.pointer)
                    {
                        return false;
                    }
                    active[index] = true;
                }
                (ipc::FORMAT_PROBE_WORKSPACE_FREE, _) if event.pointer != 0 => {
                    let Some(prior) =
                        events[..index]
                            .iter()
                            .enumerate()
                            .rev()
                            .find_map(|(prior, other)| {
                                (active[prior]
                                    && other.pointer == event.pointer
                                    && other.size == event.size)
                                    .then_some(prior)
                            })
                    else {
                        return false;
                    };
                    active[prior] = false;
                }
                _ => return false,
            }
        }
        active.iter().all(|outstanding| !outstanding)
    }

    fn workspace_did_not_own(snapshot: &ipc::FormatProbeSnapshot, pointer: usize) -> bool {
        snapshot.workspace_events[..snapshot.workspace_event_count as usize]
            .iter()
            .all(|event| event.pointer != pointer)
    }

    fn allocator_shape_matches(snapshot: &ipc::FormatProbeSnapshot, vector: usize) -> bool {
        let sample = snapshot.vectors[vector];
        if sample.allocation_length == 0 {
            workspace_did_not_own(snapshot, sample.data_address)
        } else {
            workspace_round_trip(snapshot, sample.data_address, sample.allocation_length)
        }
    }

    fn formatter_heap_ledger_clean() -> bool {
        let mut events = [ipc::AllocationEvent::default(); ipc::FORMAT_PROBE_LEDGER_CAPACITY];
        let count = ipc::read_format_heap_ledger(&mut events);
        count <= events.len() && ipc::allocation_ledger_balanced(&events[..count])
    }

    fn formatter_heap_ledger_has_exact_allocations(expected: usize) -> bool {
        let mut events = [ipc::AllocationEvent::default(); ipc::FORMAT_PROBE_LEDGER_CAPACITY];
        let count = ipc::read_format_heap_ledger(&mut events);
        count <= events.len()
            && count == expected * 2
            && ipc::allocation_ledger_balanced(&events[..count])
            && events[..count]
                .iter()
                .filter(|event| event.kind == 1)
                .count()
                == expected
    }

    fn request_ledger_has_exact_pairs(expected_allocations: usize) -> bool {
        let mut events = [ipc::AllocationEvent::default(); ipc::FORMAT_PROBE_LEDGER_CAPACITY];
        let count = ipc::read_request_ledger(&mut events);
        count <= events.len()
            && count == expected_allocations * 2
            && ipc::allocation_ledger_balanced(&events[..count])
            && events[..count]
                .iter()
                .filter(|event| event.kind == 1)
                .count()
                == expected_allocations
            && events[..count].iter().all(|event| event.size == 64)
    }

    fn allocation_lifetimes_balance(events: &[ipc::AllocationEvent], expected: usize) -> bool {
        let mut active = [false; ipc::FORMAT_PROBE_LEDGER_CAPACITY];
        if events.len() != expected * 2 || events.len() > active.len() {
            return false;
        }
        for (index, event) in events.iter().enumerate() {
            if event.kind == 1 && event.pointer != 0 {
                if events[..index]
                    .iter()
                    .enumerate()
                    .any(|(prior, other)| active[prior] && other.pointer == event.pointer)
                {
                    return false;
                }
                active[index] = true;
            } else if event.kind == 2 && event.pointer != 0 {
                let Some(prior) =
                    events[..index]
                        .iter()
                        .enumerate()
                        .rev()
                        .find_map(|(prior, other)| {
                            (active[prior]
                                && other.pointer == event.pointer
                                && other.size == event.size)
                                .then_some(prior)
                        })
                else {
                    return false;
                };
                active[prior] = false;
            } else {
                return false;
            }
        }
        active.iter().all(|live| !live)
    }

    unsafe extern "C" {
        fn IOS_IoctlvFormat(
            heap: i32,
            fd: i32,
            ioctl: i32,
            format: *const core::ffi::c_char,
            ...
        ) -> i32;

        fn IOS_IoctlvFormatAsync(
            heap: i32,
            fd: i32,
            ioctl: i32,
            callback: ipc::Ipccallback,
            user_data: *mut c_void,
            format: *const core::ffi::c_char,
            ...
        ) -> i32;
    }

    static CALLBACK_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);
    static CALLBACK_COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    static CALLBACK_USERDATA: core::sync::atomic::AtomicUsize =
        core::sync::atomic::AtomicUsize::new(0);
    static CALLBACK_OUTPUT_MATCH: AtomicBool = AtomicBool::new(false);
    static CALLBACK_OUTPUT_FIRST: core::sync::atomic::AtomicU32 =
        core::sync::atomic::AtomicU32::new(u32::MAX);
    static mut ASYNC_OUTPUT: u32 = u32::MAX;
    static mut ASYNC_PATH: [u8; 30] = [0xff; 30];
    unsafe extern "C" fn format_completed(result: i32, userdata: *mut c_void) -> i32 {
        CALLBACK_RESULT.store(result, Ordering::Release);
        CALLBACK_USERDATA.store(userdata as usize, Ordering::Release);
        let path = core::ptr::addr_of!(ASYNC_PATH).cast::<u8>();
        CALLBACK_OUTPUT_MATCH.store(
            unsafe { core::slice::from_raw_parts(path, 29) } == b"/title/00000001/00000002/data"
                && unsafe { path.add(29).read() } == 0xff,
            Ordering::Release,
        );
        CALLBACK_OUTPUT_FIRST.store(
            u32::from_be_bytes(
                unsafe { core::slice::from_raw_parts(path, 4) }
                    .try_into()
                    .unwrap(),
            ),
            Ordering::Release,
        );
        CALLBACK_COUNT.fetch_add(1, Ordering::AcqRel);
        0
    }

    #[repr(C)]
    struct FormatCall {
        heap: i32,
        fd: i32,
        ioctl: i32,
        callback: ipc::Ipccallback,
        user_data: *mut c_void,
        format: *const u8,
        registers: [u32; 4],
        register_count: u32,
        overflow: *const u32,
        asynchronous: u32,
    }
    #[repr(align(32))]
    struct TitleBytes([u8; 4]);

    let null_result = unsafe { ipc::__ogc_ipc_ioctlv_format_bridge(core::ptr::null()) };
    logger.record(
        "IPC format internal bridge null-call guard",
        null_result == ipc::IPC_EINVAL,
    );

    macro_rules! arm_format_snapshot {
        ($snapshot:expr) => {
            ipc::FORMAT_PROBE_SNAPSHOT.store(
                (&mut $snapshot as *mut ipc::FormatProbeSnapshot) as usize,
                Ordering::Release,
            )
        };
    }

    // Let the C ABI compiler place q and later arguments in registers and on
    // the stack. The one-shot hook stops after parsing, before IOS submission.
    let mut input_sync = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(input_sync);
    let input_sync_result = unsafe {
        IOS_IoctlvFormat(
            ipc::IPC_HEAP,
            0,
            0,
            c"bhiq".as_ptr(),
            0x0000_01abu32,
            0x0001_2345u32,
            0x1020_3040u32,
            0x1122_3344_5566_7788u64,
        )
    };
    logger.record(
        "IPC format public sync b/h/i/q decodes register and aligned overflow words",
        input_sync_result == ipc::FORMAT_PROBE_COMPLETE
            && ipc::FORMAT_PROBE_SNAPSHOT.load(Ordering::Acquire) == 0
            && input_sync.asynchronous == 0
            && input_sync.input_count == 4
            && input_sync.output_count == 0
            && input_sync.vectors[0].length == 1
            && input_sync.vectors[0].sample[0] == 0xab
            && input_sync.vectors[1].length == 2
            && input_sync.vectors[1].sample[..2] == [0x23, 0x45]
            && input_sync.vectors[2].length == 4
            && input_sync.vectors[2].sample[..4] == [0x10, 0x20, 0x30, 0x40]
            && input_sync.vectors[3].length == 8
            && input_sync.vectors[3].sample == [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88],
    );

    let first_input = [0x21u8; 7];
    let second_input = [0x43u8; 9];
    let mut mixed_async_output = [0xa5u8; 13];
    let mut mixed_async_abi = ipc::FormatProbeSnapshot {
        output_pattern: 0x7b,
        ..ipc::FormatProbeSnapshot::default()
    };
    arm_format_snapshot!(mixed_async_abi);
    let mixed_async_abi_result = unsafe {
        IOS_IoctlvFormatAsync(
            ipc::IPC_HEAP,
            0,
            0,
            None,
            core::ptr::null_mut(),
            c"bhqdd:d".as_ptr(),
            0xabu32,
            0x2345u32,
            0x1122_3344_5566_7788u64,
            first_input.as_ptr(),
            first_input.len() as u32,
            second_input.as_ptr(),
            second_input.len() as u32,
            mixed_async_output.as_mut_ptr(),
            mixed_async_output.len() as u32,
        )
    };
    logger.record(
        "IPC async mixed b h stack q and d arguments decode vector order and destinations",
        mixed_async_abi_result == ipc::FORMAT_PROBE_COMPLETE
            && mixed_async_abi.asynchronous == 1
            && mixed_async_abi.input_count == 5
            && mixed_async_abi.output_count == 1
            && mixed_async_abi.vectors[0].length == 1
            && mixed_async_abi.vectors[0].sample[0] == 0xab
            && mixed_async_abi.vectors[1].length == 2
            && mixed_async_abi.vectors[1].sample[..2] == [0x23, 0x45]
            && mixed_async_abi.vectors[2].length == 8
            && mixed_async_abi.vectors[2].sample
                == [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]
            && mixed_async_abi.vectors[3].length == 7
            && mixed_async_abi.vectors[3].sample[..7] == first_input
            && mixed_async_abi.vectors[4].length == 9
            && mixed_async_abi.vectors[4].content_hash == probe_hash(&second_input)
            && mixed_async_abi.vectors[5].length == 13
            && mixed_async_abi.vectors[5].data_address != 0
            && mixed_async_output == [0x7b; 13],
    );

    let mut input_iq = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(input_iq);
    let input_iq_result = unsafe {
        IOS_IoctlvFormat(
            ipc::IPC_HEAP,
            0,
            0,
            c"iq".as_ptr(),
            0x1020_3040u32,
            0x1122_3344_5566_7788u64,
        )
    };
    logger.record(
        "IPC format public sync iq skips one GPR before aligned q",
        input_iq_result == ipc::FORMAT_PROBE_COMPLETE
            && input_iq.input_count == 2
            && input_iq.vectors[0].length == 4
            && input_iq.vectors[0].sample[..4] == [0x10, 0x20, 0x30, 0x40]
            && input_iq.vectors[1].length == 8
            && input_iq.vectors[1].sample == [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88],
    );

    let mut input_iqq = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(input_iqq);
    let input_iqq_result = unsafe {
        IOS_IoctlvFormat(
            ipc::IPC_HEAP,
            0,
            0,
            c"iqq".as_ptr(),
            0x1020_3040u32,
            0x1122_3344_5566_7788u64,
            0x99aa_bbcc_ddee_ff00u64,
        )
    };
    logger.record(
        "IPC format public sync iqq advances from aligned GPR q to stack q",
        input_iqq_result == ipc::FORMAT_PROBE_COMPLETE
            && input_iqq.input_count == 3
            && input_iqq.vectors[0].sample[..4] == [0x10, 0x20, 0x30, 0x40]
            && input_iqq.vectors[1].sample == [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]
            && input_iqq.vectors[2].sample == [0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00],
    );

    let mut input_async = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(input_async);
    let input_async_result = unsafe {
        IOS_IoctlvFormatAsync(
            ipc::IPC_HEAP,
            0,
            0,
            None,
            core::ptr::null_mut(),
            c"bhiq".as_ptr(),
            0x0000_01abu32,
            0x0001_2345u32,
            0x1020_3040u32,
            0x1122_3344_5566_7788u64,
        )
    };
    logger.record(
        "IPC format public async b/h/i/q decodes register and aligned overflow words",
        input_async_result == ipc::FORMAT_PROBE_COMPLETE
            && ipc::FORMAT_PROBE_SNAPSHOT.load(Ordering::Acquire) == 0
            && input_async.asynchronous == 1
            && input_async.input_count == 4
            && input_async.vectors[0].length == 1
            && input_async.vectors[0].sample[0] == 0xab
            && input_async.vectors[1].length == 2
            && input_async.vectors[1].sample[..2] == [0x23, 0x45]
            && input_async.vectors[2].length == 4
            && input_async.vectors[2].sample[..4] == [0x10, 0x20, 0x30, 0x40]
            && input_async.vectors[3].length == 8
            && input_async.vectors[3].sample == [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88],
    );

    #[repr(C, align(8))]
    struct ScalarCanaries {
        guard_b: u8,
        b: u8,
        tail_b: u8,
        guard_h: u8,
        h: u16,
        tail_h: u8,
        guard_i: u8,
        i: u32,
        tail_i: u8,
        guard_q: u8,
        q: u64,
        tail_q: u8,
    }
    let mut scalar_outputs = ScalarCanaries {
        guard_b: 0xc1,
        b: 0xa5,
        tail_b: 0xc2,
        guard_h: 0xc3,
        h: 0xb6c7,
        tail_h: 0xc4,
        guard_i: 0xc5,
        i: 0x89ab_cdef,
        tail_i: 0xc6,
        guard_q: 0xc7,
        q: 0x0123_4567_89ab_cdef,
        tail_q: 0xc8,
    };
    let mut output_sync = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(output_sync);
    let output_sync_result = unsafe {
        IOS_IoctlvFormat(
            ipc::IPC_HEAP,
            0,
            0,
            c":bhiq".as_ptr(),
            &mut scalar_outputs.b as *mut u8,
            &mut scalar_outputs.h as *mut u16,
            &mut scalar_outputs.i as *mut u32,
            &mut scalar_outputs.q as *mut u64,
        )
    };
    logger.record(
        "IPC format public sync :b/:h/:i/:q constructs exact scalar widths",
        output_sync_result == ipc::FORMAT_PROBE_COMPLETE
            && output_sync.output_count == 4
            && [
                output_sync.vectors[0].length,
                output_sync.vectors[1].length,
                output_sync.vectors[2].length,
                output_sync.vectors[3].length,
            ] == [1, 2, 4, 8]
            && output_sync.vectors[0].sample[..1] == [0xa5]
            && output_sync.vectors[1].sample[..2] == [0xb6, 0xc7]
            && output_sync.vectors[2].sample[..4] == [0x89, 0xab, 0xcd, 0xef]
            && output_sync.vectors[3].sample == [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]
            && [
                scalar_outputs.guard_b,
                scalar_outputs.tail_b,
                scalar_outputs.guard_h,
                scalar_outputs.tail_h,
                scalar_outputs.guard_i,
                scalar_outputs.tail_i,
                scalar_outputs.guard_q,
                scalar_outputs.tail_q,
            ] == [0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8],
    );

    let mut output_async = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(output_async);
    let output_async_result = unsafe {
        IOS_IoctlvFormatAsync(
            ipc::IPC_HEAP,
            0,
            0,
            None,
            core::ptr::null_mut(),
            c":bhiq".as_ptr(),
            &mut scalar_outputs.b as *mut u8,
            &mut scalar_outputs.h as *mut u16,
            &mut scalar_outputs.i as *mut u32,
            &mut scalar_outputs.q as *mut u64,
        )
    };
    logger.record(
        "IPC format public async :b/:h/:i/:q constructs exact scalar widths",
        output_async_result == ipc::FORMAT_PROBE_COMPLETE
            && output_async.asynchronous == 1
            && output_async.output_count == 4
            && [
                output_async.vectors[0].length,
                output_async.vectors[1].length,
                output_async.vectors[2].length,
                output_async.vectors[3].length,
            ] == [1, 2, 4, 8],
    );

    #[repr(align(8))]
    struct GuardedScalarBytes([u8; 24]);
    let mut sync_scalar_copyback_ok = true;
    let mut async_scalar_copyback_ok = true;
    for (format, width) in [(c":b", 1usize), (c":h", 2), (c":i", 4), (c":q", 8)] {
        let mut guarded = GuardedScalarBytes([0xa5; 24]);
        let output = unsafe { guarded.0.as_mut_ptr().add(8) };
        let mut snapshot = ipc::FormatProbeSnapshot {
            output_pattern: 0xd3,
            ..ipc::FormatProbeSnapshot::default()
        };
        arm_format_snapshot!(snapshot);
        let result = unsafe { IOS_IoctlvFormat(ipc::IPC_HEAP, 0, 0, format.as_ptr(), output) };
        sync_scalar_copyback_ok &= result == ipc::FORMAT_PROBE_COMPLETE
            && guarded.0[..8].iter().all(|byte| *byte == 0xa5)
            && guarded.0[8..8 + width].iter().all(|byte| *byte == 0xd3)
            && guarded.0[8 + width..].iter().all(|byte| *byte == 0xa5);

        guarded.0.fill(0xa5);
        let mut async_snapshot = ipc::FormatProbeSnapshot {
            output_pattern: 0xd3,
            ..ipc::FormatProbeSnapshot::default()
        };
        arm_format_snapshot!(async_snapshot);
        let async_result = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                0,
                0,
                None,
                core::ptr::null_mut(),
                format.as_ptr(),
                output,
            )
        };
        async_scalar_copyback_ok &= async_result == ipc::FORMAT_PROBE_COMPLETE
            && guarded.0[..8].iter().all(|byte| *byte == 0xa5)
            && guarded.0[8..8 + width].iter().all(|byte| *byte == 0xd3)
            && guarded.0[8 + width..].iter().all(|byte| *byte == 0xa5);
    }
    logger.record(
        "IPC format public sync scalar output copyback preserves width canaries",
        sync_scalar_copyback_ok,
    );
    logger.record(
        "IPC format public async entry scalar cleanup preserves width canaries",
        async_scalar_copyback_ok,
    );

    let direct_input = [0x10, 0x20, 0x30, 0x40];
    let input_string = c"ios";
    let mut mixed_snapshot = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(mixed_snapshot);
    let mixed_result = unsafe {
        IOS_IoctlvFormat(
            ipc::IPC_HEAP,
            0,
            0,
            c"ds".as_ptr(),
            direct_input.as_ptr(),
            direct_input.len() as u32,
            input_string.as_ptr(),
        )
    };
    logger.record(
        "IPC format public sync ds constructs input buffer and string vectors",
        mixed_result == ipc::FORMAT_PROBE_COMPLETE
            && mixed_snapshot.input_count == 2
            && mixed_snapshot.vectors[0].length == 4
            && mixed_snapshot.vectors[0].sample[..4] == direct_input
            && mixed_snapshot.vectors[1].length == 4
            && mixed_snapshot.vectors[1].sample[..4] == *b"ios\0",
    );

    let mut async_mixed_snapshot = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(async_mixed_snapshot);
    let async_mixed_result = unsafe {
        IOS_IoctlvFormatAsync(
            ipc::IPC_HEAP,
            0,
            0,
            None,
            core::ptr::null_mut(),
            c"ds".as_ptr(),
            direct_input.as_ptr(),
            direct_input.len() as u32,
            input_string.as_ptr(),
        )
    };
    logger.record(
        "IPC format public async ds decodes input buffer and stack string",
        async_mixed_result == ipc::FORMAT_PROBE_COMPLETE
            && async_mixed_snapshot.asynchronous == 1
            && async_mixed_snapshot.input_count == 2
            && async_mixed_snapshot.vectors[0].length == direct_input.len() as u32
            && async_mixed_snapshot.vectors[0].sample[..4] == direct_input
            && async_mixed_snapshot.vectors[1].length == 4
            && async_mixed_snapshot.vectors[1].sample[..4] == *b"ios\0",
    );

    let mut output_buffer = [0x5au8; 8];
    let mut direct_output_snapshot = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(direct_output_snapshot);
    let direct_output_result = unsafe {
        IOS_IoctlvFormat(
            ipc::IPC_HEAP,
            0,
            0,
            c":d".as_ptr(),
            output_buffer.as_mut_ptr(),
            output_buffer.len() as u32,
        )
    };
    logger.record(
        "IPC format public sync :d stages an 8-byte output buffer",
        direct_output_result == ipc::FORMAT_PROBE_COMPLETE
            && direct_output_snapshot.input_count == 0
            && direct_output_snapshot.output_count == 1
            && direct_output_snapshot.vectors[0].length == 8
            && direct_output_snapshot.vectors[0].sample == output_buffer,
    );

    let mut sync_boundary_ok = true;
    let mut async_boundary_ok = true;
    for misalignment in [0usize, 1] {
        for length in [0usize, 1, 30, 31, 32, 33, 63, 64, 65] {
            let mut guarded = [0xa5u8; 160];
            let base = guarded.as_mut_ptr() as usize;
            let aligned = base + ((32 - (base & 31)) & 31);
            let start = aligned + misalignment;
            let output = start as *mut u8;
            let before = start - base;
            let after = before + length;
            let needs_staging = length != 0 && (misalignment != 0 || length % 32 != 0);
            let expected_allocation_len = if needs_staging {
                (length + 31) & !31
            } else {
                0
            };
            let mut snapshot = ipc::FormatProbeSnapshot {
                output_pattern: 0xd3,
                ..ipc::FormatProbeSnapshot::default()
            };
            ipc::FORMAT_PROBE_POSITIONAL_OUTPUT.store(true, Ordering::Release);
            arm_format_snapshot!(snapshot);
            let result = unsafe {
                IOS_IoctlvFormat(ipc::IPC_HEAP, 0, 0, c":d".as_ptr(), output, length as u32)
            };
            ipc::FORMAT_PROBE_POSITIONAL_OUTPUT.store(false, Ordering::Release);
            let sync_case_ok = result == ipc::FORMAT_PROBE_COMPLETE
                && guarded[..before].iter().all(|byte| *byte == 0xa5)
                && guarded[before..after]
                    .iter()
                    .enumerate()
                    .all(|(index, byte)| *byte == 0xd3u8.wrapping_add(index as u8))
                && guarded[after..].iter().all(|byte| *byte == 0xa5)
                && snapshot.vectors[0].length == length as u32
                && snapshot.vectors[0].allocation_length == expected_allocation_len
                && allocator_shape_matches(&snapshot, 0)
                && snapshot.vectors[0].padding_is_zero
                && ((expected_allocation_len == 0
                    && snapshot.vectors[0].data_address == output as usize)
                    || (expected_allocation_len != 0
                        && snapshot.vectors[0].data_address != output as usize
                        && snapshot.vectors[0].data_address.is_multiple_of(32)));
            if !sync_case_ok {
                logger.note_i32_index(
                    "IPC sync output boundary failure length/offset ",
                    length as i32,
                    misalignment as i32,
                );
            }
            sync_boundary_ok &= sync_case_ok;

            guarded.fill(0xa5);
            let mut async_snapshot = ipc::FormatProbeSnapshot {
                output_pattern: 0xd3,
                ..ipc::FormatProbeSnapshot::default()
            };
            let async_completion = FormatControlledCompletionSlot {
                output: core::sync::atomic::AtomicUsize::new(output as usize),
                length: core::sync::atomic::AtomicUsize::new(length),
                seed: core::sync::atomic::AtomicU32::new(0xd3),
                userdata: core::sync::atomic::AtomicUsize::new(0),
                result: AtomicI32::new(i32::MIN),
                completions: core::sync::atomic::AtomicU32::new(0),
                output_matches: AtomicBool::new(false),
            };
            let async_userdata = (&async_completion as *const FormatControlledCompletionSlot)
                .cast_mut()
                .cast::<c_void>();
            ipc::FORMAT_PROBE_POSITIONAL_OUTPUT.store(true, Ordering::Release);
            ipc::FORMAT_PROBE_COMPLETE_ASYNC_CALLBACK.store(true, Ordering::Release);
            arm_format_snapshot!(async_snapshot);
            let async_result = unsafe {
                IOS_IoctlvFormatAsync(
                    ipc::IPC_HEAP,
                    0,
                    0,
                    Some(format_controlled_completed),
                    async_userdata,
                    c":d".as_ptr(),
                    output,
                    length as u32,
                )
            };
            ipc::FORMAT_PROBE_POSITIONAL_OUTPUT.store(false, Ordering::Release);
            ipc::FORMAT_PROBE_COMPLETE_ASYNC_CALLBACK.store(false, Ordering::Release);
            let expected_userdata = async_userdata as usize;
            let async_case_ok = async_result == ipc::FORMAT_PROBE_COMPLETE
                && async_completion.completions.load(Ordering::Acquire) == 1
                && async_completion.result.load(Ordering::Acquire) == ipc::IPC_OK
                && async_completion.userdata.load(Ordering::Acquire) == expected_userdata
                && async_completion.output_matches.load(Ordering::Acquire)
                && guarded[..before].iter().all(|byte| *byte == 0xa5)
                && guarded[before..after]
                    .iter()
                    .enumerate()
                    .all(|(index, byte)| *byte == 0xd3u8.wrapping_add(index as u8))
                && guarded[after..].iter().all(|byte| *byte == 0xa5)
                && async_snapshot.vectors[0].length == length as u32
                && async_snapshot.vectors[0].allocation_length == expected_allocation_len
                && allocator_shape_matches(&async_snapshot, 0)
                && async_snapshot.vectors[0].padding_is_zero
                && ((expected_allocation_len == 0
                    && async_snapshot.vectors[0].data_address == output as usize)
                    || (expected_allocation_len != 0
                        && async_snapshot.vectors[0].data_address != output as usize
                        && async_snapshot.vectors[0].data_address.is_multiple_of(32)));
            if !async_case_ok {
                logger.note_i32_index(
                    "IPC async output boundary failure length/offset ",
                    length as i32,
                    misalignment as i32,
                );
            }
            async_boundary_ok &= async_case_ok;
        }
    }
    logger.record(
        "IPC format public sync output copyback preserves DMA boundary canaries",
        sync_boundary_ok,
    );
    logger.record(
        "IPC format public async entry staging cleanup preserves DMA boundary canaries",
        async_boundary_ok,
    );

    struct MixedOutputSlot {
        buffers: *const [[u8; 40]; 5],
        callback_count: u32,
        callback_result: i32,
        callback_userdata: usize,
        callback_matches: bool,
    }
    fn mixed_outputs_match(buffers: &[[u8; 40]; 5]) -> bool {
        [1usize, 2, 4, 8, 33]
            .into_iter()
            .enumerate()
            .all(|(vector, length)| {
                buffers[vector][0] == 0xa5
                    && buffers[vector][1..1 + length]
                        .iter()
                        .enumerate()
                        .all(|(offset, byte)| {
                            *byte == (0x20u8 + vector as u8 * 16).wrapping_add(offset as u8)
                        })
                    && buffers[vector][1 + length..]
                        .iter()
                        .all(|byte| *byte == 0xa5)
            })
    }
    unsafe extern "C" fn mixed_output_completed(result: i32, userdata: *mut c_void) -> i32 {
        let slot = unsafe { &mut *userdata.cast::<MixedOutputSlot>() };
        slot.callback_result = result;
        slot.callback_userdata = userdata as usize;
        slot.callback_matches = mixed_outputs_match(unsafe { &*slot.buffers });
        slot.callback_count += 1;
        0
    }
    for asynchronous in [false, true] {
        let mut buffers = [[0xa5u8; 40]; 5];
        let mut slot = MixedOutputSlot {
            buffers: &buffers,
            callback_count: 0,
            callback_result: i32::MIN,
            callback_userdata: 0,
            callback_matches: false,
        };
        let userdata = (&mut slot as *mut MixedOutputSlot).cast::<c_void>();
        let pointers: [*mut u8; 5] =
            core::array::from_fn(|index| unsafe { buffers[index].as_mut_ptr().add(1) });
        let mut snapshot = ipc::FormatProbeSnapshot {
            output_pattern: 0x20,
            ..ipc::FormatProbeSnapshot::default()
        };
        ipc::FORMAT_PROBE_POSITIONAL_OUTPUT.store(true, Ordering::Release);
        ipc::FORMAT_PROBE_DISTINCT_OUTPUT.store(true, Ordering::Release);
        ipc::FORMAT_PROBE_COMPLETE_ASYNC_CALLBACK.store(asynchronous, Ordering::Release);
        arm_format_snapshot!(snapshot);
        let result = if asynchronous {
            unsafe {
                IOS_IoctlvFormatAsync(
                    ipc::IPC_HEAP,
                    0,
                    0,
                    Some(mixed_output_completed),
                    userdata,
                    c":bhiqd".as_ptr(),
                    pointers[0],
                    pointers[1],
                    pointers[2],
                    pointers[3],
                    pointers[4],
                    33u32,
                )
            }
        } else {
            unsafe {
                IOS_IoctlvFormat(
                    ipc::IPC_HEAP,
                    0,
                    0,
                    c":bhiqd".as_ptr(),
                    pointers[0],
                    pointers[1],
                    pointers[2],
                    pointers[3],
                    pointers[4],
                    33u32,
                )
            }
        };
        ipc::FORMAT_PROBE_POSITIONAL_OUTPUT.store(false, Ordering::Release);
        ipc::FORMAT_PROBE_DISTINCT_OUTPUT.store(false, Ordering::Release);
        ipc::FORMAT_PROBE_COMPLETE_ASYNC_CALLBACK.store(false, Ordering::Release);
        let callback_ok = if asynchronous {
            slot.callback_count == 1
                && slot.callback_result == 0
                && slot.callback_userdata == userdata as usize
                && slot.callback_matches
        } else {
            slot.callback_count == 0
        };
        let lengths_ok = [1u32, 2, 4, 8, 33]
            .into_iter()
            .enumerate()
            .all(|(index, length)| snapshot.vectors[index].length == length);
        logger.record(
            if asynchronous { "IPC controlled async mixed scalar and buffer completion preserves widths and canaries" }
            else { "IPC controlled sync mixed scalar and buffer completion preserves widths and canaries" },
            result == ipc::FORMAT_PROBE_COMPLETE && snapshot.input_count == 0
                && snapshot.output_count == 5 && lengths_ok && callback_ok && mixed_outputs_match(&buffers),
        );
    }

    let mut sync_input_boundary_ok = true;
    let mut async_input_boundary_ok = true;
    for misalignment in [0usize, 1] {
        for length in [0usize, 1, 30, 31, 32, 33, 63, 64, 65] {
            let mut guarded = [0xa5u8; 160];
            let base = guarded.as_mut_ptr() as usize;
            let aligned = base + ((32 - (base & 31)) & 31);
            let start = aligned + misalignment;
            let input = start as *const u8;
            let before = start - base;
            let after = before + length;
            let needs_staging = length != 0 && (misalignment != 0 || length % 32 != 0);
            let expected_allocation_len = if needs_staging {
                (length + 31) & !31
            } else {
                0
            };
            for index in 0..length {
                guarded[before + index] = (index as u8).wrapping_mul(13).wrapping_add(7);
            }
            let sample_len = length.min(8);
            let input_hash = probe_hash(&guarded[before..after]);
            let mut expected_sample = [0u8; 8];
            for (index, byte) in expected_sample.iter_mut().take(sample_len).enumerate() {
                *byte = (index as u8).wrapping_mul(13).wrapping_add(7);
            }
            let mut snapshot = ipc::FormatProbeSnapshot::default();
            arm_format_snapshot!(snapshot);
            let result = unsafe {
                IOS_IoctlvFormat(ipc::IPC_HEAP, 0, 0, c"d".as_ptr(), input, length as u32)
            };
            sync_input_boundary_ok &= result == ipc::FORMAT_PROBE_COMPLETE
                && snapshot.input_count == 1
                && snapshot.output_count == 0
                && snapshot.vectors[0].length == length as u32
                && snapshot.vectors[0].sample_length as usize == sample_len
                && snapshot.vectors[0].sample[..sample_len] == expected_sample[..sample_len]
                && snapshot.vectors[0].content_hash == input_hash
                && snapshot.vectors[0].allocation_length == expected_allocation_len
                && allocator_shape_matches(&snapshot, 0)
                && snapshot.vectors[0].padding_is_zero
                && ((expected_allocation_len == 0
                    && snapshot.vectors[0].data_address == input as usize)
                    || (expected_allocation_len != 0
                        && snapshot.vectors[0].data_address != input as usize
                        && snapshot.vectors[0].data_address.is_multiple_of(32)))
                && guarded[..before].iter().all(|byte| *byte == 0xa5)
                && guarded[after..].iter().all(|byte| *byte == 0xa5);

            let mut async_snapshot = ipc::FormatProbeSnapshot::default();
            arm_format_snapshot!(async_snapshot);
            let async_result = unsafe {
                IOS_IoctlvFormatAsync(
                    ipc::IPC_HEAP,
                    0,
                    0,
                    None,
                    core::ptr::null_mut(),
                    c"d".as_ptr(),
                    input,
                    length as u32,
                )
            };
            async_input_boundary_ok &= async_result == ipc::FORMAT_PROBE_COMPLETE
                && async_snapshot.asynchronous == 1
                && async_snapshot.input_count == 1
                && async_snapshot.output_count == 0
                && async_snapshot.vectors[0].length == length as u32
                && async_snapshot.vectors[0].sample_length as usize == sample_len
                && async_snapshot.vectors[0].sample[..sample_len] == expected_sample[..sample_len]
                && async_snapshot.vectors[0].content_hash == input_hash
                && async_snapshot.vectors[0].allocation_length == expected_allocation_len
                && allocator_shape_matches(&async_snapshot, 0)
                && async_snapshot.vectors[0].padding_is_zero
                && ((expected_allocation_len == 0
                    && async_snapshot.vectors[0].data_address == input as usize)
                    || (expected_allocation_len != 0
                        && async_snapshot.vectors[0].data_address != input as usize
                        && async_snapshot.vectors[0].data_address.is_multiple_of(32)))
                && guarded[..before].iter().all(|byte| *byte == 0xa5)
                && guarded[after..].iter().all(|byte| *byte == 0xa5);
        }
    }
    logger.record(
        "IPC format public sync input staging reads selected DMA boundary lengths",
        sync_input_boundary_ok,
    );
    logger.record(
        "IPC format public async entry reads selected DMA boundary lengths",
        async_input_boundary_ok,
    );
    logger.record(
        "IPC format public sync d vectors reserve full cache lines and keep logical lengths",
        sync_boundary_ok && sync_input_boundary_ok,
    );
    logger.record(
        "IPC format public async d vectors reserve full cache lines and keep logical lengths",
        async_boundary_ok && async_input_boundary_ok,
    );

    let mut mixed_output = [0x6bu8; 5];
    let mut mixed_buffers = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(mixed_buffers);
    let mixed_buffers_result = unsafe {
        IOS_IoctlvFormat(
            ipc::IPC_HEAP,
            0,
            0,
            c"d:d".as_ptr(),
            direct_input.as_ptr(),
            direct_input.len() as u32,
            mixed_output.as_mut_ptr(),
            mixed_output.len() as u32,
        )
    };
    logger.record(
        "IPC format public sync d:d separates input and output vectors",
        mixed_buffers_result == ipc::FORMAT_PROBE_COMPLETE
            && mixed_buffers.input_count == 1
            && mixed_buffers.output_count == 1
            && mixed_buffers.vectors[0].length == 4
            && mixed_buffers.vectors[0].sample[..4] == direct_input
            && mixed_buffers.vectors[1].length == 5
            && mixed_buffers.vectors[1].sample[..5] == mixed_output,
    );

    let mut async_mixed_output = [0x7cu8; 5];
    let mut async_mixed_buffers = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(async_mixed_buffers);
    let async_mixed_buffers_result = unsafe {
        IOS_IoctlvFormatAsync(
            ipc::IPC_HEAP,
            0,
            0,
            None,
            core::ptr::null_mut(),
            c"d:d".as_ptr(),
            direct_input.as_ptr(),
            direct_input.len() as u32,
            async_mixed_output.as_mut_ptr(),
            async_mixed_output.len() as u32,
        )
    };
    logger.record(
        "IPC format public async d:d separates input and overflow output arguments",
        async_mixed_buffers_result == ipc::FORMAT_PROBE_COMPLETE
            && async_mixed_buffers.asynchronous == 1
            && async_mixed_buffers.input_count == 1
            && async_mixed_buffers.output_count == 1
            && async_mixed_buffers.vectors[0].length == 4
            && async_mixed_buffers.vectors[0].sample[..4] == direct_input
            && async_mixed_buffers.vectors[1].length == 5
            && async_mixed_buffers.vectors[1].sample[..5] == async_mixed_output,
    );

    let mut null_d_formats_ok = true;
    for length in [0u32, 4] {
        let mut snapshot = ipc::FormatProbeSnapshot::default();
        arm_format_snapshot!(snapshot);
        let result = unsafe {
            IOS_IoctlvFormat(
                ipc::IPC_HEAP,
                0,
                0,
                c"d".as_ptr(),
                core::ptr::null_mut::<u8>(),
                length,
            )
        };
        null_d_formats_ok &= result == ipc::FORMAT_PROBE_COMPLETE
            && snapshot.input_count == 1
            && snapshot.vectors[0].data_address == 0
            && snapshot.vectors[0].length == length
            && snapshot.vectors[0].allocation_length == 0;
    }
    logger.record(
        "IPC format public sync preserves null d pointers and lengths",
        null_d_formats_ok,
    );

    let mut string_lengths_ok = true;
    let mut near_limit_string = [b'x'; 256];
    near_limit_string[255] = 0;
    for (format, value, expected_len) in [
        (c"s".as_ptr(), c"".as_ptr().cast::<u8>(), 1u32),
        (c"s".as_ptr(), c"homebrew".as_ptr().cast::<u8>(), 9u32),
        (c"S".as_ptr(), near_limit_string.as_ptr(), 256u32),
    ] {
        let mut snapshot = ipc::FormatProbeSnapshot::default();
        arm_format_snapshot!(snapshot);
        let rc = unsafe {
            IOS_IoctlvFormat(
                ipc::IPC_HEAP,
                0,
                0,
                format,
                value.cast::<core::ffi::c_char>(),
            )
        };
        string_lengths_ok &= rc == ipc::FORMAT_PROBE_COMPLETE
            && snapshot.input_count == 1
            && snapshot.vectors[0].length == expected_len;
    }
    logger.record(
        "IPC format public sync accepts empty normal and maximum length strings",
        string_lengths_ok,
    );

    let mut null_format_snapshot = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(null_format_snapshot);
    let null_format_result = unsafe { IOS_IoctlvFormat(ipc::IPC_HEAP, 0, 0, core::ptr::null()) };
    logger.record(
        "IPC format public sync rejects a null format pointer",
        null_format_result == ipc::IPC_EINVAL
            && ipc::FORMAT_PROBE_SNAPSHOT.load(Ordering::Acquire) == 0,
    );

    let mut zero_vector_formats_ok = true;
    for format in [c"".as_ptr(), c":".as_ptr()] {
        let mut snapshot = ipc::FormatProbeSnapshot::default();
        arm_format_snapshot!(snapshot);
        let result = unsafe { IOS_IoctlvFormat(ipc::IPC_HEAP, 0, 0, format) };
        zero_vector_formats_ok &= result == ipc::FORMAT_PROBE_COMPLETE
            && snapshot.input_count == 0
            && snapshot.output_count == 0
            && snapshot.vector_count == 0;
    }
    logger.record(
        "IPC format public sync accepts empty and colon-only formats",
        zero_vector_formats_ok,
    );

    let mut maximum_format = [b'i'; 32];
    maximum_format[31] = 0;
    let mut maximum_snapshot = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(maximum_snapshot);
    let maximum_result = unsafe {
        IOS_IoctlvFormat(
            ipc::IPC_HEAP,
            0,
            0,
            maximum_format.as_ptr().cast(),
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
            0x1122_3344u32,
        )
    };
    logger.record(
        "IPC format public sync accepts the maximum valid format length",
        maximum_result == ipc::FORMAT_PROBE_COMPLETE
            && maximum_snapshot.input_count == 31
            && maximum_snapshot.vector_count == 31
            && maximum_snapshot
                .vectors
                .iter()
                .take(31)
                .all(|vector| vector.length == 4),
    );

    #[derive(Clone, Copy)]
    #[repr(align(32))]
    struct WorkspaceStressInput([u8; 64]);
    let mut workspace_stress_inputs = [WorkspaceStressInput([0x6du8; 64]); 31];
    let workspace_stress_pointers: [*mut c_void; 31] = core::array::from_fn(|index| unsafe {
        workspace_stress_inputs[index].0.as_mut_ptr().add(1).cast()
    });
    macro_rules! call_maximum_staged_d_format {
        ($($index:literal),+ $(,)?) => {
            unsafe {
                IOS_IoctlvFormat(
                    ipc::IPC_HEAP,
                    0,
                    0,
                    c"ddddddddddddddddddddddddddddddd".as_ptr(),
                    $(workspace_stress_pointers[$index], 33u32),+
                )
            }
        };
    }
    let mut maximum_staged_snapshot = ipc::FormatProbeSnapshot::default();
    ipc::reset_format_heap_ledger();
    ipc::reset_request_ledger();
    arm_format_snapshot!(maximum_staged_snapshot);
    let maximum_staged_result = call_maximum_staged_d_format!(
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30,
    );
    let maximum_staged_workspace_complete = maximum_staged_snapshot.workspace_event_count as usize
        == ipc::FORMAT_PROBE_MAX_WORKSPACE_EVENTS
        && lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire)
            == ipc::FORMAT_PROBE_MAX_WORKSPACE_EVENTS
        && maximum_staged_snapshot
            .vectors
            .iter()
            .take(31)
            .all(|vector| vector.length == 33 && vector.allocation_length == 64)
        && (0..31).all(|index| {
            let vector = maximum_staged_snapshot.vectors[index];
            vector.data_address != 0
                && workspace_round_trip(
                    &maximum_staged_snapshot,
                    vector.data_address,
                    vector.allocation_length,
                )
        });
    logger.record(
        "IPC format maximum 31-parameter staged d ownership balances all 64 workspace events",
        maximum_staged_result == ipc::FORMAT_PROBE_COMPLETE
            && maximum_staged_snapshot.input_count == 31
            && maximum_staged_snapshot.output_count == 0
            && maximum_staged_snapshot.vector_count == 31
            && maximum_staged_workspace_complete
            && formatter_heap_ledger_has_exact_allocations(1)
            && request_ledger_has_exact_pairs(0),
    );

    macro_rules! call_async_maximum_staged_d_format {
        ($userdata:expr; $($index:literal),+ $(,)?) => {
            unsafe {
                IOS_IoctlvFormatAsync(
                    ipc::IPC_HEAP,
                    0,
                    0,
                    Some(format_controlled_completed),
                    $userdata,
                    c"ddddddddddddddddddddddddddddddd".as_ptr(),
                    $(workspace_stress_pointers[$index], 33u32),+
                )
            }
        };
    }
    let async_stress_slot = FormatControlledCompletionSlot {
        output: core::sync::atomic::AtomicUsize::new(workspace_stress_pointers[0] as usize),
        length: core::sync::atomic::AtomicUsize::new(1),
        seed: core::sync::atomic::AtomicU32::new(0x6d),
        userdata: core::sync::atomic::AtomicUsize::new(0),
        result: AtomicI32::new(i32::MIN),
        completions: core::sync::atomic::AtomicU32::new(0),
        output_matches: AtomicBool::new(false),
    };
    let async_stress_userdata = (&async_stress_slot as *const FormatControlledCompletionSlot)
        .cast_mut()
        .cast::<c_void>();
    let mut maximum_async_snapshot = ipc::FormatProbeSnapshot::default();
    ipc::reset_format_heap_ledger();
    ipc::reset_request_ledger();
    ipc::FORMAT_PROBE_COMPLETE_ASYNC_CALLBACK.store(true, Ordering::Release);
    arm_format_snapshot!(maximum_async_snapshot);
    let maximum_async_staged_result = call_async_maximum_staged_d_format!(async_stress_userdata;
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30,
    );
    ipc::FORMAT_PROBE_COMPLETE_ASYNC_CALLBACK.store(false, Ordering::Release);
    let async_stress_callback_ok = async_stress_slot.completions.load(Ordering::Acquire) == 1
        && async_stress_slot.result.load(Ordering::Acquire) == ipc::IPC_OK
        && async_stress_slot.userdata.load(Ordering::Acquire) == async_stress_userdata as usize
        && async_stress_slot.output_matches.load(Ordering::Acquire);
    let async_stress_buffers_ok = workspace_stress_inputs
        .iter()
        .all(|buffer| buffer.0.iter().all(|byte| *byte == 0x6d));
    let async_stress_workspace_complete = maximum_async_snapshot.workspace_event_count as usize
        == ipc::FORMAT_PROBE_MAX_WORKSPACE_EVENTS
        && lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire)
            == ipc::FORMAT_PROBE_MAX_WORKSPACE_EVENTS
        && maximum_async_snapshot
            .vectors
            .iter()
            .take(31)
            .all(|vector| vector.length == 33 && vector.allocation_length == 64)
        && (0..31).all(|index| {
            let vector = maximum_async_snapshot.vectors[index];
            vector.data_address != 0
                && workspace_round_trip(
                    &maximum_async_snapshot,
                    vector.data_address,
                    vector.allocation_length,
                )
        });
    logger.note_hex32(
        "IPC async max staged d captured vector counts",
        (maximum_async_snapshot.input_count << 16) | maximum_async_snapshot.output_count,
    );
    logger.note_hex32(
        "IPC async max staged d workspace events",
        maximum_async_snapshot.workspace_event_count,
    );
    logger.note_hex32(
        "IPC async max staged d callback and buffer status",
        u32::from(async_stress_callback_ok) | (u32::from(async_stress_buffers_ok) << 1),
    );
    logger.note_i32(
        "IPC async max staged d controlled completion result",
        maximum_async_staged_result,
    );
    logger.note_hex32(
        "IPC async max staged d workspace and heap ledgers",
        u32::from(async_stress_workspace_complete)
            | (u32::from(formatter_heap_ledger_has_exact_allocations(1)) << 1)
            | (u32::from(request_ledger_has_exact_pairs(0)) << 2),
    );
    logger.record(
        "IPC format async maximum 31 staged d inputs remain intact through callback with 64 workspace events",
        maximum_async_staged_result == ipc::FORMAT_PROBE_COMPLETE
            && maximum_async_snapshot.asynchronous == 1
            && maximum_async_snapshot.input_count == 31
            && maximum_async_snapshot.output_count == 0
            && async_stress_callback_ok
            && async_stress_buffers_ok
            && async_stress_workspace_complete
            && formatter_heap_ledger_has_exact_allocations(1)
            && request_ledger_has_exact_pairs(0),
    );

    macro_rules! call_async_maximum_format {
        ($format:expr) => {
            unsafe {
                IOS_IoctlvFormatAsync(
                    ipc::IPC_HEAP,
                    0,
                    0,
                    None,
                    core::ptr::null_mut(),
                    $format,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                    0x1122_3344u32,
                )
            }
        };
    }
    let mut async_parser_boundaries_ok = true;
    let mut async_null_format_snapshot = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(async_null_format_snapshot);
    let async_null_format = unsafe {
        IOS_IoctlvFormatAsync(
            ipc::IPC_HEAP,
            0,
            0,
            None,
            core::ptr::null_mut(),
            core::ptr::null(),
        )
    };
    async_parser_boundaries_ok &= async_null_format == ipc::IPC_EINVAL
        && ipc::FORMAT_PROBE_SNAPSHOT.load(Ordering::Acquire) == 0;
    for format in [c"".as_ptr(), c":".as_ptr()] {
        let mut snapshot = ipc::FormatProbeSnapshot::default();
        arm_format_snapshot!(snapshot);
        let result = unsafe {
            IOS_IoctlvFormatAsync(ipc::IPC_HEAP, 0, 0, None, core::ptr::null_mut(), format)
        };
        async_parser_boundaries_ok &= result == ipc::FORMAT_PROBE_COMPLETE
            && snapshot.input_count == 0
            && snapshot.output_count == 0
            && snapshot.vector_count == 0;
    }
    let mut async_maximum_snapshot = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(async_maximum_snapshot);
    let async_maximum_result = call_async_maximum_format!(maximum_format.as_ptr().cast());
    async_parser_boundaries_ok &= async_maximum_result == ipc::FORMAT_PROBE_COMPLETE
        && async_maximum_snapshot.input_count == 31
        && async_maximum_snapshot.vector_count == 31
        && async_maximum_snapshot
            .vectors
            .iter()
            .take(31)
            .all(|vector| vector.length == 4);
    for length in [0u32, 4] {
        let mut snapshot = ipc::FormatProbeSnapshot::default();
        arm_format_snapshot!(snapshot);
        let result = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                0,
                0,
                None,
                core::ptr::null_mut(),
                c"d".as_ptr(),
                core::ptr::null_mut::<u8>(),
                length,
            )
        };
        async_parser_boundaries_ok &= result == ipc::FORMAT_PROBE_COMPLETE
            && snapshot.input_count == 1
            && snapshot.vectors[0].data_address == 0
            && snapshot.vectors[0].length == length
            && snapshot.vectors[0].allocation_length == 0;
    }
    logger.record(
        "IPC format public async parser matches sync null empty colon maximum and null-buffer boundaries",
        async_parser_boundaries_ok,
    );

    let mut invalid_format_ok = true;
    for (format, scalar) in [
        (c"x".as_ptr(), None),
        (c"i::i".as_ptr(), Some(1u32)),
        (c"iX".as_ptr(), Some(1u32)),
        (c":s".as_ptr(), None),
    ] {
        let mut snapshot = ipc::FormatProbeSnapshot::default();
        arm_format_snapshot!(snapshot);
        let rc = match scalar {
            Some(value) => unsafe { IOS_IoctlvFormat(ipc::IPC_HEAP, 0, 0, format, value) },
            None => unsafe { IOS_IoctlvFormat(ipc::IPC_HEAP, 0, 0, format) },
        };
        invalid_format_ok &=
            rc == ipc::IPC_EINVAL && ipc::FORMAT_PROBE_SNAPSHOT.load(Ordering::Acquire) == 0;
    }
    let mut recovered_snapshot = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(recovered_snapshot);
    let recovery_result =
        unsafe { IOS_IoctlvFormat(ipc::IPC_HEAP, 0, 0, c"i".as_ptr(), 0x1234u32) };
    let overlong_format = [b'i'; 32];
    let mut overlong_snapshot = ipc::FormatProbeSnapshot::default();
    ipc::FORMAT_PROBE_SNAPSHOT.store(
        (&mut overlong_snapshot as *mut ipc::FormatProbeSnapshot) as usize,
        Ordering::Release,
    );
    let overlong_result = unsafe {
        IOS_IoctlvFormat(
            ipc::IPC_HEAP,
            0,
            0,
            overlong_format.as_ptr().cast::<core::ffi::c_char>(),
        )
    };
    let mut long_string = [b'y'; 256];
    let mut long_string_snapshot = ipc::FormatProbeSnapshot::default();
    ipc::FORMAT_PROBE_SNAPSHOT.store(
        (&mut long_string_snapshot as *mut ipc::FormatProbeSnapshot) as usize,
        Ordering::Release,
    );
    let long_string_result = unsafe {
        IOS_IoctlvFormat(
            ipc::IPC_HEAP,
            0,
            0,
            c"s".as_ptr(),
            long_string.as_mut_ptr().cast::<core::ffi::c_char>(),
        )
    };
    logger.record(
        "IPC format public sync rejects unknown malformed overlong and unterminated input",
        invalid_format_ok
            && overlong_result == ipc::IPC_EINVAL
            && long_string_result == ipc::IPC_EINVAL
            && recovery_result == ipc::FORMAT_PROBE_COMPLETE
            && recovered_snapshot.input_count == 1
            && recovered_snapshot.vectors[0].sample[..4] == [0x00, 0x00, 0x12, 0x34]
            && ipc::FORMAT_PROBE_SNAPSHOT.load(Ordering::Acquire) == 0,
    );

    let mut null_output_snapshot = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(null_output_snapshot);
    let null_output_result = unsafe {
        IOS_IoctlvFormat(
            ipc::IPC_HEAP,
            0,
            0,
            c":i".as_ptr(),
            core::ptr::null_mut::<u32>(),
        )
    };
    logger.record(
        "IPC format public sync rejects a null scalar output pointer",
        null_output_result == ipc::IPC_EINVAL
            && ipc::FORMAT_PROBE_SNAPSHOT.load(Ordering::Acquire) == 0,
    );

    let mut invalid_heap_snapshot = ipc::FormatProbeSnapshot::default();
    arm_format_snapshot!(invalid_heap_snapshot);
    let invalid_heap_result = unsafe { IOS_IoctlvFormat(0x7fff, 0, 0, c"i".as_ptr(), 0x1234u32) };
    logger.record(
        "IPC format public sync rejects an unavailable heap",
        invalid_heap_result == ipc::IPC_EINVAL
            && ipc::FORMAT_PROBE_SNAPSHOT.load(Ordering::Acquire) == 0,
    );

    let opened = ipc::open_file(c"/dev/es", ipc::IPC_OPEN_NONE);
    if let Ok(fd) = opened {
        let mut expected = TitleBytes([0xff; 4]);
        let typed = fd.ioctlv(0x0e, 0, [ipc::IoctlvEntry::Out(&mut expected.0)]);
        let mut actual = u32::MAX;
        let call = FormatCall {
            heap: ipc::IPC_HEAP,
            fd: fd.raw(),
            ioctl: 0x0e,
            callback: None,
            user_data: core::ptr::null_mut(),
            format: c":i".as_ptr().cast(),
            registers: [(&mut actual as *mut u32) as u32, 0, 0, 0],
            register_count: 4,
            overflow: core::ptr::null(),
            asynchronous: 0,
        };
        let formatted =
            unsafe { ipc::__ogc_ipc_ioctlv_format_bridge((&call as *const FormatCall).cast()) };
        logger.note_i32("IPC typed ES title result", typed);
        logger.note_i32("IPC formatted ES title result", formatted);
        logger.note_hex32("IPC typed ES title count", u32::from_be_bytes(expected.0));
        logger.note_hex32("IPC formatted ES title count", actual);
        logger.record(
            "IPC format internal bridge copies ES title count to output vector",
            typed == 0
                && formatted == 0
                && actual == u32::from_be_bytes(expected.0)
                && actual > 0
                && actual <= 512,
        );
        let mut public_actual = u32::MAX;
        let public_sync = unsafe {
            IOS_IoctlvFormat(
                ipc::IPC_HEAP,
                fd.raw(),
                0x0e,
                c":i".as_ptr(),
                &mut public_actual as *mut u32,
            )
        };
        logger.note_i32("IPC public sync ES title result", public_sync);
        logger.record(
            "IPC format public ABI sync :i returns the ES title count",
            public_sync == 0 && public_actual == actual,
        );

        CALLBACK_RESULT.store(i32::MIN, Ordering::Release);
        CALLBACK_COUNT.store(0, Ordering::Release);
        CALLBACK_USERDATA.store(0, Ordering::Release);
        CALLBACK_OUTPUT_MATCH.store(false, Ordering::Release);
        let async_output = core::ptr::addr_of_mut!(ASYNC_OUTPUT);
        let async_path = core::ptr::addr_of_mut!(ASYNC_PATH);
        unsafe {
            async_output.write(u32::MAX);
            core::ptr::write_bytes(async_path.cast::<u8>(), 0xff, 30);
        }
        let userdata_sentinel = 0x1357_9bdfusize as *mut c_void;
        let submission = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                fd.raw(),
                0x0e,
                Some(format_completed),
                userdata_sentinel,
                c":i".as_ptr(),
                async_output,
            )
        };
        for _ in 0..1000 {
            if CALLBACK_RESULT.load(Ordering::Acquire) != i32::MIN {
                break;
            }
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
        }
        let callback_result = CALLBACK_RESULT.load(Ordering::Acquire);
        let completed = callback_result != i32::MIN;
        let async_value = if completed {
            unsafe { async_output.read() }
        } else {
            u32::MAX
        };
        logger.record(
            "IPC format public ABI async :i preserves output and callback",
            submission == 0
                && callback_result == 0
                && async_value == actual
                && CALLBACK_COUNT.load(Ordering::Acquire) == 1
                && CALLBACK_USERDATA.load(Ordering::Acquire) == userdata_sentinel as usize,
        );
        let title_id = 0x0000_0001_0000_0002u64.to_be_bytes();
        let mut typed_path = [0u8; 30];
        let typed_path_result = fd.ioctlv(
            0x1d,
            1,
            [
                ipc::IoctlvEntry::In(&title_id),
                ipc::IoctlvEntry::Out(&mut typed_path),
            ],
        );
        let mut formatted_path = [0u8; 30];
        let path_call = FormatCall {
            ioctl: 0x1d,
            format: c"q:d".as_ptr().cast(),
            registers: [1, 2, formatted_path.as_mut_ptr() as u32, 30],
            ..call
        };
        let path_result = unsafe {
            ipc::__ogc_ipc_ioctlv_format_bridge((&path_call as *const FormatCall).cast())
        };
        logger.note_i32("IPC typed ES title directory result", typed_path_result);
        logger.note_i32("IPC formatted ES title directory result", path_result);
        logger.record(
            "IPC format internal bridge transfers title input and directory output",
            typed_path_result == 0
                && path_result == 0
                && typed_path == *b"/title/00000001/00000002/data\0"
                && formatted_path == typed_path,
        );
        let mut public_path = [0u8; 30];
        let public_path_result = unsafe {
            IOS_IoctlvFormat(
                ipc::IPC_HEAP,
                fd.raw(),
                0x1d,
                c"q:d".as_ptr(),
                0x0000_0001_0000_0002u64,
                public_path.as_mut_ptr(),
                public_path.len() as u32,
            )
        };
        logger.record(
            "IPC format public ABI sync q:d formats title directory",
            public_path_result == 0 && public_path == typed_path,
        );

        let mut ios_sync_boundary_ok = true;
        for misalignment in [0usize, 1] {
            // ES reads this output buffer as a pathname and does not safely
            // reject undersized lengths in Dolphin. Keep only lengths that
            // can hold the complete 29-byte fixture path.
            for length in [31usize, 32, 33, 63, 64, 65] {
                let mut guarded = [0xffu8; 160];
                let base = guarded.as_mut_ptr() as usize;
                let aligned = base + ((32 - (base & 31)) & 31);
                let start = aligned + misalignment;
                let before = start - base;
                let output = start as *mut u8;
                let result = unsafe {
                    IOS_IoctlvFormat(
                        ipc::IPC_HEAP,
                        fd.raw(),
                        0x1d,
                        c"q:d".as_ptr(),
                        0x0000_0001_0000_0002u64,
                        output,
                        length as u32,
                    )
                };
                let actual = result == 0
                    && guarded[before..before + 29] == typed_path[..29]
                    && guarded[..before].iter().all(|byte| *byte == 0xff)
                    && guarded[before + 29..].iter().all(|byte| *byte == 0xff);
                ios_sync_boundary_ok &= actual;
            }
        }
        logger.record(
            "IPC format public sync ES output respects DMA boundary lengths and canaries",
            ios_sync_boundary_ok,
        );

        let mut ios_async_boundary_ok = true;
        let output_slot = &FORMAT_ASYNC_SLOT_BUFFER;
        for misalignment in [0usize, 1] {
            for length in [31usize, 32, 33, 63, 64, 65] {
                let mut guarded = [0xffu8; 160];
                let base = guarded.as_mut_ptr() as usize;
                let aligned = base + ((32 - (base & 31)) & 31);
                let start = aligned + misalignment;
                let before = start - base;
                let output = start as *mut u8;
                output_slot.reset(output, u32::MAX);
                let userdata = (output_slot as *const FormatAsyncProbeSlot)
                    .cast_mut()
                    .cast::<c_void>();
                let submission = unsafe {
                    IOS_IoctlvFormatAsync(
                        ipc::IPC_HEAP,
                        fd.raw(),
                        0x1d,
                        Some(format_concurrent_completed),
                        userdata,
                        c"q:d".as_ptr(),
                        0x0000_0001_0000_0002u64,
                        output,
                        length as u32,
                    )
                };
                let mut completed = false;
                for _ in 0..1000 {
                    if output_slot.completions.load(Ordering::Acquire) != 0 {
                        completed = true;
                        break;
                    }
                    lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
                }
                if completed {
                    lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 20).max(1));
                }
                ios_async_boundary_ok &= submission == 0
                    && completed
                    && output_slot.completions.load(Ordering::Acquire) == 1
                    && output_slot.result.load(Ordering::Acquire) == 0
                    && output_slot.userdata.load(Ordering::Acquire) == userdata as usize
                    && output_slot.output_matches.load(Ordering::Acquire)
                    && guarded[..before].iter().all(|byte| *byte == 0xff)
                    && guarded[before..before + 29] == typed_path[..29]
                    && guarded[before + 29..].iter().all(|byte| *byte == 0xff);
            }
        }
        logger.record(
            "IPC format public async ES output copyback preserves DMA boundary canaries",
            ios_async_boundary_ok,
        );

        // qi:d has five variadic words. The final length is beyond the four
        // synchronous GPR slots, so this valid ES request checks stack reads.
        let mut title_content_count = [0u8; 4];
        let count_result = fd.ioctlv(
            0x10,
            1,
            [
                ipc::IoctlvEntry::In(&title_id),
                ipc::IoctlvEntry::Out(&mut title_content_count),
            ],
        );
        let content_count = u32::from_be_bytes(title_content_count);
        logger.note_i32("IPC typed ES title content count result", count_result);
        logger.note_hex32("IPC typed ES title content count", content_count);

        let mut formatted_d_count = [0u8; 4];
        let formatted_d_count_result = unsafe {
            IOS_IoctlvFormat(
                ipc::IPC_HEAP,
                fd.raw(),
                0x10,
                c"d:d".as_ptr(),
                title_id.as_ptr(),
                title_id.len() as u32,
                formatted_d_count.as_mut_ptr(),
                formatted_d_count.len() as u32,
            )
        };
        logger.record(
            "IPC format public sync d input reaches ES with the complete title ID",
            count_result == 0
                && formatted_d_count_result == 0
                && formatted_d_count == title_content_count,
        );

        let mut large_staged_inputs_ok = count_result == 0;
        for length in [31usize, 32, 33, 63, 64, 65] {
            let mut storage = [0xacu8; 128];
            let base = storage.as_mut_ptr() as usize;
            let aligned = base + ((32 - (base & 31)) & 31);
            let input = (aligned + 1) as *mut u8;
            let payload = unsafe { core::slice::from_raw_parts_mut(input, length) };
            payload.fill(0x5d);
            payload[..title_id.len()].copy_from_slice(&title_id);
            let expected_tail_hash = probe_hash(&payload[32.min(length)..]);
            let expected_hash = probe_hash(payload);
            let mut output = [0u8; 4];
            let mut submitted = ipc::FormatProbeSubmission::default();
            ipc::FORMAT_PROBE_SUBMISSION.store(
                (&mut submitted as *mut ipc::FormatProbeSubmission) as usize,
                Ordering::Release,
            );
            let result = unsafe {
                IOS_IoctlvFormat(
                    ipc::IPC_HEAP,
                    fd.raw(),
                    0x10,
                    c"d:d".as_ptr(),
                    input,
                    length as u32,
                    output.as_mut_ptr(),
                    output.len() as u32,
                )
            };
            logger.note_i32_index(
                "IPC formatted ES large input result length=",
                length as i32,
                result,
            );
            large_staged_inputs_ok &= result == -1017
                && submitted.input_length == length as u32
                && submitted.input_hash == expected_hash
                && submitted.tail_hash == expected_tail_hash
                && submitted.input_address % 32 == 0
                && storage[..(input as usize - base)]
                    .iter()
                    .all(|byte| *byte == 0xac)
                && storage[(input as usize - base + length)..]
                    .iter()
                    .all(|byte| *byte == 0xac);
        }
        logger.record(
            "IPC format ES rejects oversized d inputs after full cache-line tail staging",
            large_staged_inputs_ok,
        );

        #[repr(align(32))]
        struct AlignedAesBytes<const N: usize>([u8; N]);

        const AES_CBC_KEY: [u8; 16] = [
            0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf,
            0x4f, 0x3c,
        ];
        const AES_CBC_IV: [u8; 16] = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f,
        ];
        const AES_CBC_PLAINTEXT: [u8; 64] = [
            0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73, 0x93,
            0x17, 0x2a, 0xae, 0x2d, 0x8a, 0x57, 0x1e, 0x03, 0xac, 0x9c, 0x9e, 0xb7, 0x6f, 0xac,
            0x45, 0xaf, 0x8e, 0x51, 0x30, 0xc8, 0x1c, 0x46, 0xa3, 0x5c, 0xe4, 0x11, 0xe5, 0xfb,
            0xc1, 0x19, 0x1a, 0x0a, 0x52, 0xef, 0xf6, 0x9f, 0x24, 0x45, 0xdf, 0x4f, 0x9b, 0x17,
            0xad, 0x2b, 0x41, 0x7b, 0xe6, 0x6c, 0x37, 0x10,
        ];
        const AES_CBC_CIPHERTEXT: [u8; 64] = [
            0x76, 0x49, 0xab, 0xac, 0x81, 0x19, 0xb2, 0x46, 0xce, 0xe9, 0x8e, 0x9b, 0x12, 0xe9,
            0x19, 0x7d, 0x50, 0x86, 0xcb, 0x9b, 0x50, 0x72, 0x19, 0xee, 0x95, 0xdb, 0x11, 0x3a,
            0x91, 0x76, 0x78, 0xb2, 0x73, 0xbe, 0xd6, 0xb8, 0xe3, 0xc1, 0x74, 0x3b, 0x71, 0x16,
            0xe6, 0x9e, 0x22, 0x22, 0x95, 0x16, 0x3f, 0xf1, 0xca, 0xa1, 0x68, 0x1f, 0xac, 0x09,
            0x12, 0x0e, 0xca, 0x30, 0x75, 0x86, 0xe1, 0xa7,
        ];

        let mut aes_live_input_ok = false;
        let mut async_aes_live_input_ok = false;
        if let Ok(aes_fd) = ipc::open_file(c"/dev/aes", ipc::IPC_OPEN_NONE) {
            let mut key = AlignedAesBytes([0u8; 32]);
            key.0[..16].copy_from_slice(&AES_CBC_KEY);
            let mut all_lengths_ok = true;
            let mut async_lengths_ok = true;
            let mut tail_changes_ciphertext = false;
            let mut async_tail_changes_ciphertext = false;
            let mut mixed_aes_inputs_ok = false;
            for length in [32usize, 64] {
                let mut source = [0xacu8; 128];
                let base = source.as_mut_ptr() as usize;
                let aligned = base + ((32 - (base & 31)) & 31);
                let input = (aligned + 16) as *mut u8;
                let payload = unsafe { core::slice::from_raw_parts_mut(input, length) };
                payload.copy_from_slice(&AES_CBC_PLAINTEXT[..length]);
                let mut alternate = AlignedAesBytes([0u8; 64]);
                alternate.0[..length].copy_from_slice(payload);
                if length > 32 {
                    for byte in &mut alternate.0[32..length] {
                        *byte ^= 0x5a;
                    }
                }

                let mut typed_output = AlignedAesBytes([0xa5; 96]);
                let mut typed_iv = AlignedAesBytes([0x3c; 32]);
                typed_iv.0[..16].copy_from_slice(&AES_CBC_IV);
                let typed_result = aes_fd.ioctlv(
                    2,
                    2,
                    [
                        ipc::IoctlvEntry::In(payload),
                        ipc::IoctlvEntry::In(&key.0[..16]),
                        ipc::IoctlvEntry::Out(&mut typed_output.0[..length]),
                        ipc::IoctlvEntry::Out(&mut typed_iv.0[..16]),
                    ],
                );
                let mut alternate_output = AlignedAesBytes([0xa5; 96]);
                let mut alternate_iv = AlignedAesBytes([0x3c; 32]);
                alternate_iv.0[..16].copy_from_slice(&AES_CBC_IV);
                let alternate_result = aes_fd.ioctlv(
                    2,
                    2,
                    [
                        ipc::IoctlvEntry::In(&alternate.0[..length]),
                        ipc::IoctlvEntry::In(&key.0[..16]),
                        ipc::IoctlvEntry::Out(&mut alternate_output.0[..length]),
                        ipc::IoctlvEntry::Out(&mut alternate_iv.0[..16]),
                    ],
                );
                if length == 64 {
                    let mut mixed_output = AlignedAesBytes([0xa5; 96]);
                    let mut mixed_iv = AlignedAesBytes([0x3c; 32]);
                    mixed_iv.0[..16].copy_from_slice(&AES_CBC_IV);
                    let mut mixed_capture = ipc::FormatProbeSnapshot::default();
                    arm_format_snapshot!(mixed_capture);
                    let layout = unsafe {
                        IOS_IoctlvFormat(
                            ipc::IPC_HEAP,
                            aes_fd.raw(),
                            2,
                            c"dd:dd".as_ptr(),
                            alternate.0.as_ptr(),
                            64u32,
                            key.0.as_ptr(),
                            16u32,
                            mixed_output.0.as_mut_ptr(),
                            64u32,
                            mixed_iv.0.as_mut_ptr(),
                            16u32,
                        )
                    };
                    let result = unsafe {
                        IOS_IoctlvFormat(
                            ipc::IPC_HEAP,
                            aes_fd.raw(),
                            2,
                            c"dd:dd".as_ptr(),
                            alternate.0.as_ptr(),
                            64u32,
                            key.0.as_ptr(),
                            16u32,
                            mixed_output.0.as_mut_ptr(),
                            64u32,
                            mixed_iv.0.as_mut_ptr(),
                            16u32,
                        )
                    };
                    mixed_aes_inputs_ok = layout == ipc::FORMAT_PROBE_COMPLETE
                        && mixed_capture.input_count == 2
                        && mixed_capture.vectors[0].data_address == alternate.0.as_ptr() as usize
                        && mixed_capture.vectors[0].allocation_length == 0
                        && mixed_capture.vectors[1].allocation_length == 32
                        && mixed_capture.vectors[1].data_address != key.0.as_ptr() as usize
                        && alternate_result == 0
                        && result == 0
                        && mixed_output.0[..64] == alternate_output.0[..64]
                        && mixed_iv.0[..16] == alternate_iv.0[..16]
                        && mixed_output.0[64..].iter().all(|byte| *byte == 0xa5)
                        && mixed_iv.0[16..].iter().all(|byte| *byte == 0x3c);
                }

                let mut formatted_output = AlignedAesBytes([0xa5; 96]);
                let mut formatted_iv = AlignedAesBytes([0x3c; 32]);
                formatted_iv.0[..16].copy_from_slice(&AES_CBC_IV);
                let mut submitted = ipc::FormatProbeSubmission::default();
                ipc::FORMAT_PROBE_SUBMISSION.store(
                    (&mut submitted as *mut ipc::FormatProbeSubmission) as usize,
                    Ordering::Release,
                );
                let formatted_result = unsafe {
                    IOS_IoctlvFormat(
                        ipc::IPC_HEAP,
                        aes_fd.raw(),
                        2,
                        c"dd:dd".as_ptr(),
                        input,
                        length as u32,
                        key.0.as_ptr(),
                        16u32,
                        formatted_output.0.as_mut_ptr(),
                        length as u32,
                        formatted_iv.0.as_mut_ptr(),
                        16u32,
                    )
                };
                let mut async_output = AlignedAesBytes([0xa5; 96]);
                let mut async_iv = AlignedAesBytes([0x3c; 32]);
                async_iv.0[..16].copy_from_slice(&AES_CBC_IV);
                let async_slot = FormatAesAsyncSlot::new();
                async_slot.prepare(
                    async_output.0.as_ptr(),
                    typed_output.0.as_ptr(),
                    async_iv.0.as_ptr(),
                    typed_iv.0.as_ptr(),
                    length,
                );
                let async_userdata = (&async_slot as *const FormatAesAsyncSlot)
                    .cast_mut()
                    .cast::<c_void>();
                let async_result = unsafe {
                    IOS_IoctlvFormatAsync(
                        ipc::IPC_HEAP,
                        aes_fd.raw(),
                        2,
                        Some(format_aes_completed),
                        async_userdata,
                        c"dd:dd".as_ptr(),
                        input,
                        length as u32,
                        key.0.as_ptr(),
                        16u32,
                        async_output.0.as_mut_ptr(),
                        length as u32,
                        async_iv.0.as_mut_ptr(),
                        16u32,
                    )
                };
                let mut async_completed = false;
                for _ in 0..1000 {
                    if async_slot.completions.load(Ordering::Acquire) != 0 {
                        async_completed = true;
                        break;
                    }
                    lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
                }
                async_lengths_ok &= async_result == 0
                    && async_completed
                    && async_slot.completions.load(Ordering::Acquire) == 1
                    && async_slot.result.load(Ordering::Acquire) == 0
                    && async_slot.output_matches.load(Ordering::Acquire)
                    && async_output.0[..length] == AES_CBC_CIPHERTEXT[..length]
                    && async_iv.0[..16] == AES_CBC_CIPHERTEXT[length - 16..length];
                if length > 32 {
                    let mut async_alternate_output = AlignedAesBytes([0xa5; 96]);
                    let mut async_alternate_iv = AlignedAesBytes([0x3c; 32]);
                    async_alternate_iv.0[..16].copy_from_slice(&AES_CBC_IV);
                    let async_alternate_slot = FormatAesAsyncSlot::new();
                    async_alternate_slot.prepare(
                        async_alternate_output.0.as_ptr(),
                        alternate_output.0.as_ptr(),
                        async_alternate_iv.0.as_ptr(),
                        alternate_iv.0.as_ptr(),
                        length,
                    );
                    let async_alternate_userdata = (&async_alternate_slot
                        as *const FormatAesAsyncSlot)
                        .cast_mut()
                        .cast::<c_void>();
                    let async_alternate_result = unsafe {
                        IOS_IoctlvFormatAsync(
                            ipc::IPC_HEAP,
                            aes_fd.raw(),
                            2,
                            Some(format_aes_completed),
                            async_alternate_userdata,
                            c"dd:dd".as_ptr(),
                            alternate.0.as_ptr(),
                            length as u32,
                            key.0.as_ptr(),
                            16u32,
                            async_alternate_output.0.as_mut_ptr(),
                            length as u32,
                            async_alternate_iv.0.as_mut_ptr(),
                            16u32,
                        )
                    };
                    let mut async_alternate_completed = false;
                    for _ in 0..1000 {
                        if async_alternate_slot.completions.load(Ordering::Acquire) != 0 {
                            async_alternate_completed = true;
                            break;
                        }
                        lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
                    }
                    async_tail_changes_ciphertext = async_alternate_result == 0
                        && async_alternate_completed
                        && async_alternate_slot.completions.load(Ordering::Acquire) == 1
                        && async_alternate_slot.result.load(Ordering::Acquire) == 0
                        && async_alternate_slot.output_matches.load(Ordering::Acquire)
                        && async_alternate_output.0[..length] != async_output.0[..length];
                }
                logger.note_i32_index(
                    "IPC typed AES input result length=",
                    length as i32,
                    typed_result,
                );
                logger.note_i32_index(
                    "IPC alternate typed AES input result length=",
                    length as i32,
                    alternate_result,
                );
                if ipc::FORMAT_PROBE_SUBMISSION.load(Ordering::Acquire)
                    == (&mut submitted as *mut ipc::FormatProbeSubmission) as usize
                {
                    ipc::FORMAT_PROBE_SUBMISSION.store(0, Ordering::Release);
                }
                let expected_hash = probe_hash(payload);
                let expected_tail_hash = probe_hash(&payload[32.min(length)..]);
                let outputs_match = formatted_output.0[..length] == typed_output.0[..length]
                    && formatted_iv.0[..16] == typed_iv.0[..16]
                    && typed_output.0[..length] == AES_CBC_CIPHERTEXT[..length]
                    && typed_iv.0[..16] == AES_CBC_CIPHERTEXT[length - 16..length]
                    && formatted_output.0[length..]
                        .iter()
                        .all(|byte| *byte == 0xa5)
                    && formatted_iv.0[16..].iter().all(|byte| *byte == 0x3c);
                let length_ok = typed_result == 0
                    && alternate_result == 0
                    && formatted_result == 0
                    && submitted.input_length == length as u32
                    && submitted.input_hash == expected_hash
                    && submitted.tail_hash == expected_tail_hash
                    && submitted.input_address % 32 == 0
                    && outputs_match
                    && source[..(input as usize - base)]
                        .iter()
                        .all(|byte| *byte == 0xac)
                    && source[(input as usize - base + length)..]
                        .iter()
                        .all(|byte| *byte == 0xac);
                all_lengths_ok &= length_ok;
                if length > 32 {
                    tail_changes_ciphertext =
                        typed_output.0[..length] != alternate_output.0[..length];
                }
                logger.note_i32_index(
                    "IPC formatted AES input result length=",
                    length as i32,
                    formatted_result,
                );
            }
            static mut LIVE_OUTPUT: AlignedAesBytes<128> = AlignedAesBytes([0xa5; 128]);
            static mut LIVE_IV: AlignedAesBytes<64> = AlignedAesBytes([0x3c; 64]);
            static LIVE_SLOT: FormatAesAsyncSlot = FormatAesAsyncSlot::new();
            let mut full_output_ok = true;
            let mut full_async_output_ok = true;
            for length in [32usize, 64] {
                for offset in [0usize, 1] {
                    let output_base = core::ptr::addr_of_mut!(LIVE_OUTPUT).cast::<u8>();
                    let iv_base = core::ptr::addr_of_mut!(LIVE_IV).cast::<u8>();
                    let output = unsafe { output_base.add(32 + offset) };
                    let iv = unsafe { iv_base.add(32 + offset) };
                    let expected_iv = unsafe { AES_CBC_CIPHERTEXT.as_ptr().add(length - 16) };
                    for asynchronous in [false, true] {
                        unsafe {
                            core::ptr::write_bytes(output_base, 0xa5, 128);
                            core::ptr::write_bytes(iv_base, 0x3c, 64);
                            core::ptr::copy_nonoverlapping(AES_CBC_IV.as_ptr(), iv, 16);
                        }
                        let result = if asynchronous {
                            LIVE_SLOT.prepare(
                                output,
                                AES_CBC_CIPHERTEXT.as_ptr(),
                                iv,
                                expected_iv,
                                length,
                            );
                            unsafe {
                                IOS_IoctlvFormatAsync(
                                    ipc::IPC_HEAP,
                                    aes_fd.raw(),
                                    2,
                                    Some(format_aes_completed),
                                    (&LIVE_SLOT as *const FormatAesAsyncSlot).cast_mut().cast(),
                                    c"dd:dd".as_ptr(),
                                    AES_CBC_PLAINTEXT.as_ptr(),
                                    length as u32,
                                    key.0.as_ptr(),
                                    16u32,
                                    output,
                                    length as u32,
                                    iv,
                                    16u32,
                                )
                            }
                        } else {
                            unsafe {
                                IOS_IoctlvFormat(
                                    ipc::IPC_HEAP,
                                    aes_fd.raw(),
                                    2,
                                    c"dd:dd".as_ptr(),
                                    AES_CBC_PLAINTEXT.as_ptr(),
                                    length as u32,
                                    key.0.as_ptr(),
                                    16u32,
                                    output,
                                    length as u32,
                                    iv,
                                    16u32,
                                )
                            }
                        };
                        if asynchronous && result == 0 {
                            for _ in 0..1000 {
                                if LIVE_SLOT.completions.load(Ordering::Acquire) != 0 {
                                    break;
                                }
                                lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
                            }
                            if LIVE_SLOT.completions.load(Ordering::Acquire) == 0 {
                                logger.record(
                                    "IPC async AES full output completion timed out",
                                    false,
                                );
                                return;
                            }
                            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 20).max(1));
                        }
                        let valid = result == 0
                            && unsafe { core::slice::from_raw_parts(output, length) }
                                == &AES_CBC_CIPHERTEXT[..length]
                            && unsafe { core::slice::from_raw_parts(iv, 16) }
                                == &AES_CBC_CIPHERTEXT[length - 16..length]
                            && unsafe { output.sub(1).read() } == 0xa5
                            && unsafe { output.add(length).read() } == 0xa5
                            && unsafe { iv.sub(1).read() } == 0x3c
                            && unsafe { iv.add(16).read() } == 0x3c;
                        if asynchronous {
                            full_async_output_ok &= valid
                                && LIVE_SLOT.completions.load(Ordering::Acquire) == 1
                                && LIVE_SLOT.userdata.load(Ordering::Acquire)
                                    == (&LIVE_SLOT as *const FormatAesAsyncSlot) as usize
                                && LIVE_SLOT.result.load(Ordering::Acquire) == 0
                                && LIVE_SLOT.output_matches.load(Ordering::Acquire);
                        } else {
                            full_output_ok &= valid;
                        }
                        logger.note_hex32_index(
                            "IPC AES live full output status length and offset",
                            (length * 10 + offset) as i32,
                            u32::from(valid) | (u32::from(asynchronous) << 1),
                        );
                    }
                }
            }
            logger.record(
                "IPC sync AES full 32 and 64 byte outputs preserve boundary canaries",
                full_output_ok,
            );
            logger.record(
                "IPC async AES callback sees full 32 and 64 byte outputs and IV",
                full_async_output_ok,
            );
            logger.record(
                "IPC AES direct plaintext and staged key match typed mutated-tail control",
                mixed_aes_inputs_ok,
            );
            aes_live_input_ok = all_lengths_ok && tail_changes_ciphertext && aes_fd.close().is_ok();
            async_aes_live_input_ok = async_lengths_ok && async_tail_changes_ciphertext;
        }
        logger.record(
            "IPC format AES matches NIST CBC known-answer ciphertext and consumes staged tail bytes",
            aes_live_input_ok,
        );
        logger.record(
            "IPC async AES matches NIST CBC known-answer ciphertext and consumes a mutated staged tail in the callback",
            async_aes_live_input_ok,
        );

        let mut async_d_count = [0u8; 4];
        let async_d_slot = &FORMAT_ASYNC_SLOT_SCALAR;
        async_d_slot.reset(async_d_count.as_mut_ptr().cast(), content_count);
        let async_d_userdata = (async_d_slot as *const FormatAsyncProbeSlot)
            .cast_mut()
            .cast::<c_void>();
        let async_d_submission = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                fd.raw(),
                0x10,
                Some(format_concurrent_completed),
                async_d_userdata,
                c"d:d".as_ptr(),
                title_id.as_ptr(),
                title_id.len() as u32,
                async_d_count.as_mut_ptr(),
                async_d_count.len() as u32,
            )
        };
        let mut async_d_completed = false;
        for _ in 0..1000 {
            if async_d_slot.completions.load(Ordering::Acquire) != 0 {
                async_d_completed = true;
                break;
            }
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
        }
        if async_d_completed {
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 20).max(1));
        }
        logger.record(
            "IPC format public async d input survives IOS completion",
            async_d_submission == 0
                && async_d_completed
                && async_d_slot.completions.load(Ordering::Acquire) == 1
                && async_d_slot.result.load(Ordering::Acquire) == 0
                && async_d_slot.userdata.load(Ordering::Acquire) == async_d_userdata as usize
                && async_d_slot.output_matches.load(Ordering::Acquire)
                && async_d_count == title_content_count,
        );

        let mut callbackless_count = [0xffu8; 4];
        lwp::WORKSPACE_PROBE_EVENT_COUNT.store(0, Ordering::Release);
        let callbackless_submission = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                fd.raw(),
                0x10,
                None,
                core::ptr::null_mut(),
                c"d:d".as_ptr(),
                title_id.as_ptr(),
                title_id.len() as u32,
                callbackless_count.as_mut_ptr(),
                callbackless_count.len() as u32,
            )
        };
        let mut callbackless_completed = false;
        for _ in 0..1000 {
            if callbackless_count == title_content_count {
                callbackless_completed = true;
                break;
            }
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
        }
        if callbackless_completed {
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 20).max(1));
        }
        let workspace_count = lwp::WORKSPACE_PROBE_EVENT_COUNT
            .load(Ordering::Acquire)
            .min(lwp::WORKSPACE_PROBE_CAPACITY);
        let mut workspace_events =
            [lwp::WorkspaceProbeEvent::default(); lwp::WORKSPACE_PROBE_CAPACITY];
        for (index, event) in workspace_events
            .iter_mut()
            .take(workspace_count)
            .enumerate()
        {
            let Some(slot) = lwp::WORKSPACE_PROBE_EVENTS.get(index) else {
                continue;
            };
            *event = lwp::WorkspaceProbeEvent {
                kind: slot.kind.load(Ordering::Acquire),
                pointer: slot.pointer.load(Ordering::Relaxed),
                size: slot.size.load(Ordering::Relaxed),
            };
        }
        let workspace_events_balanced =
            workspace_event_ledger_balanced(&workspace_events[..workspace_count]);
        logger.record(
            "IPC format public async d input completes without a user callback",
            callbackless_submission == 0
                && callbackless_completed
                && content_count > 0
                && callbackless_count == title_content_count
                && workspace_events_balanced,
        );

        let content_len = (content_count as usize).checked_mul(4);
        let mut typed_contents = [0u8; 4096];
        let mut public_contents = [0u8; 4096];
        let content_result = if let Some(len) = content_len.filter(|len| *len <= 4096) {
            let count_bytes = content_count.to_be_bytes();
            let typed_result = fd.ioctlv(
                0x11,
                2,
                [
                    ipc::IoctlvEntry::In(&title_id),
                    ipc::IoctlvEntry::In(&count_bytes),
                    ipc::IoctlvEntry::Out(&mut typed_contents[..len]),
                ],
            );
            let public_result = unsafe {
                IOS_IoctlvFormat(
                    ipc::IPC_HEAP,
                    fd.raw(),
                    0x11,
                    c"qi:d".as_ptr(),
                    0x0000_0001_0000_0002u64,
                    content_count,
                    public_contents.as_mut_ptr(),
                    len as u32,
                )
            };
            logger.note_i32("IPC typed ES title contents result", typed_result);
            logger.note_i32("IPC public sync ES title contents result", public_result);
            logger.note_hex32(
                "IPC typed ES title contents first value",
                u32::from_be_bytes(typed_contents[..4].try_into().unwrap()),
            );
            logger.note_hex32(
                "IPC public sync ES title contents first value",
                u32::from_be_bytes(public_contents[..4].try_into().unwrap()),
            );
            typed_result == 0
                && public_result == 0
                && public_contents[..len] == typed_contents[..len]
        } else {
            false
        };
        logger.record(
            "IPC format public ABI sync qi:d decodes the overflow length",
            count_result == 0 && content_result,
        );

        // Async only has two variadic GPR slots. This q:d request places its
        // buffer pointer and length in the compiler-generated overflow area.
        CALLBACK_RESULT.store(i32::MIN, Ordering::Release);
        CALLBACK_COUNT.store(0, Ordering::Release);
        CALLBACK_USERDATA.store(0, Ordering::Release);
        CALLBACK_OUTPUT_MATCH.store(false, Ordering::Release);
        CALLBACK_OUTPUT_FIRST.store(u32::MAX, Ordering::Release);
        let async_path = core::ptr::addr_of_mut!(ASYNC_PATH);
        unsafe { core::ptr::write_bytes(async_path.cast::<u8>(), 0xff, 30) };
        let path_userdata = 0x2468_ace0usize as *mut c_void;
        let async_path_submission = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                fd.raw(),
                0x1d,
                Some(format_completed),
                path_userdata,
                c"q:d".as_ptr(),
                0x0000_0001_0000_0002u64,
                async_path,
                30u32,
            )
        };
        logger.note_i32(
            "IPC public async ES title directory submission",
            async_path_submission,
        );
        let mut async_path_done = false;
        for _ in 0..1000 {
            if CALLBACK_RESULT.load(Ordering::Acquire) != i32::MIN {
                async_path_done = true;
                break;
            }
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
        }
        if async_path_done {
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 20).max(1));
        }
        logger.note_i32(
            "IPC public async ES title directory completion",
            CALLBACK_RESULT.load(Ordering::Acquire),
        );
        logger.note_hex32(
            "IPC public async ES title directory callback count",
            CALLBACK_COUNT.load(Ordering::Acquire),
        );
        logger.note_hex32(
            "IPC public async ES title directory callback userdata",
            CALLBACK_USERDATA.load(Ordering::Acquire) as u32,
        );
        logger.note_hex32(
            "IPC public async ES title directory callback output match",
            CALLBACK_OUTPUT_MATCH.load(Ordering::Acquire) as u32,
        );
        logger.note_hex32(
            "IPC public async ES title directory callback first word",
            CALLBACK_OUTPUT_FIRST.load(Ordering::Acquire),
        );
        logger.note_hex32(
            "IPC public async ES title directory final first word",
            u32::from_be_bytes(unsafe {
                core::slice::from_raw_parts(async_path.cast::<u8>(), 4)
                    .try_into()
                    .unwrap()
            }),
        );
        for (index, chunk) in unsafe { core::slice::from_raw_parts(async_path.cast::<u8>(), 30) }
            .chunks(4)
            .enumerate()
        {
            let mut word = [0u8; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            logger.note_hex32_index(
                "IPC public async ES title directory output word",
                index as i32,
                u32::from_be_bytes(word),
            );
        }
        logger.record(
            "IPC format public ABI async q:d spills and copies back before callback",
            async_path_submission == 0
                && async_path_done
                && CALLBACK_RESULT.load(Ordering::Acquire) == 0
                && CALLBACK_COUNT.load(Ordering::Acquire) == 1
                && CALLBACK_USERDATA.load(Ordering::Acquire) == path_userdata as usize
                && CALLBACK_OUTPUT_MATCH.load(Ordering::Acquire)
                && unsafe { core::slice::from_raw_parts(async_path.cast::<u8>(), 29) }
                    == &typed_path[..29]
                && unsafe { async_path.cast::<u8>().add(29).read() } == 0xff,
        );

        let scalar_slot = &FORMAT_ASYNC_SLOT_SCALAR;
        let buffer_slot = &FORMAT_ASYNC_SLOT_BUFFER;
        scalar_slot.reset(async_output.cast(), actual);
        buffer_slot.reset(async_path.cast(), u32::MAX);
        unsafe {
            async_output.write(u32::MAX);
            core::ptr::write_bytes(async_path.cast::<u8>(), 0xff, 30);
        }
        let concurrent_scalar_submission = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                fd.raw(),
                0x0e,
                Some(format_concurrent_completed),
                (scalar_slot as *const FormatAsyncProbeSlot)
                    .cast_mut()
                    .cast(),
                c":i".as_ptr(),
                async_output,
            )
        };
        let concurrent_buffer_submission = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                fd.raw(),
                0x1d,
                Some(format_concurrent_completed),
                (buffer_slot as *const FormatAsyncProbeSlot)
                    .cast_mut()
                    .cast(),
                c"q:d".as_ptr(),
                0x0000_0001_0000_0002u64,
                async_path,
                30u32,
            )
        };
        let both_pending_after_submission = scalar_slot.completions.load(Ordering::Acquire) == 0
            && buffer_slot.completions.load(Ordering::Acquire) == 0;
        let mut both_completed = false;
        for _ in 0..1000 {
            if scalar_slot.completions.load(Ordering::Acquire) != 0
                && buffer_slot.completions.load(Ordering::Acquire) != 0
            {
                both_completed = true;
                break;
            }
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
        }
        if both_completed {
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 20).max(1));
        }
        logger.record(
            "IPC format public async concurrent scalar and buffer requests keep callbacks separate",
            concurrent_scalar_submission == 0
                && concurrent_buffer_submission == 0
                && both_pending_after_submission
                && both_completed
                && scalar_slot.completions.load(Ordering::Acquire) == 1
                && scalar_slot.result.load(Ordering::Acquire) == 0
                && scalar_slot.userdata.load(Ordering::Acquire)
                    == (scalar_slot as *const FormatAsyncProbeSlot) as usize
                && scalar_slot.output_matches.load(Ordering::Acquire)
                && buffer_slot.completions.load(Ordering::Acquire) == 1
                && buffer_slot.result.load(Ordering::Acquire) == 0
                && buffer_slot.userdata.load(Ordering::Acquire)
                    == (buffer_slot as *const FormatAsyncProbeSlot) as usize
                && buffer_slot.output_matches.load(Ordering::Acquire),
        );

        let mut error_control_output = [0xa5u8; 4];
        let error_control = fd.ioctlv(
            0x7fff_ffff,
            0,
            [ipc::IoctlvEntry::Out(&mut error_control_output)],
        );
        let error_expected = u32::from_be_bytes(error_control_output);
        let mut error_sync_output = 0xa5a5_a5a5u32;
        ipc::reset_format_heap_ledger();
        ipc::reset_request_ledger();
        lwp::WORKSPACE_PROBE_EVENT_COUNT.store(0, Ordering::Release);
        let error_sync = unsafe {
            IOS_IoctlvFormat(
                ipc::IPC_HEAP,
                fd.raw(),
                0x7fff_ffff,
                c":i".as_ptr(),
                &mut error_sync_output,
            )
        };
        let sync_error_clean = error_control < 0
            && error_sync == error_control
            && error_sync_output == error_expected
            && formatter_heap_ledger_has_exact_allocations(2)
            && request_ledger_has_exact_pairs(1)
            && current_workspace_ledger_balanced(1);
        let mut error_recovery = u32::MAX;
        let sync_recovery = unsafe {
            IOS_IoctlvFormat(
                ipc::IPC_HEAP,
                fd.raw(),
                0x0e,
                c":i".as_ptr(),
                &mut error_recovery,
            )
        };
        logger.record(
            "IPC sync submitted ES error matches typed control and recovers",
            sync_error_clean && sync_recovery == 0 && error_recovery == actual,
        );

        for with_callback in [true, false] {
            scalar_slot.reset(async_output.cast(), error_expected);
            unsafe { async_output.write(0xa5a5_a5a5) };
            ipc::reset_format_heap_ledger();
            ipc::reset_request_ledger();
            lwp::WORKSPACE_PROBE_EVENT_COUNT.store(0, Ordering::Release);
            let error_userdata = (scalar_slot as *const FormatAsyncProbeSlot)
                .cast_mut()
                .cast();
            let submission = unsafe {
                IOS_IoctlvFormatAsync(
                    ipc::IPC_HEAP,
                    fd.raw(),
                    0x7fff_ffff,
                    if with_callback {
                        Some(format_concurrent_completed)
                    } else {
                        None
                    },
                    error_userdata,
                    c":i".as_ptr(),
                    async_output,
                )
            };
            let mut error_completed = false;
            for _ in 0..1000 {
                if request_ledger_has_exact_pairs(1) {
                    error_completed = true;
                    break;
                }
                lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
            }
            if submission == 0 && !error_completed {
                logger.record(
                    "IPC async submitted ES error completes and releases request",
                    false,
                );
                return;
            }
            let callback_valid = if with_callback {
                scalar_slot.completions.load(Ordering::Acquire) == 1
                    && scalar_slot.result.load(Ordering::Acquire) == error_control
                    && scalar_slot.userdata.load(Ordering::Acquire) == error_userdata as usize
                    && scalar_slot.output_matches.load(Ordering::Acquire)
            } else {
                scalar_slot.completions.load(Ordering::Acquire) == 0
            };
            let clean = submission == 0
                && error_completed
                && callback_valid
                && unsafe { async_output.read() } == error_expected
                && formatter_heap_ledger_has_exact_allocations(2)
                && request_ledger_has_exact_pairs(1)
                && current_workspace_ledger_balanced(1);
            error_recovery = u32::MAX;
            let recovery = unsafe {
                IOS_IoctlvFormat(
                    ipc::IPC_HEAP,
                    fd.raw(),
                    0x0e,
                    c":i".as_ptr(),
                    &mut error_recovery,
                )
            };
            logger.record(
                if with_callback {
                    "IPC async submitted ES error callback matches typed control and recovers"
                } else {
                    "IPC callback-less submitted ES error releases state and recovers"
                },
                clean && recovery == 0 && error_recovery == actual,
            );
        }

        FORMAT_REENTRY_FIRST_COMPLETIONS.store(0, Ordering::Release);
        FORMAT_REENTRY_SECOND_COMPLETIONS.store(0, Ordering::Release);
        FORMAT_REENTRY_FIRST_RESULT.store(i32::MIN, Ordering::Release);
        FORMAT_REENTRY_SECOND_RESULT.store(i32::MIN, Ordering::Release);
        FORMAT_REENTRY_SECOND_SUBMISSION.store(i32::MIN, Ordering::Release);
        FORMAT_REENTRY_USERDATA_OK.store(false, Ordering::Release);
        FORMAT_REENTRY_FIRST_OUTPUT_OK.store(false, Ordering::Release);
        FORMAT_REENTRY_SECOND_OUTPUT_OK.store(false, Ordering::Release);
        FORMAT_REENTRY_FD.store(fd.raw(), Ordering::Release);
        let first_reentry_heap = ipc::HeapId::create(256);
        let second_reentry_heap = ipc::HeapId::create(256);
        FORMAT_REENTRY_HEAP.store(
            second_reentry_heap.map_or(-1, ipc::HeapId::raw),
            Ordering::Release,
        );
        FORMAT_REENTRY_EXPECTED.store(actual, Ordering::Release);
        let first_reentry_output = core::ptr::addr_of_mut!(FORMAT_REENTRY_FIRST_OUTPUT);
        let second_reentry_output = core::ptr::addr_of_mut!(FORMAT_REENTRY_SECOND_OUTPUT);
        unsafe {
            first_reentry_output.write(u32::MAX);
            second_reentry_output.write(u32::MAX);
        }
        ipc::reset_format_heap_ledger();
        ipc::reset_request_ledger();
        lwp::WORKSPACE_PROBE_EVENT_COUNT.store(0, Ordering::Release);
        let first_reentry_userdata = core::ptr::addr_of!(FORMAT_REENTRY_FIRST_USERDATA)
            .cast_mut()
            .cast();
        let reentry_first_submission = match (first_reentry_heap, second_reentry_heap) {
            (Ok(heap), Ok(_)) => unsafe {
                IOS_IoctlvFormatAsync(
                    heap.raw(),
                    fd.raw(),
                    0x0e,
                    Some(format_reentry_first_completed),
                    first_reentry_userdata,
                    c":i".as_ptr(),
                    first_reentry_output,
                )
            },
            (Err(error), _) | (_, Err(error)) => error,
        };
        let mut reentry_completed = false;
        for _ in 0..1000 {
            if FORMAT_REENTRY_FIRST_COMPLETIONS.load(Ordering::Acquire) != 0
                && FORMAT_REENTRY_SECOND_COMPLETIONS.load(Ordering::Acquire) != 0
            {
                reentry_completed = true;
                break;
            }
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
        }
        if reentry_completed {
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 20).max(1));
        }
        let reentry_request_ledger_balanced = request_ledger_has_exact_pairs(2);
        let reentry_formatter_ledger_balanced = formatter_heap_ledger_has_exact_allocations(4);
        let reentry_workspace_ledger_balanced = current_workspace_ledger_balanced(2);
        logger.record(
            "IPC format async callback re-entry submits a separate second request exactly once",
            reentry_first_submission == 0
                && reentry_completed
                && FORMAT_REENTRY_FIRST_COMPLETIONS.load(Ordering::Acquire) == 1
                && FORMAT_REENTRY_SECOND_SUBMISSION.load(Ordering::Acquire) == 0
                && FORMAT_REENTRY_SECOND_COMPLETIONS.load(Ordering::Acquire) == 1
                && FORMAT_REENTRY_FIRST_RESULT.load(Ordering::Acquire) == 0
                && FORMAT_REENTRY_SECOND_RESULT.load(Ordering::Acquire) == 0
                && FORMAT_REENTRY_USERDATA_OK.load(Ordering::Acquire)
                && first_reentry_userdata
                    != core::ptr::addr_of!(FORMAT_REENTRY_SECOND_USERDATA)
                        .cast_mut()
                        .cast()
                && FORMAT_REENTRY_FIRST_OUTPUT_OK.load(Ordering::Acquire)
                && FORMAT_REENTRY_SECOND_OUTPUT_OK.load(Ordering::Acquire)
                && first_reentry_output != second_reentry_output
                && reentry_request_ledger_balanced
                && reentry_formatter_ledger_balanced
                && reentry_workspace_ledger_balanced,
        );

        if !reentry_completed && reentry_first_submission == 0 {
            logger.record(
                "IPC format re-entry failure fixture can safely start",
                false,
            );
            return;
        }
        FORMAT_REENTRY_FIRST_COMPLETIONS.store(0, Ordering::Release);
        FORMAT_REENTRY_SECOND_COMPLETIONS.store(0, Ordering::Release);
        FORMAT_REENTRY_FIRST_RESULT.store(i32::MIN, Ordering::Release);
        FORMAT_REENTRY_SECOND_SUBMISSION.store(i32::MIN, Ordering::Release);
        FORMAT_REENTRY_USERDATA_OK.store(false, Ordering::Release);
        FORMAT_REENTRY_FIRST_OUTPUT_OK.store(false, Ordering::Release);
        FORMAT_REENTRY_REJECT_SECOND.store(true, Ordering::Release);
        unsafe {
            first_reentry_output.write(u32::MAX);
            second_reentry_output.write(u32::MAX);
        }
        ipc::reset_format_heap_ledger();
        ipc::reset_request_ledger();
        lwp::WORKSPACE_PROBE_EVENT_COUNT.store(0, Ordering::Release);
        let rejected_first = match first_reentry_heap {
            Ok(heap) => unsafe {
                IOS_IoctlvFormatAsync(
                    heap.raw(),
                    fd.raw(),
                    0x0e,
                    Some(format_reentry_first_completed),
                    first_reentry_userdata,
                    c":i".as_ptr(),
                    first_reentry_output,
                )
            },
            Err(error) => error,
        };
        for _ in 0..1000 {
            if FORMAT_REENTRY_SECOND_SUBMISSION.load(Ordering::Acquire) != i32::MIN {
                break;
            }
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
        }
        let rejected_second = FORMAT_REENTRY_SECOND_SUBMISSION.load(Ordering::Acquire);
        if rejected_first == 0 && rejected_second == i32::MIN {
            logger.record(
                "IPC format re-entry submission failure completes without a second callback",
                false,
            );
            return;
        }
        lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 20).max(1));
        logger.record(
            "IPC format re-entry submission failure completes without a second callback",
            rejected_first == 0
                && rejected_second == ipc::IPC_EQUEUEFULL
                && FORMAT_REENTRY_FIRST_COMPLETIONS.load(Ordering::Acquire) == 1
                && FORMAT_REENTRY_SECOND_COMPLETIONS.load(Ordering::Acquire) == 0
                && FORMAT_REENTRY_FIRST_RESULT.load(Ordering::Acquire) == 0
                && FORMAT_REENTRY_USERDATA_OK.load(Ordering::Acquire)
                && FORMAT_REENTRY_FIRST_OUTPUT_OK.load(Ordering::Acquire)
                && unsafe { first_reentry_output.read() } == actual
                && unsafe { second_reentry_output.read() } == u32::MAX
                && request_ledger_has_exact_pairs(2)
                && formatter_heap_ledger_has_exact_allocations(4)
                && current_workspace_ledger_balanced(2),
        );

        for index in 0..3 {
            FORMAT_CHAIN_COUNTS[index].store(0, Ordering::Release);
            FORMAT_CHAIN_RESULTS[index].store(i32::MIN, Ordering::Release);
            FORMAT_CHAIN_SUBMISSIONS[index].store(i32::MIN, Ordering::Release);
            FORMAT_CHAIN_CHECKS[index].store(false, Ordering::Release);
        }
        unsafe {
            core::ptr::addr_of_mut!(FORMAT_CHAIN_OUTPUTS)
                .write([[0xa5a5_a5a5, u32::MAX, 0x5a5a_5a5a]; 3])
        };
        ipc::reset_format_heap_ledger();
        ipc::reset_request_ledger();
        lwp::WORKSPACE_PROBE_EVENT_COUNT.store(0, Ordering::Release);
        let first_chain_output = unsafe {
            core::ptr::addr_of_mut!(FORMAT_CHAIN_OUTPUTS)
                .cast::<u32>()
                .add(1)
        };
        let chain_start = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                fd.raw(),
                0x0e,
                Some(format_chain_completed),
                FORMAT_CHAIN_USERDATA.as_ptr().cast_mut().cast(),
                c":i".as_ptr(),
                first_chain_output,
            )
        };
        FORMAT_CHAIN_SUBMISSIONS[0].store(chain_start, Ordering::Release);
        for _ in 0..1000 {
            if FORMAT_CHAIN_COUNTS[2].load(Ordering::Acquire) != 0
                || FORMAT_CHAIN_SUBMISSIONS[1..].iter().any(|value| {
                    value.load(Ordering::Acquire) < 0 && value.load(Ordering::Acquire) != i32::MIN
                })
            {
                break;
            }
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
        }
        if chain_start == 0
            && FORMAT_CHAIN_COUNTS[2].load(Ordering::Acquire) == 0
            && FORMAT_CHAIN_SUBMISSIONS[1..].iter().all(|value| {
                value.load(Ordering::Acquire) >= 0 || value.load(Ordering::Acquire) == i32::MIN
            })
        {
            logger.record(
                "IPC async three callback-linked requests retain separate outputs and ownership",
                false,
            );
            return;
        }
        lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 20).max(1));
        let mut chain_heap = [ipc::AllocationEvent::default(); ipc::FORMAT_PROBE_LEDGER_CAPACITY];
        let mut chain_requests =
            [ipc::AllocationEvent::default(); ipc::FORMAT_PROBE_LEDGER_CAPACITY];
        let heap_count = ipc::read_format_heap_ledger(&mut chain_heap);
        let request_count = ipc::read_request_ledger(&mut chain_requests);
        let chain_clean = heap_count <= chain_heap.len()
            && request_count <= chain_requests.len()
            && allocation_lifetimes_balance(&chain_heap[..heap_count.min(chain_heap.len())], 6)
            && allocation_lifetimes_balance(
                &chain_requests[..request_count.min(chain_requests.len())],
                3,
            )
            && current_workspace_ledger_balanced(3);
        logger.record(
            "IPC async three callback-linked requests retain separate outputs and ownership",
            (0..3).all(|index| {
                FORMAT_CHAIN_COUNTS[index].load(Ordering::Acquire) == 1
                    && FORMAT_CHAIN_RESULTS[index].load(Ordering::Acquire) == 0
                    && FORMAT_CHAIN_SUBMISSIONS[index].load(Ordering::Acquire) == 0
                    && FORMAT_CHAIN_CHECKS[index].load(Ordering::Acquire)
            }) && chain_clean,
        );

        static FORMAT_LWP_START: AtomicBool = AtomicBool::new(false);
        static FORMAT_LWP_READY: core::sync::atomic::AtomicU32 =
            core::sync::atomic::AtomicU32::new(0);
        static FORMAT_LWP_SUBMISSIONS: core::sync::atomic::AtomicU32 =
            core::sync::atomic::AtomicU32::new(0);
        static FORMAT_LWP_FD: AtomicI32 = AtomicI32::new(-1);
        static FORMAT_LWP_EXPECTED_SCALAR: core::sync::atomic::AtomicU32 =
            core::sync::atomic::AtomicU32::new(0);
        static FORMAT_LWP_RESULTS: [AtomicI32; 2] = [const { AtomicI32::new(i32::MIN) }; 2];

        unsafe extern "C" fn formatter_lwp_worker(arg: *mut c_void) -> *mut c_void {
            let index = arg as usize;
            FORMAT_LWP_READY.fetch_add(1, Ordering::AcqRel);
            while !FORMAT_LWP_START.load(Ordering::Acquire) {
                ogc_lwp::yield_now();
            }
            let (slot, rc) = if index == 0 {
                let output = core::ptr::addr_of_mut!(ASYNC_OUTPUT);
                FORMAT_ASYNC_SLOT_SCALAR.reset(
                    output.cast(),
                    FORMAT_LWP_EXPECTED_SCALAR.load(Ordering::Acquire),
                );
                unsafe { output.write(u32::MAX) };
                let userdata = (&FORMAT_ASYNC_SLOT_SCALAR as *const FormatAsyncProbeSlot)
                    .cast_mut()
                    .cast();
                let rc = unsafe {
                    IOS_IoctlvFormatAsync(
                        ipc::IPC_HEAP,
                        FORMAT_LWP_FD.load(Ordering::Acquire),
                        0x0e,
                        Some(format_concurrent_completed),
                        userdata,
                        c":i".as_ptr(),
                        output,
                    )
                };
                (0, rc)
            } else {
                let output = core::ptr::addr_of_mut!(ASYNC_PATH).cast::<u8>();
                FORMAT_ASYNC_SLOT_BUFFER.reset(output, u32::MAX);
                unsafe { core::ptr::write_bytes(output, 0xff, 30) };
                let userdata = (&FORMAT_ASYNC_SLOT_BUFFER as *const FormatAsyncProbeSlot)
                    .cast_mut()
                    .cast();
                let rc = unsafe {
                    IOS_IoctlvFormatAsync(
                        ipc::IPC_HEAP,
                        FORMAT_LWP_FD.load(Ordering::Acquire),
                        0x1d,
                        Some(format_concurrent_completed),
                        userdata,
                        c"q:d".as_ptr(),
                        0x0000_0001_0000_0002u64,
                        output,
                        30u32,
                    )
                };
                (1, rc)
            };
            FORMAT_LWP_RESULTS[slot].store(rc, Ordering::Release);
            FORMAT_LWP_SUBMISSIONS.fetch_add(1, Ordering::AcqRel);
            core::ptr::null_mut()
        }

        FORMAT_LWP_START.store(false, Ordering::Release);
        FORMAT_LWP_READY.store(0, Ordering::Release);
        FORMAT_LWP_SUBMISSIONS.store(0, Ordering::Release);
        FORMAT_LWP_RESULTS[0].store(i32::MIN, Ordering::Release);
        FORMAT_LWP_RESULTS[1].store(i32::MIN, Ordering::Release);
        FORMAT_LWP_FD.store(fd.raw(), Ordering::Release);
        FORMAT_LWP_EXPECTED_SCALAR.store(actual, Ordering::Release);
        scalar_slot.reset(core::ptr::addr_of_mut!(ASYNC_OUTPUT).cast(), actual);
        buffer_slot.reset(core::ptr::addr_of_mut!(ASYNC_PATH).cast::<u8>(), u32::MAX);
        let mut raw_threads = [ogc_lwp::sys::LWP_THREAD_NULL; 2];
        let mut thread_handles = [None; 2];
        for index in 0..2 {
            thread_handles[index] = unsafe {
                ogc_lwp::ThreadHandle::create(
                    &mut raw_threads[index],
                    Some(formatter_lwp_worker),
                    index as *mut c_void,
                    core::ptr::null_mut(),
                    8192,
                    64,
                )
            }
            .ok();
        }
        let both_threads_created = thread_handles.iter().all(Option::is_some);
        let mut both_workers_ready = false;
        if both_threads_created {
            for _ in 0..1000 {
                if FORMAT_LWP_READY.load(Ordering::Acquire) == 2 {
                    both_workers_ready = true;
                    break;
                }
                ogc_lwp::yield_now();
            }
            if both_workers_ready {
                ipc::reset_format_heap_ledger();
                ipc::reset_request_ledger();
                ipc::arm_two_thread_parse_barrier();
            }
            FORMAT_LWP_START.store(true, Ordering::Release);
        } else {
            FORMAT_LWP_START.store(true, Ordering::Release);
        }
        let mut both_lwp_submitted = false;
        if both_threads_created {
            for _ in 0..2000 {
                if FORMAT_LWP_SUBMISSIONS.load(Ordering::Acquire) == 2 {
                    both_lwp_submitted = true;
                    break;
                }
                ogc_lwp::yield_now();
            }
        }
        let mut both_lwp_completed = false;
        if both_lwp_submitted {
            for _ in 0..1000 {
                if scalar_slot.completions.load(Ordering::Acquire) != 0
                    && buffer_slot.completions.load(Ordering::Acquire) != 0
                {
                    both_lwp_completed = true;
                    break;
                }
                lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
            }
            if both_lwp_completed {
                lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 20).max(1));
            }
        }
        for handle in thread_handles.into_iter().flatten() {
            let _ = handle.join();
        }
        let barrier_arrivals = ipc::parse_barrier_arrivals();
        let request_ledger_balanced = request_ledger_has_exact_pairs(2);
        let formatter_heap_balanced = formatter_heap_ledger_clean();
        logger.note_u32(
            "IPC formatter concurrent workers ready",
            FORMAT_LWP_READY.load(Ordering::Acquire),
        );
        logger.note_u32(
            "IPC formatter concurrent parser arrivals",
            barrier_arrivals as u32,
        );
        logger.note_u32(
            "IPC formatter concurrent submissions",
            FORMAT_LWP_SUBMISSIONS.load(Ordering::Acquire),
        );
        logger.note_i32_index(
            "IPC formatter concurrent request result=",
            0,
            FORMAT_LWP_RESULTS[0].load(Ordering::Acquire),
        );
        logger.note_i32_index(
            "IPC formatter concurrent request result=",
            1,
            FORMAT_LWP_RESULTS[1].load(Ordering::Acquire),
        );
        logger.note_u32(
            "IPC formatter concurrent callback count",
            scalar_slot.completions.load(Ordering::Acquire)
                + buffer_slot.completions.load(Ordering::Acquire),
        );
        logger.note_u32(
            "IPC formatter concurrent scalar output matched",
            u32::from(scalar_slot.output_matches.load(Ordering::Acquire)),
        );
        logger.note_u32(
            "IPC formatter concurrent buffer output matched",
            u32::from(buffer_slot.output_matches.load(Ordering::Acquire)),
        );
        logger.note_u32(
            "IPC formatter concurrent request ledger balanced",
            u32::from(request_ledger_balanced),
        );
        logger.note_u32(
            "IPC formatter concurrent heap ledger balanced",
            u32::from(formatter_heap_balanced),
        );
        logger.record(
            "IPC format formatter construction enters concurrently on two LWPs with separate IOS state",
            both_threads_created
                && both_workers_ready
                && FORMAT_LWP_READY.load(Ordering::Acquire) == 2
                && barrier_arrivals == 2
                && both_lwp_submitted
                && FORMAT_LWP_RESULTS[0].load(Ordering::Acquire) == 0
                && FORMAT_LWP_RESULTS[1].load(Ordering::Acquire) == 0
                && both_lwp_completed
                && scalar_slot.completions.load(Ordering::Acquire) == 1
                && scalar_slot.result.load(Ordering::Acquire) == 0
                && scalar_slot.output_matches.load(Ordering::Acquire)
                && buffer_slot.completions.load(Ordering::Acquire) == 1
                && buffer_slot.result.load(Ordering::Acquire) == 0
                && buffer_slot.output_matches.load(Ordering::Acquire)
                && request_ledger_balanced
                && formatter_heap_balanced,
        );

        let live_before_invalid_fd = ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire);
        scalar_slot.reset(async_output.cast(), actual);
        unsafe { async_output.write(u32::MAX) };
        let invalid_fd_userdata = (scalar_slot as *const FormatAsyncProbeSlot)
            .cast_mut()
            .cast::<c_void>();
        let invalid_fd_submission = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                -1,
                0x0e,
                Some(format_concurrent_completed),
                invalid_fd_userdata,
                c":i".as_ptr(),
                async_output,
            )
        };
        let mut invalid_fd_completed = false;
        for _ in 0..1000 {
            if scalar_slot.completions.load(Ordering::Acquire) != 0 {
                invalid_fd_completed = true;
                break;
            }
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
        }
        if invalid_fd_completed {
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 20).max(1));
        }
        logger.record(
            "IPC format public async invalid descriptor completes once with error and releases state",
            invalid_fd_submission == 0
                && invalid_fd_completed
                && scalar_slot.completions.load(Ordering::Acquire) == 1
                && scalar_slot.result.load(Ordering::Acquire) < 0
                && scalar_slot.userdata.load(Ordering::Acquire)
                    == invalid_fd_userdata as usize
                && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire)
                    == live_before_invalid_fd,
        );

        let live_before_faults = ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire);
        ipc::reset_format_heap_ledger();
        let mut successful_parse = ipc::FormatProbeSnapshot::default();
        arm_format_snapshot!(successful_parse);
        let successful_parse_result = unsafe {
            IOS_IoctlvFormat(
                ipc::IPC_HEAP,
                fd.raw(),
                0,
                c"ii".as_ptr(),
                0x1122_3344u32,
                0x5566_7788u32,
            )
        };
        let successful_parse_owned_three_records = {
            let mut events = [ipc::AllocationEvent::default(); ipc::FORMAT_PROBE_LEDGER_CAPACITY];
            let count = ipc::read_format_heap_ledger(&mut events);
            successful_parse_result == ipc::FORMAT_PROBE_COMPLETE
                && count == 6
                && ipc::allocation_ledger_balanced(&events[..count])
                && events[..count]
                    .iter()
                    .filter(|event| event.kind == 1)
                    .filter(|event| event.role == ipc::FORMAT_PROBE_ROLE_ARGV as u8)
                    .count()
                    == 1
                && events[..count]
                    .iter()
                    .filter(|event| event.kind == 1)
                    .filter(|event| event.role == ipc::FORMAT_PROBE_ROLE_SCALAR as u8)
                    .count()
                    == 2
        };
        logger.record(
            "IPC format successful parse balances independent argv and scalar heap events",
            successful_parse_owned_three_records,
        );
        let mut sync_faults_clean = true;
        for (role, occurrence, format, expected_heap_allocs, label) in [
            (
                ipc::FORMAT_PROBE_ROLE_STATE,
                1usize,
                c"i",
                0,
                "IPC format State allocation failure leaves formatter heap ledger empty",
            ),
            (
                ipc::FORMAT_PROBE_ROLE_ARGV,
                1,
                c"i",
                0,
                "IPC format Argv allocation failure leaves formatter heap ledger empty",
            ),
            (
                ipc::FORMAT_PROBE_ROLE_SCALAR,
                2,
                c"ii",
                2,
                "IPC format second Scalar allocation failure balances prior heap records",
            ),
        ] {
            ipc::reset_format_heap_ledger();
            ipc::FORMAT_PROBE_ALLOCATION_ROLE_ATTEMPTS.store(0, Ordering::Release);
            ipc::FORMAT_PROBE_FAIL_ALLOCATION_OCCURRENCE.store(occurrence, Ordering::Release);
            ipc::FORMAT_PROBE_FAIL_ALLOCATION_ROLE.store(role, Ordering::Release);
            let result = match format.to_bytes() {
                b"i" => unsafe {
                    IOS_IoctlvFormat(ipc::IPC_HEAP, fd.raw(), 0, format.as_ptr(), 0x1122_3344u32)
                },
                _ => unsafe {
                    IOS_IoctlvFormat(
                        ipc::IPC_HEAP,
                        fd.raw(),
                        0,
                        format.as_ptr(),
                        0x1122_3344u32,
                        0x5566_7788u32,
                    )
                },
            };
            ipc::FORMAT_PROBE_FAIL_ALLOCATION_ROLE.store(0, Ordering::Release);
            let path_clean = result == ipc::IPC_ENOMEM
                && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire) == live_before_faults
                && formatter_heap_ledger_has_exact_allocations(expected_heap_allocs);
            sync_faults_clean &= path_clean;
            logger.record(label, path_clean);
        }
        let mut staging_input = [0x73u8; 65];
        ipc::reset_format_heap_ledger();
        ipc::FORMAT_PROBE_ALLOCATION_ROLE_ATTEMPTS.store(0, Ordering::Release);
        ipc::FORMAT_PROBE_FAIL_ALLOCATION_OCCURRENCE.store(1, Ordering::Release);
        ipc::FORMAT_PROBE_FAIL_ALLOCATION_ROLE
            .store(ipc::FORMAT_PROBE_ROLE_STAGING_BUFFER, Ordering::Release);
        let staging_failure = unsafe {
            IOS_IoctlvFormat(
                ipc::IPC_HEAP,
                fd.raw(),
                0,
                c"d".as_ptr(),
                staging_input.as_mut_ptr().add(1),
                33u32,
            )
        };
        ipc::FORMAT_PROBE_FAIL_ALLOCATION_ROLE.store(0, Ordering::Release);
        sync_faults_clean &= staging_failure == ipc::IPC_ENOMEM
            && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire) == live_before_faults
            && formatter_heap_ledger_has_exact_allocations(1);
        logger.record(
            "IPC format StagingBuffer failure balances formatter argv ownership",
            staging_failure == ipc::IPC_ENOMEM && formatter_heap_ledger_has_exact_allocations(1),
        );

        // These two small IOS heaps exercise the production allocator. The
        // 40-byte heap has only 32 usable bytes after alignment, so it cannot
        // satisfy the real argv block request. With 160 bytes, `ii` can own
        // argv and its first scalar, but not the second scalar allocation.
        let argv_exhaustion_heap = ipc::HeapId::create(40);
        ipc::reset_format_heap_ledger();
        let argv_exhaustion_result = match argv_exhaustion_heap {
            Ok(heap) => unsafe {
                IOS_IoctlvFormat(heap.raw(), fd.raw(), 0, c"i".as_ptr(), 0x1122_3344u32)
            },
            Err(error) => error,
        };
        let argv_exhaustion_clean = argv_exhaustion_heap.is_ok()
            && argv_exhaustion_result == ipc::IPC_ENOMEM
            && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire) == live_before_faults
            && formatter_heap_ledger_has_exact_allocations(0);
        logger.record(
            "IPC formatter real heap exhaustion rejects Argv allocation without leaks",
            argv_exhaustion_clean,
        );

        let scalar_exhaustion_heap = ipc::HeapId::create(160);
        ipc::reset_format_heap_ledger();
        let scalar_exhaustion_result = match scalar_exhaustion_heap {
            Ok(heap) => unsafe {
                IOS_IoctlvFormat(
                    heap.raw(),
                    fd.raw(),
                    0,
                    c"ii".as_ptr(),
                    0x1122_3344u32,
                    0x5566_7788u32,
                )
            },
            Err(error) => error,
        };
        let scalar_exhaustion_clean = scalar_exhaustion_heap.is_ok()
            && scalar_exhaustion_result == ipc::IPC_ENOMEM
            && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire) == live_before_faults
            && formatter_heap_ledger_has_exact_allocations(2);
        logger.record(
            "IPC formatter real heap exhaustion frees Argv and the first Scalar exactly once",
            scalar_exhaustion_clean,
        );

        let recovery_after_exhaustion = || {
            let mut output = u32::MAX;
            let result = unsafe {
                IOS_IoctlvFormat(ipc::IPC_HEAP, fd.raw(), 0x0e, c":i".as_ptr(), &mut output)
            };
            result == 0 && output == actual
        };
        for (heap, two_scalars, expected_allocations) in [
            (argv_exhaustion_heap, false, 0usize),
            (scalar_exhaustion_heap, true, 2usize),
        ] {
            scalar_slot.reset(async_output.cast(), actual);
            unsafe { async_output.write(u32::MAX) };
            ipc::reset_format_heap_ledger();
            ipc::reset_request_ledger();
            lwp::WORKSPACE_PROBE_EVENT_COUNT.store(0, Ordering::Release);
            let userdata = (scalar_slot as *const FormatAsyncProbeSlot)
                .cast_mut()
                .cast();
            let result = match heap {
                Ok(heap) if two_scalars => unsafe {
                    IOS_IoctlvFormatAsync(
                        heap.raw(),
                        fd.raw(),
                        0,
                        Some(format_concurrent_completed),
                        userdata,
                        c"ii".as_ptr(),
                        0x1122_3344u32,
                        0x5566_7788u32,
                    )
                },
                Ok(heap) => unsafe {
                    IOS_IoctlvFormatAsync(
                        heap.raw(),
                        fd.raw(),
                        0,
                        Some(format_concurrent_completed),
                        userdata,
                        c"i".as_ptr(),
                        0x1122_3344u32,
                    )
                },
                Err(error) => error,
            };
            if result == 0 {
                logger.record("IPC async real heap exhaustion rejects allocation", false);
                return;
            }
            let clean = result == ipc::IPC_ENOMEM
                && scalar_slot.completions.load(Ordering::Acquire) == 0
                && unsafe { async_output.read() } == u32::MAX
                && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire) == live_before_faults
                && formatter_heap_ledger_has_exact_allocations(expected_allocations)
                && request_ledger_has_exact_pairs(0)
                && current_workspace_ledger_balanced(1);
            logger.record(
                if two_scalars {
                    "IPC formatter async real heap exhaustion releases the first Scalar and Argv"
                } else {
                    "IPC formatter async real heap exhaustion rejects Argv"
                },
                clean,
            );
            let recovered = recovery_after_exhaustion();
            logger.record(
                if two_scalars {
                    "IPC async Scalar heap exhaustion immediately recovers with a formatted ES request"
                } else {
                    "IPC async Argv heap exhaustion immediately recovers with a formatted ES request"
                },
                clean && recovered,
            );
        }

        let mut heap_recovery = ipc::FormatProbeSnapshot::default();
        ipc::reset_format_heap_ledger();
        let heap_recovery_result = match scalar_exhaustion_heap {
            Ok(heap) => {
                ipc::FORMAT_PROBE_SNAPSHOT.store(
                    (&mut heap_recovery as *mut ipc::FormatProbeSnapshot) as usize,
                    Ordering::Release,
                );
                unsafe { IOS_IoctlvFormat(heap.raw(), fd.raw(), 0, c"i".as_ptr(), 0xaabb_ccddu32) }
            }
            Err(error) => error,
        };
        logger.record(
            "IPC formatter real heap exhaustion recovers on the same heap",
            scalar_exhaustion_clean
                && heap_recovery_result == ipc::FORMAT_PROBE_COMPLETE
                && heap_recovery.input_count == 1
                && heap_recovery.vectors[0].sample[..4] == [0xaa, 0xbb, 0xcc, 0xdd]
                && formatter_heap_ledger_has_exact_allocations(2)
                && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire) == live_before_faults,
        );

        // Fill the actual fixed LWP workspace arena with bounded, tracked
        // reservations. Halve the request after each failed size so the
        // remaining space is smaller than the formatter's FormatState. This
        // uses the production allocator path; no formatter fault hook is set.
        lwp::WORKSPACE_PROBE_EVENT_COUNT.store(0, Ordering::Release);
        let mut workspace_reservations = [(core::ptr::null_mut(), 0usize); 32];
        let mut workspace_reservation_count = 0usize;
        let mut reservation_size = 256 * 1024usize;
        while reservation_size >= 32
            && workspace_reservation_count < workspace_reservations.len()
            && lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire)
                < lwp::WORKSPACE_PROBE_CAPACITY - workspace_reservations.len()
        {
            let allocation = unsafe { lwp::allocate_workspace(reservation_size) };
            if allocation.is_null() {
                reservation_size /= 2;
            } else {
                workspace_reservations[workspace_reservation_count] =
                    (allocation, reservation_size);
                workspace_reservation_count += 1;
            }
        }
        let workspace_reservation_oom = reservation_size < 32;
        let format_state_failure_index = lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire);
        ipc::reset_format_heap_ledger();
        let workspace_state_exhaustion_result =
            unsafe { IOS_IoctlvFormat(ipc::IPC_HEAP, fd.raw(), 0, c"i".as_ptr(), 0x3141_5926u32) };
        scalar_slot.reset(async_output.cast(), actual);
        unsafe { async_output.write(u32::MAX) };
        ipc::reset_request_ledger();
        let async_state_failure_index = lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire);
        let async_state_exhaustion_result = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                fd.raw(),
                0,
                Some(format_concurrent_completed),
                (scalar_slot as *const FormatAsyncProbeSlot)
                    .cast_mut()
                    .cast(),
                c":i".as_ptr(),
                async_output,
            )
        };
        if async_state_exhaustion_result == 0 {
            logger.record(
                "IPC async FormatState real workspace exhaustion balances all reservations",
                false,
            );
            return;
        }
        for (allocation, size) in workspace_reservations
            .iter()
            .take(workspace_reservation_count)
            .copied()
        {
            unsafe { lwp::release_workspace(allocation, size) };
        }
        let workspace_event_count = lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire);
        let mut workspace_oom_events =
            [lwp::WorkspaceProbeEvent::default(); lwp::WORKSPACE_PROBE_CAPACITY];
        if workspace_event_count <= workspace_oom_events.len() {
            for (index, event) in workspace_oom_events
                .iter_mut()
                .take(workspace_event_count)
                .enumerate()
            {
                let slot = &lwp::WORKSPACE_PROBE_EVENTS[index];
                *event = lwp::WorkspaceProbeEvent {
                    kind: slot.kind.load(Ordering::Acquire),
                    pointer: slot.pointer.load(Ordering::Relaxed),
                    size: slot.size.load(Ordering::Relaxed),
                };
            }
        }
        let workspace_state_oom_clean = workspace_reservation_oom
            && workspace_reservation_count != 0
            && workspace_state_exhaustion_result == ipc::IPC_ENOMEM
            && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire) == live_before_faults
            && formatter_heap_ledger_has_exact_allocations(0)
            && workspace_event_count <= lwp::WORKSPACE_PROBE_CAPACITY
            && workspace_oom_ledger_complete(
                &workspace_oom_events[..workspace_event_count.min(workspace_oom_events.len())],
                format_state_failure_index,
            );
        logger.record(
            "IPC formatter FormatState real workspace exhaustion balances all reservations",
            workspace_state_oom_clean,
        );
        logger.record(
            "IPC async FormatState real workspace exhaustion balances all reservations",
            workspace_state_oom_clean
                && async_state_exhaustion_result == ipc::IPC_ENOMEM
                && async_state_failure_index < workspace_event_count
                && workspace_oom_events
                    .get(async_state_failure_index)
                    .is_some_and(|event| {
                        event.kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
                            && event.pointer == 0
                            && event.size != 0
                    })
                && scalar_slot.completions.load(Ordering::Acquire) == 0
                && unsafe { async_output.read() } == u32::MAX
                && request_ledger_has_exact_pairs(0),
        );
        let state_recovered = recovery_after_exhaustion();
        logger.record(
            "IPC async FormatState workspace exhaustion immediately recovers with a formatted ES request",
            async_state_exhaustion_result == ipc::IPC_ENOMEM && state_recovered,
        );

        // Keep one isolated workspace block large enough for FormatState but
        // too small for FormatState plus the 64-byte staged d buffer. This
        // reaches the production staging allocator after the state allocation
        // has succeeded, without using the formatter's role-fault hook.
        lwp::WORKSPACE_PROBE_EVENT_COUNT.store(0, Ordering::Release);
        let mut staging_reservations = [(core::ptr::null_mut(), 0usize); 32];
        let mut staging_reservation_count = 0usize;
        let state_size = maximum_staged_snapshot.workspace_events[0].size;
        let target_block_size = state_size.saturating_add(64);
        let mut target_block_index = None;
        let filler_size =
            (512 * 1024usize).saturating_sub(target_block_size.saturating_add(256)) & !31usize;
        let filler = unsafe { lwp::allocate_workspace(filler_size) };
        if !filler.is_null() {
            staging_reservations[staging_reservation_count] = (filler, filler_size);
            staging_reservation_count += 1;
        }
        let target_block = unsafe { lwp::allocate_workspace(target_block_size) };
        if !target_block.is_null() {
            target_block_index = Some(staging_reservation_count);
            staging_reservations[staging_reservation_count] = (target_block, target_block_size);
            staging_reservation_count += 1;
        }
        if target_block_index.is_some() && staging_reservation_count < staging_reservations.len() {
            while staging_reservation_count < staging_reservations.len()
                && lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire)
                    + staging_reservation_count
                    + 9
                    <= lwp::WORKSPACE_PROBE_CAPACITY
            {
                let allocation = unsafe { lwp::allocate_workspace(32) };
                if allocation.is_null() {
                    break;
                }
                staging_reservations[staging_reservation_count] = (allocation, 32);
                staging_reservation_count += 1;
            }
        }
        let mut staging_state_failure_index =
            lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire);
        let staging_workspace_result = if let Some(target_index) = target_block_index {
            let (target, size) = staging_reservations[target_index];
            unsafe { lwp::release_workspace(target, size) };
            staging_reservations[target_index] = (core::ptr::null_mut(), 0);
            staging_state_failure_index = lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire);
            ipc::reset_format_heap_ledger();
            let mut source = [0x45u8; 65];
            unsafe {
                IOS_IoctlvFormat(
                    ipc::IPC_HEAP,
                    fd.raw(),
                    0,
                    c"d".as_ptr(),
                    source.as_mut_ptr().add(1),
                    33u32,
                )
            }
        } else {
            ipc::IPC_EINVAL
        };
        static mut ASYNC_STAGING_OOM_OUTPUT: [u8; 65] = [0xa5; 65];
        let staging_output = core::ptr::addr_of_mut!(ASYNC_STAGING_OOM_OUTPUT).cast::<u8>();
        unsafe { core::ptr::write_bytes(staging_output, 0xa5, 65) };
        scalar_slot.reset(async_output.cast(), actual);
        ipc::reset_request_ledger();
        let async_staging_state_index = lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire);
        let async_staging_result = if target_block_index.is_some() {
            unsafe {
                IOS_IoctlvFormatAsync(
                    ipc::IPC_HEAP,
                    fd.raw(),
                    0,
                    Some(format_concurrent_completed),
                    (scalar_slot as *const FormatAsyncProbeSlot)
                        .cast_mut()
                        .cast(),
                    c":d".as_ptr(),
                    staging_output.add(1),
                    33u32,
                )
            }
        } else {
            ipc::IPC_EINVAL
        };
        if async_staging_result == 0 {
            logger.record(
                "IPC async staged-buffer real workspace exhaustion releases state and argv",
                false,
            );
            return;
        }
        for (allocation, size) in staging_reservations
            .iter()
            .take(staging_reservation_count)
            .copied()
        {
            if !allocation.is_null() {
                unsafe { lwp::release_workspace(allocation, size) };
            }
        }
        let staging_workspace_event_count =
            lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire);
        let mut staging_oom_events =
            [lwp::WorkspaceProbeEvent::default(); lwp::WORKSPACE_PROBE_CAPACITY];
        if staging_workspace_event_count <= staging_oom_events.len() {
            for (index, event) in staging_oom_events
                .iter_mut()
                .take(staging_workspace_event_count)
                .enumerate()
            {
                let slot = &lwp::WORKSPACE_PROBE_EVENTS[index];
                *event = lwp::WorkspaceProbeEvent {
                    kind: slot.kind.load(Ordering::Acquire),
                    pointer: slot.pointer.load(Ordering::Relaxed),
                    size: slot.size.load(Ordering::Relaxed),
                };
            }
        }
        let staging_workspace_state_allocated = staging_state_failure_index
            < staging_oom_events.len()
            && staging_oom_events[staging_state_failure_index].kind
                == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
            && staging_oom_events[staging_state_failure_index].pointer != 0
            && staging_oom_events[staging_state_failure_index].size == state_size;
        let staging_failure_index = staging_oom_events
            .iter()
            .take(staging_workspace_event_count.min(staging_oom_events.len()))
            .enumerate()
            .skip(staging_state_failure_index + 1)
            .find(|(_, event)| {
                event.kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
                    && event.pointer == 0
                    && event.size == 64
            })
            .map(|(index, _)| index);
        let staging_workspace_oom_observed = staging_failure_index.is_some();
        let staging_workspace_oom_clean = target_block_index.is_some()
            && staging_workspace_result == ipc::IPC_ENOMEM
            && staging_workspace_state_allocated
            && staging_workspace_oom_observed
            && formatter_heap_ledger_has_exact_allocations(2)
            && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire) == live_before_faults
            && staging_workspace_event_count <= lwp::WORKSPACE_PROBE_CAPACITY
            && workspace_oom_ledger_complete(
                &staging_oom_events[..staging_workspace_event_count.min(staging_oom_events.len())],
                staging_failure_index.unwrap_or(usize::MAX),
            );
        logger.record(
            "IPC formatter staged-buffer real workspace exhaustion releases state and argv",
            staging_workspace_oom_clean,
        );
        logger.record(
            "IPC async staged-buffer real workspace exhaustion releases state and argv",
            staging_workspace_oom_clean
                && async_staging_result == ipc::IPC_ENOMEM
                && staging_oom_events
                    .get(async_staging_state_index)
                    .is_some_and(|event| {
                        event.kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
                            && event.pointer != 0
                            && event.size == state_size
                    })
                && staging_oom_events
                    .get(async_staging_state_index + 1)
                    .is_some_and(|event| {
                        event.kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
                            && event.pointer == 0
                            && event.size == 64
                    })
                && scalar_slot.completions.load(Ordering::Acquire) == 0
                && unsafe { core::slice::from_raw_parts(staging_output, 65) }
                    .iter()
                    .all(|b| *b == 0xa5)
                && request_ledger_has_exact_pairs(0),
        );
        let staging_recovered = recovery_after_exhaustion();
        logger.record(
            "IPC async staged-buffer workspace exhaustion immediately recovers with a formatted ES request",
            async_staging_result == ipc::IPC_ENOMEM && staging_recovered,
        );

        static mut LATE_OOM_SOURCE: AlignedAesBytes<65> = AlignedAesBytes([0x45; 65]);
        static mut LATE_OOM_OUTPUT: AlignedAesBytes<65> = AlignedAesBytes([0xa5; 65]);
        static mut LATE_OOM_LARGE_OUTPUT: AlignedAesBytes<4097> = AlignedAesBytes([0xa5; 4097]);
        for asynchronous in [false, true] {
            lwp::WORKSPACE_PROBE_EVENT_COUNT.store(0, Ordering::Release);
            let mut held = [(core::ptr::null_mut(), 0usize); 32];
            let mut held_count = 0usize;
            let target_size = state_size + 512;
            let filler_size = (512 * 1024usize).saturating_sub(target_size + 256) & !31usize;
            let filler = unsafe { lwp::allocate_workspace(filler_size) };
            if !filler.is_null() {
                held[held_count] = (filler, filler_size);
                held_count += 1;
            }
            let target = unsafe { lwp::allocate_workspace(target_size) };
            if !target.is_null() {
                held[held_count] = (target, target_size);
                held_count += 1;
            }
            while !target.is_null()
                && held_count < held.len()
                && lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire) + held_count + 12
                    <= lwp::WORKSPACE_PROBE_CAPACITY
            {
                let allocation = unsafe { lwp::allocate_workspace(32) };
                if allocation.is_null() {
                    break;
                }
                held[held_count] = (allocation, 32);
                held_count += 1;
            }
            if !target.is_null() {
                unsafe { lwp::release_workspace(target, target_size) };
                if let Some(entry) = held.iter_mut().find(|entry| entry.0 == target) {
                    *entry = (core::ptr::null_mut(), 0);
                }
            }
            let start = lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire);
            let input = core::ptr::addr_of_mut!(LATE_OOM_SOURCE).cast::<u8>();
            let first = core::ptr::addr_of_mut!(LATE_OOM_OUTPUT).cast::<u8>();
            let last = core::ptr::addr_of_mut!(LATE_OOM_LARGE_OUTPUT).cast::<u8>();
            unsafe {
                core::ptr::write_bytes(first, 0xa5, 65);
                core::ptr::write_bytes(last, 0xa5, 4097);
            }
            scalar_slot.reset(async_output.cast(), actual);
            ipc::reset_format_heap_ledger();
            ipc::reset_request_ledger();
            let result = if target.is_null() {
                ipc::IPC_EINVAL
            } else if asynchronous {
                unsafe {
                    IOS_IoctlvFormatAsync(
                        ipc::IPC_HEAP,
                        fd.raw(),
                        0,
                        Some(format_concurrent_completed),
                        (scalar_slot as *const FormatAsyncProbeSlot)
                            .cast_mut()
                            .cast(),
                        c"d:dd".as_ptr(),
                        input.add(1),
                        33u32,
                        first.add(1),
                        33u32,
                        last.add(1),
                        4096u32,
                    )
                }
            } else {
                unsafe {
                    IOS_IoctlvFormat(
                        ipc::IPC_HEAP,
                        fd.raw(),
                        0,
                        c"d:dd".as_ptr(),
                        input.add(1),
                        33u32,
                        first.add(1),
                        33u32,
                        last.add(1),
                        4096u32,
                    )
                }
            };
            if asynchronous && result == 0 {
                logger.record("IPC async final staged-buffer real workspace exhaustion cleans prior ownership", false);
                return;
            }
            for (pointer, size) in held.iter().take(held_count).copied() {
                if !pointer.is_null() {
                    unsafe { lwp::release_workspace(pointer, size) };
                }
            }
            let count = lwp::WORKSPACE_PROBE_EVENT_COUNT.load(Ordering::Acquire);
            let mut events = [lwp::WorkspaceProbeEvent::default(); lwp::WORKSPACE_PROBE_CAPACITY];
            if count <= events.len() {
                for (index, event) in events.iter_mut().take(count).enumerate() {
                    let slot = &lwp::WORKSPACE_PROBE_EVENTS[index];
                    *event = lwp::WorkspaceProbeEvent {
                        kind: slot.kind.load(Ordering::Acquire),
                        pointer: slot.pointer.load(Ordering::Relaxed),
                        size: slot.size.load(Ordering::Relaxed),
                    };
                }
            }
            let correct_stages = events.get(start..start + 4).is_some_and(|e| {
                e[0].kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
                    && e[0].pointer != 0
                    && e[0].size == state_size
                    && e[1].kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
                    && e[1].pointer != 0
                    && e[1].size == 64
                    && e[2].kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
                    && e[2].pointer != 0
                    && e[2].size == 64
                    && e[3].kind == ipc::FORMAT_PROBE_WORKSPACE_ALLOC
                    && e[3].pointer == 0
                    && e[3].size == 4096
            });
            let clean = result == ipc::IPC_ENOMEM
                && correct_stages
                && count <= events.len()
                && workspace_oom_ledger_complete(&events[..count.min(events.len())], start + 3)
                && formatter_heap_ledger_has_exact_allocations(1)
                && request_ledger_has_exact_pairs(0)
                && scalar_slot.completions.load(Ordering::Acquire) == 0
                && unsafe { core::slice::from_raw_parts(first, 65) }
                    .iter()
                    .all(|byte| *byte == 0xa5)
                && unsafe { core::slice::from_raw_parts(last, 4097) }
                    .iter()
                    .all(|byte| *byte == 0xa5);
            let mut recovery = u32::MAX;
            let recovery_result = unsafe {
                IOS_IoctlvFormat(ipc::IPC_HEAP, fd.raw(), 0x0e, c":i".as_ptr(), &mut recovery)
            };
            logger.record(
                if asynchronous {
                    "IPC async final staged-buffer real workspace exhaustion cleans prior ownership"
                } else {
                    "IPC sync final staged-buffer real workspace exhaustion cleans prior ownership"
                },
                clean && recovery_result == 0 && recovery == actual,
            );
        }

        logger.record(
            "IPC format public sync allocation failures release partial formatter state",
            sync_faults_clean,
        );

        scalar_slot.reset(async_output.cast(), actual);
        unsafe { async_output.write(u32::MAX) };
        ipc::reset_format_heap_ledger();
        ipc::reset_request_ledger();
        ipc::FORMAT_PROBE_ALLOCATION_ROLE_ATTEMPTS.store(0, Ordering::Release);
        ipc::FORMAT_PROBE_FAIL_ALLOCATION_OCCURRENCE.store(1, Ordering::Release);
        ipc::FORMAT_PROBE_FAIL_ALLOCATION_ROLE
            .store(ipc::FORMAT_PROBE_ROLE_ASYNC_REQUEST, Ordering::Release);
        let async_allocation_failure = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                fd.raw(),
                0,
                Some(format_concurrent_completed),
                (scalar_slot as *const FormatAsyncProbeSlot)
                    .cast_mut()
                    .cast(),
                c":i".as_ptr(),
                async_output,
            )
        };
        ipc::FORMAT_PROBE_FAIL_ALLOCATION_ROLE.store(0, Ordering::Release);
        let async_fault_clean = async_allocation_failure == ipc::IPC_ENOMEM
            && scalar_slot.completions.load(Ordering::Acquire) == 0
            && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire) == live_before_faults
            && formatter_heap_ledger_has_exact_allocations(2)
            && request_ledger_has_exact_pairs(0);
        logger.record(
            "IPC format public async request allocation failure releases state without callback",
            async_fault_clean,
        );
        logger.record(
            "IPC format async request allocation fault balances formatter heap records",
            async_fault_clean,
        );

        scalar_slot.reset(async_output.cast(), actual);
        unsafe { async_output.write(u32::MAX) };
        ipc::reset_format_heap_ledger();
        ipc::reset_request_ledger();
        ipc::FORMAT_PROBE_FAIL_ASYNC_SUBMISSION.store(true, Ordering::Release);
        let submit_failure = unsafe {
            IOS_IoctlvFormatAsync(
                ipc::IPC_HEAP,
                fd.raw(),
                0,
                Some(format_concurrent_completed),
                (scalar_slot as *const FormatAsyncProbeSlot)
                    .cast_mut()
                    .cast(),
                c":i".as_ptr(),
                async_output,
            )
        };
        let submit_fault_clean = submit_failure == ipc::IPC_EQUEUEFULL
            && scalar_slot.completions.load(Ordering::Acquire) == 0
            && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire) == live_before_faults
            && formatter_heap_ledger_has_exact_allocations(2)
            && request_ledger_has_exact_pairs(1);
        logger.record(
            "IPC format public async submission failure releases request and formatter state",
            submit_fault_clean,
        );
        logger.record(
            "IPC format submission failure frees its one allocated request record exactly once",
            submit_fault_clean,
        );
        logger.record(
            "IPC format submission failure balances formatter argv and scalar heap records",
            submit_fault_clean,
        );

        let exhaustion_heap = ipc::HeapId::create(4096);
        ipc::reset_request_ledger();
        let (held_request_count, request_exhaustion_result) =
            ipc::hold_request_records_until_exhausted();
        ipc::reset_format_heap_ledger();
        let exhausted_async_result = match exhaustion_heap {
            Ok(heap) => unsafe {
                IOS_IoctlvFormatAsync(
                    heap.raw(),
                    fd.raw(),
                    0,
                    None,
                    core::ptr::null_mut(),
                    c"i".as_ptr(),
                    0x1234_5678u32,
                )
            },
            Err(error) => error,
        };
        let request_events_before_release = {
            let mut events = [ipc::AllocationEvent::default(); ipc::FORMAT_PROBE_LEDGER_CAPACITY];
            ipc::read_request_ledger(&mut events)
        };
        let released_request_count = ipc::release_held_request_records();
        let request_heap_failure_proved = held_request_count > 0
            && held_request_count < ipc::FORMAT_PROBE_LEDGER_CAPACITY
            && exhaustion_heap.is_ok()
            && request_exhaustion_result == ipc::IPC_ENOMEM
            && exhausted_async_result == ipc::IPC_ENOMEM
            && request_events_before_release == held_request_count
            && released_request_count == held_request_count
            && request_ledger_has_exact_pairs(held_request_count)
            && formatter_heap_ledger_has_exact_allocations(2);
        logger.record(
            "IPC format async request allocator exhaustion returns ENOMEM and balances held records",
            request_heap_failure_proved,
        );

        let mut recovery_snapshot = ipc::FormatProbeSnapshot::default();
        arm_format_snapshot!(recovery_snapshot);
        let recovery_after_faults =
            unsafe { IOS_IoctlvFormat(ipc::IPC_HEAP, fd.raw(), 0, c"i".as_ptr(), 0x0102_0304u32) };
        let fault_recovery_ok = recovery_after_faults == ipc::FORMAT_PROBE_COMPLETE
            && recovery_snapshot.input_count == 1
            && recovery_snapshot.vectors[0].sample[..4] == [1, 2, 3, 4]
            && ipc::FORMAT_PROBE_LIVE_ALLOCATIONS.load(Ordering::Acquire) == live_before_faults;
        logger.record(
            "IPC format formatter recovers after injected allocation failures",
            fault_recovery_ok,
        );
        let closed = if completed || submission < 0 {
            fd.close().is_ok()
        } else {
            false
        };
        logger.record("IPC fixture closes ES descriptor", closed);
    } else {
        logger.record(
            "IPC format internal bridge copies ES title count to output vector",
            false,
        );
        logger.record(
            "IPC format public ABI sync :i returns the ES title count",
            false,
        );
        logger.record(
            "IPC format public ABI async :i preserves output and callback",
            false,
        );
        logger.record(
            "IPC format internal bridge transfers title input and directory output",
            false,
        );
        logger.record(
            "IPC format public ABI sync q:d formats title directory",
            false,
        );
        logger.record(
            "IPC format public ABI sync qi:d decodes the overflow length",
            false,
        );
        logger.record(
            "IPC format public ABI async q:d spills and copies back before callback",
            false,
        );
        logger.record("IPC fixture closes ES descriptor", false);
    }
}

#[cfg(feature = "dolphin-automation")]
pub fn probe_sysbase_default_device(logger: &mut ProbeLogger) {
    logger.section("SYSBASE DEFAULT DEVICE");

    // Keep the registered table alive until Dolphin stops this probe. The
    // default device table stores a raw pointer and has no reset operation.
    let mut device: sysbase::Devoptab = unsafe { core::mem::zeroed() };
    device.name = c"sysbasedefaultprobe".as_ptr();
    device.struct_size = 1;
    let device_ptr = unsafe {
        let storage = core::ptr::addr_of_mut!(SYSBASE_DEFAULT_PROBE_DEVICE);
        (*storage).write(device);
        (*storage).as_ptr()
    };
    // SAFETY: The device remains in static storage for the rest of this DOL.
    let index = unsafe { sysbase::add_device(&*device_ptr) };
    if index < 0 {
        logger.record("setDefaultDevice fixture registers", false);
        return;
    }

    sysbase::setDefaultDevice(index);
    logger.record(
        "setDefaultDevice selects a registered default device",
        index >= 3
            && sysbase::find_device(c"relative/path") == index
            && sysbase::device_op_tab(c"relative/path") == Some(device_ptr),
    );

    sysbase::setDefaultDevice(-1);
    sysbase::setDefaultDevice(35);
    logger.record(
        "setDefaultDevice ignores out-of-range indexes",
        sysbase::find_device(c"relative/path") == index,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_raw_video_setup(logger: &mut ProbeLogger) {
    use core::ptr::{null_mut, read_volatile};
    use ogc_video::sys;

    unsafe extern "C" fn marker(_: u32) {}

    let mode = crate::probe_support::framebuffer_mode();
    let framebuffer = sys::get_current_framebuffer();
    let ready = mode.is_some() && !framebuffer.is_null();
    logger.record("Raw video setup has a live mode and framebuffer", ready);
    if !ready {
        return;
    }
    let Some(mut original) = mode else { return };
    let mut narrower = original;
    narrower.vi_width /= 2;
    narrower.vi_x_origin = 0;
    let mut invalid = original;
    invalid.vi_tv_mode = u32::MAX;
    let horizontal_end = 0xcc00_2008 as *const u16;
    let before = unsafe { read_volatile(horizontal_end) };

    let pre = sys::set_pre_retrace_callback(Some(marker));
    let post = sys::set_post_retrace_callback(Some(marker));
    sys::init();
    let cleared_pre = sys::set_pre_retrace_callback(pre).is_none();
    let cleared_post = sys::set_post_retrace_callback(post).is_none();
    let retrace = sys::wait_v_sync_timeout_us(100_000);
    logger.record(
        "Raw video init clears callbacks and keeps retrace active",
        cleared_pre && cleared_post && retrace,
    );

    unsafe {
        sys::configure(&mut narrower);
        sys::configure(&mut invalid);
        sys::configure(null_mut());
        sys::set_next_framebuffer(framebuffer);
    }
    sys::set_black(0);
    sys::flush();
    let updated = sys::wait_v_sync_timeout_us(100_000);
    let changed = unsafe { read_volatile(horizontal_end) } != before;

    unsafe { sys::configure(&mut original) };
    sys::flush();
    let restored =
        sys::wait_v_sync_timeout_us(100_000) && unsafe { read_volatile(horizontal_end) } == before;
    logger.record(
        "Raw video configure applies valid geometry despite invalid requests",
        updated && changed && restored,
    );
}

fn probe_pad_status_decode(logger: &mut ProbeLogger) {
    use ogc_input::sys as raw_pad;
    let invalid_low = raw_pad::pad_debug_make_status(-1, [0, 0]);
    let invalid_high = raw_pad::pad_debug_make_status(4, [0, 0]);
    let decoded = raw_pad::pad_debug_make_status(0, [0x0100_8080, 0x8080_0000]);
    logger.record(
        "PAD diagnostic decoder handles neutral sample and invalid channels",
        invalid_low.err == -1
            && invalid_high.err == -1
            && decoded.button == 0x0100
            && decoded.stick_x == 0
            && decoded.stick_y == 0
            && decoded.substick_x == 0
            && decoded.substick_y == 0
            && decoded.trigger_l == 0
            && decoded.trigger_r == 0,
    );
}

fn probe_pad_clamp(logger: &mut ProbeLogger) {
    use ogc_input as pad;
    use ogc_input::sys as raw_pad;
    let mut status = [pad::PadStatus::default(); 4];
    status[0].stick_x = -128;
    status[0].substick_x = 127;
    status[0].trigger_l = 29;
    status[0].trigger_r = 200;
    status[1].stick_x = 15;
    status[1].stick_y = -15;
    status[1].trigger_l = 30;
    status[1].trigger_r = 180;
    status[2].err = -1;
    status[2].stick_x = 127;
    status[2].trigger_l = 255;
    let mut raw_status = status;
    pad::clamp(&mut status);
    // SAFETY: The array contains four writable PAD status records.
    unsafe {
        raw_pad::pad_clamp(raw_status.as_mut_ptr());
    }
    let expected = |samples: &[pad::PadStatus; 4]| {
        samples[0].stick_x == -72
            && samples[0].substick_x == 59
            && samples[0].trigger_l == 0
            && samples[0].trigger_r == 150
            && samples[1].stick_x == 0
            && samples[1].stick_y == 0
            && samples[1].trigger_l == 0
            && samples[1].trigger_r == 150
            && samples[2].stick_x == 127
            && samples[2].trigger_l == 255
    };
    logger.record(
        "PAD clamp applies bounds and preserves error samples",
        expected(&status) && expected(&raw_status),
    );
}

fn probe_controller_usb_ownership(logger: &mut ProbeLogger) {
    use ogc_controller::{ControllerManager, InputFailure};

    let mut first = ControllerManager::new();
    let mut second = ControllerManager::new();
    first.enable_usb_hid();
    first.enable_usb_hid();
    second.enable_usb_hid();
    let denied = matches!(second.shutdown_usb_hid(), Err(error)
        if error.failure == InputFailure::AlreadyOwned && error.operation == "USB bus ownership");
    let released = first.shutdown_usb_hid() == Ok(true);
    second.enable_usb_hid();
    let reacquired = second.shutdown_usb_hid() == Ok(true);
    let idle = first.shutdown_usb_hid() == Ok(true);
    logger.record(
        "Controller USB ownership rejects contention and permits reuse",
        denied && released && reacquired && idle,
    );
}

fn probe_controller_slots(logger: &mut ProbeLogger) {
    use ogc_bt_sync::BluetoothAddress;
    use ogc_controller::usb_hid::UsbHidProfileError;
    use ogc_controller::{
        BluetoothHidSlot, Buttons, ControllerKind, ControllerManager, ControllerSource,
        InputFailure, SwitchCalibration,
    };

    let slot = BluetoothHidSlot::empty(4);
    logger.record(
        "Controller empty slot keeps source",
        !slot.connected && slot.state.source == ControllerSource::BluetoothHid(4),
    );
    let mut manager = ControllerManager::new();
    logger.record(
        "Controller manager starts with empty slots",
        manager.bluetooth_slots().iter().enumerate().all(|(i, s)| {
            !s.connected && s.state.source == ControllerSource::BluetoothHid(i as u8)
        }) && manager.usb_slots().iter().all(|s| !s.connected)
            && manager.joycon_pair().is_none(),
    );
    logger.record(
        "Controller USB profile checks identity and usage",
        manager.bind_usb_hid_button(0, 0, 1, Buttons::A)
            == Err(UsbHidProfileError::InvalidIdentity)
            && manager.bind_usb_hid_button(1, 2, 0, Buttons::A)
                == Err(UsbHidProfileError::InvalidBinding)
            && manager.bind_usb_hid_button(1, 2, 64, Buttons::A).is_ok(),
    );

    let left = BluetoothAddress {
        bytes: [1, 2, 3, 4, 5, 6],
    };
    let right = BluetoothAddress {
        bytes: [6, 5, 4, 3, 2, 1],
    };
    manager.set_bluetooth_connected(2, left, ControllerKind::JoyConLeft);
    let l = &manager.bluetooth_slots()[2];
    logger.record(
        "Controller left slot needs a right partner",
        l.address == left
            && l.connection_handle == 0
            && l.state.connected
            && !manager.pair_joycons(),
    );
    manager.set_bluetooth_connected_with_handle(1, right, ControllerKind::JoyConRight, 0x321);
    let r = &manager.bluetooth_slots()[1];
    logger.record(
        "Controller right slot retains address and handle",
        r.address == right && r.connection_handle == 0x321 && r.kind == ControllerKind::JoyConRight,
    );
    logger.record(
        "Controller pairs left and right by role",
        manager.pair_joycons() && manager.joycon_pair() == Some((2, 1)),
    );
    manager.clear_joycon_pair();
    logger.record(
        "Controller split keeps both devices",
        manager.joycon_pair().is_none()
            && manager.bluetooth_slots()[1].connected
            && manager.bluetooth_slots()[2].connected,
    );
    let paired = manager.pair_joycons();
    manager.clear_bluetooth_slot(2);
    logger.record(
        "Controller disconnect clears pair and one device",
        paired
            && manager.joycon_pair().is_none()
            && !manager.bluetooth_slots()[2].connected
            && manager.bluetooth_slots()[1].connected,
    );

    manager.set_bluetooth_connected(0, left, ControllerKind::XboxOne);
    let guide = manager.set_bluetooth_report(0, ControllerKind::XboxOne, &[2, 1]);
    let x = &manager.bluetooth_slots()[0];
    logger.record(
        "Controller guide report sets HOME",
        guide && x.state.buttons == Buttons::HOME && x.report_count == 1 && x.last_report_id == 2,
    );
    let released = manager.set_bluetooth_report_checked(0, ControllerKind::XboxOne, &[2, 0]);
    logger.record(
        "Controller guide release clears HOME",
        released.is_ok()
            && manager.bluetooth_slots()[0].state.buttons.is_empty()
            && manager.bluetooth_slots()[0].report_count == 2,
    );
    let malformed = manager.set_bluetooth_report_checked(0, ControllerKind::XboxOne, &[2]);
    logger.record(
        "Controller short guide report invalidates sample",
        malformed == Err(InputFailure::MalformedReport)
            && !manager.bluetooth_slots()[0].state.connected,
    );
    let calibration = SwitchCalibration::default();
    logger.record(
        "Controller rejects missing or incompatible calibration",
        manager.set_bluetooth_calibration_checked(1, calibration)
            == Err(InputFailure::MalformedReport)
            && manager.set_bluetooth_calibration_checked(0, calibration)
                == Err(InputFailure::UnsupportedReport),
    );
}

static LWP_QUEUE_READY: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static LWP_QUEUE_WOKEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

unsafe extern "C" fn probe_lwp_queue_worker(arg: *mut core::ffi::c_void) -> *mut core::ffi::c_void {
    let queue = ogc_lwp::QueueHandle::new(arg as usize as u32);
    LWP_QUEUE_READY.fetch_add(1, Ordering::Release);
    if queue.sleep().is_ok() {
        LWP_QUEUE_WOKEN.fetch_add(1, Ordering::Release);
    }
    core::ptr::null_mut()
}

fn probe_lwp_queue_wake(logger: &mut ProbeLogger) {
    use ogc_lwp as api;
    LWP_QUEUE_READY.store(0, Ordering::Release);
    LWP_QUEUE_WOKEN.store(0, Ordering::Release);
    let mut raw_queue = api::sys::LWP_TQUEUE_NULL;
    let queue = api::QueueHandle::init(&mut raw_queue);
    if let Ok(queue) = queue {
        let mut raw = [api::sys::LWP_THREAD_NULL; 2];
        let mut handles = [None; 2];
        for index in 0..2 {
            // SAFETY: The queue remains live until both workers are joined.
            handles[index] = unsafe {
                api::ThreadHandle::create(
                    &mut raw[index],
                    Some(probe_lwp_queue_worker),
                    raw_queue as usize as *mut core::ffi::c_void,
                    core::ptr::null_mut(),
                    8192,
                    64,
                )
            }
            .ok();
        }
        for _ in 0..1000 {
            if LWP_QUEUE_READY.load(Ordering::Acquire) == 2 {
                break;
            }
            api::yield_now();
        }
        for _ in 0..16 {
            api::yield_now();
        }
        let ready = LWP_QUEUE_READY.load(Ordering::Acquire) == 2
            && LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 0;
        queue.signal();
        for _ in 0..1000 {
            if LWP_QUEUE_WOKEN.load(Ordering::Acquire) >= 1 {
                break;
            }
            api::yield_now();
        }
        let one = LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 1;
        logger.record("LWP queue signal wakes one waiter", ready && one);
        queue.broadcast();
        for _ in 0..1000 {
            if LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 2 {
                break;
            }
            api::yield_now();
        }
        let both = LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 2;
        if !both {
            queue.close();
        }
        let joined = handles
            .into_iter()
            .flatten()
            .all(|handle| handle.join().is_ok());
        if both {
            queue.close();
        }
        logger.record("LWP queue broadcast wakes remaining waiter", both && joined);
    } else {
        logger.record("LWP queue signal wakes one waiter", false);
        logger.record("LWP queue broadcast wakes remaining waiter", false);
    }
}

unsafe extern "C" fn probe_lwp_driver_queue_worker(
    arg: *mut core::ffi::c_void,
) -> *mut core::ffi::c_void {
    let queue = arg as usize as u32;
    LWP_QUEUE_READY.fetch_add(1, Ordering::Release);
    if ogc_lwp_driver::queue_sleep(queue) == 0 {
        LWP_QUEUE_WOKEN.fetch_add(1, Ordering::Release);
    }
    core::ptr::null_mut()
}

fn probe_lwp_driver_queue_wake(logger: &mut ProbeLogger) {
    use ogc_lwp as api;
    use ogc_lwp_driver as driver;
    LWP_QUEUE_READY.store(0, Ordering::Release);
    LWP_QUEUE_WOKEN.store(0, Ordering::Release);
    let mut raw_queue = api::sys::LWP_TQUEUE_NULL;
    let initialized = unsafe { driver::init_queue(&mut raw_queue) };
    if initialized == 0 {
        let mut raw = [api::sys::LWP_THREAD_NULL; 2];
        let mut handles = [None; 2];
        for index in 0..2 {
            // SAFETY: The queue remains live until both workers are joined.
            handles[index] = unsafe {
                api::ThreadHandle::create(
                    &mut raw[index],
                    Some(probe_lwp_driver_queue_worker),
                    raw_queue as usize as *mut core::ffi::c_void,
                    core::ptr::null_mut(),
                    8192,
                    64,
                )
            }
            .ok();
        }
        for _ in 0..1000 {
            if LWP_QUEUE_READY.load(Ordering::Acquire) == 2 {
                break;
            }
            api::yield_now();
        }
        for _ in 0..16 {
            api::yield_now();
        }
        let ready = LWP_QUEUE_READY.load(Ordering::Acquire) == 2
            && LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 0;
        driver::queue_signal(raw_queue);
        for _ in 0..1000 {
            if LWP_QUEUE_WOKEN.load(Ordering::Acquire) >= 1 {
                break;
            }
            api::yield_now();
        }
        let one = LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 1;
        logger.record("LWP driver queue signal wakes one waiter", ready && one);
        driver::queue_broadcast(raw_queue);
        for _ in 0..1000 {
            if LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 2 {
                break;
            }
            api::yield_now();
        }
        let both = LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 2;
        if !both {
            driver::close_queue(raw_queue);
        }
        let joined = handles
            .into_iter()
            .flatten()
            .all(|handle| handle.join().is_ok());
        if both {
            driver::close_queue(raw_queue);
        }
        logger.record(
            "LWP driver queue broadcast wakes remaining waiter",
            both && joined,
        );
    } else {
        logger.record("LWP driver queue signal wakes one waiter", false);
        logger.record("LWP driver queue broadcast wakes remaining waiter", false);
    }
}

unsafe extern "C" fn probe_lwp_sys_queue_worker(
    arg: *mut core::ffi::c_void,
) -> *mut core::ffi::c_void {
    let queue = arg as usize as u32;
    LWP_QUEUE_READY.fetch_add(1, Ordering::Release);
    if ogc_lwp::sys::thread_sleep(queue) == 0 {
        LWP_QUEUE_WOKEN.fetch_add(1, Ordering::Release);
    }
    core::ptr::null_mut()
}

fn probe_lwp_sys_queue_wake(logger: &mut ProbeLogger) {
    use ogc_lwp as api;
    use ogc_lwp::sys as raw_lwp;
    LWP_QUEUE_READY.store(0, Ordering::Release);
    LWP_QUEUE_WOKEN.store(0, Ordering::Release);
    let mut raw_queue = api::sys::LWP_TQUEUE_NULL;
    let initialized = unsafe { raw_lwp::init_queue(&mut raw_queue) };
    if initialized == 0 {
        let mut raw = [api::sys::LWP_THREAD_NULL; 2];
        let mut handles = [None; 2];
        for index in 0..2 {
            // SAFETY: The queue remains live until both workers are joined.
            handles[index] = unsafe {
                api::ThreadHandle::create(
                    &mut raw[index],
                    Some(probe_lwp_sys_queue_worker),
                    raw_queue as usize as *mut core::ffi::c_void,
                    core::ptr::null_mut(),
                    8192,
                    64,
                )
            }
            .ok();
        }
        for _ in 0..1000 {
            if LWP_QUEUE_READY.load(Ordering::Acquire) == 2 {
                break;
            }
            api::yield_now();
        }
        for _ in 0..16 {
            api::yield_now();
        }
        let ready = LWP_QUEUE_READY.load(Ordering::Acquire) == 2
            && LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 0;
        raw_lwp::thread_signal(raw_queue);
        for _ in 0..1000 {
            if LWP_QUEUE_WOKEN.load(Ordering::Acquire) >= 1 {
                break;
            }
            api::yield_now();
        }
        let one = LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 1;
        logger.record("LWP raw queue signal wakes one waiter", ready && one);
        raw_lwp::thread_broadcast(raw_queue);
        for _ in 0..1000 {
            if LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 2 {
                break;
            }
            api::yield_now();
        }
        let both = LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 2;
        if !both {
            raw_lwp::close_queue(raw_queue);
        }
        let joined = handles
            .into_iter()
            .flatten()
            .all(|handle| handle.join().is_ok());
        if both {
            raw_lwp::close_queue(raw_queue);
        }
        logger.record(
            "LWP raw queue broadcast wakes remaining waiter",
            both && joined,
        );
    } else {
        logger.record("LWP raw queue signal wakes one waiter", false);
        logger.record("LWP raw queue broadcast wakes remaining waiter", false);
    }
}

fn probe_lwp_abi_queue_wake(logger: &mut ProbeLogger) {
    use ogc_lwp as api;
    use ogc_lwp::sys as raw_lwp;
    LWP_QUEUE_READY.store(0, Ordering::Release);
    LWP_QUEUE_WOKEN.store(0, Ordering::Release);
    let mut raw_queue = api::sys::LWP_TQUEUE_NULL;
    let initialized = unsafe { raw_lwp::init_queue(&mut raw_queue) };
    if initialized == 0 {
        let mut raw = [api::sys::LWP_THREAD_NULL; 2];
        let mut handles = [None; 2];
        for index in 0..2 {
            // SAFETY: The queue remains live until both workers are joined.
            handles[index] = unsafe {
                api::ThreadHandle::create(
                    &mut raw[index],
                    Some(probe_lwp_sys_queue_worker),
                    raw_queue as usize as *mut core::ffi::c_void,
                    core::ptr::null_mut(),
                    8192,
                    64,
                )
            }
            .ok();
        }
        for _ in 0..1000 {
            if LWP_QUEUE_READY.load(Ordering::Acquire) == 2 {
                break;
            }
            api::yield_now();
        }
        for _ in 0..16 {
            api::yield_now();
        }
        let ready = LWP_QUEUE_READY.load(Ordering::Acquire) == 2
            && LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 0;
        raw_lwp::lwp_thread_signal_abi(raw_queue);
        for _ in 0..1000 {
            if LWP_QUEUE_WOKEN.load(Ordering::Acquire) >= 1 {
                break;
            }
            api::yield_now();
        }
        let one = LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 1;
        logger.record("LWP ABI queue signal wakes one waiter", ready && one);
        raw_lwp::lwp_thread_broadcast_abi(raw_queue);
        for _ in 0..1000 {
            if LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 2 {
                break;
            }
            api::yield_now();
        }
        let both = LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 2;
        if !both {
            raw_lwp::close_queue(raw_queue);
        }
        let joined = handles
            .into_iter()
            .flatten()
            .all(|handle| handle.join().is_ok());
        if both {
            raw_lwp::close_queue(raw_queue);
        }
        logger.record(
            "LWP ABI queue broadcast wakes remaining waiter",
            both && joined,
        );
    } else {
        logger.record("LWP ABI queue signal wakes one waiter", false);
        logger.record("LWP ABI queue broadcast wakes remaining waiter", false);
    }
}

#[cfg(feature = "dolphin-automation")]
static LWP_PROBE_ALLOC: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "dolphin-automation")]
static LWP_PROBE_FREE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "dolphin-automation")]
static LWP_PROBE_POINTER: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "dolphin-automation")]
static LWP_PROBE_FREED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "dolphin-automation")]
static LWP_PROBE_FAILURE: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "dolphin-automation")]
static LWP_PROBE_ALLOC_CALLS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static LWP_PROBE_FREE_CALLS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

#[cfg(feature = "dolphin-automation")]
unsafe fn probe_lwp_workspace_alloc(size: usize) -> *mut u8 {
    LWP_PROBE_ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
    if LWP_PROBE_FAILURE.load(Ordering::Acquire) {
        return core::ptr::null_mut();
    }
    let address = LWP_PROBE_ALLOC.load(Ordering::Acquire);
    // SAFETY: The address was saved from the registered workspace allocator.
    let alloc: unsafe fn(usize) -> *mut u8 = unsafe { core::mem::transmute(address) };
    let pointer = unsafe { alloc(size) };
    LWP_PROBE_POINTER.store(pointer as usize, Ordering::Release);
    pointer
}

#[cfg(feature = "dolphin-automation")]
unsafe fn probe_lwp_workspace_free(pointer: *mut u8, size: usize) {
    LWP_PROBE_FREE_CALLS.fetch_add(1, Ordering::Relaxed);
    LWP_PROBE_FREED.store(pointer as usize, Ordering::Release);
    let address = LWP_PROBE_FREE.load(Ordering::Acquire);
    // SAFETY: The address was saved from the registered workspace allocator.
    let free: unsafe fn(*mut u8, usize) = unsafe { core::mem::transmute(address) };
    unsafe { free(pointer, size) };
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn probe_lwp_workspace_worker(
    arg: *mut core::ffi::c_void,
) -> *mut core::ffi::c_void {
    arg
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwp_workspace_thread_lifecycle(logger: &mut ProbeLogger) {
    use ogc_lwp_driver as driver;

    let irq = ogc_irq::irq_disable();
    // SAFETY: Interrupts are disabled while the previous callbacks are saved.
    let previous = unsafe { driver::swap_workspace_allocator_for_probe(None, None) };
    let (Some(alloc), Some(free)) = previous else {
        unsafe { driver::swap_workspace_allocator_for_probe(previous.0, previous.1) };
        ogc_irq::irq_restore(irq);
        logger.record("LWP tracked workspace allocator is available", false);
        return;
    };
    LWP_PROBE_ALLOC.store(alloc as usize, Ordering::Release);
    LWP_PROBE_FREE.store(free as usize, Ordering::Release);
    LWP_PROBE_POINTER.store(0, Ordering::Release);
    LWP_PROBE_FREED.store(0, Ordering::Release);
    LWP_PROBE_FAILURE.store(false, Ordering::Release);
    LWP_PROBE_ALLOC_CALLS.store(0, Ordering::Release);
    LWP_PROBE_FREE_CALLS.store(0, Ordering::Release);
    // Both public setters install and restore the same production allocator pair.
    driver::set_workspace_allocator(
        Some(probe_lwp_workspace_alloc),
        Some(probe_lwp_workspace_free),
    );
    ogc_irq::irq_restore(irq);

    let mut thread = driver::LWP_THREAD_NULL;
    let marker = 0x5231usize as *mut core::ffi::c_void;
    // SAFETY: The entry returns its opaque argument and owns a workspace stack.
    let created = unsafe {
        driver::create_thread(
            &mut thread,
            Some(probe_lwp_workspace_worker),
            marker,
            core::ptr::null_mut(),
            40 * 1024,
            64,
        )
    };
    let allocated = LWP_PROBE_POINTER.load(Ordering::Acquire);
    let mut result = core::ptr::null_mut();
    let joined = created == driver::LWP_SUCCESSFUL
        && unsafe { driver::join_thread(thread, &mut result) } == driver::LWP_SUCCESSFUL;
    let freed = LWP_PROBE_FREED.load(Ordering::Acquire);
    LWP_PROBE_FAILURE.store(true, Ordering::Release);
    let mut rejected_thread = 0;
    // SAFETY: Allocation failure is injected before any stack is published.
    let rejected = unsafe {
        driver::create_thread(
            &mut rejected_thread,
            Some(probe_lwp_workspace_worker),
            marker,
            core::ptr::null_mut(),
            40 * 1024,
            64,
        )
    };
    LWP_PROBE_FAILURE.store(false, Ordering::Release);
    if rejected == driver::LWP_SUCCESSFUL {
        // SAFETY: Join any thread that was unexpectedly accepted.
        let cleanup = unsafe { driver::join_thread(rejected_thread, core::ptr::null_mut()) };
        logger.record(
            "LWP unexpected thread cleanup completes",
            cleanup == driver::LWP_SUCCESSFUL,
        );
    }
    let mut recovered_thread = driver::LWP_THREAD_NULL;
    let recovered = unsafe {
        driver::create_thread(
            &mut recovered_thread,
            Some(probe_lwp_workspace_worker),
            marker,
            core::ptr::null_mut(),
            40 * 1024,
            64,
        )
    };
    let recovered_joined = recovered == driver::LWP_SUCCESSFUL
        && unsafe { driver::join_thread(recovered_thread, core::ptr::null_mut()) }
            == driver::LWP_SUCCESSFUL;
    let recovered_pointer = LWP_PROBE_POINTER.load(Ordering::Acquire);
    let recovered_freed = LWP_PROBE_FREED.load(Ordering::Acquire);
    // SAFETY: Both successfully created threads have been joined before restore.
    lwp::set_workspace_allocator(previous.0, previous.1);
    logger.record(
        "LWP tracked workspace frees the joined thread stack",
        allocated != 0 && joined && result == marker && freed == allocated,
    );
    logger.record(
        "LWP failed stack allocation releases its slot and recovers",
        rejected == driver::LWP_CLOSED
            && rejected_thread == driver::LWP_THREAD_NULL
            && recovered_joined
            && recovered_pointer != 0
            && recovered_freed == recovered_pointer
            && LWP_PROBE_ALLOC_CALLS.load(Ordering::Acquire) == 3
            && LWP_PROBE_FREE_CALLS.load(Ordering::Acquire) == 2,
    );
}

static LWP_WORKER_READY: AtomicBool = AtomicBool::new(false);
static LWP_WORKER_RELEASE: AtomicBool = AtomicBool::new(false);
static LWP_WORKER_COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

unsafe extern "C" fn probe_lwp_suspend_worker(_: *mut core::ffi::c_void) -> *mut core::ffi::c_void {
    LWP_WORKER_READY.store(true, Ordering::Release);
    while !LWP_WORKER_RELEASE.load(Ordering::Acquire) {
        LWP_WORKER_COUNT.fetch_add(1, Ordering::Relaxed);
        ogc_lwp::yield_now();
    }
    core::ptr::null_mut()
}

fn probe_lwp_driver_thread_metadata(logger: &mut ProbeLogger) {
    use ogc_lwp_driver as driver;
    let current = driver::current_thread();
    logger.record(
        "LWP driver reports current thread",
        current != driver::LWP_THREAD_NULL && current == ogc_lwp::current_thread().raw(),
    );
    LWP_WORKER_READY.store(false, Ordering::Release);
    LWP_WORKER_RELEASE.store(false, Ordering::Release);
    let mut marker = 0u8;
    let arg = (&mut marker as *mut u8).cast();
    let mut raw = driver::LWP_THREAD_NULL;
    // SAFETY: The argument remains live until join and the driver owns the stack.
    let created = unsafe {
        driver::create_thread(
            &mut raw,
            Some(probe_lwp_suspend_worker),
            arg,
            core::ptr::null_mut(),
            8192,
            64,
        )
    };
    if created == 0 {
        for _ in 0..1000 {
            if LWP_WORKER_READY.load(Ordering::Acquire) {
                break;
            }
            ogc_lwp::yield_now();
        }
        let ready = LWP_WORKER_READY.load(Ordering::Acquire);
        let suspended = driver::suspend_thread(raw) == 0;
        logger.record(
            "LWP driver finds thread by its argument",
            ready
                && suspended
                && driver::thread_argument(raw) == Some(arg)
                && driver::thread_handle_by_argument(arg) == Some(raw)
                && driver::thread_handle_by_argument(core::ptr::null_mut()).is_none(),
        );
        let context = driver::thread_context_snapshot(raw);
        logger.record(
            "LWP driver captures suspended thread context",
            context.is_some_and(|context| context.pc != 0 && context.gpr[1] != 0),
        );
        driver::resume_thread(raw);
        LWP_WORKER_RELEASE.store(true, Ordering::Release);
        let joined = ogc_lwp::ThreadHandle::new(raw).join();
        logger.record(
            "LWP driver removes joined thread metadata",
            joined.is_ok()
                && driver::thread_argument(raw).is_none()
                && driver::thread_context_snapshot(raw).is_none()
                && driver::thread_handle_by_argument(arg).is_none(),
        );
    } else {
        logger.record("LWP driver finds thread by its argument", false);
        logger.record("LWP driver captures suspended thread context", false);
        logger.record("LWP driver removes joined thread metadata", false);
    }
}

fn probe_lwp_driver_suspend(logger: &mut ProbeLogger) {
    use ogc_lwp_driver as driver;
    LWP_WORKER_READY.store(false, Ordering::Release);
    LWP_WORKER_RELEASE.store(false, Ordering::Release);
    LWP_WORKER_COUNT.store(0, Ordering::Release);
    let mut raw = driver::LWP_THREAD_NULL;
    // SAFETY: The worker uses static state and the driver owns the stack.
    let created = unsafe {
        driver::create_thread(
            &mut raw,
            Some(probe_lwp_suspend_worker),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            8192,
            64,
        )
    };
    if created == 0 {
        for _ in 0..1000 {
            if LWP_WORKER_READY.load(Ordering::Acquire) {
                break;
            }
            ogc_lwp::yield_now();
        }
        let ready = LWP_WORKER_READY.load(Ordering::Acquire);
        let first = driver::suspend_thread(raw);
        let second = driver::suspend_thread(raw);
        let nested = driver::thread_is_suspended(raw);
        let one_resume = driver::resume_thread(raw);
        let still_suspended = driver::thread_is_suspended(raw);
        let before = LWP_WORKER_COUNT.load(Ordering::Acquire);
        for _ in 0..16 {
            ogc_lwp::yield_now();
        }
        let after = LWP_WORKER_COUNT.load(Ordering::Acquire);
        logger.record(
            "LWP driver nested suspension stops worker",
            ready
                && first == 0
                && second == 0
                && nested
                && one_resume == 0
                && still_suspended
                && before == after,
        );
        let final_resume = driver::resume_thread(raw);
        let resumed = !driver::thread_is_suspended(raw);
        LWP_WORKER_RELEASE.store(true, Ordering::Release);
        let joined = ogc_lwp::ThreadHandle::new(raw).join();
        logger.record(
            "LWP driver final resume lets worker finish",
            final_resume == 0 && resumed && joined == Ok(core::ptr::null_mut()),
        );
    } else {
        logger.record("LWP driver nested suspension stops worker", false);
        logger.record("LWP driver final resume lets worker finish", false);
    }
}

fn probe_lwp_suspend_resume(logger: &mut ProbeLogger) {
    use ogc_lwp as api;
    LWP_WORKER_READY.store(false, Ordering::Release);
    LWP_WORKER_RELEASE.store(false, Ordering::Release);
    LWP_WORKER_COUNT.store(0, Ordering::Release);
    let mut raw = api::sys::LWP_THREAD_NULL;
    // SAFETY: The worker uses static state and the driver owns its stack.
    let thread = unsafe {
        api::ThreadHandle::create(
            &mut raw,
            Some(probe_lwp_suspend_worker),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            8192,
            64,
        )
    };
    if let Ok(thread) = thread {
        for _ in 0..1000 {
            if LWP_WORKER_READY.load(Ordering::Acquire) {
                break;
            }
            api::yield_now();
        }
        let ready = LWP_WORKER_READY.load(Ordering::Acquire);
        let suspended = thread.suspend();
        let state = thread.is_suspended();
        let before = LWP_WORKER_COUNT.load(Ordering::Acquire);
        for _ in 0..16 {
            api::yield_now();
        }
        let after = LWP_WORKER_COUNT.load(Ordering::Acquire);
        logger.record(
            "LWP suspended worker stops running",
            ready && suspended.is_ok() && state && before == after,
        );
        let resumed = thread.resume();
        let state = thread.is_suspended();
        LWP_WORKER_RELEASE.store(true, Ordering::Release);
        let joined = thread.join();
        logger.record(
            "LWP resumed worker finishes",
            resumed.is_ok() && !state && joined == Ok(core::ptr::null_mut()),
        );
    } else {
        logger.record("LWP suspended worker stops running", false);
        logger.record("LWP resumed worker finishes", false);
    }
}

static LWP_DETACH_DONE: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn probe_lwp_detached_worker(
    _: *mut core::ffi::c_void,
) -> *mut core::ffi::c_void {
    while !LWP_WORKER_RELEASE.load(Ordering::Acquire) {
        ogc_lwp::yield_now();
    }
    LWP_DETACH_DONE.store(true, Ordering::Release);
    core::ptr::null_mut()
}

fn probe_lwp_detach(logger: &mut ProbeLogger) {
    use ogc_lwp as api;
    LWP_WORKER_RELEASE.store(false, Ordering::Release);
    LWP_DETACH_DONE.store(false, Ordering::Release);
    let before = ogc_lwp_driver::thread_cleanup_counters().detached_reaped;
    let mut raw = api::sys::LWP_THREAD_NULL;
    // SAFETY: The worker uses static state and the driver owns its stack.
    let created = unsafe {
        api::ThreadHandle::create(
            &mut raw,
            Some(probe_lwp_detached_worker),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            8192,
            64,
        )
    };
    if let Ok(thread) = created {
        let detached = thread.detach();
        let second = thread.detach();
        let join = thread.join();
        LWP_WORKER_RELEASE.store(true, Ordering::Release);
        for _ in 0..1000 {
            if LWP_DETACH_DONE.load(Ordering::Acquire) {
                break;
            }
            api::yield_now();
        }
        for _ in 0..16 {
            api::yield_now();
        }
        let worker_finished = LWP_DETACH_DONE.load(Ordering::Acquire);
        let mut cleanup_raw = api::sys::LWP_THREAD_NULL;
        // SAFETY: The cleanup worker takes no argument and owns its stack.
        let cleanup = unsafe {
            api::ThreadHandle::create(
                &mut cleanup_raw,
                Some(probe_lwp_detached_worker),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                8192,
                64,
            )
        };
        if let Ok(cleanup) = cleanup {
            let _ = cleanup.join();
        }
        logger.record(
            "LWP detached worker finishes without join",
            detached.is_ok()
                && second.is_err()
                && join.is_err()
                && worker_finished
                && ogc_lwp_driver::thread_cleanup_counters().detached_reaped > before,
        );
    } else {
        logger.record("LWP detached worker finishes without join", false);
    }
}

fn probe_lwp_sys_detach(logger: &mut ProbeLogger) {
    use ogc_lwp as api;
    use ogc_lwp::sys as raw_lwp;
    LWP_WORKER_RELEASE.store(false, Ordering::Release);
    LWP_DETACH_DONE.store(false, Ordering::Release);
    let before = ogc_lwp_driver::thread_cleanup_counters().detached_reaped;
    let mut raw = api::sys::LWP_THREAD_NULL;
    // SAFETY: The worker uses static state and the driver owns its stack.
    let created = unsafe {
        api::ThreadHandle::create(
            &mut raw,
            Some(probe_lwp_detached_worker),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            8192,
            64,
        )
    };
    if let Ok(thread) = created {
        let detached = raw_lwp::detach_thread(raw);
        let second = raw_lwp::detach_thread(raw);
        let join = thread.join();
        LWP_WORKER_RELEASE.store(true, Ordering::Release);
        for _ in 0..1000 {
            if LWP_DETACH_DONE.load(Ordering::Acquire) {
                break;
            }
            raw_lwp::lwp_yield_thread_abi();
        }
        for _ in 0..16 {
            raw_lwp::lwp_yield_thread_abi();
        }
        let worker_finished = LWP_DETACH_DONE.load(Ordering::Acquire);
        let mut cleanup_raw = api::sys::LWP_THREAD_NULL;
        // SAFETY: The cleanup worker takes no argument and owns its stack.
        let cleanup = unsafe {
            api::ThreadHandle::create(
                &mut cleanup_raw,
                Some(probe_lwp_detached_worker),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                8192,
                64,
            )
        };
        if let Ok(cleanup) = cleanup {
            let _ = cleanup.join();
        }
        logger.record(
            "LWP raw detached worker finishes without join",
            detached == 0
                && second != 0
                && join.is_err()
                && worker_finished
                && ogc_lwp_driver::thread_cleanup_counters().detached_reaped > before,
        );
    } else {
        logger.record("LWP raw detached worker finishes without join", false);
    }
}

unsafe extern "C" fn probe_lwp_thread_entry(arg: *mut core::ffi::c_void) -> *mut core::ffi::c_void {
    // SAFETY: The caller keeps the byte alive until the thread is joined.
    unsafe {
        *arg.cast::<u8>() = 0x6d;
    }
    arg
}

fn probe_lwp_thread_handle(logger: &mut ProbeLogger) {
    use ogc_lwp as api;
    let current = api::current_thread();
    logger.record(
        "LWP current thread handle is live",
        !current.is_null() && current.raw() == current.into_raw(),
    );
    let mut raw = api::sys::LWP_THREAD_NULL;
    let mut marker = 0u8;
    let arg = (&mut marker as *mut u8).cast();
    // SAFETY: The argument remains live until join and the driver owns the stack.
    let thread = unsafe {
        api::ThreadHandle::create(
            &mut raw,
            Some(probe_lwp_thread_entry),
            arg,
            core::ptr::null_mut(),
            8192,
            64,
        )
    };
    if let Ok(thread) = thread {
        logger.record(
            "LWP created thread returns its handle",
            !thread.is_null() && thread.raw() == raw && thread.into_raw() == raw,
        );
        let result = thread.join();
        logger.record(
            "LWP thread runs and returns its argument",
            result == Ok(arg) && marker == 0x6d,
        );
    } else {
        logger.record("LWP created thread returns its handle", false);
        logger.record("LWP thread runs and returns its argument", false);
    }
}

fn probe_lwp_driver_resources(logger: &mut ProbeLogger) {
    use ogc_lwp_driver as driver;
    // SAFETY: Allocations remain within their requested bounds and are freed once.
    unsafe {
        let first = driver::allocate_workspace(64);
        let second = driver::allocate_workspace(64);
        let allocated = !first.is_null() && !second.is_null() && first != second;
        if allocated {
            core::ptr::write_bytes(first, 0x21, 64);
            core::ptr::write_bytes(second, 0x87, 64);
            let intact = core::slice::from_raw_parts(first, 64)
                .iter()
                .all(|x| *x == 0x21)
                && core::slice::from_raw_parts(second, 64)
                    .iter()
                    .all(|x| *x == 0x87);
            logger.record(
                "LWP driver workspace preserves separate allocations",
                intact,
            );
        } else {
            logger.record("LWP driver workspace preserves separate allocations", false);
        }
        driver::release_workspace(first, 64);
        driver::release_workspace(second, 64);
        let again = driver::allocate_workspace(64);
        logger.record(
            "LWP driver workspace allocates after release",
            !again.is_null(),
        );
        driver::release_workspace(again, 64);
    }
    LWP_QUEUE_READY.store(0, Ordering::Release);
    LWP_QUEUE_WOKEN.store(0, Ordering::Release);
    let mut queue = driver::LWP_TQUEUE_NULL;
    let initialized = unsafe { driver::init_queue(&mut queue) };
    let mut raw = driver::LWP_THREAD_NULL;
    // SAFETY: The queue remains valid until it cancels the waiter.
    let worker = unsafe {
        ogc_lwp::ThreadHandle::create(
            &mut raw,
            Some(probe_lwp_driver_queue_worker),
            queue as usize as *mut core::ffi::c_void,
            core::ptr::null_mut(),
            8192,
            64,
        )
    };
    for _ in 0..1000 {
        if LWP_QUEUE_READY.load(Ordering::Acquire) == 1 {
            break;
        }
        ogc_lwp::yield_now();
    }
    for _ in 0..16 {
        ogc_lwp::yield_now();
    }
    let waiting = LWP_QUEUE_READY.load(Ordering::Acquire) == 1
        && LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 0;
    driver::close_queue(queue);
    let joined = worker.is_ok_and(|worker| worker.join().is_ok());
    logger.record(
        "LWP driver closing queue cancels waiter",
        initialized == 0
            && waiting
            && joined
            && LWP_QUEUE_WOKEN.load(Ordering::Acquire) == 0
            && driver::queue_sleep(queue) != 0,
    );
}

fn probe_lwp_sleep_ticks(logger: &mut ProbeLogger) {
    use ogc_lwp::sys as raw_lwp;
    use ogc_lwp_driver as driver;
    let ticks = driver::TICKS_PER_SECOND / 1000;
    let start = ogc_core::powerpc::read_timebase();
    driver::sleep_ticks(ticks);
    let elapsed = ogc_core::powerpc::read_timebase().wrapping_sub(start);
    logger.record("LWP driver sleep waits requested ticks", elapsed >= ticks);
    let start = ogc_core::powerpc::read_timebase();
    raw_lwp::sleep_ticks(ticks);
    let elapsed = ogc_core::powerpc::read_timebase().wrapping_sub(start);
    logger.record("LWP raw sleep waits requested ticks", elapsed >= ticks);
}

fn probe_lwp_sys_resources(logger: &mut ProbeLogger) {
    use ogc_lwp::sys as raw_lwp;
    // SAFETY: The allocations are written within their requested lengths and released once.
    unsafe {
        let first = raw_lwp::allocate_workspace(64);
        let second = raw_lwp::allocate_workspace(64);
        let allocated = !first.is_null() && !second.is_null() && first != second;
        if allocated {
            core::ptr::write_bytes(first, 0x42, 64);
            core::ptr::write_bytes(second, 0x97, 64);
            let intact = core::slice::from_raw_parts(first, 64)
                .iter()
                .all(|x| *x == 0x42)
                && core::slice::from_raw_parts(second, 64)
                    .iter()
                    .all(|x| *x == 0x97);
            logger.record("LWP workspace retains separate allocations", intact);
        } else {
            logger.record("LWP workspace retains separate allocations", false);
        }
        raw_lwp::release_workspace(first, 64);
        raw_lwp::release_workspace(second, 64);
        let again = raw_lwp::allocate_workspace(64);
        logger.record("LWP workspace allocates after release", !again.is_null());
        raw_lwp::release_workspace(again, 64);
    }
    let mut mutex = raw_lwp::LWP_MUTEX_NULL;
    let init = unsafe { raw_lwp::mutex_init(&mut mutex, 0) };
    let first = raw_lwp::mutex_try_lock(mutex);
    let second = raw_lwp::mutex_try_lock(mutex);
    logger.record(
        "LWP raw try lock reports busy",
        init == 0 && first == 0 && second == 1,
    );
    raw_lwp::mutex_unlock(mutex);
    raw_lwp::mutex_destroy(mutex);

    let mut sem = raw_lwp::LWP_SEM_NULL;
    let init = unsafe { raw_lwp::sem_init(&mut sem, 3, 4) };
    let mut count = 0;
    let read = unsafe { raw_lwp::sem_get_value(sem, &mut count) };
    logger.record(
        "LWP raw semaphore reports its count",
        init == 0 && read == 0 && count == 3,
    );
    raw_lwp::sem_destroy(sem);

    let mut queue = raw_lwp::LWP_TQUEUE_NULL;
    let init = unsafe { raw_lwp::init_queue(&mut queue) };
    raw_lwp::close_queue(queue);
    logger.record(
        "LWP raw closed queue rejects sleep",
        init == 0 && raw_lwp::thread_sleep(queue) != 0,
    );
    let mut abi_queue = raw_lwp::LWP_TQUEUE_NULL;
    let init = unsafe { raw_lwp::lwp_init_queue_abi(&mut abi_queue) };
    raw_lwp::lwp_close_queue_abi(abi_queue);
    logger.record(
        "LWP ABI closed queue rejects sleep",
        init == 0 && raw_lwp::lwp_thread_sleep_abi(abi_queue) != 0,
    );
}

fn probe_lwp_driver_mutex_cond(logger: &mut ProbeLogger) {
    use ogc_lwp_driver as driver;
    let mut mutex = driver::LWP_MUTEX_NULL;
    let initialized = unsafe { driver::init_mutex(&mut mutex, false) };
    let first = driver::mutex_try_lock(mutex);
    let second = driver::mutex_try_lock(mutex);
    logger.record(
        "LWP driver mutex rejects repeated nonrecursive lock",
        initialized == 0 && first == 0 && second == 1,
    );
    let unlocked = driver::mutex_unlock(mutex);
    let relocked = driver::mutex_try_lock(mutex);
    let unlocked_again = driver::mutex_unlock(mutex);
    logger.record(
        "LWP driver mutex can be locked after release",
        unlocked == 0 && relocked == 0 && unlocked_again == 0,
    );
    let closed = driver::close_mutex(mutex);
    logger.record(
        "LWP driver closed mutex rejects lock",
        closed == 0 && driver::mutex_try_lock(mutex) != 0,
    );

    let mut cond = driver::LWP_COND_NULL;
    let initialized = unsafe { driver::init_cond(&mut cond) };
    let broadcast = driver::cond_broadcast(cond);
    logger.record(
        "LWP driver empty condition broadcasts",
        initialized == 0 && broadcast == 0,
    );
    let closed = driver::close_cond(cond);
    logger.record(
        "LWP driver closed condition rejects broadcast",
        closed == 0 && driver::cond_broadcast(cond) != 0,
    );
}

fn probe_lwp_driver_objects(logger: &mut ProbeLogger) {
    use ogc_lwp_driver as driver;
    let mut sem = driver::LWP_SEM_NULL;
    let initialized = unsafe { driver::init_semaphore(&mut sem, 2, 3) };
    let mut value = 99;
    let read = unsafe { driver::semaphore_get_value(sem, &mut value) };
    logger.record(
        "LWP driver semaphore starts at two",
        initialized == 0 && read == 0 && value == 2,
    );
    let waited = driver::semaphore_wait(sem);
    let read = unsafe { driver::semaphore_get_value(sem, &mut value) };
    logger.record(
        "LWP driver semaphore wait decrements",
        waited == 0 && read == 0 && value == 1,
    );
    let posted = driver::semaphore_post(sem);
    let read = unsafe { driver::semaphore_get_value(sem, &mut value) };
    logger.record(
        "LWP driver semaphore post increments",
        posted == 0 && read == 0 && value == 2,
    );
    let closed = driver::close_semaphore(sem);
    logger.record(
        "LWP driver closed semaphore rejects access",
        closed == 0 && driver::semaphore_post(sem) != 0,
    );

    let mut queue = driver::MQ_BOX_NULL;
    let initialized = unsafe { driver::init_message_queue(&mut queue, 2) };
    let mut first = 11u8;
    let mut urgent = 22u8;
    let a = (&mut first as *mut u8).cast();
    let b = (&mut urgent as *mut u8).cast();
    let sent = driver::message_send(queue, a, driver::MQ_MSG_NOBLOCK);
    let jammed = driver::message_jam(queue, b, driver::MQ_MSG_NOBLOCK);
    logger.record(
        "LWP driver queue rejects overflow",
        initialized == 0
            && sent
            && jammed
            && !driver::message_send(queue, a, driver::MQ_MSG_NOBLOCK),
    );
    let mut output = core::ptr::null_mut();
    let one = unsafe { driver::message_receive(queue, &mut output, driver::MQ_MSG_NOBLOCK) }
        && output == b;
    let two = unsafe { driver::message_receive(queue, &mut output, driver::MQ_MSG_NOBLOCK) }
        && output == a;
    let empty = unsafe { driver::message_receive(queue, &mut output, driver::MQ_MSG_NOBLOCK) };
    logger.record(
        "LWP driver queue returns urgent then FIFO",
        one && two && !empty,
    );
    driver::close_message_queue(queue);
    logger.record(
        "LWP driver closed queue rejects send",
        !driver::message_send(queue, a, driver::MQ_MSG_NOBLOCK),
    );
}

struct LwpConditionProbe {
    mutex: ogc_lwp::MutexHandle,
    cond: ogc_lwp::CondVarHandle,
    ready: AtomicBool,
    awakened: AtomicBool,
}

unsafe extern "C" fn probe_lwp_condition_worker(
    arg: *mut core::ffi::c_void,
) -> *mut core::ffi::c_void {
    // SAFETY: The parent keeps the probe live until the worker is joined.
    let probe = unsafe { &*arg.cast::<LwpConditionProbe>() };
    if probe.mutex.lock().is_ok() {
        probe.ready.store(true, Ordering::Release);
        let waited = probe.cond.wait(probe.mutex);
        probe.awakened.store(waited.is_ok(), Ordering::Release);
        let _ = probe.mutex.unlock();
    }
    core::ptr::null_mut()
}

fn probe_lwp_condition_wait(logger: &mut ProbeLogger) {
    use ogc_lwp as api;
    let mut raw_mutex = api::sys::LWP_MUTEX_NULL;
    let mut raw_cond = api::sys::LWP_COND_NULL;
    let mutex = api::MutexHandle::init(&mut raw_mutex, false);
    let cond = api::CondVarHandle::init(&mut raw_cond);
    if let (Ok(mutex), Ok(cond)) = (mutex, cond) {
        let locked = mutex.lock();
        let timeout = api::TimeSpec {
            tv_sec: 0,
            tv_nsec: 1_000_000,
        };
        let result = cond.timed_wait(mutex, &timeout);
        let owned = mutex.try_lock() == Ok(false);
        let unlocked = mutex.unlock();
        logger.record(
            "LWP condition timeout reacquires mutex",
            locked.is_ok() && result == Err(116) && owned && unlocked.is_ok(),
        );

        let mut probe = LwpConditionProbe {
            mutex,
            cond,
            ready: AtomicBool::new(false),
            awakened: AtomicBool::new(false),
        };
        let mut raw_thread = api::sys::LWP_THREAD_NULL;
        // SAFETY: The probe remains live until the worker is joined.
        let worker = unsafe {
            api::ThreadHandle::create(
                &mut raw_thread,
                Some(probe_lwp_condition_worker),
                (&mut probe as *mut LwpConditionProbe).cast(),
                core::ptr::null_mut(),
                8192,
                64,
            )
        };
        for _ in 0..1000 {
            if probe.ready.load(Ordering::Acquire) {
                break;
            }
            api::yield_now();
        }
        for _ in 0..16 {
            api::yield_now();
        }
        let waiting =
            probe.ready.load(Ordering::Acquire) && !probe.awakened.load(Ordering::Acquire);
        let signaled = cond.signal();
        for _ in 0..1000 {
            if probe.awakened.load(Ordering::Acquire) {
                break;
            }
            api::yield_now();
        }
        let awakened = probe.awakened.load(Ordering::Acquire);
        if !awakened {
            let _ = cond.broadcast();
        }
        let joined = worker.is_ok_and(|worker| worker.join().is_ok());
        logger.record(
            "LWP condition signal wakes waiting worker",
            waiting && signaled.is_ok() && awakened && joined,
        );
        let _ = cond.destroy();
        let _ = mutex.destroy();
    } else {
        logger.record("LWP condition timeout reacquires mutex", false);
        logger.record("LWP condition signal wakes waiting worker", false);
    }
}

fn probe_lwp_sync_handles(logger: &mut ProbeLogger) {
    use ogc_lwp as api;
    let mut raw_mutex = api::sys::LWP_MUTEX_NULL;
    let mutex = api::MutexHandle::init(&mut raw_mutex, false);
    if let Ok(mutex) = mutex {
        logger.record(
            "LWP mutex handle retains initialized raw value",
            raw_mutex != api::sys::LWP_MUTEX_NULL && mutex.raw() == raw_mutex,
        );
        logger.record("LWP mutex handle closes", mutex.destroy().is_ok());
    } else {
        logger.record("LWP mutex handle retains initialized raw value", false);
        logger.record("LWP mutex handle closes", false);
    }
    let mut raw_queue = 0;
    let queue = api::QueueHandle::init(&mut raw_queue);
    if let Ok(queue) = queue {
        logger.record(
            "LWP queue handle retains output",
            queue.raw() == raw_queue && queue.into_raw() == raw_queue,
        );
        queue.signal();
        queue.broadcast();
        queue.close();
    } else {
        logger.record("LWP queue handle retains output", false);
    }
    let mut raw_cond = 0;
    let cond = api::CondVarHandle::init(&mut raw_cond);
    if let Ok(cond) = cond {
        logger.record(
            "LWP condition handle retains output",
            cond.raw() == raw_cond,
        );
        logger.record(
            "LWP condition signal and broadcast succeed",
            cond.signal().is_ok() && cond.broadcast().is_ok(),
        );
        logger.record("LWP condition destroy succeeds", cond.destroy().is_ok());
    } else {
        logger.record("LWP condition handle retains output", false);
        logger.record("LWP condition signal and broadcast succeed", false);
        logger.record("LWP condition destroy succeeds", false);
    }
    let mut raw_sem = 0;
    let sem = api::SemaphoreHandle::init(&mut raw_sem, 1, 2);
    if let Ok(sem) = sem {
        logger.record(
            "LWP semaphore handle retains output",
            sem.raw() == raw_sem && sem.get_value() == Ok(1),
        );
        logger.record("LWP semaphore destroy succeeds", sem.destroy().is_ok());
    } else {
        logger.record("LWP semaphore handle retains output", false);
        logger.record("LWP semaphore destroy succeeds", false);
    }
}

fn probe_lwp_message_queue(logger: &mut ProbeLogger) {
    use ogc_lwp as lwp_api;
    let mut raw = lwp_api::sys::MQ_BOX_NULL;
    let initialized = lwp_api::MessageQueueHandle::init(&mut raw, 2);
    if let Ok(queue) = initialized {
        logger.record(
            "LWP message queue handle matches initialized queue",
            queue.raw() == raw && raw != lwp_api::sys::MQ_BOX_NULL,
        );
        let mut first = 0x17u8;
        let mut urgent = 0x82u8;
        let mut extra = 0x44u8;
        let first_ptr = (&mut first as *mut u8).cast();
        let urgent_ptr = (&mut urgent as *mut u8).cast();
        let extra_ptr = (&mut extra as *mut u8).cast();
        // SAFETY: The message storage remains live until the queue is drained.
        let sent = unsafe { queue.send(first_ptr, false) };
        let jammed = unsafe { queue.jam(urgent_ptr, false) };
        let full = unsafe { queue.send(extra_ptr, false) };
        logger.record(
            "LWP message queue rejects send when full",
            sent && jammed && !full,
        );
        let one = queue.receive(false);
        let two = queue.receive(false);
        let empty = queue.receive(false);
        logger.record(
            "LWP message queue returns urgent before FIFO and reports empty",
            one == Some(urgent_ptr) && two == Some(first_ptr) && empty.is_none(),
        );
        queue.close();
        let closed = unsafe { queue.send(extra_ptr, false) };
        logger.record("LWP closed message queue rejects send", !closed);
    } else {
        logger.record("LWP message queue handle matches initialized queue", false);
        logger.record("LWP message queue rejects send when full", false);
        logger.record(
            "LWP message queue returns urgent before FIFO and reports empty",
            false,
        );
        logger.record("LWP closed message queue rejects send", false);
    }
}

#[cfg(feature = "dolphin-automation")]
fn probe_owned_tcp_service(logger: &mut ProbeLogger) {
    use raw_network::std_net as service;
    logger.report_step("Owned TCP service");
    let numeric = service::lookup(b"127.0.0.1");
    let empty = service::lookup(b"");
    let embedded_nul = service::lookup(b"host\0name");
    logger.record(
        "Owned resolver returns loopback and rejects invalid names",
        numeric.is_ok_and(|ips| ips == [0x7f00_0001]) && empty.is_err() && embedded_nul.is_err(),
    );
    let before = service::snapshot();
    let listener = service::Socket::bind(0x7f00_0001, 0, false, owned_network_clock);
    if let Ok(listener) = listener {
        let listen_address = listener.address(false);
        let client = match listen_address {
            Ok((ip, port)) if ip == 0x7f00_0001 && port != 0 => {
                service::Socket::connect(ip, port, owned_network_clock)
            }
            _ => Err(service::NetError::local(22)),
        };
        if let Ok(client) = client {
            let accepted = listener.accept();
            if let Ok((accepted, peer_ip, peer_port)) = accepted {
                let receive_timeout = accepted
                    .set_timeout(false, Some(core::time::Duration::from_secs(3)))
                    .is_ok();
                let client_address = client.address(false);
                let peer = accepted.address(true);
                logger.record(
                    "Owned TCP connect and accept match peer addresses",
                    client_address == Ok((peer_ip, peer_port))
                        && peer_ip == 0x7f00_0001
                        && peer_port != 0
                        && peer == client_address,
                );
                let value = b"owned TCP\0\xff";
                let sent = client.send(value, None);
                let mut output = [0xa5u8; 32];
                let received = if receive_timeout && sent == Ok(value.len()) {
                    accepted.receive(&mut output, false, false)
                } else {
                    Err(service::NetError::local(5))
                };
                logger.record(
                    "Owned TCP connection transfers bytes",
                    received == Ok((value.len(), None))
                        && output[..value.len()] == *value
                        && output[value.len()..].iter().all(|byte| *byte == 0xa5),
                );
                let shutdown = client.shutdown(1);
                let eof = if shutdown.is_ok() {
                    accepted.receive(&mut output, false, false)
                } else {
                    Err(service::NetError::local(5))
                };
                logger.record(
                    "Owned TCP shutdown delivers EOF",
                    shutdown.is_ok() && eof == Ok((0, None)),
                );
                let rejected = client.shutdown(3).is_err();
                logger.record("Owned TCP rejects invalid shutdown mode", rejected);
                let close_accepted = accepted.release();
                let close_client = client.release();
                let close_listener = listener.release();
                let after = service::snapshot();
                let deinit = raw_network::net_deinit();
                logger.record(
                    "Owned TCP closes all sockets",
                    close_accepted.is_ok()
                        && close_client.is_ok()
                        && close_listener.is_ok()
                        && after.live_sockets == before.live_sockets
                        && after.close_failures == before.close_failures
                        && deinit == 0,
                );
                return;
            }
        }
    }
    logger.record("Owned TCP connect and accept match peer addresses", false);
    logger.record("Owned TCP connection transfers bytes", false);
    logger.record("Owned TCP shutdown delivers EOF", false);
    logger.record("Owned TCP rejects invalid shutdown mode", false);
    logger.record("Owned TCP closes all sockets", false);
    logger.note_i32("Owned TCP cleanup result", raw_network::net_deinit());
}

#[cfg(feature = "dolphin-automation")]
fn owned_network_clock() -> Result<core::time::Duration, raw_network::std_net::NetError> {
    let ticks = ogc_core::powerpc::read_timebase();
    Ok(core::time::Duration::from_millis(
        ticks.saturating_mul(1000) / lwp::TICKS_PER_SECOND,
    ))
}

#[cfg(feature = "dolphin-automation")]
fn probe_owned_udp_service(logger: &mut ProbeLogger) {
    use core::time::Duration;
    use raw_network::std_net as service;
    logger.report_step("Owned UDP service");
    let initialized = service::initialize(false);
    logger.record(
        "Owned UDP service initializes",
        initialized.is_ok() && raw_network::net_get_status() == 0,
    );
    let before = service::snapshot();
    let mut request_handle = 0u8;
    let handle = core::ptr::addr_of_mut!(request_handle).cast::<core::ffi::c_void>();
    let request = service::NetRequest::new(7, handle);
    logger.record(
        "Owned network request constructor initializes ABI fields",
        request.operation == 7
            && request.handle == handle
            && request.data.is_null()
            && request.length == 0
            && request.ip == 0
            && request.port == 0
            && request.flags == 0
            && request.seconds == 0
            && request.nanos == 0,
    );
    let sender = service::Socket::bind(0x7f00_0001, 0, true, owned_network_clock);
    let receiver = service::Socket::bind(0x7f00_0001, 0, true, owned_network_clock);
    if let (Ok(sender), Ok(receiver)) = (sender, receiver) {
        let sender_address = sender.address(false);
        let receiver_address = receiver.address(false);
        let live = service::snapshot();
        let addresses_ok = matches!((sender_address, receiver_address), (Ok((0x7f00_0001, a)), Ok((0x7f00_0001, b))) if a != 0 && b != 0 && a != b);
        logger.record(
            "Owned UDP binds distinct loopback sockets",
            addresses_ok && live.live_sockets == before.live_sockets + 2,
        );
        let invalid_set_option = sender.set_option(0xffff, 0x7fff, 1).is_err();
        logger.record(
            "Owned network set option rejects unsupported options locally",
            invalid_set_option,
        );
        let invalid_bool_option = receiver.bool_option(0xffff, 0x7fff).is_err();
        logger.record(
            "Owned network boolean option rejects unsupported options locally",
            invalid_bool_option,
        );
        let local_error = service::NetError::local(22);
        logger.record(
            "Owned network local error preserves its errno domain",
            local_error.domain == 3 && local_error.code == 22 && local_error.errno() == 22,
        );
        let retryable_error = service::NetError {
            domain: 1,
            code: -6,
        };
        let socket_error = service::NetError {
            domain: 1,
            code: -5,
        };
        let ipc_error = service::NetError {
            domain: 2,
            code: -6,
        };
        logger.record(
            "Owned network retry classification uses IOS socket errors",
            retryable_error.retryable() && !socket_error.retryable() && !ipc_error.retryable(),
        );
        let timeout = Duration::from_secs(3);
        let timeout_ok = receiver.set_timeout(false, Some(timeout)).is_ok()
            && receiver.timeout(false) == Ok(Some(timeout))
            && receiver.set_timeout(true, Some(Duration::ZERO)).is_err();
        logger.record("Owned UDP timeout state validates values", timeout_ok);
        let nonblock_set = receiver.set_nonblocking(true).is_ok();
        let mut bytes = [0xa5u8; 32];
        let empty = receiver.receive(&mut bytes, false, true);
        let nonblock_clear = receiver.set_nonblocking(false).is_ok();
        logger.record(
            "Owned UDP nonblocking empty receive preserves bytes",
            nonblock_set && empty.is_err() && bytes == [0xa5; 32] && nonblock_clear,
        );
        let payload = [0x12u8, 0, 0xfe, 0x80, 0x44];
        let sent = receiver_address
            .is_ok_and(|destination| sender.send(&payload, Some(destination)) == Ok(payload.len()));
        let received = if sent {
            receiver.receive(&mut bytes, false, true)
        } else {
            Err(service::NetError::local(5))
        };
        let source_ok = matches!(received, Ok((5, Some(source))) if Ok(source) == sender_address);
        logger.record(
            "Owned UDP addressed transfer preserves payload and source",
            sent && source_ok && bytes[..5] == payload && bytes[5..] == [0xa5; 27],
        );
        let connected =
            receiver_address.is_ok_and(|(ip, port)| sender.udp_connect(ip, port).is_ok());
        let payload = b"owned connected";
        let sent = connected && sender.send(payload, None) == Ok(payload.len());
        bytes.fill(0xa5);
        let received = if sent {
            receiver.receive(&mut bytes, false, false)
        } else {
            Err(service::NetError::local(5))
        };
        logger.record(
            "Owned UDP connected transfer preserves payload",
            sent && received == Ok((payload.len(), None))
                && bytes[..payload.len()] == *payload
                && bytes[payload.len()..].iter().all(|byte| *byte == 0xa5),
        );
        let busy = raw_network::net_deinit();
        let sender_closed = sender.release();
        let receiver_closed = receiver.release();
        let after = service::snapshot();
        let closed = raw_network::net_deinit();
        logger.record(
            "Owned UDP releases leases and closes sockets",
            busy == -16
                && sender_closed.is_ok()
                && receiver_closed.is_ok()
                && after.live_sockets == before.live_sockets
                && after.close_failures == before.close_failures
                && closed == 0
                && raw_network::net_get_status() == -100,
        );
    } else {
        logger.record("Owned UDP binds distinct loopback sockets", false);
        logger.record("Owned UDP timeout state validates values", false);
        logger.record("Owned UDP nonblocking empty receive preserves bytes", false);
        logger.record(
            "Owned UDP addressed transfer preserves payload and source",
            false,
        );
        logger.record("Owned UDP connected transfer preserves payload", false);
        logger.record("Owned UDP releases leases and closes sockets", false);
        logger.note_i32("Owned UDP cleanup result", raw_network::net_deinit());
    }
}

#[cfg(feature = "dolphin-automation")]
static NETWORK_ASYNC_COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static NETWORK_ASYNC_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);
#[cfg(feature = "dolphin-automation")]
static NETWORK_ASYNC_USERDATA: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn network_async_callback(result: i32, userdata: *mut core::ffi::c_void) -> i32 {
    NETWORK_ASYNC_RESULT.store(result, Ordering::Relaxed);
    NETWORK_ASYNC_USERDATA.store(userdata as usize as u32, Ordering::Relaxed);
    NETWORK_ASYNC_COUNT.fetch_add(1, Ordering::Release);
    0
}

#[cfg(feature = "dolphin-automation")]
fn probe_async_network_init(logger: &mut ProbeLogger) {
    use ogc_network as net;
    use raw_network as raw;
    const TOKEN: usize = 0x1248;
    for wrapper in [false, true] {
        NETWORK_ASYNC_COUNT.store(0, Ordering::Relaxed);
        NETWORK_ASYNC_RESULT.store(i32::MIN, Ordering::Relaxed);
        NETWORK_ASYNC_USERDATA.store(0, Ordering::Relaxed);
        let start = if wrapper {
            unsafe {
                net::init_async(
                    Some(network_async_callback),
                    TOKEN as *mut core::ffi::c_void,
                )
            }
        } else {
            unsafe {
                raw::net_init_async(
                    Some(network_async_callback),
                    TOKEN as *mut core::ffi::c_void,
                )
            }
        };
        for _ in 0..1000 {
            if NETWORK_ASYNC_COUNT.load(Ordering::Acquire) != 0 {
                break;
            }
            lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
        }
        let completed = start == 0
            && NETWORK_ASYNC_COUNT.load(Ordering::Acquire) == 1
            && NETWORK_ASYNC_RESULT.load(Ordering::Relaxed) == 0
            && NETWORK_ASYNC_USERDATA.load(Ordering::Relaxed) == TOKEN as u32
            && raw::net_get_status() == 0;
        let socket = if completed {
            raw::net_socket(raw::PF_INET, raw::SOCK_DGRAM, 0)
        } else {
            -1
        };
        let closed = socket >= 0 && raw::net_close(socket) == 0;
        let deinit = raw::net_deinit();
        let passed = completed && closed && deinit == 0 && raw::net_get_status() == -100;
        logger.record(
            if wrapper {
                "Network wrapper asynchronous initialization completes"
            } else {
                "Raw network asynchronous initialization completes"
            },
            passed,
        );
    }
}

fn probe_network_error_conversion(logger: &mut ProbeLogger) {
    use ogc_network as net;
    use ogc_network_sys as raw;
    logger.record(
        "Network error conversion preserves nonnegative results",
        raw::_net_convert_error(0) == 0
            && raw::_net_convert_error(17) == 17
            && net::convert_error(17) == 17,
    );
    logger.record(
        "Network error conversion maps IOS errors",
        raw::_net_convert_error(-3) == -112
            && raw::_net_convert_error(-6) == -11
            && raw::_net_convert_error(-28) == -22
            && net::convert_error(-3) == -112,
    );
    logger.record(
        "Network error conversion offsets unknown values",
        raw::_net_convert_error(-78) == -10078 && net::convert_error(-100) == -10100,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_si_polling_registers(logger: &mut ProbeLogger) {
    use ogc_si as si;
    use ogc_si::sys as raw_si;
    logger.report_step("SI polling and command registers");
    let base = if ogc_core::powerpc::hollywood_revision() == 0 {
        0xcc00_6400usize
    } else {
        0xcd00_6400usize
    };
    let poll_reg = (base + 12 * 4) as *const u32;
    let command_reg = (base + 9 * 4) as *const u32;
    let saved_irq = ogc_irq::irq_disable();
    // SAFETY: SI is initialized, interrupts are masked, and these are readable SI registers.
    let original_poll = unsafe { core::ptr::read_volatile(poll_reg) };
    let original_command = unsafe { core::ptr::read_volatile(command_reg) };
    si::set_xy(0x155, 0x46);
    let xy = unsafe { core::ptr::read_volatile(poll_reg) };
    raw_si::set_xy(0x2aa, 0x79);
    let raw_xy = unsafe { core::ptr::read_volatile(poll_reg) };
    si::disable_polling(0x1000_0000);
    si::enable_polling(0x1000_0000);
    let enabled = unsafe { core::ptr::read_volatile(poll_reg) };
    si::disable_polling(0x1000_0000);
    let disabled = unsafe { core::ptr::read_volatile(poll_reg) };
    raw_si::enable_polling(0x1000_0000);
    let raw_enabled = unsafe { core::ptr::read_volatile(poll_reg) };
    raw_si::disable_polling(0x1000_0000);
    let raw_disabled = unsafe { core::ptr::read_volatile(poll_reg) };
    si::set_command(3, 0x1234_5678);
    let command = unsafe { core::ptr::read_volatile(command_reg) };
    raw_si::set_command(3, 0x89ab_cdef);
    let raw_command = unsafe { core::ptr::read_volatile(command_reg) };
    raw_si::set_command(3, original_command);
    si::set_xy(
        ((original_poll >> 16) & 0x3ff) as u16,
        ((original_poll >> 8) & 0xff) as u8,
    );
    si::enable_polling(0x1000_0000 | ((original_poll & 1) << 24));
    if original_poll & 0x10 == 0 {
        si::disable_polling(0x1000_0000);
    }
    let restored_poll = unsafe { core::ptr::read_volatile(poll_reg) };
    let restored_command = unsafe { core::ptr::read_volatile(command_reg) };
    ogc_irq::irq_restore(saved_irq);
    si::transfer_commands();
    let transfer_status = si::sync();
    // SAFETY: SI was initialized, and the completed transfer status is read
    // after SI_Sync has waited for the hardware transfer-start bit to clear.
    let transfer_idle = unsafe { core::ptr::read_volatile((base + 13 * 4) as *const u32) } & 1 == 0
        && si::busy() == 0;
    logger.record(
        "SI wrapper sets polling coordinates",
        xy & 0x03ff_ff00 == 0x0155_4600 && xy & !0x03ff_ff00 == original_poll & !0x03ff_ff00,
    );
    logger.record(
        "SI raw sets polling coordinates",
        raw_xy & 0x03ff_ff00 == 0x02aa_7900
            && raw_xy & !0x03ff_ff00 == original_poll & !0x03ff_ff00,
    );
    logger.record(
        "SI wrapper enables and disables polling",
        enabled & 0x10 != 0 && disabled & 0x10 == 0,
    );
    logger.record(
        "SI raw enables and disables polling",
        raw_enabled & 0x10 != 0 && raw_disabled & 0x10 == 0,
    );
    logger.record("SI wrapper writes channel command", command == 0x1234_5678);
    logger.record("SI raw writes channel command", raw_command == 0x89ab_cdef);
    logger.record(
        "SI polling and command registers restored",
        restored_poll == original_poll && restored_command == original_command,
    );
    logger.note_hex32("SI direct transfer command status", transfer_status);
    logger.record("SI direct transfer command syncs to idle", transfer_idle);
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn probe_si_polling_handler(_: u32, _: *mut core::ffi::c_void) {}

#[cfg(feature = "dolphin-automation")]
fn probe_si_sampling_rates(logger: &mut ProbeLogger) {
    use ogc_si as si;
    use ogc_si::sys as raw_si;
    logger.report_step("SI sampling rate configuration");
    let base = if ogc_core::powerpc::hollywood_revision() == 0 {
        0xcc00_6400usize
    } else {
        0xcd00_6400usize
    };
    let poll = (base + 12 * 4) as *const u32;
    let video_control = (0xcc00_2000usize + 54 * 2) as *const u16;
    let pal = ogc_video::get_current_tv_mode() == 1;
    let saved_irq = ogc_irq::irq_disable();
    // SAFETY: The initialized SI registers are read while interrupts are masked.
    let original = unsafe { core::ptr::read_volatile(poll) };
    let multiplier = if unsafe { core::ptr::read_volatile(video_control) } & 1 != 0 {
        2
    } else {
        1
    };
    let xy = |line: u32, count: u32| ((line * multiplier) << 16) | (count << 8);
    let original_xy = if pal { xy(0x128, 2) } else { xy(0xf6, 2) };
    if original & 0x03ff_ff00 != original_xy {
        ogc_irq::irq_restore(saved_irq);
        logger.record("SI sampling fixture starts at rate zero", false);
        return;
    }
    let rate1 = if pal { xy(15, 21) } else { xy(15, 18) };
    let rate11 = if pal { xy(156, 2) } else { xy(131, 2) };
    si::set_sampling_rate(1);
    let set = unsafe { core::ptr::read_volatile(poll) };
    si::set_xy(7, 7);
    si::refresh_sampling_rate();
    let refreshed = unsafe { core::ptr::read_volatile(poll) };
    raw_si::set_sampling_rate(u32::MAX);
    let raw_set = unsafe { core::ptr::read_volatile(poll) };
    raw_si::set_xy(9, 9);
    raw_si::refresh_sampling_rate();
    let raw_refreshed = unsafe { core::ptr::read_volatile(poll) };
    si::set_sampling_rate(0);
    let restored = unsafe { core::ptr::read_volatile(poll) };
    ogc_irq::irq_restore(saved_irq);
    logger.record(
        "SI wrapper sets sampling rate one",
        set & 0x03ff_ff00 == rate1 && set & !0x03ff_ff00 == original & !0x03ff_ff00,
    );
    logger.record(
        "SI wrapper refresh restores selected sampling rate",
        refreshed == set,
    );
    logger.record(
        "SI raw clamps and sets sampling rate",
        raw_set & 0x03ff_ff00 == rate11 && raw_set & !0x03ff_ff00 == original & !0x03ff_ff00,
    );
    logger.record(
        "SI raw refresh restores selected sampling rate",
        raw_refreshed == raw_set,
    );
    logger.record("SI sampling rate fixture restored", restored == original);
    let wait_for_retrace = || {
        ogc_video::wait_vsync_timeout_us(200_000) && ogc_video::wait_vsync_timeout_us(200_000)
    };
    si::set_xy(7, 7);
    let retraced = wait_for_retrace();
    let unflushed = unsafe { core::ptr::read_volatile(poll) };
    ogc_video::flush();
    let empty_flushed = wait_for_retrace();
    let after_empty_flush = unsafe { core::ptr::read_volatile(poll) };
    logger.record(
        "SI sampling ignores retraces without a VI flush",
        retraced && unflushed & 0x03ff_ff00 == (7 << 16) | (7 << 8),
    );
    logger.record(
        "SI sampling refreshes after an empty VI flush",
        empty_flushed && after_empty_flush == original,
    );
    let mut original_mode = ogc_video::sys::TV_NTSC_480_INT_DF;
    unsafe { ogc_video::get_preferred_mode(&mut original_mode) };
    let mut progressive_mode = ogc_video::sys::TV_NTSC_480_PROG;
    // Prove configure is staged and a committed mode refresh uses its SI rate.
    si::set_xy(7, 7);
    unsafe { ogc_video::configure(&mut progressive_mode) };
    let staged = unsafe { core::ptr::read_volatile(poll) };
    ogc_video::flush();
    let committed = wait_for_retrace();
    let actual = unsafe { core::ptr::read_volatile(poll) };
    let progressive = unsafe { core::ptr::read_volatile(video_control) } & 1 != 0;
    unsafe { ogc_video::configure(&mut original_mode) };
    ogc_video::flush();
    let restored = wait_for_retrace();
    let expected = ((0xf6 * 2) << 16) | (2 << 8);
    logger.record(
        "SI sampling uses the new rate after the VI mode commit",
        staged & 0x03ff_ff00 == (7 << 16) | (7 << 8)
            && committed
            && progressive
            && actual & 0x03ff_ff00 == expected
            && restored,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_si_polling_handlers_and_transfer(logger: &mut ProbeLogger) {
    use ogc_si as si;
    use ogc_si::sys as raw_si;
    logger.report_step("SI polling handlers and transfers");
    let base = if ogc_core::powerpc::hollywood_revision() == 0 {
        0xcc00_6400usize
    } else {
        0xcd00_6400usize
    };
    let control = (base + 13 * 4) as *const u32;
    let saved_irq = ogc_irq::irq_disable();
    let original_interrupt = unsafe { core::ptr::read_volatile(control) } & (1 << 27) != 0;
    let previous = si::enable_polling_interrupt(0);
    let disabled = unsafe { core::ptr::read_volatile(control) } & (1 << 27) == 0;
    let before_enable = si::enable_polling_interrupt(1);
    let enabled = unsafe { core::ptr::read_volatile(control) } & (1 << 27) != 0;
    let raw_previous = raw_si::enable_polling_interrupt(0);
    let raw_disabled = unsafe { core::ptr::read_volatile(control) } & (1 << 27) == 0;
    let raw_before_enable = raw_si::enable_polling_interrupt(1);
    let raw_enabled = unsafe { core::ptr::read_volatile(control) } & (1 << 27) != 0;
    let handler =
        Some(probe_si_polling_handler as unsafe extern "C" fn(u32, *mut core::ffi::c_void));
    let registered = si::register_polling_handler(handler);
    let duplicate = si::register_polling_handler(handler);
    let removed = si::unregister_polling_handler(handler);
    let removed_again = si::unregister_polling_handler(handler);
    let raw_registered = raw_si::register_polling_handler(handler);
    let raw_duplicate = raw_si::register_polling_handler(handler);
    let raw_removed = raw_si::unregister_polling_handler(handler);
    let raw_removed_again = raw_si::unregister_polling_handler(handler);
    raw_si::enable_polling_interrupt(i32::from(original_interrupt));
    let restored =
        (unsafe { core::ptr::read_volatile(control) } & (1 << 27) != 0) == original_interrupt;

    let output = 0u32;
    let mut input = 0xa5a5_a5a5u32;
    // SAFETY: The aligned words remain live while interrupts are masked until sync completes.
    let submit = unsafe {
        si::transfer(
            3,
            (&output as *const u32).cast(),
            1,
            (&mut input as *mut u32).cast(),
            3,
            None,
            0,
        )
    };
    let busy = si::busy();
    si::init();
    let busy_after_wrapper_init = si::busy();
    raw_si::init();
    let busy_after_raw_init = raw_si::busy();
    let result = si::sync();
    let idle = si::busy();
    let mut raw_input = 0xa5a5_a5a5u32;
    // SAFETY: The aligned words remain live until raw sync completes.
    let raw_submit = unsafe {
        raw_si::transfer(
            3,
            (&output as *const u32).cast(),
            1,
            (&mut raw_input as *mut u32).cast(),
            3,
            None,
            0,
        )
    };
    let raw_busy = raw_si::busy();
    let raw_result = raw_si::sync();
    let raw_idle = raw_si::busy();
    ogc_irq::irq_restore(saved_irq);

    logger.record(
        "SI wrapper polling interrupt changes and reports previous state",
        previous == u32::from(original_interrupt) && disabled && before_enable == 0 && enabled,
    );
    logger.record(
        "SI raw polling interrupt changes and reports previous state",
        raw_previous == 1 && raw_disabled && raw_before_enable == 0 && raw_enabled && restored,
    );
    logger.record(
        "SI wrapper polling handler registration and removal",
        registered == 1 && duplicate == 1 && removed == 1 && removed_again == 0,
    );
    logger.record(
        "SI raw polling handler registration and removal",
        raw_registered == 1 && raw_duplicate == 1 && raw_removed == 1 && raw_removed_again == 0,
    );
    logger.record(
        "SI repeated initialization preserves an active transfer",
        submit == 1
            && busy == 1
            && busy_after_wrapper_init == 1
            && busy_after_raw_init == 1
            && result == si::SI_ERROR_NO_RESPONSE
            && idle == 0
            && input & 0xff == 0xa5,
    );
    logger.record(
        "SI wrapper transfer reports no controller and clears busy",
        submit == 1
            && busy == 1
            && result == si::SI_ERROR_NO_RESPONSE
            && idle == 0
            && input & 0xff == 0xa5,
    );
    logger.record(
        "SI raw transfer reports no controller and clears busy",
        raw_submit == 1
            && raw_busy == 1
            && raw_result == si::SI_ERROR_NO_RESPONSE
            && raw_idle == 0
            && raw_input & 0xff == 0xa5,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_si_wireless_id_completion(logger: &mut ProbeLogger) {
    use ogc_si as si;
    use ogc_si::sys as raw_si;

    const CHANNEL: u32 = 2;
    let old_id = system::get_wireless_id(CHANNEL);
    SI_WIRELESS_GET_CHANNEL.store(u32::MAX, Ordering::Release);
    SI_WIRELESS_SET_CHANNEL.store(u32::MAX, Ordering::Release);
    SI_WIRELESS_SET_ID.store(u32::MAX, Ordering::Release);
    SI_WIRELESS_SET_CALLS.store(0, Ordering::Release);
    SI_TYPE_CALLBACK_COUNT.store(0, Ordering::Release);
    SI_TYPE_CALLBACK_CHANNEL.store(-1, Ordering::Release);
    SI_TYPE_CALLBACK_VALUE.store(0, Ordering::Release);
    // SAFETY: These callbacks accept all valid SI channels and delegate access
    // to the production SRAM getter and setter. Their atomics record arguments.
    let previous_accessors = unsafe {
        raw_si::swap_wireless_id_accessors(Some((
            probe_si_wireless_id_getter,
            probe_si_wireless_id_setter,
        )))
    };
    system::set_wireless_id(CHANNEL, 0);

    let discovered_type = si::SI_GC_WAVEBIRD | 0x0042_3100;
    let steps = [
        raw_si::SiFaultStep::new(
            raw_si::SI_FAULT_OPERATION_TRANSFER,
            CHANNEL as i32,
            0x00,
            0,
            raw_si::SI_FAULT_HOLD,
            0,
            (3, [0x8b, 0x52, 0x31, 0, 0, 0, 0, 0, 0, 0]),
        ),
        raw_si::SiFaultStep::new(
            raw_si::SI_FAULT_OPERATION_TRANSFER,
            CHANNEL as i32,
            0x4e,
            0,
            raw_si::SI_FAULT_HOLD,
            0,
            (3, [0x8b, 0x52, 0x31, 0, 0, 0, 0, 0, 0, 0]),
        ),
    ];
    let installed = raw_si::si_fault_install(&steps);
    let query_result = si::get_type_async(CHANNEL as i32, Some(probe_si_type_callback));
    let queued_before_completion = SI_TYPE_CALLBACK_COUNT.load(Ordering::Acquire) == 0;
    let first_released = raw_si::si_fault_release(CHANNEL as i32) == 1;
    let callback_waited_for_handshake = SI_TYPE_CALLBACK_COUNT.load(Ordering::Acquire) == 0;
    let second_released = raw_si::si_fault_release(CHANNEL as i32) == 1;
    let expected_id = ((raw_si::SI_WIRELESS_FIX_ID
        | (discovered_type & raw_si::SI_WIRELESS_TYPE_ID))
        >> 8) as u16;
    let fault_report = raw_si::si_fault_report();
    let getter_called_for_channel = SI_WIRELESS_GET_CHANNEL.load(Ordering::Acquire) == CHANNEL;
    let setter_called_with_expected_id = SI_WIRELESS_SET_CALLS.load(Ordering::Acquire) >= 1
        && SI_WIRELESS_SET_CHANNEL.load(Ordering::Acquire) == CHANNEL
        && SI_WIRELESS_SET_ID.load(Ordering::Acquire) == u32::from(expected_id);
    logger.note(&alloc::format!(
        "SI wireless completion query={query_result:#x} expected_id={expected_id:#x} get_channel={} set_channel={} set_id={:#x} set_calls={} fault_installed={} fault_consumed={} fault_unmatched={} fault_held={}",
        SI_WIRELESS_GET_CHANNEL.load(Ordering::Acquire),
        SI_WIRELESS_SET_CHANNEL.load(Ordering::Acquire),
        SI_WIRELESS_SET_ID.load(Ordering::Acquire),
        SI_WIRELESS_SET_CALLS.load(Ordering::Acquire),
        fault_report.installed,
        fault_report.consumed,
        fault_report.unmatched_operations,
        fault_report.held_operations,
    ));
    raw_si::si_fault_clear();
    let new_id = system::get_wireless_id(CHANNEL);
    system::set_wireless_id(CHANNEL, old_id);
    // SAFETY: The previous callbacks were already registered by system startup.
    unsafe { raw_si::swap_wireless_id_accessors(previous_accessors) };

    logger.record(
        "SI wireless type completion calls registered SRAM accessors",
        installed == 2
            && query_result == si::SI_ERROR_BUSY
            && queued_before_completion
            && first_released
            && callback_waited_for_handshake
            && second_released
            && SI_TYPE_CALLBACK_COUNT.load(Ordering::Acquire) == 1
            && SI_TYPE_CALLBACK_CHANNEL.load(Ordering::Acquire) == CHANNEL as i32
            && SI_TYPE_CALLBACK_VALUE.load(Ordering::Acquire) == discovered_type
            && getter_called_for_channel
            && setter_called_with_expected_id
            && new_id == expected_id
            && fault_report.installed == 2
            && fault_report.consumed == 2
            // The public async query has no scripted type-level override.
            && fault_report.unmatched_operations == 1
            && fault_report.dropped_steps == 0
            && fault_report.held_operations == 0
            && system::get_wireless_id(CHANNEL) == old_id,
    );
}

fn probe_si_raw_queries(logger: &mut ProbeLogger) {
    use ogc_si::sys as raw_si;
    logger.record(
        "SI raw decodes known device and errors",
        raw_si::decode_type(0x0900_0000) == 0x0900_0000
            && raw_si::decode_type(0x0004_0000) == 0x0004_0000
            && raw_si::decode_type(8) == 8
            && raw_si::decode_type(1) == 0x40,
    );
    let mut words = [0x1234_5678u32, 0x8765_4321];
    let mut valid = true;
    for channel in [-1, 4] {
        // SAFETY: The two-word output buffer is writable and remains live.
        let response = unsafe { raw_si::get_response(channel, words.as_mut_ptr().cast()) };
        valid &= raw_si::is_chan_busy(channel) == 0
            && raw_si::get_status(channel) == 0
            && raw_si::get_response_raw(channel) == 0
            && response == 0
            && words == [0x1234_5678, 0x8765_4321]
            && raw_si::debug_last_response(channel).is_none()
            && raw_si::get_command(channel) == 0
            && raw_si::get_type(channel) == 0x40
            && raw_si::get_type_async(channel, None) == 0x40
            && raw_si::probe(channel) == 0x80;
    }
    logger.record(
        "SI raw rejects invalid channels without output writes",
        valid,
    );
}

fn probe_si_queries(logger: &mut ProbeLogger) {
    use ogc_si as si;
    logger.record(
        "SI decodes controller and error types",
        si::decode_type(0x0900_0000) == 0x0900_0000
            && si::decode_type(0x0500_0000) == 0x0500_0000
            && si::decode_type(8) == 8
            && si::decode_type(1) == 0x40
            && si::decode_type(0x20) == 0x80,
    );
    let mut words = [0x1234_5678u32, 0x8765_4321];
    let mut valid = true;
    for channel in [-1, 4] {
        let response = unsafe { si::get_response(channel, words.as_mut_ptr().cast()) };
        valid &= si::is_chan_busy(channel) == 0
            && si::get_status(channel) == 0
            && si::get_response_raw(channel) == 0
            && response == 0
            && words == [0x1234_5678, 0x8765_4321]
            && si::get_command(channel) == 0
            && si::get_type(channel) == 0x40
            && si::get_type_async(channel, None) == 0x40
            && si::probe(channel) == 0x80;
    }
    logger.record("SI rejects channels outside zero through three", valid);
}

unsafe extern "C" fn probe_irq_handler(_: u32, _: *mut core::ffi::c_void) {}

static EXI_UNLOCK_CALLS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static EXI_UNLOCK_ARGS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

unsafe extern "C" fn probe_exi_unlock_callback(channel: i32, device: i32) -> i32 {
    EXI_UNLOCK_ARGS.store(((channel as u32) << 16) | device as u32, Ordering::Release);
    EXI_UNLOCK_CALLS.fetch_add(1, Ordering::Release);
    1
}

fn probe_exi_raw_lock_queue(logger: &mut ProbeLogger) {
    use ogc_exi::sys as raw_exi;
    EXI_UNLOCK_CALLS.store(0, Ordering::Release);
    EXI_UNLOCK_ARGS.store(0, Ordering::Release);
    let locked = raw_exi::lock(1, 1, None);
    let blocked = raw_exi::lock(1, 2, Some(probe_exi_unlock_callback));
    let duplicate = raw_exi::lock(1, 2, Some(probe_exi_unlock_callback));
    let unlocked = raw_exi::unlock(1);
    let callback = EXI_UNLOCK_CALLS.load(Ordering::Acquire) == 1
        && EXI_UNLOCK_ARGS.load(Ordering::Acquire) == 0x0001_0002;
    let relocked = raw_exi::lock(1, 2, None);
    let released = raw_exi::unlock(1);
    logger.record(
        "Raw EXI lock delivers each queued callback once",
        locked == 1
            && blocked == 0
            && duplicate == 0
            && unlocked == 1
            && callback
            && relocked == 1
            && released == 1
            && EXI_UNLOCK_CALLS.load(Ordering::Acquire) == 2,
    );

    EXI_UNLOCK_CALLS.store(0, Ordering::Release);
    EXI_UNLOCK_ARGS.store(0, Ordering::Release);
    let locked = raw_exi::lock(1, 1, None) == 1;
    let queued_all = (0..33).all(|_| raw_exi::lock(1, 2, Some(probe_exi_unlock_callback)) == 0);
    let mut drained = true;
    for index in 0..32 {
        drained &= raw_exi::unlock(1) == 1;
        if index < 31 {
            drained &= raw_exi::lock(1, 2, None) == 1;
        }
    }
    let released_after_drain = raw_exi::lock(1, 2, None) == 1 && raw_exi::unlock(1) == 1;
    logger.record(
        "Raw EXI lock queue holds 32 callbacks and drops overflow",
        locked
            && queued_all
            && drained
            && released_after_drain
            && EXI_UNLOCK_CALLS.load(Ordering::Acquire) == 32,
    );
}

fn probe_exi_dma_write(logger: &mut ProbeLogger) {
    use ogc_exi as exi;
    use ogc_exi::sys as raw_exi;
    #[repr(align(32))]
    struct DmaBuffer([u8; 32]);
    let mut data = DmaBuffer([0x5a; 32]);
    // SAFETY: The aligned live buffer is published before DMA, and remains owned until sync.
    unsafe {
        ogc_cache::dc_store_range(data.0.as_ptr().cast(), 32);
    }
    let locked = unsafe { exi::lock(1, 1, None) };
    if locked == 1 {
        let selected = exi::select(1, 1, 0);
        let first = unsafe {
            exi::dma(
                1,
                data.0.as_mut_ptr().cast(),
                32,
                exi::EXI_WRITE as i32,
                None,
            )
        };
        let pending = exi::get_state(1) as u32 & exi::EXI_FLAG_DMA != 0;
        let first_sync = exi::try_sync(1);
        let second = unsafe {
            exi::try_dma(
                1,
                data.0.as_mut_ptr().cast(),
                32,
                exi::EXI_WRITE as i32,
                None,
            )
        };
        let second_sync = exi::try_sync(1);
        let raw = unsafe {
            raw_exi::dma(
                1,
                data.0.as_mut_ptr().cast(),
                32,
                exi::EXI_WRITE as i32,
                None,
            )
        };
        let raw_sync = exi::try_sync(1);
        let deselected = exi::deselect(1);
        let unlocked = exi::unlock(1);
        logger.record(
            "EXI DMA writes complete and preserve source",
            selected == 1
                && first == 1
                && pending
                && first_sync.is_ok()
                && second.is_ok()
                && second_sync.is_ok()
                && raw == 1
                && raw_sync.is_ok()
                && data.0 == [0x5a; 32]
                && deselected == 1
                && unlocked == 1,
        );
    } else {
        logger.record("EXI DMA writes complete and preserve source", false);
    }
}

fn probe_exi_immediate_write(logger: &mut ProbeLogger) {
    use ogc_exi as exi;
    use ogc_exi::sys as raw_exi;
    // SAFETY: No callback is installed and the lock is released below.
    let locked = unsafe { exi::lock(1, 1, None) };
    if locked == 1 {
        let selected = exi::select(1, 1, 0);
        let mut bytes = [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc];
        // SAFETY: The byte buffer remains live until each synchronous completion.
        let first =
            unsafe { exi::imm(1, bytes.as_mut_ptr().cast(), 4, exi::EXI_WRITE as i32, None) };
        let pending = exi::get_state(1) as u32 & exi::EXI_FLAG_IMM != 0;
        let first_sync = exi::try_sync(1);
        let second =
            unsafe { exi::try_imm(1, bytes.as_mut_ptr().cast(), 2, exi::EXI_WRITE as i32, None) };
        let second_sync = exi::try_sync(1);
        let extended =
            unsafe { exi::imm_ex(1, bytes.as_mut_ptr().cast(), 6, exi::EXI_WRITE as i32) };
        let try_extended =
            unsafe { exi::try_imm_ex(1, bytes.as_mut_ptr().cast(), 6, exi::EXI_WRITE as i32) };
        let raw =
            unsafe { raw_exi::imm(1, bytes.as_mut_ptr().cast(), 4, exi::EXI_WRITE as i32, None) };
        let raw_sync = exi::try_sync(1);
        let raw_extended =
            unsafe { raw_exi::imm_ex(1, bytes.as_mut_ptr().cast(), 6, exi::EXI_WRITE as i32) };
        let deselected = exi::deselect(1);
        let unlocked = exi::unlock(1);
        logger.record(
            "EXI immediate writes complete and preserve source",
            selected == 1
                && first == 1
                && pending
                && first_sync.is_ok()
                && second.is_ok()
                && second_sync.is_ok()
                && extended == 1
                && try_extended.is_ok()
                && raw == 1
                && raw_sync.is_ok()
                && raw_extended == 1
                && bytes == [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc]
                && deselected == 1
                && unlocked == 1,
        );
    } else {
        logger.record("EXI immediate writes complete and preserve source", false);
    }
}

fn probe_exi_callback_registry(logger: &mut ProbeLogger) {
    use ogc_exi as exi;
    use ogc_exi::sys as raw_exi;
    let ready = raw_exi::interrupts_ready();
    let previous = exi::register_exi_callback(1, Some(probe_exi_unlock_callback));
    let replaced = raw_exi::register_exi_callback(1, previous);
    let callback = replaced.is_some_and(|callback| {
        core::ptr::fn_addr_eq(
            callback,
            probe_exi_unlock_callback as unsafe extern "C" fn(i32, i32) -> i32,
        )
    });
    logger.record(
        "EXI callback registry installs and restores callback",
        ready && callback,
    );
}

fn probe_exi_selection(logger: &mut ProbeLogger) {
    use ogc_exi as exi;
    use ogc_exi::sys as raw_exi;
    // SAFETY: The lock has no callback and is released before return.
    let locked = unsafe { exi::lock(1, 1, None) };
    if locked == 1 {
        let selected = exi::select(1, 1, 0);
        let marked = exi::get_state(1) as u32 & exi::EXI_FLAG_SELECT != 0;
        let duplicate = exi::try_select(1, 1, 0);
        let deselected = exi::deselect(1);
        let cleared = exi::get_state(1) as u32 & exi::EXI_FLAG_SELECT == 0;
        let selected_again = exi::try_select(1, 1, 0);
        let deselected_again = exi::try_deselect(1);
        let raw_selected = raw_exi::select(1, 1, 0);
        let raw_removed = raw_exi::deselect(1);
        let sd_selected = exi::select_sd(1, 1, 0);
        let sd_removed = exi::deselect(1);
        let try_sd = exi::try_select_sd(1, 1, 0);
        let try_sd_removed = exi::try_deselect(1);
        let raw_sd = raw_exi::select_sd(1, 1, 0);
        let raw_sd_removed = raw_exi::deselect(1);
        let unlocked = exi::unlock(1);
        logger.record(
            "EXI selection tracks state and rejects duplicates",
            selected == 1
                && marked
                && duplicate.is_err()
                && deselected == 1
                && cleared
                && selected_again.is_ok()
                && deselected_again.is_ok()
                && raw_selected == 1
                && raw_removed == 1
                && sd_selected == 1
                && sd_removed == 1
                && try_sd.is_ok()
                && try_sd_removed.is_ok()
                && raw_sd == 1
                && raw_sd_removed == 1
                && unlocked == 1,
        );
    } else {
        logger.record("EXI selection tracks state and rejects duplicates", false);
    }
}

#[cfg(feature = "dolphin-automation")]
fn probe_exi_invalid_channels(logger: &mut ProbeLogger) {
    use ogc_exi as exi;
    use ogc_exi::sys as raw_exi;

    logger.record(
        "raw EXI attach rejects an invalid channel",
        raw_exi::attach(-1, None) == 0,
    );
    logger.record(
        "raw EXI detach rejects an invalid channel",
        raw_exi::detach(-1) == 0,
    );
    let mut raw_id = 0xa5a5_5a5a;
    // SAFETY: `raw_id` is a writable output for the complete call.
    let raw_get_id_rc = unsafe { raw_exi::get_id(-1, 0, &mut raw_id) };
    logger.record(
        "raw EXI device ID query rejects an invalid channel without changing output",
        raw_get_id_rc == 0 && raw_id == 0xa5a5_5a5a,
    );

    logger.record(
        "EXI attach rejects an invalid channel",
        exi::attach(-1, None) == 0,
    );
    logger.record(
        "EXI detach rejects an invalid channel",
        exi::detach(-1) == 0,
    );
    let mut id = 0xa5a5_5a5a;
    // SAFETY: `id` is a writable output for the complete call.
    let get_id_rc = unsafe { exi::get_id(-1, 0, &mut id) };
    logger.record(
        "EXI device ID query rejects an invalid channel",
        get_id_rc == 0,
    );
    logger.record(
        "EXI safe device ID query maps an invalid channel to an error",
        exi::read_id(-1, 0).is_err(),
    );
    logger.record(
        "EXI try attach maps an invalid channel to an error",
        exi::try_attach(-1, None).is_err(),
    );
    logger.record(
        "EXI try detach maps an invalid channel to an error",
        exi::try_detach(-1).is_err(),
    );
    logger.record(
        "EXI try probe reports no device on an invalid channel",
        exi::try_probe(-1).is_ok_and(|present| !present),
    );
    logger.record(
        "EXI try extended probe maps an invalid channel to an error",
        exi::try_probe_ex(-1).is_err(),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_exi_reset(logger: &mut ProbeLogger) {
    use ogc_exi as exi;
    use ogc_exi::sys as raw_exi;

    logger.record(
        "raw EXI base selects the Wii register window",
        raw_exi::hardware_exi_reg_base() == 0xcd00_6800,
    );

    exi::probe_reset();
    raw_exi::probe_reset();
    let mut previous = (raw_exi::probe(0), raw_exi::probe(1));
    let mut stable = false;
    for _ in 0..32 {
        let current = (raw_exi::probe(0), raw_exi::probe(1));
        if current == previous {
            stable = true;
            break;
        }
        previous = current;
    }
    logger.record("raw EXI probe reset reaches stable channel results", stable);
}

#[cfg(feature = "dolphin-automation")]
fn probe_exi_locking(logger: &mut ProbeLogger) {
    use ogc_exi as exi;
    // SAFETY: No callback is installed, and the acquired lock is released below.
    let first = unsafe { exi::lock(1, 1, None) };
    let busy = unsafe { exi::try_lock(1, 1, None) };
    let released = exi::unlock(1);
    let second = unsafe { exi::try_lock(1, 1, None) };
    let released_again = exi::try_unlock(1);
    let invalid = unsafe { exi::try_lock(-1, 1, None) };
    logger.record(
        "EXI lock rejects contention and permits reacquisition",
        first == 1
            && busy.is_err()
            && released == 1
            && second.is_ok()
            && released_again.is_ok()
            && invalid.is_err(),
    );
}

fn probe_irq_mask_state(logger: &mut ProbeLogger) {
    use ogc_irq as irq;
    use ogc_irq::sys as raw_irq;
    let mask = 1u32 << irq::IRQ_PI_DEBUG;
    let saved = irq::irq_disable();
    let original = raw_irq::mask();
    irq::disable(mask);
    let disabled = raw_irq::mask() & mask == 0;
    irq::enable(mask);
    let enabled = raw_irq::mask() & mask == mask;
    irq::mask(mask);
    let masked = raw_irq::mask() & mask == 0;
    irq::unmask(mask);
    let unmasked = raw_irq::mask() & mask == mask;
    raw_irq::k_irq_disable(mask);
    let raw_disabled = raw_irq::mask() & mask == 0;
    raw_irq::k_irq_enable(mask);
    let raw_enabled = raw_irq::mask() & mask == mask;
    if original & mask == 0 {
        raw_irq::k_irq_disable(mask);
    }
    let restored = raw_irq::mask() == original;
    irq::irq_restore(saved);
    logger.record(
        "IRQ mask operations update and restore debug bit",
        disabled && enabled && masked && unmasked && raw_disabled && raw_enabled && restored,
    );
}

fn probe_irq_dispatch_pending(logger: &mut ProbeLogger) {
    use ogc_irq as irq;

    let dispatched = irq::dispatch_pending();
    logger.record(
        "IRQ dispatch reports no handled pending interrupt",
        !dispatched,
    );
}

fn probe_irq_delivery_state(logger: &mut ProbeLogger) {
    use ogc_irq as irq;
    use ogc_irq::sys as raw_irq;
    let before: u32;
    let disabled: u32;
    let nested: u32;
    let restored_nested: u32;
    let restored: u32;
    // SAFETY: This reads MSR and restores the saved interrupt state before reporting.
    unsafe {
        core::arch::asm!("mfmsr {value}", value = out(reg) before, options(nomem, nostack));
    }
    let outer = irq::irq_disable();
    unsafe {
        core::arch::asm!("mfmsr {value}", value = out(reg) disabled, options(nomem, nostack));
    }
    let inner = raw_irq::k_irq_disable_all();
    unsafe {
        core::arch::asm!("mfmsr {value}", value = out(reg) nested, options(nomem, nostack));
    }
    raw_irq::k_irq_restore_all(inner);
    unsafe {
        core::arch::asm!("mfmsr {value}", value = out(reg) restored_nested, options(nomem, nostack));
    }
    irq::irq_restore(outer);
    unsafe {
        core::arch::asm!("mfmsr {value}", value = out(reg) restored, options(nomem, nostack));
    }
    let ee = 1u32 << 15;
    logger.record(
        "IRQ nested disable and restore preserve MSR delivery state",
        disabled & ee == 0
            && nested & ee == 0
            && restored_nested & ee == 0
            && restored & ee == before & ee,
    );
}

fn probe_irq_raw_handler_registry(logger: &mut ProbeLogger) {
    use ogc_irq as irq;
    use ogc_irq::sys as raw_irq;
    let id = irq::IRQ_PI_DEBUG;
    if raw_irq::k_irq_get(id).is_none() {
        let previous = raw_irq::k_irq_set(id, Some(probe_irq_handler), core::ptr::null_mut());
        let registered = raw_irq::k_irq_get(id).is_some_and(|handler| {
            core::ptr::fn_addr_eq(
                handler,
                probe_irq_handler as unsafe extern "C" fn(u32, *mut core::ffi::c_void),
            )
        });
        let cleared = irq::clear(id).is_some_and(|handler| {
            core::ptr::fn_addr_eq(
                handler,
                probe_irq_handler as unsafe extern "C" fn(u32, *mut core::ffi::c_void),
            )
        });
        logger.record(
            "Raw IRQ registry stores and clears handler",
            previous.is_none() && registered && cleared && raw_irq::k_irq_get(id).is_none(),
        );
    } else {
        logger.record("Raw IRQ registry stores and clears handler", false);
    }
}

fn probe_irq_handler_registry(logger: &mut ProbeLogger) {
    use ogc_irq as irq;
    let id = irq::IRQ_PI_DEBUG;
    let initial = irq::get_handler(id);
    if initial.is_none() {
        // SAFETY: The handler has static lifetime and carries no user pointer.
        let previous = unsafe { irq::request(id, Some(probe_irq_handler), core::ptr::null_mut()) };
        let registered = irq::get_handler(id).is_some_and(|handler| {
            core::ptr::fn_addr_eq(
                handler,
                probe_irq_handler as unsafe extern "C" fn(u32, *mut core::ffi::c_void),
            )
        });
        let removed = irq::free(id).is_some_and(|handler| {
            core::ptr::fn_addr_eq(
                handler,
                probe_irq_handler as unsafe extern "C" fn(u32, *mut core::ffi::c_void),
            )
        });
        logger.record(
            "IRQ handler registry stores and removes handler",
            previous.is_none() && registered && removed && irq::get_handler(id).is_none(),
        );
    } else {
        logger.record("IRQ handler registry stores and removes handler", false);
    }
}

struct ErrnoProbe {
    address: usize,
    value: i32,
}

static SYSBASE_PROBE_OPEN_FLAGS: AtomicI32 = AtomicI32::new(i32::MIN);
static SYSBASE_PROBE_OPEN_COUNT: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);

unsafe extern "C" fn sysbase_probe_open(
    _reent: *mut sysbase::Reent,
    _file: *mut core::ffi::c_void,
    _path: *const core::ffi::c_char,
    flags: i32,
    _mode: i32,
) -> i32 {
    SYSBASE_PROBE_OPEN_FLAGS.store(flags, Ordering::Release);
    SYSBASE_PROBE_OPEN_COUNT.fetch_add(1, Ordering::AcqRel);
    0
}

unsafe extern "C" fn sysbase_probe_close(
    _reent: *mut sysbase::Reent,
    _file: *mut core::ffi::c_void,
) -> i32 {
    0
}

unsafe fn stdin_devoptab() -> *const sysbase::Devoptab {
    // SAFETY: The probe serializes access to the device table on the main thread.
    unsafe {
        core::ptr::addr_of!(sysbase::devoptab_list)
            .cast::<*const sysbase::Devoptab>()
            .read()
    }
}

fn probe_sysbase_device_helpers(logger: &mut ProbeLogger) {
    logger.section("SYSBASE DEVICE HELPERS");

    // SAFETY: Null pointers and `None` callbacks are valid in this C-compatible
    // table. The test sets the name and callbacks required for registration.
    let mut device: sysbase::Devoptab = unsafe { core::mem::zeroed() };
    device.name = c"sysbaseprobe".as_ptr();
    device.struct_size = 1;
    device.open_r = Some(sysbase_probe_open);
    device.close_r = Some(sysbase_probe_close);
    // SAFETY: `device` and its callbacks stay live until it is removed below.
    let device_index = unsafe { sysbase::add_device(&device) };
    if device_index < 0 {
        logger.record("sysbase probe devoptab registers", false);
        return;
    }

    SYSBASE_PROBE_OPEN_COUNT.store(0, Ordering::Release);
    SYSBASE_PROBE_OPEN_FLAGS.store(i32::MIN, Ordering::Release);
    let append_opened = sysbase::DeviceFile::open_append(c"sysbaseprobe:/append")
        .is_some_and(|file| file.close().is_ok());
    let append_flags = SYSBASE_PROBE_OPEN_FLAGS.load(Ordering::Acquire);
    let append_count = SYSBASE_PROBE_OPEN_COUNT.load(Ordering::Acquire);
    logger.record(
        "DeviceFile open_append sets append and create flags",
        append_opened
            && append_flags == (sysbase::O_WRONLY | sysbase::O_APPEND | sysbase::O_CREAT)
            && append_count == 1,
    );

    SYSBASE_PROBE_OPEN_COUNT.store(0, Ordering::Release);
    SYSBASE_PROBE_OPEN_FLAGS.store(i32::MIN, Ordering::Release);
    let truncate_opened = sysbase::DeviceFile::open_truncate(c"sysbaseprobe:/truncate")
        .is_some_and(|file| file.close().is_ok());
    let truncate_flags = SYSBASE_PROBE_OPEN_FLAGS.load(Ordering::Acquire);
    let truncate_count = SYSBASE_PROBE_OPEN_COUNT.load(Ordering::Acquire);
    logger.record(
        "DeviceFile open_truncate sets truncate and create flags",
        truncate_opened
            && truncate_flags == (sysbase::O_WRONLY | sysbase::O_CREAT | sysbase::O_TRUNC)
            && truncate_count == 1,
    );

    // SAFETY: The temporary devoptab remains valid until stdin is restored.
    let previous_stdin = unsafe { sysbase::set_stdin_device(&device) };
    let replacement_active = unsafe { stdin_devoptab() } == &device;
    // SAFETY: Restore the exact pointer returned by `set_stdin_device`.
    let restored_stdin = unsafe { sysbase::restore_stdin_device(&device, previous_stdin) };
    let previous_active = unsafe { stdin_devoptab() } == previous_stdin;
    if !restored_stdin && unsafe { stdin_devoptab() } == &device {
        // SAFETY: Restore the original pointer if the conditional helper fails.
        unsafe { sysbase::set_stdin_device(previous_stdin) };
    }
    // SAFETY: The expected device is no longer active, so this must not change
    // the restored pointer.
    let changed_device_rejected =
        !unsafe { sysbase::restore_stdin_device(&device, previous_stdin) }
            && unsafe { stdin_devoptab() } == previous_stdin;
    logger.record(
        "stdin device replacement restores the previous device",
        replacement_active && restored_stdin && previous_active,
    );
    logger.record(
        "stdin restore leaves a changed device untouched",
        changed_device_rejected,
    );

    let removed = sysbase::remove_device(c"sysbaseprobe") == 0;
    logger.record(
        "sysbase probe devoptab cleanup restores the registry",
        removed && sysbase::find_device(c"sysbaseprobe:/append") == -1,
    );
}

unsafe extern "C" fn probe_errno_worker(arg: *mut core::ffi::c_void) -> *mut core::ffi::c_void {
    // SAFETY: The parent owns this probe and waits for the worker to finish.
    let probe = unsafe { &mut *arg.cast::<ErrnoProbe>() };
    let reent = sysbase::current_reent();
    let location = sysbase::errno_location();
    // SAFETY: The calling worker owns its reentrancy record.
    unsafe {
        sysbase::set_reent_errno(reent, 13);
    }
    probe.address = location as usize;
    probe.value = sysbase::errno();
    core::ptr::null_mut()
}

fn probe_sysbase_errno(logger: &mut ProbeLogger) {
    use ogc_sysbase as base;
    use ogc_sysbase::error::{ErrnoKind, describe_errno};
    let reent = base::current_reent();
    let location = base::errno_location();
    let saved = base::errno();
    // SAFETY: The current thread exclusively owns this field.
    unsafe {
        base::set_reent_errno(reent, 22);
    }
    let mut probe = ErrnoProbe {
        address: 0,
        value: 0,
    };
    let mut raw = ogc_lwp::sys::LWP_THREAD_NULL;
    // SAFETY: The probe remains writable until the worker is joined.
    let worker = unsafe {
        ogc_lwp::ThreadHandle::create(
            &mut raw,
            Some(probe_errno_worker),
            (&mut probe as *mut ErrnoProbe).cast(),
            core::ptr::null_mut(),
            8192,
            64,
        )
    };
    let joined = worker.is_ok_and(|worker| worker.join().is_ok());
    let parent_value = base::errno();
    // SAFETY: Restore the caller's errno after the worker has exited.
    unsafe {
        base::set_reent_errno(reent, saved);
    }
    logger.record(
        "Newlib errno is isolated per thread",
        !reent.is_null()
            && !location.is_null()
            && joined
            && parent_value == 22
            && probe.value == 13
            && probe.address != 0
            && probe.address != location as usize,
    );
    logger.record(
        "Newlib errno classification maps known and unknown codes",
        describe_errno(2).kind == ErrnoKind::NotFound
            && describe_errno(13).kind == ErrnoKind::PermissionDenied
            && describe_errno(28).kind == ErrnoKind::StorageFull
            && describe_errno(123456).kind == ErrnoKind::Other,
    );
}

fn probe_device_registry(logger: &mut ProbeLogger) {
    use ogc_sysbase as base;
    let name = c"codexprobe";
    let path = c"codexprobe:/sample";
    let other = c"codexprobeextra:/sample";
    // SAFETY: Zero is valid for every field in this C-compatible table.
    let mut device: base::Devoptab = unsafe { core::mem::zeroed() };
    device.name = name.as_ptr();
    // SAFETY: This probe serializes its table access and removes the local entry before return.
    let index = unsafe { base::add_device(&device) };
    let found = base::find_device(path);
    let direct = unsafe { base::FindDevice(path.as_ptr()) };
    logger.record(
        "Device registry finds the exact prefix",
        index >= 3 && found == index && direct == index && base::find_device(other) == -1,
    );
    let table = base::device_op_tab(path);
    let raw_table = unsafe { base::GetDeviceOpTab(path.as_ptr()) };
    logger.record(
        "Device registry returns the registered table",
        table == Some(&device as *const _) && core::ptr::eq(raw_table, &device),
    );
    let removed = base::remove_device(name);
    logger.record(
        "Device registry removes the registered name",
        removed == 0 && base::find_device(path) == -1 && base::device_op_tab(path).is_none(),
    );
    let second = unsafe { base::AddDevice(&device) };
    let removed_raw = unsafe { base::RemoveDevice(path.as_ptr()) };
    logger.record(
        "Device C registry removes by path",
        second >= 3 && removed_raw == 0 && unsafe { base::FindDevice(path.as_ptr()) } == -1,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_ipc_file_reads(logger: &mut ProbeLogger) {
    use ogc_ipc as ipc;

    #[repr(align(32))]
    struct Aligned<const N: usize>([u8; N]);

    logger.report_step("IPC file read and seek");
    let c_open = unsafe {
        ipc::IOS_Open(
            c"/title/00000001/00000002/data/setting.txt".as_ptr(),
            ipc::IPC_OPEN_READ,
        )
    };
    let mut c_bytes = Aligned([0; 32]);
    let c_read = if c_open >= 0 {
        unsafe {
            ipc::IOS_Read(
                c_open,
                c_bytes.0.as_mut_ptr().cast(),
                c_bytes.0.len() as i32,
            )
        }
    } else {
        c_open
    };
    let c_seek = if c_open >= 0 {
        ipc::IOS_Seek(c_open, 0, 0)
    } else {
        c_open
    };
    let mut c_repeat = Aligned([0; 32]);
    let c_repeat_read = if c_open >= 0 {
        unsafe {
            ipc::IOS_Read(
                c_open,
                c_repeat.0.as_mut_ptr().cast(),
                c_repeat.0.len() as i32,
            )
        }
    } else {
        c_open
    };
    let c_close = if c_open >= 0 {
        ipc::IOS_Close(c_open)
    } else {
        c_open
    };
    logger.record(
        "IPC C ABI open/read/seek/close uses the IOS file request path",
        c_read == 32
            && c_seek == 0
            && c_repeat_read == 32
            && c_bytes.0 == c_repeat.0
            && c_close == ipc::IPC_OK,
    );
    logger.record(
        "IPC C ABI open/read rejects invalid path and buffer inputs",
        unsafe { ipc::IOS_Open(core::ptr::null(), ipc::IPC_OPEN_READ) } == ipc::IPC_EINVAL
            && unsafe { ipc::IOS_Read(-1, core::ptr::null_mut(), 1) } == ipc::IPC_EINVAL
            && unsafe { ipc::IOS_Read(-1, core::ptr::null_mut(), -1) } == ipc::IPC_EINVAL,
    );
    let Ok(file) = ipc::open_file(
        c"/title/00000001/00000002/data/setting.txt",
        ipc::IPC_OPEN_READ,
    ) else {
        for label in [
            "IPC descriptor identifies open file",
            "IPC reads settings bytes",
            "IPC seek selects file offsets",
            "IPC exact read detects short file",
        ] {
            logger.record(label, false);
        }
        return;
    };
    let raw_file = ipc::FileDescriptor::new(file.raw());
    let mut raw_bytes = Aligned([0; 32]);
    let raw_read = raw_file.read(&mut raw_bytes.0) == Ok(32);
    let reset = file.seek(0, 0) == Ok(0);
    let mut all = Aligned([0; 256]);
    let full_read = file.read(&mut all.0) == Ok(256);
    let mut decoded = all.0;
    let mut key = 0x73b5_dbfau32;
    for byte in &mut decoded {
        *byte ^= key as u8;
        key = key.rotate_left(1);
    }
    let valid_settings = decoded.windows(5).any(|bytes| bytes == b"AREA=")
        && decoded.windows(5).any(|bytes| bytes == b"GAME=");
    logger.record(
        "IPC descriptor identifies open file",
        raw_read && reset && full_read && valid_settings && raw_bytes.0 == all.0[..32],
    );
    logger.record("IPC reads settings bytes", full_read && valid_settings);

    let mut chunk = Aligned([0; 32]);
    let seek = file.seek(64, 0) == Ok(64);
    let chunk_read = file.read(&mut chunk.0) == Ok(32) && chunk.0 == all.0[64..96];
    let end = file.seek(-16, 2) == Ok(240);
    logger.record(
        "IPC seek selects file offsets",
        full_read && seek && chunk_read && end,
    );

    let short = file.read_exact(&mut chunk.0) == Err(ipc::IPC_EINVAL);
    let positioned = file.seek(128, 0) == Ok(128);
    let exact = file.read_exact(&mut chunk.0) == Ok(()) && chunk.0 == all.0[128..160];
    let closed = file.close().is_ok();
    logger.record(
        "IPC exact read detects short file",
        full_read && short && positioned && exact && closed,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_ipc_ioctl_file_stats(logger: &mut ProbeLogger) {
    use ogc_ipc as ipc;
    logger.report_step("IPC file stat ioctls");
    let Ok(file) = ipc::open_file(
        c"/title/00000001/00000002/data/setting.txt",
        ipc::IPC_OPEN_READ,
    ) else {
        for label in [
            "IPC ioctl reads file stats",
            "IPC ioctl_result reads guarded file stats",
            "IPC ioctl_async returns file stats",
        ] {
            logger.record(label, false);
        }
        return;
    };
    let positioned = file.seek(64, 0) == Ok(64);
    let expected = [0, 0, 1, 0, 0, 0, 0, 64];
    let mut c_stats = AlignedIsfsBytes([0xa5; 32]);
    let c_result = unsafe {
        ipc::IOS_Ioctl(
            file.raw(),
            11,
            core::ptr::null_mut(),
            0,
            c_stats.0.as_mut_ptr().cast(),
            8,
        )
    };
    logger.record(
        "IPC C ioctl returns file stats",
        positioned && c_result == 0 && c_stats.0[..8] == expected && c_stats.0[8..] == [0xa5; 24],
    );
    c_stats.0.fill(0xa5);
    let userdata = core::ptr::from_mut(&mut c_stats).cast();
    reset_isfs_callback();
    let rejected_sync = unsafe {
        ipc::IOS_Ioctl(
            file.raw(),
            11,
            core::ptr::null_mut(),
            1,
            core::ptr::null_mut(),
            0,
        )
    };
    let rejected_async = unsafe {
        ipc::IOS_IoctlAsync(
            file.raw(),
            11,
            core::ptr::null_mut(),
            1,
            core::ptr::null_mut(),
            0,
            Some(isfs_probe_callback),
            userdata,
        )
    };
    lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 60).max(1));
    logger.record(
        "IPC C ioctl rejects invalid arguments without a callback",
        rejected_sync == ipc::IPC_EINVAL
            && rejected_async == ipc::IPC_EINVAL
            && ISFS_CALLBACK_COUNT.load(Ordering::Acquire) == 0,
    );
    let (c_submit, c_reply) = run_isfs_async_and_wait(|| unsafe {
        ipc::IOS_IoctlAsync(
            file.raw(),
            11,
            core::ptr::null_mut(),
            0,
            c_stats.0.as_mut_ptr().cast(),
            8,
            Some(isfs_probe_callback),
            userdata,
        )
    });
    logger.record(
        "IPC C ioctl async returns file stats",
        ISFS_CALLBACK_COUNT.load(Ordering::Acquire) == 1
            && ISFS_CALLBACK_USERDATA.load(Ordering::Acquire) == userdata as usize
            && positioned
            && c_submit == 0
            && c_reply == 0
            && c_stats.0[..8] == expected
            && c_stats.0[8..] == [0xa5; 24],
    );
    let mut first = AlignedIsfsBytes([0xa5; 32]);
    let result = file.ioctl(
        11,
        ipc::IoctlBuffers::from_slices(None, Some(&mut first.0[..8])),
    );
    logger.record(
        "IPC ioctl reads file stats",
        positioned && result == 0 && first.0[..8] == expected && first.0[8..] == [0xa5; 24],
    );
    let mut guarded = [0xa5; 10];
    let result = file.ioctl_result(
        11,
        ipc::IoctlBuffers::from_slices(None, Some(&mut guarded[1..9])),
    );
    logger.record(
        "IPC ioctl_result reads guarded file stats",
        positioned
            && result == Ok(0)
            && guarded[1..9] == expected
            && guarded[0] == 0xa5
            && guarded[9] == 0xa5,
    );
    let mut asynchronous = AlignedIsfsBytes([0xa5; 32]);
    // SAFETY: The aligned output and callback remain live until the request completes.
    let (submit, reply) = run_isfs_async_and_wait(|| unsafe {
        file.ioctl_async(
            11,
            ipc::IoctlBuffers::from_slices(None, Some(&mut asynchronous.0[..8])),
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    });
    let closed = file.close().is_ok();
    logger.record(
        "IPC ioctl_async returns file stats",
        positioned
            && submit >= 0
            && reply == 0
            && asynchronous.0[..8] == expected
            && asynchronous.0[8..] == [0xa5; 24]
            && closed,
    );
    let Ok(fs) = ipc::open_file(c"/dev/fs", ipc::IPC_OPEN_NONE) else {
        logger.record("IPC C mixed file attribute fixture opens", false);
        return;
    };
    #[repr(align(32))]
    struct AttrBuffer([u8; 96]);
    let mut input = AlignedIsfsBytes([0; 32]);
    let path = b"/title/00000001/00000002/data/setting.txt\0";
    let mut path_buffer = AttrBuffer([0; 96]);
    path_buffer.0[..path.len()].copy_from_slice(path);
    for (valid_path, expected_result) in [(true, 0), (false, filesystem::ISFS_ENOENT)] {
        if !valid_path {
            path_buffer.0.fill(0);
            let missing = b"/tmp/libogc-no-attr-fixture\0";
            path_buffer.0[..missing.len()].copy_from_slice(missing);
        }
        let original = path_buffer.0;
        let mut output = AttrBuffer([0xa5; 96]);
        let mut async_output = AttrBuffer([0xa5; 96]);
        let userdata = input.0.as_mut_ptr().cast();
        let path = path_buffer.0.as_mut_ptr().cast();
        let sync =
            unsafe { ipc::IOS_Ioctl(fs.raw(), 6, path, 64, output.0.as_mut_ptr().cast(), 76) };
        let (submitted, reply) = run_isfs_async_and_wait(|| unsafe {
            ipc::IOS_IoctlAsync(
                fs.raw(),
                6,
                path,
                64,
                async_output.0.as_mut_ptr().cast(),
                76,
                Some(isfs_probe_callback),
                userdata,
            )
        });
        logger.record(
            if valid_path {
                "IPC C mixed ioctl returns matching file attributes"
            } else {
                "IPC C mixed ioctl preserves buffers on missing file"
            },
            sync == expected_result
                && submitted == 0
                && reply == expected_result
                && path_buffer.0 == original
                && output.0 == async_output.0
                && output.0[76..] == [0xa5; 20]
                && if valid_path {
                    output.0[..76] != [0xa5; 76]
                } else {
                    output.0 == [0xa5; 96]
                }
                && ISFS_CALLBACK_COUNT.load(Ordering::Acquire) == 1
                && ISFS_CALLBACK_USERDATA.load(Ordering::Acquire) == userdata as usize,
        );
    }
    logger.record(
        "IPC C mixed file attribute fixture closes",
        fs.close().is_ok(),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_ipc_buffer_bounds(logger: &mut ProbeLogger) {
    use ogc_ipc as ipc;
    logger.report_step("IPC buffer boundary accessors");
    let saved_irq = ogc_irq::irq_disable();
    let lo = ipc::get_buffer_lo();
    let hi = ipc::get_buffer_hi();
    let extent = (hi as usize).saturating_sub(lo as usize);
    if extent < 160 {
        ogc_irq::irq_restore(saved_irq);
        logger.record("IPC buffer fixture has room for bounds checks", false);
        return;
    }
    let lo1 = lo.wrapping_byte_add(32);
    let hi1 = hi.wrapping_byte_sub(32);
    let lo2 = lo.wrapping_byte_add(64);
    let hi2 = hi.wrapping_byte_sub(64);
    // SAFETY: All temporary boundaries remain within the existing buffer,
    // and interrupts stay masked until the original bounds are restored.
    unsafe {
        ipc::set_buffer_lo(lo1);
        ipc::set_buffer_hi(hi1);
    }
    let rust_lo = ipc::get_buffer_lo();
    let rust_hi = ipc::get_buffer_hi();
    let c_lo = ipc::IPC_GetBufferLo();
    let c_hi = ipc::IPC_GetBufferHi();
    unsafe {
        ipc::IPC_SetBufferLo(lo2);
        ipc::IPC_SetBufferHi(hi2);
    }
    let changed_lo = ipc::get_buffer_lo();
    let changed_hi = ipc::get_buffer_hi();
    let changed_c_lo = ipc::IPC_GetBufferLo();
    let changed_c_hi = ipc::IPC_GetBufferHi();
    unsafe {
        ipc::set_buffer_lo(lo);
        ipc::set_buffer_hi(hi);
    }
    let restored = ipc::get_buffer_lo() == lo && ipc::get_buffer_hi() == hi;
    ogc_irq::irq_restore(saved_irq);
    logger.record(
        "IPC Rust buffer setters and getters update bounds",
        rust_lo == lo1 && rust_hi == hi1 && c_lo == lo1 && c_hi == hi1,
    );
    logger.record(
        "IPC C buffer setters and getters update bounds",
        changed_lo == lo2 && changed_hi == hi2 && changed_c_lo == lo2 && changed_c_hi == hi2,
    );
    logger.record("IPC buffer bounds restored", restored);
}

fn probe_ipc_heap_handles(logger: &mut ProbeLogger) {
    use ogc_ipc as ipc;
    logger.record(
        "IPC heap rejects nonpositive size",
        ipc::HeapId::create(0).is_err(),
    );
    let default = ipc::HeapId::default_heap();
    logger.record(
        "IPC default heap remains stable",
        default.is_ok() && default == ipc::HeapId::default_heap(),
    );
    if let Ok(heap) = ipc::HeapId::create(1024) {
        logger.record("IPC created heap has valid ID", heap.raw() >= 0);
        let first = heap.alloc(32);
        let second = heap.alloc(64);
        if let (Some(first), Some(second)) = (first, second) {
            let a = first.as_ptr().cast::<u8>();
            let b = second.as_ptr().cast::<u8>();
            // SAFETY: Each allocation has the requested size and is uniquely owned.
            unsafe {
                core::ptr::write_bytes(a, 0x35, 32);
                core::ptr::write_bytes(b, 0xa7, 64);
            }
            // SAFETY: Both buffers remain allocated and readable.
            let intact = unsafe {
                core::slice::from_raw_parts(a, 32)
                    .iter()
                    .all(|v| *v == 0x35)
                    && core::slice::from_raw_parts(b, 64)
                        .iter()
                        .all(|v| *v == 0xa7)
            };
            logger.record(
                "IPC allocations are aligned and distinct",
                intact && (a as usize).is_multiple_of(32) && (b as usize).is_multiple_of(32),
            );
            // SAFETY: These allocations belong to this heap and are freed once.
            unsafe {
                heap.free(first);
                heap.free(second);
            }
            let reused = heap.alloc(800);
            logger.record(
                "IPC freed space supports a larger allocation",
                reused.is_some(),
            );
            if let Some(block) = reused {
                unsafe {
                    heap.free(block);
                }
            }
        } else {
            logger.record("IPC allocations are aligned and distinct", false);
            logger.record("IPC freed space supports a larger allocation", false);
            if let Some(block) = first {
                unsafe {
                    heap.free(block);
                }
            }
            if let Some(block) = second {
                unsafe {
                    heap.free(block);
                }
            }
        }
    } else {
        logger.record("IPC created heap has valid ID", false);
        logger.record("IPC allocations are aligned and distinct", false);
        logger.record("IPC freed space supports a larger allocation", false);
    }
}

fn probe_wd_scan_defaults(logger: &mut ProbeLogger) {
    use ogc_wd as wd;
    let mut params = wd::ScanParameters {
        channel_bitmap: 1,
        max_channel_time: 1,
        bssid: [0x12; 6],
        scan_type: 3,
        ssid_length: 4,
        ssid: [0x34; wd::SSID_LENGTH],
        ssid_match_mask: [0x56; 6],
    };
    // SAFETY: The parameter block is writable and remains live for the call.
    unsafe {
        wd::set_default_scan_parameters(&mut params);
    }
    let defaults = wd::default_scan_parameters();
    let matches = |p: &wd::ScanParameters| {
        p.channel_bitmap == 0xfffe
            && p.max_channel_time == 100
            && p.bssid == [0xff; 6]
            && p.scan_type == 0
            && p.ssid_length == 0
            && p.ssid == [0; wd::SSID_LENGTH]
            && p.ssid_match_mask == [0xff; 6]
    };
    logger.record(
        "WD defaults overwrite every scan parameter",
        matches(&params),
    );
    logger.record(
        "WD default scan constructor returns expected fields",
        matches(&defaults),
    );
}

fn probe_wd_information_elements(logger: &mut ProbeLogger) {
    use ogc_wd as wd;
    const HEADER: usize = core::mem::size_of::<wd::BssDescriptor>();
    let mut bytes = [0u8; HEADER + 9];
    let offset = core::mem::offset_of!(wd::BssDescriptor, ies_length);
    bytes[offset..offset + 2].copy_from_slice(&9u16.to_ne_bytes());
    bytes[HEADER..].copy_from_slice(&[1, 2, 0xaa, 0xbb, 5, 1, 0xcc, 9, 0]);
    let ptr = bytes.as_ptr().cast::<wd::BssDescriptor>();
    // SAFETY: The descriptor and the declared trailing bytes are readable.
    let count = unsafe { wd::get_number_of_ies(ptr, bytes.len()) };
    logger.record(
        "WD counts complete nonempty elements",
        count == 2 && wd::number_of_ies(&bytes) == 2,
    );
    let length = unsafe { wd::get_ie_length(ptr, bytes.len(), 1) };
    logger.record(
        "WD element lengths and missing IDs",
        length == 2 && wd::ie_length(&bytes, 5) == Ok(1) && wd::ie_length(&bytes, 7).is_err(),
    );
    let mut out = [0x55; 4];
    let copied = unsafe { wd::get_ie(ptr, bytes.len(), 5, out.as_mut_ptr(), out.len()) };
    logger.record(
        "WD copies payload and clears remaining buffer",
        copied == 0 && out == [0xcc, 0, 0, 0],
    );
    let mut short = [0x77; 1];
    let failed = wd::copy_ie(&bytes, 1, &mut short);
    let mut exact = [0; 2];
    let ok = wd::copy_ie(&bytes, 1, &mut exact);
    logger.record(
        "WD safe copy checks capacity",
        failed.is_err() && short == [0x77] && ok.is_ok() && exact == [0xaa, 0xbb],
    );
    logger.record(
        "WD rejects truncated descriptor",
        unsafe { wd::get_ie_length(ptr, HEADER, 1) } == -1
            && wd::number_of_ies(&bytes[..HEADER]) == 0,
    );
}

fn probe_video_console_state(logger: &mut ProbeLogger) {
    use ogc_video as video;
    let default = video::console_get_default();
    // SAFETY: Zero is valid for the console's pointer, callback, and scalar fields.
    let mut console: video::PrintConsole = unsafe { core::mem::zeroed() };
    console.con_cols = 80;
    console.con_rows = 30;
    console.cursor_x = 9;
    console.cursor_y = 6;
    let mut glyph = [0x5au8; 1];
    let font = video::ConsoleFont {
        gfx: glyph.as_mut_ptr(),
        ascii_offset: 32,
        num_chars: 96,
    };
    // SAFETY: The local console is live until the previous selection is restored.
    let previous = unsafe { video::console_select(&mut console) };
    let mut cols = 0;
    let mut rows = 0;
    let mut col = 0;
    let mut row = 0;
    video::console_get_metrics(&mut cols, &mut rows);
    video::console_get_position(&mut col, &mut row);
    // SAFETY: The selected console and font remain live for these calls.
    unsafe {
        video::console_set_font(core::ptr::null_mut(), &font);
        video::console_set_window(core::ptr::null_mut(), 75, 25, 20, 20);
    }
    let mut window_col = 0;
    let mut window_row = 0;
    video::console_get_position(&mut window_col, &mut window_row);
    // SAFETY: Restore the selection returned by console_select.
    let selected = unsafe { video::console_select(previous) };
    let default_ok = !default.is_null() && unsafe { (*default).font.num_chars == 256 };
    logger.record(
        "Video console selection exposes metrics and position",
        core::ptr::eq(selected, &console) && cols == 80 && rows == 30 && col == 9 && row == 6,
    );
    logger.record(
        "Video console window clips and font copies",
        console.window_x == 75
            && console.window_y == 25
            && console.window_width == 6
            && console.window_height == 6
            && window_col == 1
            && window_row == 1
            && console.font.gfx == glyph.as_mut_ptr()
            && console.font.ascii_offset == 32
            && console.font.num_chars == 96,
    );
    logger.record("Video default console supplies its font", default_ok);
    // SAFETY: `previous` is the live console that was active before the local selection.
    let clear_ready = unsafe { !previous.is_null() && !(*previous).destbuffer.is_null() };
    if clear_ready {
        unsafe {
            (*previous).cursor_x = 9;
            (*previous).cursor_y = 6;
        }
    }
    video::console_clear();
    let mut clear_col = 0;
    let mut clear_row = 0;
    video::console_get_position(&mut clear_col, &mut clear_row);
    logger.record(
        "Video console clear resets the cursor",
        clear_ready && clear_col == 1 && clear_row == 1,
    );

    let short_image = [0u8; 3];
    let invalid_blits = video::console_blit_rgba(0, 0, 0, 1, 1, 1, &[0; 4]) == Err(-1)
        && video::console_blit_rgba(0, 0, 1, 1, 0, 1, &[0; 4]) == Err(-1)
        && video::console_blit_rgba(0, 0, 1, 1, 1, 1, &short_image) == Err(-1);
    logger.record("Video RGBA blit rejects invalid image sizes", invalid_blits);
}

#[cfg(feature = "dolphin-automation")]
fn probe_video_register_checks(logger: &mut ProbeLogger) {
    use ogc_video as video;
    use ogc_video::sys as raw_video;
    logger.report_step("Video register checks and retrace waits");
    let Some(regions) = crate::probe_support::framebuffer_regions() else {
        logger.record("Video register fixture has two framebuffers", false);
        return;
    };
    let Some(mut active) = crate::probe_support::framebuffer_mode() else {
        logger.record("Video register fixture has an active mode", false);
        return;
    };
    let mode = &mut active as *mut video::GxrModeObj;
    // SAFETY: The live mode and both complete framebuffer regions belong to the probe.
    let mut other_mode = unsafe { *mode };
    other_mode.vi_tv_mode ^= 2;
    let saved_irq = ogc_irq::irq_disable();
    let framebuffer = raw_video::get_next_framebuffer();
    let other = if framebuffer as usize == regions[0].start {
        regions[1].start
    } else {
        regions[0].start
    } as *mut core::ffi::c_void;
    let registers = 0xcc00_2000usize as *const u16;
    let read = |index: usize| unsafe { core::ptr::read_volatile(registers.add(index)) };
    let snapshot = raw_video::read_register_snapshot();
    let direct = snapshot.control == read(1)
        && snapshot.vertical_timing == read(0)
        && snapshot.top_field_high == read(14)
        && snapshot.top_field_low == read(15)
        && snapshot.bottom_field_high == read(18)
        && snapshot.bottom_field_low == read(19)
        && snapshot.current_framebuffer == raw_video::get_current_framebuffer() as usize
        && snapshot.next_framebuffer == framebuffer as usize;
    let control = unsafe {
        video::control_register_matches(mode) && !video::control_register_matches(&mut other_mode)
    };
    let raw_control = unsafe {
        raw_video::control_register_matches(mode) == 1
            && raw_video::control_register_matches(&mut other_mode) == 0
    };
    let framebuffer_match = unsafe {
        video::framebuffer_registers_match(framebuffer, mode)
            && !video::framebuffer_registers_match(other, mode)
    };
    let raw_framebuffer_match = unsafe {
        raw_video::framebuffer_registers_match(framebuffer, mode) == 1
            && raw_video::framebuffer_registers_match(other, mode) == 0
    };
    let mode_value = active.vi_tv_mode;
    let expected_tv = match (mode_value >> 2) & 7 {
        0 | 3 => 0,
        2 => 2,
        5 => 5,
        _ => 1,
    };
    let expected_scan = if read(54) & 1 != 0 {
        2
    } else {
        u32::from((read(1) >> 2) & 1)
    };
    let tv = video::get_current_tv_mode();
    let raw_tv = raw_video::get_current_tv_mode();
    let scan = video::get_video_scan_mode();
    ogc_irq::irq_restore(saved_irq);
    let before = raw_video::retrace_count();
    video::wait_vsync();
    let after = raw_video::retrace_count();
    raw_video::wait_v_sync();
    let raw_after = raw_video::retrace_count();
    logger.note_u32("Video fixture configured mode", mode_value);
    let preferred = unsafe { video::get_preferred_mode(core::ptr::null_mut()) };
    if !preferred.is_null() {
        logger.note_u32("Video current preferred mode", unsafe {
            (*preferred).vi_tv_mode
        });
    }
    logger.record("Video raw register snapshot matches VI registers", direct);
    logger.record("Video control match distinguishes mode", control);
    logger.record("Video raw control match distinguishes mode", raw_control);
    logger.record(
        "Video framebuffer match distinguishes buffers",
        framebuffer_match,
    );
    logger.record(
        "Video raw framebuffer match distinguishes buffers",
        raw_framebuffer_match,
    );
    logger.record(
        "Video current TV mode matches configured mode",
        tv == expected_tv,
    );
    logger.record(
        "Video raw TV mode matches configured mode",
        raw_tv == expected_tv,
    );
    logger.record(
        "Video scan mode matches VI registers",
        scan == expected_scan,
    );
    logger.record("Video wait_vsync observes retrace", after != before);
    logger.record("Video raw wait_v_sync observes retrace", raw_after != after);
}

#[cfg(feature = "dolphin-automation")]
fn probe_video_snapshot_consistency(
    logger: &mut ProbeLogger,
    mode: *mut ogc_video::GxrModeObj,
    original: *mut core::ffi::c_void,
    other: *mut core::ffi::c_void,
) {
    use ogc_video as video;

    // Keep blackout active while swapping the probe's two retained buffers.
    unsafe extern "C" fn alternate(count: u32) {
        if let Some([a, b]) = crate::probe_support::framebuffer_regions() {
            let next = if count & 1 == 0 { a.start } else { b.start };
            // SAFETY: The probe keeps both XFBs live for this entire callback.
            unsafe { video::set_next_framebuffer(next as *mut core::ffi::c_void) };
            video::flush();
        }
    }

    let saved_pre = video::set_pre_retrace_callback(None);
    let saved_post = video::set_post_retrace_callback(None);
    let select = |fb| {
        // SAFETY: This test uses the probe's two live, mode-sized XFBs.
        unsafe { video::set_next_framebuffer(fb) };
        video::flush();
        video::wait_vsync_timeout_us(200_000)
            && video::get_current_framebuffer() == fb
            && unsafe { video::framebuffer_registers_match(fb, mode) }
    };
    video::set_black(true);
    let first = select(original);
    let a = video::read_register_snapshot();
    let second = select(other);
    let b = video::read_register_snapshot();
    let field_words = |s: video::VideoRegisterSnapshot| {
        [
            s.top_field_high,
            s.top_field_low,
            s.bottom_field_high,
            s.bottom_field_low,
        ]
    };
    let mut torn = 0u32;
    let mut contradictory = 0u32;
    let mut seen = 0u8;
    const RETRACES: u32 = 16;
    let start = video::retrace_count();
    let now = ogc_core::powerpc::read_timebase();
    let limit = u64::from(video::timer_clock_hz());
    video::set_pre_retrace_callback(Some(alternate));
    while video::retrace_count().wrapping_sub(start) < RETRACES
        && ogc_core::powerpc::read_timebase().wrapping_sub(now) < limit
    {
        // SAFETY: The mode and buffers outlive the retrace callback.
        let proof = unsafe { video::hardware_proof(mode, original) };
        if proof.registers == a {
            seen |= 1;
        } else if proof.registers == b {
            seen |= 2;
        } else {
            torn += 1;
        }
        if !proof.control_register_matches
            || proof.next_framebuffer_registers_match
                != (field_words(proof.registers) == field_words(a))
        {
            contradictory += 1;
        }
    }
    video::set_pre_retrace_callback(None);
    let frames = video::retrace_count().wrapping_sub(start);
    video::set_black(false);
    let restored = select(original);
    video::set_post_retrace_callback(saved_post);
    video::set_pre_retrace_callback(saved_pre);
    logger.note_u32("VI snapshot retraces", frames);
    logger.note_u32("VI snapshot mixed fields", torn);
    logger.note_u32("VI snapshot contradictory verdicts", contradictory);
    logger.record(
        "VI snapshot observes both buffers and restores display",
        first
            && second
            && restored
            && field_words(a) != field_words(b)
            && seen == 3
            && frames >= RETRACES,
    );
    logger.record("VI snapshot contains one retrace state", torn == 0);
    logger.record(
        "VI verdict agrees with recorded registers",
        contradictory == 0,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_video_framebuffer_updates(logger: &mut ProbeLogger) {
    use ogc_video as video;
    use ogc_video::sys as raw_video;
    logger.report_step("Video framebuffer updates and display state");
    let Some(regions) = crate::probe_support::framebuffer_regions() else {
        logger.record("Video update fixture has two framebuffers", false);
        return;
    };
    let Some(mut active) = crate::probe_support::framebuffer_mode() else {
        logger.record("Video update fixture has an allocated mode", false);
        return;
    };
    let mode = &mut active as *mut video::GxrModeObj;
    let original = raw_video::get_current_framebuffer();
    let next = raw_video::get_next_framebuffer();
    if original != next
        || (original as usize != regions[0].start && original as usize != regions[1].start)
    {
        logger.record("Video update fixture has one stable framebuffer", false);
        return;
    }
    let other = if original as usize == regions[0].start {
        regions[1].start
    } else {
        regions[0].start
    } as *mut core::ffi::c_void;
    probe_video_snapshot_consistency(logger, mode, original, other);
    // SAFETY: Both framebuffers remain allocated for the complete probe.
    unsafe { raw_video::set_framebuffer(other) };
    let raw_immediate = unsafe { raw_video::framebuffer_registers_match(other, mode) == 1 };
    // Immediate MMIO is not a new published or retrace-latched pointer.
    let original_latched = || {
        raw_video::get_current_framebuffer() == original
            && raw_video::get_next_framebuffer() == original
    };
    let immediate_getters = original_latched();
    // Request A again even though both getters still say A. Check the actual
    // register pairs after a retrace, not just the unchanged getters.
    unsafe { raw_video::set_next_framebuffer(original) };
    raw_video::flush();
    let scheduled_restore = raw_video::wait_v_sync_timeout_us(100_000)
        && original_latched()
        && unsafe { raw_video::framebuffer_registers_match(original, mode) == 1 };

    // An already flushed A must survive a later immediate B. Conversely,
    // a flush without a framebuffer write must not replay A over B.
    let pending_write = |schedule: bool| {
        let saved_irq = ogc_irq::irq_disable();
        if schedule {
            unsafe { raw_video::set_next_framebuffer(original) };
        }
        raw_video::flush();
        unsafe { raw_video::set_framebuffer(other) };
        ogc_irq::irq_restore(saved_irq);
        let expected = if schedule { original } else { other };
        raw_video::wait_v_sync_timeout_us(100_000)
            && original_latched()
            && unsafe { raw_video::framebuffer_registers_match(expected, mode) == 1 }
    };
    let unrelated_flush = pending_write(false);
    let queued_restore = pending_write(true);
    unsafe { video::set_framebuffer(original) };
    let wrapper_immediate = unsafe { raw_video::framebuffer_registers_match(original, mode) == 1 };
    unsafe { raw_video::set_next_framebuffer(other) };
    let before_flush = raw_video::get_next_framebuffer() == original;
    raw_video::flush();
    let published = raw_video::get_next_framebuffer() == other;
    for _ in 0..4 {
        if raw_video::get_current_framebuffer() == other {
            break;
        }
        video::wait_vsync();
    }
    let swapped = raw_video::get_current_framebuffer() == other
        && unsafe { raw_video::framebuffer_registers_match(other, mode) == 1 };
    unsafe { video::set_next_framebuffer(original) };
    video::flush();
    for _ in 0..4 {
        if raw_video::get_current_framebuffer() == original {
            break;
        }
        video::wait_vsync();
    }
    let restored = raw_video::get_current_framebuffer() == original
        && raw_video::get_next_framebuffer() == original
        && unsafe { raw_video::framebuffer_registers_match(original, mode) == 1 };
    let previous_right = video::snapshot().next_right_framebuffer;
    // SAFETY: `original` is the live framebuffer used by the active VI mode.
    unsafe { video::set_next_right_framebuffer(original) };
    let right_framebuffer_recorded = video::snapshot().next_right_framebuffer == original as usize;
    // SAFETY: Restore the previously recorded pointer accepted by the same API.
    unsafe { video::set_next_right_framebuffer(previous_right as *mut core::ffi::c_void) };
    let right_framebuffer_restored = video::snapshot().next_right_framebuffer == previous_right;
    let previous_raw_right = raw_video::read_register_snapshot().next_right_framebuffer;
    // SAFETY: `original` is the live framebuffer used by the active VI mode.
    unsafe { raw_video::set_next_right_framebuffer(original) };
    let raw_right_framebuffer_recorded =
        raw_video::read_register_snapshot().next_right_framebuffer == original as usize;
    // SAFETY: Restore the previously recorded pointer accepted by the same API.
    unsafe { raw_video::set_next_right_framebuffer(previous_raw_right as *mut _) };
    let raw_right_framebuffer_restored =
        raw_video::read_register_snapshot().next_right_framebuffer == previous_raw_right;

    let registers = 0xcc00_2000usize as *const u16;
    let saved_irq = ogc_irq::irq_disable();
    let original_vertical = raw_video::read_register_snapshot().vertical_timing;
    raw_video::set_black(1);
    let before_black_flush = raw_video::read_register_snapshot().vertical_timing;
    raw_video::flush();
    let before_black_retrace = raw_video::read_register_snapshot().vertical_timing;
    // A new unflushed request must not overwrite the shadow state.
    raw_video::set_black(0);
    let before_latch = raw_video::read_register_snapshot().vertical_timing;
    ogc_irq::irq_restore(saved_irq);
    let black_latched = raw_video::wait_v_sync_timeout_us(100_000);
    let black_vertical = raw_video::read_register_snapshot().vertical_timing;
    let still_black = raw_video::wait_v_sync_timeout_us(100_000)
        && raw_video::read_register_snapshot().vertical_timing == black_vertical;
    raw_video::flush();
    let visible_latched = raw_video::wait_v_sync_timeout_us(100_000);
    let restored_vertical = raw_video::read_register_snapshot().vertical_timing;
    let cable_register = unsafe { core::ptr::read_volatile(registers.add(55)) };
    let cable = raw_video::have_component_cable();
    let mut copied = unsafe { *mode };
    copied.vi_tv_mode = u32::MAX;
    copied.fb_width = 1;
    copied.xfb_height = 1;
    copied.vi_height = 1;
    copied.xfb_mode = u32::MAX;
    let copied_ptr = unsafe { raw_video::get_preferred_mode(&mut copied) };
    let preferred = unsafe { raw_video::get_preferred_mode(core::ptr::null_mut()) };
    let current = if preferred.is_null() {
        active
    } else {
        unsafe { *preferred }
    };
    let expected_format = match conf::get_video() {
        1 if conf::get_eu_rgb60() > 0 => 5,
        1 => 1,
        2 => 2,
        _ => 0,
    };
    let expected_progressive = conf::get_progressive_scan() > 0 && cable != 0;
    let mode_ok = !preferred.is_null()
        && core::ptr::eq(copied_ptr, &copied)
        && copied.vi_tv_mode == current.vi_tv_mode
        && copied.vi_tv_mode == ((expected_format << 2) | (u32::from(expected_progressive) * 2))
        && copied.fb_width == current.fb_width
        && copied.xfb_height == current.xfb_height
        && copied.vi_height == current.vi_height
        && copied.xfb_mode == current.xfb_mode;

    // VIDEO_Init clears pending register writes, not currentFb / nextFb.
    // Both XFBs remain allocated. Hold off retrace until after reinitialization,
    // then check the actual VI register pairs separately from those getters.
    let matches = |fb| unsafe { raw_video::framebuffer_registers_match(fb, mode) == 1 };
    let reset = |publish: bool, immediate: bool| {
        let saved_irq = ogc_irq::irq_disable();
        let pre = raw_video::set_pre_retrace_callback(None);
        let post = raw_video::set_post_retrace_callback(None);
        if immediate {
            unsafe { raw_video::set_framebuffer(other) };
        }
        let (shown, staged) = if immediate {
            (other, original)
        } else {
            (original, other)
        };
        unsafe { raw_video::set_next_framebuffer(staged) };
        if publish {
            raw_video::flush();
        }
        let before = matches(shown) && !matches(staged);
        raw_video::init();
        let unchanged = matches(shown) && !matches(staged);
        let retained = raw_video::get_current_framebuffer() == original
            && raw_video::get_next_framebuffer() == if publish { staged } else { original };
        raw_video::set_black(1);
        raw_video::flush();
        let published = raw_video::get_next_framebuffer() == staged
            && raw_video::get_current_framebuffer() == original;
        ogc_irq::irq_restore(saved_irq);
        let latched = raw_video::wait_v_sync_timeout_us(100_000);
        let unchanged_after = matches(shown) && !matches(staged);
        let getters = retained && published && raw_video::get_current_framebuffer() == staged;

        unsafe { raw_video::set_next_framebuffer(original) };
        raw_video::set_black(0);
        raw_video::flush();
        let back =
            raw_video::wait_v_sync_timeout_us(100_000) && matches(original) && original_latched();
        raw_video::set_pre_retrace_callback(pre);
        raw_video::set_post_retrace_callback(post);
        (
            before && unchanged && latched && back,
            unchanged_after,
            getters,
        )
    };
    let staged = reset(false, false);
    let published_reset = reset(true, false);
    let immediate_reset = reset(true, true);
    logger.record(
        "VI reinit before, retraces and restores",
        staged.0 && published_reset.0 && immediate_reset.0,
    );
    logger.record(
        "VI reinit retains getter publication and latching",
        staged.2 && published_reset.2 && immediate_reset.2,
    );
    logger.record("VI reinit drops staged B before blank-only flush", staged.1);
    logger.record(
        "VI reinit drops published B before blank-only flush",
        published_reset.1,
    );
    logger.record(
        "VI reinit leaves immediate B in hardware",
        immediate_reset.1,
    );
    logger.record("Video raw immediate framebuffer programs VI", raw_immediate);
    logger.record(
        "Video immediate preserves published getters",
        immediate_getters,
    );
    logger.record(
        "Video scheduled A restores registers after immediate B",
        scheduled_restore,
    );
    logger.record(
        "Video empty flush leaves immediate B in VI",
        unrelated_flush,
    );
    logger.record("Video queued A survives later immediate B", queued_restore);
    logger.record(
        "Video wrapper immediate framebuffer programs VI",
        wrapper_immediate,
    );
    logger.record(
        "Video raw next framebuffer latches after flush",
        before_flush && published && swapped,
    );
    logger.record(
        "Video raw flush publishes framebuffer",
        before_flush && published && swapped,
    );
    logger.record("Video framebuffer fixture restored", restored);
    logger.record(
        "Video raw black toggles vertical display",
        original_vertical & 0xfff0 != 0
            && before_black_flush == original_vertical
            && before_black_retrace == original_vertical
            && before_latch == original_vertical
            && black_latched
            && black_vertical & 0xfff0 == 0
            && still_black
            && visible_latched
            && restored_vertical == original_vertical,
    );
    logger.record(
        "Video raw component cable matches VI register",
        cable == u32::from(cable_register & 1),
    );
    logger.record(
        "Video raw preferred mode copies into caller storage",
        mode_ok,
    );
    logger.record(
        "Video right framebuffer setter records and restores its pointer",
        right_framebuffer_recorded && right_framebuffer_restored,
    );
    logger.record(
        "Video raw right framebuffer setter records and restores its pointer",
        raw_right_framebuffer_recorded && raw_right_framebuffer_restored,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_video_console_init_ex(logger: &mut ProbeLogger) {
    use ogc_video as video;

    logger.report_step("Video extended console initialization");
    let active = crate::probe_support::framebuffer_mode();
    let framebuffer = video::get_current_framebuffer();
    if active.is_none() || framebuffer.is_null() {
        logger.record(
            "Video console_init_ex has a live mode and framebuffer",
            false,
        );
        return;
    }

    let Some(mut active) = active else { return };
    let mode = &mut active as *mut video::GxrModeObj;
    let width = active.fb_width as i32;
    let height = active.xfb_height as i32;
    let previous_callback = video::set_post_retrace_callback(None);
    let first = unsafe { video::console_init_ex(mode, 0, 0, width, height) };
    let first_console = video::console_get_default();
    let first_buffer = if first_console.is_null() {
        core::ptr::null_mut()
    } else {
        unsafe { (*first_console).destbuffer }
    };
    let first_layout = !first_buffer.is_null()
        && unsafe {
            (*first_console).con_xres == width / 8 * 8
                && (*first_console).con_yres == height / 16 * 16
                && (*first_console).tgt_stride == width * 2
                && (*first_console).con_stride == width / 8 * 8 * 2
        };

    let second = unsafe { video::console_init_ex(mode, 0, 0, width, height) };
    let second_console = video::console_get_default();
    let second_buffer = if second_console.is_null() {
        core::ptr::null_mut()
    } else {
        unsafe { (*second_console).destbuffer }
    };
    // The application has taken the post-retrace slot back from the buffered
    // console. Switching to a direct XFB must not silently remove its callback.
    static TICKED: AtomicBool = AtomicBool::new(false);
    unsafe extern "C" fn marker(_: u32) {
        TICKED.store(true, Ordering::Release);
    }
    unsafe extern "C" fn pre_marker(_: u32) {}
    let previous_pre = video::sys::set_pre_retrace_callback(Some(pre_marker));
    let installed_callback = video::set_post_retrace_callback(Some(marker));
    let reused_buffer = !first_buffer.is_null() && first_buffer == second_buffer;
    let direct = || unsafe {
        video::console_init_framebuffer(mode, framebuffer, 0, 0, width, height).is_ok()
    };
    let restored = direct();
    TICKED.store(false, Ordering::Release);
    let retraced = video::wait_vsync_timeout_us(250_000);
    let delivered = TICKED.load(Ordering::Acquire);
    // Sample without unregistering either callback. A raw VI registration and
    // a wrapper registration must be visible through the same snapshot.
    let active_hooks = video::snapshot();
    let pre_hook = video::set_pre_retrace_callback(previous_pre);
    let app_hook = video::set_post_retrace_callback(None);
    let no_post = video::snapshot().post_retrace_callback == 0;

    // When the console still owns the slot, the opposite rule applies.
    let buffered = unsafe { video::console_init_ex(mode, 0, 0, 32, 32) }.is_ok();
    let reset = direct();
    let remaining = video::set_post_retrace_callback(previous_callback);
    logger.record(
        "Video snapshot sees raw VI and wrapper callbacks",
        pre_hook.is_some_and(|cb| active_hooks.pre_retrace_callback == cb as usize)
            && app_hook.is_some_and(|cb| active_hooks.post_retrace_callback == cb as usize),
    );
    logger.record("Video snapshot tracks post-retrace removal", no_post);
    logger.record("Video direct console observes a fresh retrace", retraced);
    logger.record(
        "Video direct console preserves application post-retrace delivery",
        restored
            && delivered
            && app_hook
                .is_some_and(|cb| core::ptr::fn_addr_eq(cb, marker as unsafe extern "C" fn(u32))),
    );
    logger.record(
        "Video direct console removes its buffered copy callback",
        buffered && reset && remaining.is_none(),
    );
    logger.record(
        "Video console_init_ex initializes and reuses its console buffer",
        first.is_ok()
            && second.is_ok()
            && first_layout
            && reused_buffer
            && installed_callback.is_some()
            && restored,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_video_console_init(logger: &mut ProbeLogger) {
    use ogc_video as video;

    logger.report_step("Video default console initialization");
    let active = crate::probe_support::framebuffer_mode();
    let display_framebuffer = video::get_current_framebuffer();
    if active.is_none() || display_framebuffer.is_null() {
        logger.record("Video console_init has a live mode and framebuffer", false);
        return;
    }

    let Some(mut active) = active else { return };
    let mode = &mut active as *mut video::GxrModeObj;
    let first = unsafe { video::console_init(core::ptr::null_mut()) };
    let first_console = video::console_get_default();
    let first_framebuffer = if first_console.is_null() {
        core::ptr::null_mut()
    } else {
        unsafe { (*first_console).destbuffer }
    };
    let first_initialized = !first.is_null()
        && !first_framebuffer.is_null()
        && unsafe { (*first_console).console_initialised };

    let second = unsafe { video::console_init(core::ptr::null_mut()) };
    let second_console = video::console_get_default();
    let second_framebuffer = if second_console.is_null() {
        core::ptr::null_mut()
    } else {
        unsafe { (*second_console).destbuffer }
    };
    let repeated_call_reuses_state = first == second
        && first_console == second_console
        && first_framebuffer == second_framebuffer;

    let width = active.fb_width as i32;
    let height = active.xfb_height as i32;
    let restored = unsafe {
        video::console_init_framebuffer(mode, display_framebuffer, 0, 0, width, height).is_ok()
    };
    unsafe {
        video::configure(mode);
        video::set_next_framebuffer(display_framebuffer);
    };
    video::flush();
    for _ in 0..4 {
        video::wait_vsync();
        if video::get_current_framebuffer() == display_framebuffer
            && unsafe { video::hardware_proof(mode, display_framebuffer) }
                .next_framebuffer_registers_match
        {
            break;
        }
    }
    let display_restored = video::get_current_framebuffer() == display_framebuffer
        && unsafe { video::hardware_proof(mode, display_framebuffer) }
            .next_framebuffer_registers_match;
    logger.record(
        "Video console_init initializes once and restores the probe display",
        first_initialized && repeated_call_reuses_state && restored && display_restored,
    );
}

fn probe_video_queries(logger: &mut ProbeLogger) {
    use ogc_video as video;
    // SAFETY: A null destination requests the active preferred mode.
    let preferred = unsafe { video::get_preferred_mode(core::ptr::null_mut()) };
    if preferred.is_null() {
        logger.record(
            "Video framebuffer size aligns width and adds AA rows",
            false,
        );
    } else {
        // SAFETY: The preferred mode points to an initialized mode.
        let mut mode = unsafe { *preferred };
        mode.fb_width = 17;
        mode.xfb_height = 3;
        mode.aa = 0;
        // SAFETY: Both calls use the live local mode.
        let plain = unsafe { video::get_frame_buffer_size(&mut mode) };
        mode.aa = 1;
        let antialiased = unsafe { video::get_frame_buffer_size(&mut mode) };
        logger.record(
            "Video framebuffer size aligns width and adds AA rows",
            plain == 192 && antialiased == 448,
        );
    }
    let tv = video::get_current_tv_mode();
    let scan = video::get_video_scan_mode();
    let line = video::get_current_line();
    let field = video::get_next_field();
    let snapshot = video::snapshot();
    logger.record(
        "Video snapshot retains last queried state",
        snapshot.current_tv_mode == tv
            && snapshot.video_scan_mode == scan
            && snapshot.current_line == line
            && snapshot.next_field == field
            && field <= 1,
    );
    logger.record("Video current line query returns", line <= 1_000);
    logger.record("Video next field query returns", field <= 1);
}

#[cfg(feature = "dolphin-automation")]
fn probe_video_sys_queries(logger: &mut ProbeLogger) {
    use ogc_video::sys as raw_video;

    let line = raw_video::get_current_line();
    let field = raw_video::get_next_field();
    let clock_hz = raw_video::timer_clock_hz();

    logger.record("Video sys current line query stays in range", line <= 1_000);
    logger.record("Video sys next field query is a valid field", field <= 1);
    logger.record(
        "Video sys reports the Broadway timer frequency",
        clock_hz == 60_750_000,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_reset_registration(logger: &mut ProbeLogger) {
    let empty = raw_system::LwpNode {
        next: core::ptr::null_mut(),
        prev: core::ptr::null_mut(),
    };
    let mut first = raw_system::SysResetInfo {
        node: empty,
        func: None,
        prio: 0x7fff_4321,
    };
    let mut second = raw_system::SysResetInfo {
        node: empty,
        func: None,
        prio: 0x7fff_4321,
    };
    let first_ptr = &mut first as *mut raw_system::SysResetInfo;
    let second_ptr = &mut second as *mut raw_system::SysResetInfo;
    // SAFETY: Both records remain live until their removal below.
    unsafe {
        raw_system::sys_register_reset_func(first_ptr);
        raw_system::sys_register_reset_func(second_ptr);
        raw_system::sys_register_reset_func(second_ptr);
    }
    let registered = raw_system::snapshot_reset_registration();
    let linked = first.node.next == second_ptr.cast()
        && second.node.prev == first_ptr.cast()
        && second.node.next != second_ptr.cast();
    // SAFETY: Both records remain live while they are removed.
    unsafe {
        raw_system::sys_unregister_reset_func(second_ptr);
    }
    let unlinked = first.node.next != second_ptr.cast()
        && second.node.next.is_null()
        && second.node.prev.is_null();
    let removed = raw_system::snapshot_reset_registration();
    unsafe {
        raw_system::sys_unregister_reset_func(first_ptr);
    }
    logger.record(
        "System reset registration tracks the same live record",
        linked
            && unlinked
            && registered.register_called
            && registered.register_ptr == second_ptr as usize
            && removed.unregister_called
            && removed.unregister_ptr == second_ptr as usize,
    );
}

#[cfg(feature = "dolphin-automation")]
static SYSTEM_POWER_CALLBACK_COUNT: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn probe_power_callback() {
    SYSTEM_POWER_CALLBACK_COUNT.fetch_add(1, Ordering::Release);
}

#[cfg(feature = "dolphin-automation")]
unsafe extern "C" fn probe_reset_callback(_: u32, _: *mut core::ffi::c_void) {}

#[cfg(feature = "dolphin-automation")]
fn probe_system_callbacks(logger: &mut ProbeLogger) {
    SYSTEM_POWER_CALLBACK_COUNT.store(0, Ordering::Release);
    // SAFETY: The callbacks have static lifetime and the previous handlers are restored.
    let previous = unsafe { raw_system::sys_set_power_callback(Some(probe_power_callback)) };
    ogc_lwp::sys::sleep_ticks(ogc_lwp::sys::TICKS_PER_SECOND / 10);
    unsafe {
        raw_system::sys_do_power_cb();
    }
    let first = raw_system::snapshot_power_dispatch();
    unsafe {
        raw_system::sys_do_power_cb();
    }
    let second = raw_system::snapshot_power_dispatch();
    let replaced = unsafe { raw_system::sys_set_power_callback(previous) };
    let power_ok = first.called
        && first.result
        && second.called
        && !second.result
        && SYSTEM_POWER_CALLBACK_COUNT.load(Ordering::Acquire) == 1
        && replaced.is_some_and(|handler| {
            core::ptr::fn_addr_eq(handler, probe_power_callback as unsafe extern "C" fn())
        });
    logger.record("System power callback dispatch observes cooldown", power_ok);

    let previous = unsafe { raw_system::sys_set_reset_callback(Some(probe_reset_callback)) };
    let replaced = unsafe { raw_system::sys_set_reset_callback(previous) };
    logger.record(
        "System reset callback setter returns previous handler",
        replaced.is_some_and(|handler| {
            core::ptr::fn_addr_eq(
                handler,
                probe_reset_callback as unsafe extern "C" fn(u32, *mut core::ffi::c_void),
            )
        }),
    );
}

#[cfg(feature = "dolphin-automation")]
unsafe fn probe_reset_debug_hook(_: u32, _: u32, _: i32) {}

#[cfg(feature = "dolphin-automation")]
fn probe_system_api_batch(logger: &mut ProbeLogger) {
    let first_reset = raw_system::snapshot_reset_system();
    let second_reset = raw_system::snapshot_reset_system();
    logger.record(
        "Raw reset snapshot returns stable state",
        first_reset == second_reset,
    );

    // SAFETY: The query reads the Wii revision value in supported low memory.
    let revision = unsafe { raw_system::sys_get_hollywood_revision() };
    logger.record(
        "Hollywood revision query marks its hardware snapshot",
        revision == unsafe { raw_system::sys_get_hollywood_revision() }
            && raw_system::snapshot_hardware_probe().hollywood_revision_called,
    );

    // SAFETY: The reset-button query reads the PI reset-button register.
    let reset_down = unsafe { raw_system::sys_reset_button_down() };
    logger.record(
        "Reset button query returns its documented boolean value",
        reset_down <= 1 && raw_system::snapshot_hardware_probe().reset_button_called,
    );

    let reload_stub = raw_system::sys_hbc_reload_stub_present();
    logger.record(
        "HBC reload-stub query returns a stable result",
        reload_stub == raw_system::sys_hbc_reload_stub_present(),
    );
    let fp_stage = raw_system::sys_runtime_fp_disabled_stage();
    logger.record("Runtime FP disabled stage remains clear", fp_stage == 0);
    let stdout = raw_system::sys_stdio_report_uses_stdout();
    logger.record(
        "System stdio report mode query returns stable state",
        stdout == raw_system::sys_stdio_report_uses_stdout(),
    );

    let previous = raw_system::set_reset_debug_hook(Some(probe_reset_debug_hook));
    let restored = raw_system::set_reset_debug_hook(previous);
    logger.record(
        "Reset debug hook setter returns and restores the previous hook",
        restored.is_some_and(|hook| {
            core::ptr::fn_addr_eq(hook, probe_reset_debug_hook as unsafe fn(u32, u32, i32))
        }),
    );
}

#[cfg(feature = "dolphin-automation")]
fn es_argument_guard_results() -> [(&'static str, i32); 4] {
    let launch = unsafe { es::launch_title(0, core::ptr::null()) };
    let background = unsafe { es::launch_title_background(0, core::ptr::null()) };
    let identify = unsafe {
        es::identify(
            core::ptr::null(),
            0,
            core::ptr::null(),
            0,
            core::ptr::null(),
            0,
            core::ptr::null_mut(),
        )
    };
    let verify = unsafe {
        es::verify_with_ticket_view(
            core::ptr::null(),
            0,
            core::ptr::null(),
            0,
            core::ptr::null(),
            core::ptr::null_mut(),
        )
    };
    [
        ("ES launch rejects null ticket view", launch),
        ("ES background launch rejects null ticket view", background),
        ("ES identify rejects invalid ticket size", identify),
        ("ES verify rejects null signed metadata", verify),
    ]
}

#[cfg(feature = "dolphin-automation")]
fn es_invalid_argument_guard_results() -> [(&'static str, i32); 10] {
    let verify_ticket = unsafe {
        raw_es::di_verify_with_ticket_view(
            core::ptr::null(),
            0,
            core::ptr::null(),
            0,
            core::ptr::null(),
            core::ptr::null_mut(),
        )
    };

    let add_title = unsafe {
        raw_es::add_title_start(
            core::ptr::null(),
            0,
            core::ptr::null(),
            0,
            core::ptr::null(),
            0,
        )
    };

    let add_content = unsafe { raw_es::add_content_data(-1, core::ptr::null(), 0) };

    let export_title = unsafe { raw_es::export_title_init(0, core::ptr::null_mut(), 0) };

    let export_content = unsafe { raw_es::export_content_data(-1, core::ptr::null_mut(), 0) };

    let sign = unsafe {
        raw_es::sign(
            core::ptr::null(),
            1,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        )
    };

    let verify = unsafe {
        raw_es::verify_sign(
            core::ptr::null(),
            1,
            core::ptr::null(),
            core::ptr::null(),
            0,
        )
    };

    let add_ticket = unsafe {
        raw_es::add_ticket(
            core::ptr::null(),
            0,
            core::ptr::null(),
            0,
            core::ptr::null(),
            0,
        )
    };

    let delete_ticket = unsafe { raw_es::delete_ticket(core::ptr::null()) };

    let reimport = unsafe { raw_es::reimport_title_init(core::ptr::null(), 0) };
    [
        (
            "ES ticket-view verifier rejects null metadata",
            verify_ticket,
        ),
        ("ES title add rejects null metadata", add_title),
        ("ES content add rejects empty input", add_content),
        (
            "ES title export rejects an empty output buffer",
            export_title,
        ),
        (
            "ES content export rejects an empty output buffer",
            export_content,
        ),
        ("ES signing rejects null buffers", sign),
        ("ES signature verifier rejects null buffers", verify),
        ("ES ticket add rejects invalid size", add_ticket),
        ("ES ticket delete rejects null view", delete_ticket),
        ("ES title reimport rejects null metadata", reimport),
    ]
}

#[cfg(feature = "dolphin-automation")]
fn probe_es_argument_guard_lifecycle(logger: &mut ProbeLogger) {
    // The preceding general ES checks close their session. A null output is
    // rejected before any IOS request, and distinguishes closed from ready.
    let before = unsafe { es::get_device_id(core::ptr::null_mut()) };
    logger.note_i32("ES argument guards before init", before);
    let closed = es_argument_guard_results();
    let closed_raw = es_invalid_argument_guard_results();

    logger.record(
        "ES argument guards start with a closed descriptor",
        before == es::ES_ENOTINIT,
    );
    let mut each_closed = true;
    for (label, rc) in closed.into_iter().chain(closed_raw) {
        logger.note(&alloc::format!("ES closed guard rc={rc}: {label}"));
        each_closed &= rc == es::ES_ENOTINIT;
    }
    logger.record(
        "ES closed argument guards report not initialized",
        each_closed,
    );

    // Do not take ownership of an already-open session. Only the test that
    // opens the descriptor may close it.
    let opened = if before == es::ES_ENOTINIT {
        es::init()
    } else {
        before
    };
    logger.note_i32("ES argument guards init rc", opened);
    let ready = unsafe { es::get_device_id(core::ptr::null_mut()) };
    logger.note_i32("ES argument guards ready rc", ready);
    logger.record(
        "ES argument guards open a private probe session",
        opened == 0 && ready == es::ES_EINVAL,
    );
    for (label, rc) in es_argument_guard_results()
        .into_iter()
        .chain(es_invalid_argument_guard_results())
    {
        logger.note(&alloc::format!("ES ready guard rc={rc}: {label}"));
        logger.record(label, opened == 0 && rc == es::ES_EINVAL);
    }

    // init can fail after opening ES, for example during FS registration.
    // In that case close the descriptor too, but retain the failed verdict.
    let closed = if before == es::ES_ENOTINIT && ready == es::ES_EINVAL {
        es::close()
    } else {
        ready
    };
    logger.note_i32("ES argument guards close rc", closed);
    let after = unsafe { es::get_device_id(core::ptr::null_mut()) };
    logger.note_i32("ES argument guards after checks", after);
    logger.record(
        "ES argument guards restore a closed descriptor",
        closed == 0 && after == es::ES_ENOTINIT,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_sram_lock_lifecycle(logger: &mut ProbeLogger) {
    let sram = unsafe { raw_system::_sys_lock_sram() };
    let sync_result = unsafe { raw_system::_sys_sync_sram() };
    let unlock = unsafe { raw_system::_sys_unlock_sram(0) };

    let extended = unsafe { raw_system::_sys_lock_sram_ex() };
    let extended_unlock = unsafe { raw_system::_sys_unlock_sram_ex(0) };

    // SRAM locks disable interrupts. Record only after both locks are released
    // so pagination cannot wait for VI retraces while interrupts are disabled.
    logger.record("System SRAM lock returns access", !sram.is_null());
    logger.record("System SRAM sync reports current state", sync_result <= 1);
    logger.record(
        "System SRAM unlock without write returns ready",
        unlock == 1,
    );
    logger.record("Extended SRAM lock returns access", !extended.is_null());
    logger.record(
        "Extended SRAM unlock without write returns ready",
        extended_unlock == 1,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_framebuffer_null_mode(logger: &mut ProbeLogger) {
    // SAFETY: A null video mode is an explicitly supported zero-size query.
    let framebuffer = unsafe { raw_system::sys_allocate_framebuffer(core::ptr::null_mut()) };
    let snapshot = raw_system::snapshot_framebuffer();
    logger.record(
        "System framebuffer rejects null mode",
        framebuffer.is_null(),
    );
    logger.record(
        "System framebuffer snapshot records null mode",
        snapshot.called && snapshot.rmode == 0 && snapshot.bytes == 0,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_protect_range_snapshot(logger: &mut ProbeLogger) {
    let address = core::ptr::dangling_mut::<u8>().cast();
    // SAFETY: The invalid channel records the call and returns before MMIO access.
    unsafe { raw_system::sys_protect_range(u32::MAX, address, 0x1234, 0x5678) };
    let snapshot = raw_system::snapshot_protect_range();
    logger.record(
        "System protection call records its arguments",
        snapshot.called
            && snapshot.chan == u32::MAX
            && snapshot.addr == address
            && snapshot.bytes == 0x1234
            && snapshot.cntrl == 0x5678,
    );
    let reread = raw_system::snapshot_protect_range();
    logger.record(
        "System protection snapshot returns recorded arguments",
        reread == snapshot,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_pmc_lifecycle(logger: &mut ProbeLogger) {
    // SAFETY: Dolphin supports these performance monitor register operations.
    unsafe { raw_system::sys_start_pmc(0x1234, 0x5678) };
    let started = raw_system::snapshot_pmc();
    logger.record(
        "PMC start stores control values",
        started.started
            && !started.dumped
            && started.mcr0val == 0x1234
            && started.mcr1val == 0x5678,
    );
    // SAFETY: Read the counters configured above.
    unsafe { raw_system::sys_dump_pmc() };
    let dumped = raw_system::snapshot_pmc();
    logger.record(
        "PMC dump marks counters read",
        dumped.started && dumped.dumped,
    );
    // SAFETY: Stop and reset the counters configured above.
    unsafe { raw_system::sys_stop_pmc() };
    let stopped = raw_system::snapshot_pmc();
    logger.record("PMC stop marks counters stopped", stopped.stopped);
    // SAFETY: Reset the performance counters configured above.
    unsafe { raw_system::sys_reset_pmc() };
    let reset = raw_system::snapshot_pmc();
    logger.record(
        "PMC reset clears started state",
        reset.reset && !reset.started,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_usb_api_batch(logger: &mut ProbeLogger) {
    use core::ffi::c_void;
    use ogc_usb::sys as usb_sys;

    let open_rc = unsafe { usb_sys::open_device(0, 0, 0, core::ptr::null_mut()) };
    logger.record(
        "USB open rejects a null output descriptor",
        open_rc == usb_sys::USB_FAILED,
    );

    let close_rc = unsafe { usb_sys::close_device(core::ptr::null_mut()) };
    logger.record(
        "USB close rejects a null descriptor pointer",
        close_rc == usb_sys::USB_FAILED,
    );

    let close_async_rc =
        unsafe { usb_sys::close_device_async(core::ptr::null_mut(), None, core::ptr::null_mut()) };
    logger.record(
        "USB async close rejects a null descriptor pointer",
        close_async_rc < 0,
    );

    let description_rc = unsafe { usb_sys::get_device_description(0, core::ptr::null_mut()) };
    logger.record(
        "USB device description rejects a null output",
        description_rc == usb_sys::USB_FAILED,
    );

    let descriptors_rc = unsafe { usb_sys::get_descriptors(0, core::ptr::null_mut()) };
    logger.record(
        "USB descriptor query rejects a null output",
        descriptors_rc == usb_sys::USB_FAILED,
    );

    // SAFETY: The null data pointer is an explicitly rejected input.
    let generic_rc = unsafe {
        usb_sys::get_generic_descriptor(0, usb_sys::USB_DT_DEVICE, 0, 0, core::ptr::null_mut(), 18)
    };
    logger.record(
        "USB generic descriptor rejects a null buffer",
        generic_rc == usb_sys::USB_FAILED,
    );

    // SAFETY: The null descriptor pointer is an explicitly rejected input.
    let hid_rc = unsafe { usb_sys::get_hid_descriptor(0, 0, core::ptr::null_mut(), 9) };
    logger.record("USB HID descriptor rejects a null output", hid_rc < 0);

    // SAFETY: The null report buffer is an explicitly rejected input.
    let report_rc =
        unsafe { usb_sys::get_report_descriptor(0, 0, core::ptr::null_mut::<c_void>(), 8) };
    logger.record("USB report descriptor rejects a null buffer", report_rc < 0);

    let mut count = u8::MAX;
    // SAFETY: A null descriptor array with a nonzero capacity is rejected
    // before it is read or written; `count` is a valid writable output.
    let list_rc = unsafe { usb_sys::get_device_list(core::ptr::null_mut(), 1, 0, &mut count) };
    logger.record(
        "USB device list rejects a null array without changing count",
        list_rc == usb_sys::USB_FAILED && count == u8::MAX,
    );

    // SAFETY: This query rejects a null destination before it accesses it.
    let string_rc = unsafe { usb_sys::get_ascii_string(0, 1, 0x0409, 1, core::ptr::null_mut()) };
    logger.record(
        "USB ASCII string query rejects a null buffer",
        string_rc < 0,
    );

    // SAFETY: The null descriptor is explicitly accepted as a no-op.
    unsafe { usb_sys::free_descriptors(core::ptr::null_mut()) };
    logger.record("USB descriptor free accepts a null descriptor", true);
}

#[cfg(feature = "dolphin-automation")]
fn probe_usb_lifecycle(logger: &mut ProbeLogger) {
    use ogc_usb as usb;

    logger.report_step("USB service lifecycle");
    let initialize = usb::initialize();
    logger.record(
        "USB service initializes with the raw API",
        initialize == usb::USB_OK,
    );
    let deinitialize = usb::deinitialize();
    logger.record(
        "USB service deinitializes after raw initialization",
        deinitialize == usb::USB_OK,
    );

    let try_initialize = usb::try_initialize();
    logger.record(
        "USB fallible initialization reports success",
        try_initialize.is_ok(),
    );
    let try_deinitialize = usb::try_deinitialize();
    logger.record(
        "USB fallible deinitialization reports success",
        try_deinitialize.is_ok(),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_usb_sys_lifecycle(logger: &mut ProbeLogger) {
    logger.report_step("USB raw system lifecycle");

    let initialized = ogc_usb::sys::initialize();
    logger.record(
        "USB sys initialize starts both host services",
        initialized == ogc_usb::USB_OK,
    );
    let deinitialized = ogc_usb::sys::deinitialize();
    logger.record(
        "USB sys deinitialize stops both host services",
        deinitialized == ogc_usb::USB_OK,
    );

    let vendor_initialized = ogc_usb::sys::initialize_vendor();
    logger.record(
        "USB sys vendor initialize starts the vendor host",
        vendor_initialized == ogc_usb::USB_OK,
    );
    let vendor_deinitialized = ogc_usb::sys::deinitialize_vendor();
    logger.record(
        "USB sys vendor deinitialize stops the vendor host",
        vendor_deinitialized == ogc_usb::USB_OK,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_usb_mouse_lifecycle(logger: &mut ProbeLogger) {
    use ogc_usb as usb;

    logger.report_step("USB mouse lifecycle");
    let initialize = usb::mouse::init();
    logger.record(
        "USB mouse initializes its worker",
        initialize == usb::USB_OK,
    );
    let deinitialize = usb::mouse::deinit();
    let usb_cleanup = if deinitialize == 1 {
        usb::deinitialize()
    } else {
        usb::USB_FAILED
    };
    logger.record(
        "USB mouse deinitialization joins its worker and releases state",
        deinitialize == 1 && !usb::mouse::is_connected() && usb_cleanup == usb::USB_OK,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_usb_raw_invalid_handle_operations(logger: &mut ProbeLogger) {
    use ogc_usb as usb;
    probe_usb_device_notifications(logger);
    // SAFETY: The descriptor buffer points to writable storage. A zero
    // capacity prevents the driver from reading or writing that entry.
    let mut unused_entry = core::mem::MaybeUninit::<usb::UsbDeviceEntry>::uninit();
    let mut count = u8::MAX;
    let list_result = unsafe {
        usb::get_device_list(unused_entry.as_mut_ptr(), 0, usb::USB_CLASS_HID, &mut count)
    };
    logger.record(
        "USB zero-capacity device list returns an empty result",
        list_result == usb::USB_OK && count == 0,
    );
    // SAFETY: An invalid descriptor is rejected before callback registration.
    let removal_result =
        unsafe { usb::device_removal_notify_async(-1, None, core::ptr::null_mut()) };
    logger.record(
        "USB removal notification rejects an invalid descriptor",
        removal_result < 0,
    );
    let mut ascii = [0xa5; 8];
    // SAFETY: `ascii` is a valid writable buffer. The invalid descriptor is
    // rejected before the USB service can write to it.
    let ascii_result = unsafe {
        usb::get_ascii_string(-1, 1, 0x0409, ascii.len() as u16, ascii.as_mut_ptr().cast())
    };
    logger.record(
        "USB ASCII string rejects an invalid descriptor without changing output",
        ascii_result < 0 && ascii == [0xa5; 8],
    );
    logger.record(
        "USB mouse event queue starts empty",
        usb::mouse::get_event(None) == 0,
    );
    logger.record(
        "USB mouse event flush preserves an empty queue",
        usb::mouse::flush_events() == 0,
    );
    logger.record(
        "USB mouse reports disconnected before initialization",
        !usb::mouse::is_connected(),
    );
    logger.record(
        "USB open handle rejects an invalid device id",
        usb::open_device_handle(-1, 0, 0).is_err(),
    );
    let mut close_fd = -1;
    logger.record(
        "USB handle close rejects an invalid descriptor",
        usb::close_device_handle(&mut close_fd).is_err() && close_fd == -1,
    );
    let mut async_close_fd = -1;
    // SAFETY: The descriptor pointer is valid. The invalid descriptor returns
    // before USB registers or invokes an asynchronous callback.
    let async_close =
        unsafe { usb::close_device_async(&mut async_close_fd, None, core::ptr::null_mut()) };
    logger.record(
        "USB async handle close rejects an invalid descriptor",
        async_close < 0 && async_close_fd == -1,
    );
    let mut try_async_close_fd = -1;
    // SAFETY: The descriptor pointer is valid and the invalid descriptor is
    // rejected before callback registration.
    let try_async_close = unsafe {
        usb::try_close_device_async(&mut try_async_close_fd, None, core::ptr::null_mut())
    };
    logger.record(
        "USB fallible async close maps an invalid descriptor",
        try_async_close.is_err() && try_async_close_fd == -1,
    );
    logger.record(
        "USB report descriptor size rejects an invalid handle",
        usb::get_report_descriptor_size(-1, 0) < 0,
    );
    logger.record(
        "USB raw suspend rejects invalid handle",
        usb::suspend_device(-1) < 0,
    );
    logger.record(
        "USB raw resume rejects invalid handle",
        usb::resume_device(-1) < 0,
    );
    logger.record(
        "USB raw configuration rejects invalid handle",
        usb::set_configuration(-1, 1) < 0,
    );
    logger.record(
        "USB raw alternate interface rejects invalid handle",
        usb::set_alternative_interface(-1, 0, 0) < 0,
    );
    logger.record(
        "USB raw clear halt rejects invalid handle",
        usb::clear_halt(-1, 0x81) < 0,
    );
    logger.record(
        "USB configuration query rejects invalid handle",
        usb::configuration(-1).is_err(),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_usb_device_notifications(logger: &mut ProbeLogger) {
    use ogc_usb as usb;

    let change_userdata = core::ptr::addr_of!(USB_CHANGE_USERDATA_TOKEN)
        .cast_mut()
        .cast::<core::ffi::c_void>();
    let removal_userdata = core::ptr::addr_of!(USB_REMOVAL_USERDATA_TOKEN)
        .cast_mut()
        .cast::<core::ffi::c_void>();
    logger.report_step("USB device change and removal notifications");

    let initialize = usb::initialize();
    logger.note_i32("USB notification service initialize result", initialize);
    if initialize != usb::USB_OK {
        logger.record("USB notification service initializes", false);
        return;
    }

    let mut entries = [usb::UsbDeviceEntry::default(); 8];
    let device_count = match usb::device_list(&mut entries, 0) {
        Ok(count) => {
            logger.note_u32("USB notification guest device count", count as u32);
            for (index, entry) in entries.iter().take(count).enumerate() {
                logger.note_i32_index("USB notification device id", index as i32, entry.device_id);
                logger.note_hex32_index(
                    "USB notification device VID",
                    index as i32,
                    u32::from(entry.vid),
                );
                logger.note_hex32_index(
                    "USB notification device PID",
                    index as i32,
                    u32::from(entry.pid),
                );
            }
            count
        }
        Err(error) => {
            logger.note_i32("USB notification guest list result", error.raw());
            0
        }
    };

    USB_CHANGE_CALLBACK_COUNT.store(0, Ordering::Release);
    USB_CHANGE_CALLBACK_RESULT.store(i32::MIN, Ordering::Release);
    USB_CHANGE_CALLBACK_USERDATA.store(0, Ordering::Release);
    // SAFETY: The callback and opaque userdata use static storage for the
    // entire USB service lifetime.
    let change_result = unsafe {
        usb::device_change_notify_async(
            usb::USB_CLASS_HID,
            Some(probe_usb_change_callback),
            change_userdata,
        )
    };
    logger.note_i32("USB HID device change registration result", change_result);
    if let Some((stage, error)) = usb::sys::v5_failure_status() {
        logger.note_u32("USB notification watcher failure stage", stage as u32);
        logger.note_i32("USB notification watcher failure result", error);
    }
    logger.record(
        "USB HID device change registration accepted",
        change_result == usb::USB_OK,
    );

    let mut removal_result = None;
    if let Some(entry) = entries.first().filter(|_| device_count > 0) {
        USB_REMOVAL_CALLBACK_COUNT.store(0, Ordering::Release);
        USB_REMOVAL_CALLBACK_RESULT.store(i32::MIN, Ordering::Release);
        USB_REMOVAL_CALLBACK_USERDATA.store(0, Ordering::Release);
        // SAFETY: The callback and opaque userdata use static storage. The
        // listed device id remains the removal-notify registration key.
        let result = unsafe {
            usb::device_removal_notify_async(
                entry.device_id,
                Some(probe_usb_removal_callback),
                removal_userdata,
            )
        };
        logger.note_i32("USB device removal registration result", result);
        logger.note_i32("USB device removal registration identity", entry.device_id);
        logger.record(
            "USB guest device removal registration accepted",
            result == usb::USB_OK,
        );
        removal_result = Some(result);
    } else {
        logger.note("USB removal registration skipped because the guest has no device identity");
    }

    for _ in 0..30 {
        let _ = ogc_ipc::poll();
        logger.display().wait_vsync();
    }
    let change_count = USB_CHANGE_CALLBACK_COUNT.load(Ordering::Acquire);
    logger.note_u32("USB device change callback count", change_count);
    if change_result < 0 {
        logger.record(
            "USB rejected change submission produces no callback",
            change_count == 0,
        );
    }
    if change_count > 0 {
        let result = USB_CHANGE_CALLBACK_RESULT.load(Ordering::Acquire);
        let userdata = USB_CHANGE_CALLBACK_USERDATA.load(Ordering::Acquire);
        logger.note_i32("USB device change callback result", result);
        logger.note_hex32("USB device change callback userdata", userdata as u32);
        logger.record(
            "USB device change callback is one shot and preserves userdata",
            change_count == 1 && userdata == change_userdata as usize,
        );
    } else {
        logger.note("USB device change event was not observed in this guest");
    }

    if device_count == 0 {
        USB_REMOVAL_CALLBACK_COUNT.store(0, Ordering::Release);
        // SAFETY: The callback and userdata use static probe storage. The
        // invalid device id must be rejected before callback registration.
        let rejected = unsafe {
            usb::device_removal_notify_async(-1, Some(probe_usb_removal_callback), removal_userdata)
        };
        logger.note_i32("USB invalid removal registration result", rejected);
        for _ in 0..2 {
            let _ = ogc_ipc::poll();
            logger.display().wait_vsync();
        }
        let callback_count = USB_REMOVAL_CALLBACK_COUNT.load(Ordering::Acquire);
        logger.note_u32("USB rejected removal callback count", callback_count);
        logger.record(
            "USB invalid removal submission is rejected without a callback",
            rejected < 0 && callback_count == 0,
        );
    } else if removal_result == Some(usb::USB_OK) {
        let callback_count = USB_REMOVAL_CALLBACK_COUNT.load(Ordering::Acquire);
        logger.note_u32("USB device removal callback count", callback_count);
        if callback_count > 0 {
            let result = USB_REMOVAL_CALLBACK_RESULT.load(Ordering::Acquire);
            let userdata = USB_REMOVAL_CALLBACK_USERDATA.load(Ordering::Acquire);
            logger.note_i32("USB device removal callback result", result);
            logger.note_hex32("USB device removal callback userdata", userdata as u32);
            logger.record(
                "USB device removal callback is one shot and preserves userdata",
                callback_count == 1 && userdata == removal_userdata as usize,
            );
        } else {
            logger.note("USB guest device was not removed during the observation window");
        }
    }

    let deinitialize = usb::deinitialize();
    logger.note_i32("USB notification service deinitialize result", deinitialize);
    logger.record(
        "USB notification service deinitializes",
        deinitialize == usb::USB_OK,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_usb_sys_invalid_handle_operations(logger: &mut ProbeLogger) {
    use ogc_usb::sys as raw_usb;

    logger.record(
        "USB sys suspend rejects invalid handle",
        raw_usb::suspend_device(-1) < 0,
    );
    logger.record(
        "USB sys resume rejects invalid handle",
        raw_usb::resume_device(-1) < 0,
    );

    let mut configuration = 0xa5;
    // SAFETY: `configuration` is a live output byte. The invalid handle returns
    // before the USB transport can write the destination.
    let configuration_rc = unsafe { raw_usb::get_configuration(-1, &mut configuration) };
    logger.record(
        "USB sys configuration query preserves output on invalid handle",
        configuration_rc < 0 && configuration == 0xa5,
    );

    logger.record(
        "USB sys configuration set rejects invalid handle",
        raw_usb::set_configuration(-1, 1) < 0,
    );
    logger.record(
        "USB sys alternate interface rejects invalid handle",
        raw_usb::set_alternative_interface(-1, 0, 0) < 0,
    );
    logger.record(
        "USB sys clear halt rejects invalid handle",
        raw_usb::clear_halt(-1, 0x81) < 0,
    );
    logger.record(
        "USB sys report descriptor size rejects invalid handle",
        raw_usb::get_report_descriptor_size(-1, 0) < 0,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_usb_sys_control_async_invalid_handles(logger: &mut ProbeLogger) {
    use ogc_usb::sys as raw_usb;

    let request = raw_usb::UsbControlRequest {
        fd: -1,
        request_type: 0,
        request: 0,
        value: 0,
        index: 0,
        length: 0,
        data: core::ptr::null_mut(),
    };
    let completion = raw_usb::UsbAsyncCompletion {
        callback: None,
        userdata: core::ptr::null_mut(),
    };

    // SAFETY: A zero length permits a null data pointer. No callback is
    // supplied, and the invalid descriptor is rejected before transport I/O.
    let read_rc = unsafe { raw_usb::read_ctrl_msg_async(request, completion) };
    logger.record(
        "USB sys async control read rejects invalid handle",
        read_rc < 0,
    );

    // SAFETY: The zero-length request has a null data pointer and no callback.
    let write_rc = unsafe { raw_usb::write_ctrl_msg_async(request, completion) };
    logger.record(
        "USB sys async control write rejects invalid handle",
        write_rc < 0,
    );

    let status_is_valid = match raw_usb::v5_failure_status() {
        None => true,
        Some((stage, error)) => {
            matches!(
                stage,
                raw_usb::UsbV5FailureStage::DeviceChange | raw_usb::UsbV5FailureStage::AttachFinish
            ) && error < 0
        }
    };
    logger.record(
        "USB sys V5 failure status reports a valid stage and error",
        status_is_valid,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_usb_safe_result_wrappers(logger: &mut ProbeLogger) {
    use ogc_usb as usb;

    logger.record(
        "USB device description maps invalid handle to error",
        usb::device_description(-1).is_err(),
    );
    logger.record(
        "USB descriptor query maps invalid handle to error",
        usb::descriptors(-1).is_err(),
    );
    logger.record(
        "USB generic descriptor maps invalid handle to error",
        usb::generic_descriptor(-1, usb::USB_DT_DEVICE, 0, 0, &mut [0; 18]).is_err(),
    );
    logger.record(
        "USB HID descriptor maps invalid handle to error",
        usb::hid_descriptor(-1, 0).is_err(),
    );
    logger.record(
        "USB report descriptor size maps invalid handle to error",
        usb::report_descriptor_size(-1, 0).is_err(),
    );
    logger.record(
        "USB report descriptor maps invalid handle to error",
        usb::report_descriptor(-1, 0, &mut [0; 8]).is_err(),
    );
    logger.record(
        "USB ASCII string maps invalid handle to error",
        usb::ascii_string(-1, 1, 0x0409, &mut [0; 32]).is_err(),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_usb_invalid_handle_operations(logger: &mut ProbeLogger) {
    use ogc_usb as usb;

    logger.record(
        "USB suspend rejects invalid handle",
        usb::try_suspend_device(-1).is_err(),
    );
    logger.record(
        "USB resume rejects invalid handle",
        usb::try_resume_device(-1).is_err(),
    );
    logger.record(
        "USB set configuration rejects invalid handle",
        usb::try_set_configuration(-1, 1).is_err(),
    );
    logger.record(
        "USB set alternate interface rejects invalid handle",
        usb::try_set_alternative_interface(-1, 0, 0).is_err(),
    );
    logger.record(
        "USB clear halt rejects invalid handle",
        usb::try_clear_halt(-1, 0x81).is_err(),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_font_snapshot(logger: &mut ProbeLogger) {
    // SAFETY: This query reads the video register and caches the encoding.
    let encoding = unsafe { raw_system::sys_get_font_encoding() };
    let raw = raw_system::snapshot_font();
    let snapshot = system::snapshot_font();
    logger.record(
        "System font encoding and snapshots report query",
        encoding == 0
            && raw.encoding_queried
            && snapshot.encoding_queried
            && snapshot.init_called == raw.init_called
            && snapshot.init_ptr == raw.init_ptr
            && snapshot.texture_called == raw.texture_called
            && snapshot.texel_called == raw.texel_called,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_raw_snapshots(logger: &mut ProbeLogger) {
    let startup = raw_system::snapshot_startup();
    let pre_main = raw_system::snapshot_pre_main();
    let calls = raw_system::snapshot_runtime_calls();
    logger.record(
        "Raw system snapshots report completed startup",
        startup.init_called
            && startup.init_started
            && startup.init_completed
            && startup.init_failed_stage == 0
            && startup.init_completed_mask == 0x7ff
            && pre_main.called
            && pre_main.completed
            && pre_main.result == 0
            && calls.init_called
            && calls.pre_main_called,
    );
    let mode_address = crate::probe_support::framebuffer_mode_address();
    let framebuffer = raw_system::snapshot_framebuffer();
    let expected = crate::probe_support::framebuffer_mode().map_or(0, |mode| {
        u32::from(mode.fb_width).div_ceil(16)
            * 16
            * (u32::from(mode.xfb_height) + if mode.aa != 0 { 4 } else { 0 })
            * 2
    });
    logger.record(
        "Raw system framebuffer snapshot records allocation",
        framebuffer.called
            && framebuffer.rmode == mode_address
            && expected > 0
            && framebuffer.bytes == expected,
    );
    let _ = system::time();
    logger.record(
        "Raw system time snapshot records call",
        raw_system::snapshot_time_probe().called,
    );
    let combined = system::snapshot();
    logger.record(
        "System aggregate snapshot includes startup and framebuffer",
        combined.startup.init_completed
            && combined.startup.init_completed_mask == 0x7ff
            && combined.pre_main.completed
            && combined.framebuffer.last_request_rmode == mode_address
            && combined.framebuffer.last_request_bytes == expected,
    );
}

fn probe_system_framebuffer_status(logger: &mut ProbeLogger) {
    let Some(mode) = crate::probe_support::framebuffer_mode() else {
        logger.record(
            "System framebuffer snapshot matches probe mode allocation",
            false,
        );
        return;
    };
    let expected = (usize::from(mode.fb_width).div_ceil(16) * 16)
        * (usize::from(mode.xfb_height) + if mode.aa != 0 { 4 } else { 0 })
        * 2;
    let snapshot = system::snapshot_framebuffer();
    logger.record(
        "System framebuffer snapshot matches probe mode allocation",
        expected > 0
            && snapshot.last_request_rmode == crate::probe_support::framebuffer_mode_address()
            && snapshot.last_request_bytes as usize == expected
            && snapshot.last_bytes == expected
            && system::last_framebuffer_bytes() == expected,
    );
}

fn probe_system_startup_status(logger: &mut ProbeLogger) {
    use system::startup::{self, InitError};
    let pre_main = system::snapshot_pre_main();
    let startup = system::snapshot_startup();
    logger.record(
        "System startup snapshots report completed initialization",
        pre_main.called
            && pre_main.completed
            && pre_main.failed_stage == 0
            && pre_main.result == 0
            && startup.init_completed
            && startup.init_failed_stage == 0
            && startup.init_completed_mask == 0x7ff
            && system::runtime_fp_disabled_stage() == 0,
    );
    logger.record(
        "System startup validation preserves failed stage and incomplete state",
        startup::validate(true, 0) == Ok(())
            && startup::validate(false, 0) == Err(InitError::NotCompleted)
            && startup::validate(false, 7) == Err(InitError::FailedStage(7))
            && startup::validate(true, 9) == Err(InitError::FailedStage(9)),
    );
    let before = system::snapshot_startup();
    let checked = system::init_checked();
    let after = system::snapshot_startup();
    logger.record(
        "Checked initialization preserves completed startup",
        checked == Ok(())
            && before.init_completed
            && before.init_failed_stage == 0
            && after.init_completed
            && after.init_failed_stage == 0
            && after.init_completed_mask == before.init_completed_mask
            && after.init_stage == before.init_stage,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_sys_argv_contracts(logger: &mut ProbeLogger) {
    // SAFETY: Probe startup has completed. No probe task changes the runtime
    // argument descriptor while this function reads it.
    let first = unsafe { raw_system::current_system_argv() };
    // SAFETY: Same single-threaded runtime-owned descriptor access as above.
    let second = unsafe { raw_system::current_system_argv() };
    logger.record(
        "System sys argv accessor returns a stable descriptor",
        first == second,
    );

    raw_system::_check_argv();
    // SAFETY: The descriptor belongs to the runtime and remains live for the
    // process. Copy only its fields; do not follow its argument pointers.
    let first_state = unsafe { first.as_ref().copied() };
    raw_system::_check_argv();
    // SAFETY: Same runtime-owned descriptor remains live after the check.
    let second_state = unsafe { first.as_ref().copied() };
    let valid_state = second_state.is_none_or(|argv| {
        if argv.argv_magic != 0x5f61_7267 {
            argv.argc == 0 && argv.argv.is_null()
        } else {
            argv.argc >= 0 && (argv.argc == 0 || (!argv.argv.is_null() && !argv.end_argv.is_null()))
        }
    });
    logger.record(
        "System sys argv check preserves a valid stable descriptor",
        first_state == second_state && valid_state,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_wrapper_contracts(logger: &mut ProbeLogger) {
    // SAFETY: Probe startup owns this descriptor for the process lifetime.
    let argv = unsafe { raw_system::current_system_argv() };
    // SAFETY: The descriptor remains live while the wrapper checks it.
    let before = unsafe { argv.as_ref().copied() };
    system::check_argv();
    // SAFETY: The same runtime-owned descriptor remains live after the check.
    let after = unsafe { argv.as_ref().copied() };
    logger.record(
        "System argv wrapper preserves the checked descriptor",
        before == after,
    );

    raw_system::sys_stdio_report(1);
    let selected = raw_system::sys_stdio_report_uses_stdout();
    raw_system::sys_stdio_report(0);
    let remains_selected = raw_system::sys_stdio_report_uses_stdout();
    logger.record(
        "Raw stdio report keeps stdout routing selected after a false call",
        selected && remains_selected,
    );

    let wrapper_state = system::stdio_report_uses_stdout();
    let raw_state = raw_system::sys_stdio_report_uses_stdout();
    let repeated_state = system::stdio_report_uses_stdout();
    logger.record(
        "System stdio wrapper matches the raw report mode",
        wrapper_state == raw_state && wrapper_state == repeated_state,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_extended_sram_getters(logger: &mut ProbeLogger) {
    let sram = unsafe { system::lock_sram_ex() };
    if sram.is_null() {
        logger.record("Extended SRAM fixture lock and restoration", false);
        return;
    }
    // SAFETY: The lock owns the packed buffer until the paired unlock. Field
    // writes use unaligned access and the original image is restored below.
    let original = unsafe { *sram };
    unsafe {
        core::ptr::write_unaligned(
            core::ptr::addr_of_mut!((*sram).wireless_pad_id),
            [0x1234, 0xabcd, 0, 0xff00],
        );
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*sram).gbs), 0x2945);
    }
    let released = unsafe { system::unlock_sram_ex(false) };
    logger.record(
        "Wireless ID getter reads each extended SRAM channel",
        released
            && system::get_wireless_id(0) == 0x1234
            && system::get_wireless_id(1) == 0xabcd
            && system::get_wireless_id(2) == 0
            && system::get_wireless_id(3) == 0xff00
            && system::get_wireless_id(4) == 0
            && system::get_wireless_id(u32::MAX) == 0,
    );
    logger.record(
        "GBS getter reads extended SRAM",
        system::get_gbs_mode() == 0x2945,
    );
    let restore = unsafe { system::lock_sram_ex() };
    let restored = if restore.is_null() {
        false
    } else {
        unsafe {
            *restore = original;
            system::unlock_sram_ex(false)
        }
    };
    let checked = system::snapshot_sram_ex() == Some(original);
    logger.record(
        "Extended SRAM fixture lock and restoration",
        restored && checked,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_sram_setters(logger: &mut ProbeLogger) {
    logger.report_step("System SRAM configuration setters");
    let (Some(original), Some(original_ex)) = (system::snapshot_sram(), system::snapshot_sram_ex())
    else {
        logger.record("SRAM setter fixtures acquired", false);
        return;
    };
    let original_ids = original_ex.wireless_pad_id;
    let original_gbs = original_ex.gbs;
    let bias = original.counter_bias ^ 0x1020_3040;
    let offset = original.display_offset_h.wrapping_add(1);
    let language = original.lang.wrapping_add(1) % 6;
    let rgb = ((original.ntd >> 6) & 1) ^ 1;
    let progressive = ((original.flags >> 7) & 1) ^ 1;
    let sound = ((original.flags >> 2) & 1) ^ 1;
    let video = ((original.flags & 3) + 1) & 3;
    let wireless = original_ids[2] ^ 0x5142;
    let gbs = if original_gbs == 0x0445 {
        0x0846
    } else {
        0x0445
    };
    system::set_counter_bias(bias);
    system::set_display_offset_h(offset);
    system::set_language(language);
    system::set_eu_rgb60(rgb);
    system::set_progressive_scan(progressive);
    system::set_sound_mode(sound);
    system::set_video_mode(video);
    system::set_wireless_id(2, wireless);
    system::set_gbs_mode(gbs);
    logger.record(
        "System last config write result follows SRAM setters",
        system::last_config_write_result() == 0,
    );
    let sync_result = system::sync_sram();
    logger.record("System SRAM sync reports success", sync_result);
    let standard = system::snapshot_sram();
    let extended = system::snapshot_sram_ex();
    logger.record(
        "SRAM counter bias setter updates field",
        standard.is_some_and(|s| s.counter_bias == bias),
    );
    logger.record(
        "SRAM display offset setter updates field",
        standard.is_some_and(|s| s.display_offset_h == offset),
    );
    logger.record(
        "SRAM language setter updates field",
        standard.is_some_and(|s| s.lang == language),
    );
    logger.record(
        "SRAM RGB60 setter updates bit",
        standard.is_some_and(|s| (s.ntd >> 6) & 1 == rgb && s.ntd & !0x40 == original.ntd & !0x40),
    );
    logger.record(
        "SRAM progressive setter updates bit",
        standard.is_some_and(|s| (s.flags >> 7) & 1 == progressive),
    );
    logger.record(
        "SRAM sound setter updates bit",
        standard.is_some_and(|s| (s.flags >> 2) & 1 == sound),
    );
    logger.record(
        "SRAM video setter updates bits",
        standard.is_some_and(|s| s.flags & 3 == video && s.flags & 0x78 == original.flags & 0x78),
    );
    logger.record(
        "SRAM wireless setter updates selected channel",
        extended.is_some_and(|s| {
            let ids = s.wireless_pad_id;
            ids == [original_ids[0], original_ids[1], wireless, original_ids[3]]
        }),
    );
    logger.record(
        "SRAM GBS setter updates field",
        extended.is_some_and(|s| {
            let actual = s.gbs;
            actual == gbs
        }),
    );
    let standard_ptr = unsafe { system::lock_sram() };
    let standard_restored = if standard_ptr.is_null() {
        false
    } else {
        unsafe {
            *standard_ptr = original;
            system::unlock_sram(true)
        }
    };
    let extended_ptr = unsafe { system::lock_sram_ex() };
    let extended_restored = if extended_ptr.is_null() {
        false
    } else {
        unsafe {
            *extended_ptr = original_ex;
            system::unlock_sram_ex(true)
        }
    };
    logger.record(
        "SRAM setter fixture restores both images",
        standard_restored
            && extended_restored
            && system::snapshot_sram() == Some(original)
            && system::snapshot_sram_ex() == Some(original_ex)
            && system::sync_sram(),
    );
}

fn probe_wiilaunch_error_codes(logger: &mut ProbeLogger) {
    use ogc_wiilaunch::LaunchError;
    let fallible_initialize = ogc_wiilaunch::try_initialize();
    logger.record(
        "Wii launch fallible initialization reads state files",
        fallible_initialize.is_ok(),
    );

    let initialize_first = ogc_wiilaunch::initialize();
    let initialize_second = ogc_wiilaunch::initialize();
    logger.record(
        "Wii launch initialization succeeds on repeated calls",
        initialize_first == 0 && initialize_second == 0,
    );

    let cases = [
        (-0x9001, LaunchError::NotInitialized),
        (-0x9002, LaunchError::Internal),
        (-0x9003, LaunchError::Checksum),
        (-0x9004, LaunchError::InstallMissing),
        (-0x9005, LaunchError::ArgsTooLarge),
        (-106, LaunchError::Es(-106)),
        (0, LaunchError::Es(0)),
    ];
    logger.record(
        "Wii launch error codes preserve named and ES values",
        cases.into_iter().all(|(code, expected)| {
            LaunchError::from_raw_code(code) == expected && expected.raw_code() == code
        }),
    );

    let missing_title = ogc_wiilaunch::try_launch_title(0);
    let missing_title_error = match missing_title {
        Err(LaunchError::Es(error)) if error < 0 => ogc_wiilaunch::launch_title(0) == error,
        _ => false,
    };
    logger.record(
        "Wii launch rejects an unknown title and preserves its IOS error",
        missing_title_error,
    );

    let mut oversized_bytes = [b'x'; 4097];
    oversized_bytes[4096] = 0;
    let oversized = core::ffi::CStr::from_bytes_with_nul(&oversized_bytes)
        .expect("oversized launch argument is NUL terminated");
    let oversized_typed =
        ogc_wiilaunch::try_launch_title_with_args(0x0000_0001_0000_0002, 1, &[oversized]);
    logger.note_i32(
        "Wii launch oversized typed rc",
        oversized_typed.as_ref().err().map_or(0, |error| error.raw_code()),
    );
    logger.record(
        "Wii launch rejects oversized arguments before persistence",
        oversized_typed == Err(LaunchError::ArgsTooLarge),
    );
    let oversized_legacy =
        ogc_wiilaunch::launch_title_with_args(0x0000_0001_0000_0002, 1, &[oversized]);
    logger.note_i32("Wii launch oversized legacy rc", oversized_legacy);
    logger.record(
        "Wii launch legacy args API returns the size error",
        oversized_legacy == ogc_wiilaunch::WII_E2BIG,
    );
}

fn probe_system_runtime_state(logger: &mut ProbeLogger) {
    use system::{
        MainLoopDecision, MainLoopExitReason, PowerButtonState, StmEvent, SystemRuntimeState,
    };
    let mut wii = SystemRuntimeState::new(true);
    let initial = wii.is_wii
        && !wii.main_loop_done
        && wii.power_enable_time == 0
        && wii.power_button_state == PowerButtonState::Idle
        && wii.main_loop_step(true) == MainLoopDecision::Continue;
    wii.note_stm_event(StmEvent::Reset, false);
    let ignored = wii.power_button_state == PowerButtonState::Idle;
    wii.note_stm_event(StmEvent::Reset, true);
    wii.note_stm_event(StmEvent::Power, false);
    let exit = wii.power_button_state == PowerButtonState::ResetPressed
        && wii.main_loop_step(false) == MainLoopDecision::Exit(MainLoopExitReason::PowerButton)
        && wii.main_loop_step(false) == MainLoopDecision::Exit(MainLoopExitReason::AlreadyDone);
    let mut gc = SystemRuntimeState::new(false);
    let gc_exit = gc.main_loop_step(false) == MainLoopDecision::Continue
        && gc.main_loop_step(true) == MainLoopDecision::Exit(MainLoopExitReason::ResetButton);
    logger.record(
        "System runtime state tracks Wii and GameCube input",
        initial && ignored && exit && gc_exit,
    );

    let mut throttle = SystemRuntimeState::new(true);
    let first = throttle.power_callback_attempt(100, 50) && throttle.power_enable_time == 150;
    let blocked = !throttle.power_callback_attempt(120, 50) && throttle.power_enable_time == 170;
    let due = throttle.power_callback_attempt(170, 50) && throttle.power_enable_time == 220;
    logger.record(
        "System runtime power cooldown extends after attempts",
        first && blocked && due,
    );

    let gc_plan = gc.reset_plan(system::SYS_HOTRESET, true, false);
    let wii_plan = wii.reset_plan(system::SYS_POWEROFF, false, true);
    logger.record(
        "System runtime reset plan reflects target and requested action",
        gc_plan.terminal == Some(system::ResetSystemTerminal::HotReset)
            && gc_plan.sets_boot_ipl
            && !gc_plan.clears_active_input_list
            && wii_plan.terminal == Some(system::ResetSystemTerminal::ShutdownToIdle)
            && wii_plan.clears_active_input_list
            && !wii_plan.sets_boot_ipl,
    );
}

fn probe_bt_transport_metadata(logger: &mut ProbeLogger) {
    use ogc_bt_sync::{BluetoothAddress, BtSyncHost, Error, HciEvent};

    // This synthetic descriptor is never submitted to IOS.
    let host = BtSyncHost::from_file_descriptor(ogc_ipc::FileDescriptor::new(-1), 2, 0x81, 0x83);
    let Ok(host) = host else {
        logger.record(
            "Bluetooth transport keeps supplied descriptor and endpoints",
            false,
        );
        return;
    };
    logger.record(
        "Bluetooth transport keeps supplied descriptor and endpoints",
        host.fd().raw() == -1
            && host.acl_out_endpoint() == 2
            && host.event_in_endpoint() == 0x81
            && host.acl_in_endpoint() == 0x83,
    );
    logger.record(
        "Bluetooth transport parses and rejects event frames",
        matches!(
            host.parse_event(&[0x0e, 4, 1, 3, 0x0c, 0]),
            Ok(HciEvent::CommandComplete { .. })
        ) && host.parse_event(&[0x0e, 4, 1]) == Err(Error::MalformedEvent),
    );
    logger.record(
        "Bluetooth transport rejects oversized PIN before submission",
        host.pin_code_request_reply(BluetoothAddress::new([1, 2, 3, 4, 5, 6]), &[0; 17])
            == Err(Error::BufferTooSmall),
    );
    logger.record(
        "Bluetooth transport rejects invalid endpoints before open",
        matches!(
            BtSyncHost::open_with_endpoints(c"/missing", 0x82, 0x81, 0x83),
            Err(Error::InvalidEndpoint)
        ),
    );
}

fn probe_bt_transport_error_paths(logger: &mut ProbeLogger) {
    use ogc_bt_sync::{
        BluetoothAddress, BtSyncHost, ClassOfDevice, Error, HciOpcode, InquiryResult, ScanEnable,
    };
    use ogc_ipc::FileDescriptor;

    let host = BtSyncHost::from_file_descriptor(FileDescriptor::new(-1), 2, 0x81, 0x82);
    let Ok(transport) = host else {
        logger.record("Bluetooth invalid descriptor transport setup", false);
        return;
    };
    let address = BluetoothAddress::new([1, 2, 3, 4, 5, 6]);
    let mut event = [0; 64];
    let mut acl = [0; 64];
    let mut scratch = [0; 64];

    let read_event = transport.read_event(&mut event);
    let read_acl = transport.read_acl(&mut acl);
    let read_packet = transport.read_acl_packet(&mut acl);
    let write_acl = transport.write_acl(&[1, 2, 3]);
    let command = transport.send_hci_command(HciOpcode::RESET, &[]);
    logger.record(
        "Bluetooth sync reads and writes propagate invalid descriptor errors",
        matches!(read_event, Err(Error::Ipc(_)))
            && matches!(read_acl, Err(Error::Ipc(_)))
            && matches!(read_packet, Err(Error::Ipc(_)))
            && matches!(write_acl, Err(Error::Ipc(_)))
            && matches!(command, Err(Error::Ipc(_))),
    );

    let reset = transport.reset(&mut event);
    let read_address = transport.read_bd_addr(&mut event);
    let scan = transport.set_scan_enable(ScanEnable::Inquiry, &mut event);
    let mask = transport.set_event_mask(0x0102_0304_0506_0708);
    let authentication = transport.set_authentication_enable(true);
    let inquiry = transport.start_inquiry([0x33, 0x8b, 0x9e], 8, 8);
    let connection = transport.create_connection(address, 0xcc18, 1, 0, 0, true);
    let remote_name = transport.remote_name_request(address, 1, 0, 0);
    let pin_reject = transport.pin_code_request_negative_reply(address);
    let key_reply = transport.link_key_request_reply(address, &[0xa5; 16]);
    let key_reject = transport.link_key_request_negative_reply(address);
    let command_complete = transport.command_complete(HciOpcode::RESET, &[], &mut event);
    let mut results = [InquiryResult {
        address,
        class_of_device: ClassOfDevice::new([0; 3]),
        page_scan_rep_mode: 0,
        page_scan_mode: 0,
        clock_offset: 0,
    }; 8];
    let scan_results = transport.scan_inquiry(&mut event, &mut results);
    logger.record(
        "Bluetooth HCI helpers propagate invalid descriptor errors",
        matches!(reset, Err(Error::Ipc(_)))
            && matches!(read_address, Err(Error::Ipc(_)))
            && matches!(scan, Err(Error::Ipc(_)))
            && matches!(mask, Err(Error::Ipc(_)))
            && matches!(authentication, Err(Error::Ipc(_)))
            && matches!(inquiry, Err(Error::Ipc(_)))
            && matches!(connection, Err(Error::Ipc(_)))
            && matches!(remote_name, Err(Error::Ipc(_)))
            && matches!(pin_reject, Err(Error::Ipc(_)))
            && matches!(key_reply, Err(Error::Ipc(_)))
            && matches!(key_reject, Err(Error::Ipc(_)))
            && matches!(command_complete, Err(Error::Ipc(_)))
            && matches!(scan_results, Err(Error::Ipc(_))),
    );

    let connection_request =
        transport.send_l2cap_connection_request(&mut scratch, 0x123, 1, 1, 0x40);
    let configuration_request =
        transport.send_l2cap_configuration_request(&mut scratch, 0x123, 2, 0x70);
    let configuration_mtu =
        transport.send_l2cap_configuration_request_with_mtu(&mut scratch, 0x123, 3, 0x70, 672);
    let configuration_response =
        transport.send_l2cap_configuration_response(&mut scratch, 0x123, 4, 0x40, 0);
    let hid_data = transport.send_l2cap_hid_data(&mut scratch, 0x123, 0x40, &[0xa2, 1]);
    logger.record(
        "Bluetooth L2CAP send helpers propagate invalid descriptor errors",
        matches!(connection_request, Err(Error::Ipc(_)))
            && matches!(configuration_request, Err(Error::Ipc(_)))
            && matches!(configuration_mtu, Err(Error::Ipc(_)))
            && matches!(configuration_response, Err(Error::Ipc(_)))
            && matches!(hid_data, Err(Error::Ipc(_))),
    );

    let oversized = transport.send_hci_command(HciOpcode::RESET, &[0; 256]);
    let oversized_pin = transport.pin_code_request_reply(address, &[0; 17]);
    logger.record(
        "Bluetooth transport validates command and PIN lengths before IOS",
        oversized == Err(Error::BufferTooSmall) && oversized_pin == Err(Error::BufferTooSmall),
    );
}

unsafe extern "C" fn bt_async_result_callback(result: i32, _: *mut core::ffi::c_void) -> i32 {
    BT_RAW_ASYNC_RESULT.store(result, Ordering::Release);
    BT_RAW_ASYNC_COMPLETIONS.fetch_add(1, Ordering::AcqRel);
    result
}

fn probe_bt_async_request_paths(logger: &mut ProbeLogger) {
    use ogc_bt_sync::{
        BtSyncHost, Error, HciCommandRequest, HciCommandRequestStatus, HciOpcode, TransferRequest,
    };
    use ogc_ipc::FileDescriptor;

    let host = BtSyncHost::from_file_descriptor(FileDescriptor::new(-1), 2, 0x81, 0x82);
    let Ok(transport) = host else {
        logger.record("Bluetooth async invalid descriptor setup", false);
        return;
    };

    BT_RAW_ASYNC_RESULT.store(i32::MAX, Ordering::Release);
    BT_RAW_ASYNC_COMPLETIONS.store(0, Ordering::Release);
    BT_OWNED_ASYNC_RESULT.store(i32::MAX, Ordering::Release);
    BT_OWNED_ASYNC_COMPLETIONS.store(0, Ordering::Release);

    let event_read = transport.read_event_async();
    let acl_read = transport.read_acl_async();
    let acl_write = transport.write_acl_async(&[1, 2, 3]);
    let raw_command = unsafe {
        transport.send_hci_command_async(
            HciOpcode::RESET,
            &[],
            Some(bt_async_result_callback),
            core::ptr::null_mut(),
        )
    };
    let owned_command = transport.send_hci_command_async_owned(HciOpcode::RESET, &[]);
    let callback_command = transport.send_hci_command_async_with(HciOpcode::RESET, &[], |result| {
        let code = match result {
            Ok(()) => 0,
            Err(Error::Ipc(code)) => code,
            Err(_) => i32::MAX,
        };
        BT_OWNED_ASYNC_RESULT.store(code, Ordering::Release);
        BT_OWNED_ASYNC_COMPLETIONS.fetch_add(1, Ordering::AcqRel);
    });
    let close_host = BtSyncHost::from_file_descriptor(FileDescriptor::new(-1), 2, 0x81, 0x82);
    let async_close = match close_host {
        Ok(close_transport) => close_transport.close_async(),
        Err(error) => Err(error),
    };

    let transfer_done = |result: &Result<TransferRequest, Error>| match result {
        Err(Error::Ipc(_)) => true,
        Ok(request) => request.raw_result().is_some(),
        Err(_) => false,
    };
    let command_done = |result: &Result<HciCommandRequest, Error>| match result {
        Err(Error::Ipc(_)) => true,
        Ok(request) => request.status() != HciCommandRequestStatus::Pending,
        Err(_) => false,
    };
    for _ in 0..90 {
        let raw_done =
            raw_command.is_err() || BT_RAW_ASYNC_COMPLETIONS.load(Ordering::Acquire) != 0;
        let callback_done =
            callback_command.is_err() || BT_OWNED_ASYNC_COMPLETIONS.load(Ordering::Acquire) != 0;
        if transfer_done(&event_read)
            && transfer_done(&acl_read)
            && transfer_done(&acl_write)
            && command_done(&owned_command)
            && command_done(&async_close)
            && raw_done
            && callback_done
        {
            break;
        }
        logger.display().wait_vsync();
    }

    let transfer_state_consistent = |request: &TransferRequest| {
        let raw = request.raw_result();
        let mut output = [0; 1024];
        let copied = request.copy_to(&mut output);
        match (raw, copied) {
            (None, None) => true,
            (Some(code), Some(Err(Error::Ipc(error)))) => code < 0 && code == error,
            (Some(code), Some(Ok(length))) => code >= 0 && length == code as usize,
            _ => false,
        }
    };
    let transfer_observation_valid = |result: &Result<TransferRequest, Error>| match result {
        Err(Error::Ipc(_)) => true,
        Ok(request) => transfer_state_consistent(request),
        Err(_) => false,
    };
    let transfer_handle_received = event_read.is_ok() || acl_read.is_ok() || acl_write.is_ok();
    logger.record(
        "Bluetooth async transfers publish consistent request results",
        transfer_handle_received
            && transfer_observation_valid(&event_read)
            && transfer_observation_valid(&acl_read)
            && transfer_observation_valid(&acl_write)
            && matches!(
                transport.write_acl_async(&[] as &[u8]),
                Err(Error::BufferTooSmall)
            ),
    );

    let command_state_consistent = |request: &HciCommandRequest| {
        for _ in 0..4 {
            let complete = request.is_complete();
            let raw = request.raw_result();
            let result = request.result();
            let status = request.status();
            let stable = match status {
                HciCommandRequestStatus::Pending => !complete && raw.is_none() && result.is_none(),
                HciCommandRequestStatus::Complete(mapped) => {
                    complete && raw.is_some() && result == Some(mapped)
                }
            };
            if stable {
                return true;
            }
        }
        false
    };
    let command_observation_valid = |result: &Result<HciCommandRequest, Error>| match result {
        Err(Error::Ipc(_)) => true,
        Ok(request) => command_state_consistent(request),
        Err(_) => false,
    };
    let command_handle_received =
        owned_command.is_ok() || callback_command.is_ok() || async_close.is_ok();
    logger.record(
        "Bluetooth owned command and close results match request status",
        command_handle_received
            && command_observation_valid(&owned_command)
            && command_observation_valid(&callback_command)
            && command_observation_valid(&async_close),
    );

    let raw_callback_valid = match raw_command {
        Err(Error::Ipc(_)) => BT_RAW_ASYNC_COMPLETIONS.load(Ordering::Acquire) == 0,
        Ok(()) => {
            BT_RAW_ASYNC_COMPLETIONS.load(Ordering::Acquire) == 1
                && BT_RAW_ASYNC_RESULT.load(Ordering::Acquire) < 0
        }
        Err(_) => false,
    };
    let owned_callback_valid = match callback_command {
        Err(Error::Ipc(_)) => BT_OWNED_ASYNC_COMPLETIONS.load(Ordering::Acquire) == 0,
        Ok(_) => {
            BT_OWNED_ASYNC_COMPLETIONS.load(Ordering::Acquire) == 1
                && BT_OWNED_ASYNC_RESULT.load(Ordering::Acquire) < 0
        }
        Err(_) => false,
    };
    logger.record(
        "Bluetooth async callbacks report invalid descriptor completion",
        raw_callback_valid && owned_callback_valid,
    );

    let reference_close = FileDescriptor::new(-1).close().map_err(Error::Ipc);
    let wrapper_close =
        match BtSyncHost::from_file_descriptor(FileDescriptor::new(-1), 2, 0x81, 0x82) {
            Ok(close_transport) => close_transport.close(),
            Err(error) => Err(error),
        };
    logger.record(
        "Bluetooth synchronous close maps the IPC descriptor result",
        wrapper_close == reference_close,
    );

    logger.record(
        "Bluetooth raw async command rejects a missing completion callback",
        unsafe {
            transport.send_hci_command_async(HciOpcode::RESET, &[], None, core::ptr::null_mut())
                == Err(Error::Ipc(ogc_ipc::IPC_EINVAL))
        },
    );
}

fn probe_bt_key_requests(logger: &mut ProbeLogger) {
    use ogc_bt_sync::{BluetoothAddress, HidHost, Outgoing};

    let mut host = HidHost::new();
    host.load_link_key(BluetoothAddress::new([1, 2, 3, 4, 5, 6]), [0xa5; 16]);
    host.reset_preserving_keys();
    host.receive_event(&[0x17, 6, 1, 2, 3, 4, 5, 6], 1);
    host.start();
    let matched = matches!(host.next_outgoing(2), Some(Outgoing::Hci { opcode, params })
        if opcode.raw() == 0x040b && params.len() == 22
            && params[..6] == [1, 2, 3, 4, 5, 6] && params[6..] == [0xa5; 16])
        && host.diagnostics().link_key_requests == 1
        && host.diagnostics().link_key_matches == 1;
    let mut unknown = HidHost::new();
    unknown.receive_event(&[0x17, 6, 6, 5, 4, 3, 2, 1], 1);
    unknown.start();
    let rejected = matches!(unknown.next_outgoing(2), Some(Outgoing::Hci { opcode, params })
        if opcode.raw() == 0x040c && params == [6, 5, 4, 3, 2, 1])
        && unknown.diagnostics().link_key_misses == 1;
    let before = unknown.diagnostics();
    unknown.receive_event(&[0x17, 6, 6], 3);
    let malformed = unknown.diagnostics().malformed == before.malformed + 1
        && unknown.diagnostics().link_key_requests == before.link_key_requests;
    logger.record(
        "Bluetooth link key requests preserve keys and reject unknown peers",
        matched && rejected && malformed,
    );
}

fn probe_bt_opcode_and_disconnected(logger: &mut ProbeLogger) {
    use ogc_bt_sync::{Failure, HciOpcode, HidHost, HostStage};
    logger.record(
        "Bluetooth opcode packs group and masked command",
        HciOpcode::new(3, 3).raw() == 0x0c03
            && HciOpcode::new(1, 0xffff).raw() == 0x07ff
            && HciOpcode::new(0x3f, 0x4c).raw() == 0xfc4c,
    );
    let mut host = HidHost::new();
    let empty = host.request_disconnect(0) == Err(Failure::Protocol)
        && host.request_disconnect(usize::MAX) == Err(Failure::Protocol)
        && host.switch_calibration(0).is_none()
        && host.switch_calibration(usize::MAX).is_none();
    host.disconnect(0);
    host.disconnect(usize::MAX);
    logger.record(
        "Bluetooth disconnected slots reject disconnect requests",
        empty
            && host.diagnostics().stage == HostStage::Disabled
            && host.next_event().is_none()
            && host.next_outgoing(0).is_none(),
    );
}

fn probe_bt_unavailable_protocol_calls(logger: &mut ProbeLogger) {
    use ogc_bt_sync::{HidHost, HostStage};

    let mut hid = HidHost::new();
    let search_started = hid.search(0);
    hid.stop_search();
    let report_queued = hid.send_report(0, &[1]);
    hid.tick(1);
    let before_acl = hid.diagnostics();
    hid.receive_acl(&[]);
    let after_acl = hid.diagnostics();

    logger.record(
        "Bluetooth disabled protocol calls reject work and count malformed ACL",
        !search_started
            && !report_queued
            && before_acl.stage == HostStage::Disabled
            && after_acl.stage == HostStage::Disabled
            && after_acl.acl_packets == before_acl.acl_packets + 1
            && after_acl.malformed == before_acl.malformed + 1,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwbt_pcb_lifecycle(logger: &mut ProbeLogger) {
    use lwbt_sys as bte;
    // SAFETY: The PCB returned by `new` remains allocated until `free` below.
    let pcb = unsafe { bte::new() };
    if pcb.is_null() {
        logger.record("Bluetooth PCB allocation returns a slot", false);
        return;
    }
    let initialized = unsafe {
        (*pcb).state == bte::HIDP_STATE_READY && (*pcb).cbarg.is_null() && (*pcb).recv.is_none()
    };
    logger.record("Bluetooth PCB allocation initializes fields", initialized);
    let callback_arg = 0x1234usize as *mut core::ffi::c_void;
    unsafe { bte::arg(pcb, callback_arg) };
    logger.record("Bluetooth PCB argument setter stores value", unsafe {
        (*pcb).cbarg == callback_arg
    });
    unsafe { bte::received(pcb, None) };
    logger.record("Bluetooth PCB receive setter clears callback", unsafe {
        (*pcb).recv.is_none()
    });
    unsafe { bte::disconnected(pcb, None) };
    logger.record("Bluetooth PCB disconnect setter clears callback", unsafe {
        (*pcb).disconn_cfm.is_none()
    });
    unsafe { bte::free(pcb) };
    // SAFETY: `new` returns a fresh live slot, which is released immediately.
    let replacement = unsafe { bte::new() };
    let reallocated = !replacement.is_null();
    logger.record("Bluetooth PCB free releases a slot", reallocated);
    if reallocated {
        unsafe { bte::free(replacement) };
    }
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwbt_invalid_key_pointers(logger: &mut ProbeLogger) {
    use lwbt_sys as bte;
    let write = unsafe { bte::write_stored_link_key(core::ptr::null_mut(), core::ptr::null_mut()) };
    logger.record(
        "Bluetooth key write rejects null address",
        write == bte::ERR_ARG,
    );
    let delete = unsafe { bte::delete_stored_link_key(core::ptr::null_mut()) };
    logger.record(
        "Bluetooth key delete rejects null address",
        delete == bte::ERR_ARG,
    );
    let reply =
        unsafe { bte::link_key_request_reply(core::ptr::null_mut(), core::ptr::null_mut()) };
    logger.record(
        "Bluetooth key reply rejects null address",
        reply == bte::ERR_ARG,
    );
    let negative = bte::link_key_request_negative_reply(core::ptr::null_mut());
    logger.record(
        "Bluetooth negative key reply rejects null address",
        negative == bte::ERR_ARG,
    );
    let read = unsafe { bte::read_stored_link_key(core::ptr::null_mut(), 1, None) };
    logger.record(
        "Bluetooth key read rejects null output",
        read == bte::ERR_ARG,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwbt_invalid_pcbs(logger: &mut ProbeLogger) {
    use lwbt_sys as bte;
    let null = core::ptr::null_mut();
    // SAFETY: Each API checks the PCB pointer before reading it.
    let disconnect = unsafe { bte::disconnect(null) };
    logger.record(
        "Bluetooth disconnect rejects null PCB",
        disconnect == bte::ERR_ARG,
    );
    let listen = unsafe { bte::listenasync(null, core::ptr::null_mut(), None) };
    logger.record("Bluetooth listen rejects null PCB", listen == bte::ERR_ARG);
    let connect = unsafe { bte::connectasync(null, core::ptr::null_mut(), None) };
    logger.record(
        "Bluetooth connect rejects null PCB",
        connect == bte::ERR_ARG,
    );
    let listen_step = unsafe { bte::listenasync_step2(null, None) };
    logger.record(
        "Bluetooth listen step rejects null PCB",
        listen_step == bte::ERR_ARG,
    );
    let connect_step = unsafe { bte::connectasync_step2(null, None) };
    logger.record(
        "Bluetooth connect step rejects null PCB",
        connect_step == bte::ERR_ARG,
    );
    let send = unsafe { bte::senddata(null, core::ptr::null_mut(), 1) };
    logger.record("Bluetooth send data rejects null PCB", send == bte::ERR_ARG);
    let message = unsafe { bte::sendmessage(null, core::ptr::null_mut(), 1) };
    logger.record(
        "Bluetooth send message rejects null PCB",
        message == bte::ERR_ARG,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwbt_closed_adapter(logger: &mut ProbeLogger) {
    use core::ptr::null_mut;
    use core::sync::atomic::AtomicU32;
    use lwbt_sys as bte;

    static COMPLETIONS: AtomicU32 = AtomicU32::new(0);
    static STATUS: AtomicI32 = AtomicI32::new(i32::MAX);
    static NULL_ARGUMENT: AtomicBool = AtomicBool::new(false);

    unsafe extern "C" fn complete(status: i32, argument: *mut core::ffi::c_void) -> i32 {
        STATUS.store(status, Ordering::Relaxed);
        NULL_ARGUMENT.store(argument.is_null(), Ordering::Relaxed);
        COMPLETIONS.fetch_add(1, Ordering::Release);
        bte::ERR_OK
    }

    fn completed_once(returned: i32, expected: i32) -> bool {
        let completions = COMPLETIONS.swap(0, Ordering::AcqRel);
        returned == expected
            && completions == 1
            && STATUS.load(Ordering::Relaxed) == expected
            && NULL_ARGUMENT.load(Ordering::Relaxed)
    }

    logger.section("LWBT CLOSED ADAPTER");
    // C BTE_Close clears only a pending command callback. It does not release
    // caller-owned PCBs or shut down the transport as BTE_Shutdown does.
    // SAFETY: `new` returns an owned PCB, which is freed below.
    let close_pcb = unsafe { bte::new() };
    bte::close();
    let close_disconnect = if close_pcb.is_null() {
        bte::ERR_ARG
    } else {
        // SAFETY: `close` must preserve this live PCB. A fresh PCB without a
        // connection can be disconnected safely and then freed below.
        unsafe { bte::disconnect(close_pcb) }
    };
    logger.record(
        "lwBT close preserves the live PCB instead of shutting down",
        !close_pcb.is_null() && close_disconnect != bte::ERR_ARG,
    );
    if !close_pcb.is_null() {
        // SAFETY: This probe owns the PCB returned by `new`.
        unsafe { bte::free(close_pcb) };
    }

    // SAFETY: `new` gives the probe a live PCB until shutdown releases it.
    let pcb = unsafe { bte::new() };
    let shutdown = bte::try_shutdown();
    let mut disconnected = bte::ERR_OK;
    // SAFETY: `disconnect` checks the slot is live before dereferencing it.
    if !pcb.is_null() {
        disconnected = unsafe { bte::disconnect(pcb) };
    }
    logger.note_hex32("lwBT shutdown status", shutdown as u32);
    logger.note_hex32("lwBT released PCB disconnect status", disconnected as u32);
    logger.record(
        "lwBT shutdown releases a live PCB",
        !pcb.is_null() && shutdown == bte::ERR_OK && disconnected == bte::ERR_ARG,
    );
    let core = bte::init_core(Some(complete));
    logger.record(
        "lwBT core init completes with closed adapter error",
        completed_once(core, bte::ERR_IF),
    );
    let patch = bte::apply_patch(Some(complete));
    logger.record(
        "lwBT patch completes with closed adapter error",
        completed_once(patch, bte::ERR_IF),
    );
    let sub = bte::init_sub(Some(complete));
    logger.record(
        "lwBT sub init completes with closed adapter error",
        completed_once(sub, bte::ERR_IF),
    );

    let mut address = bte::BdAddr { addr: [0xa5; 6] };
    let mut name = bte::PadNameInfo {
        bdaddr: address,
        name: [0x5a; bte::BD_NAME_LEN],
    };
    // SAFETY: Both output objects stay live through synchronous completion.
    let read_address = unsafe { bte::read_bd_addr(&mut address, Some(complete)) };
    logger.record(
        "lwBT address read preserves output on closed adapter",
        completed_once(read_address, bte::ERR_IF) && address.addr == [0xa5; 6],
    );
    let read_name = unsafe { bte::read_remote_name(&mut name, Some(complete)) };
    logger.record(
        "lwBT name read preserves output on closed adapter",
        completed_once(read_name, bte::ERR_IF)
            && name.bdaddr.addr == [0xa5; 6]
            && name.name == [0x5a; bte::BD_NAME_LEN],
    );
    let inquiry = bte::inquiry(1, 0, Some(complete));
    logger.record(
        "lwBT inquiry completes with closed adapter error",
        completed_once(inquiry, bte::ERR_IF),
    );
    let periodic = bte::periodic_inquiry(1, 0, Some(complete));
    logger.record(
        "lwBT periodic inquiry rejects closed adapter",
        completed_once(periodic, bte::ERR_IF),
    );
    let mode = bte::get_pair_mode();
    logger.record(
        "lwBT failed inquiry preserves normal pair mode",
        mode == bte::PAIR_MODE_NORMAL,
    );
    let exit = bte::exit_periodic_inquiry();
    logger.record(
        "lwBT inquiry exit rejects closed adapter",
        exit == bte::ERR_IF,
    );

    let bad_filter = bte::set_evt_filter(0xff, 0, null_mut(), Some(complete));
    let bad_filter_rejected = completed_once(bad_filter, bte::ERR_VAL);
    let missing_condition = bte::set_evt_filter(2, 0, null_mut(), Some(complete));
    let missing_condition_rejected = completed_once(missing_condition, bte::ERR_ARG);
    let clear_filter = bte::set_evt_filter(0, 0, null_mut(), Some(complete));
    logger.record(
        "lwBT event filter validates input before transport",
        bad_filter_rejected
            && missing_condition_rejected
            && completed_once(clear_filter, bte::ERR_IF),
    );

    let mut message = [0x52u8];
    // SAFETY: The message is readable and the null PCB must be rejected.
    let send = unsafe { bte::sendmessageasync(null_mut(), message.as_mut_ptr().cast(), 1, None) };
    logger.record(
        "lwBT asynchronous message rejects null PCB",
        send == bte::ERR_ARG,
    );

    let init = bte::try_init();
    logger.note_i32("lwBT public init result", init);
    logger.record(
        "lwBT last status reports public init result",
        bte::last_status() == init,
    );
    let init_sentinel = bte::set_evt_filter(0xff, 0, null_mut(), Some(complete));
    bte::init();
    logger.record(
        "lwBT void init forwards the successful initialization result",
        init_sentinel == bte::ERR_VAL && init == bte::ERR_OK && bte::last_status() == init,
    );
    let shutdown = bte::try_shutdown();
    logger.note_i32("lwBT public shutdown result", shutdown);
    logger.record(
        "lwBT last status reports public shutdown result",
        shutdown == bte::ERR_OK && bte::last_status() == shutdown,
    );
    let shutdown_sentinel = bte::set_evt_filter(0xff, 0, null_mut(), Some(complete));
    bte::shutdown();
    logger.record(
        "lwBT void shutdown forwards the successful shutdown result",
        shutdown_sentinel == bte::ERR_VAL
            && shutdown == bte::ERR_OK
            && bte::last_status() == shutdown,
    );
}

fn probe_bt_host_startup(logger: &mut ProbeLogger) {
    use ogc_bt_sync::{Failure, HidEvent, HidHost, HostStage, Outgoing};

    let mut host = HidHost::new();
    let initial = host.diagnostics().stage == HostStage::Disabled
        && host.peek_event().is_none()
        && host.next_event().is_none()
        && host.next_outgoing(0).is_none()
        && !host.search(0)
        && host.switch_calibration(0).is_none();
    host.adapter_opening();
    let opening = host.diagnostics().stage == HostStage::AdapterOpen;
    host.start();
    let reset = host.diagnostics().stage == HostStage::Reset
        && matches!(host.next_outgoing(1), Some(Outgoing::Hci { opcode, params })
            if opcode.raw() == 0x0c03 && params.is_empty())
        && host.next_outgoing(2).is_none();
    host.fail_timeout();
    let expected = Some(HidEvent::Failed {
        slot: None,
        failure: Failure::Timeout,
    });
    let failed = host.diagnostics().stage == HostStage::Failed
        && host.diagnostics().failed_stage == Some(HostStage::Reset)
        && host.diagnostics().failure == Some(Failure::Timeout)
        && host.peek_event() == expected
        && host.peek_event() == expected
        && host.next_event() == expected
        && host.next_event().is_none()
        && host.next_outgoing(3).is_none();
    host.reset_preserving_keys();
    let reset_state = host.diagnostics().stage == HostStage::Disabled
        && host.diagnostics().failure.is_none()
        && host.peek_event().is_none();
    host.fail_transport(-7);
    let transport = host.diagnostics().failure == Some(Failure::Transport(-7))
        && host.next_event()
            == Some(HidEvent::Failed {
                slot: None,
                failure: Failure::Transport(-7),
            });
    logger.record(
        "Bluetooth host startup and failure lifecycle",
        initial && opening && reset && failed && reset_state && transport,
    );
}

fn probe_bt_l2cap_state(logger: &mut ProbeLogger) {
    use ogc_bt_sync::{HidL2capState, L2capHidChannelState, L2capSignal};

    let mut channel = L2capHidChannelState::new(0x11, 0x40);
    let initial = channel.psm == 0x11
        && channel.local_cid == 0x40
        && channel.remote_cid == 0
        && !L2capHidChannelState::ready(channel);
    channel.remote_cid = 0x70;
    channel.active = true;
    channel.connected = true;
    channel.local_configured = true;
    channel.remote_configured = true;
    let complete = L2capHidChannelState::ready(channel);
    channel.remote_cid = 0;
    logger.record(
        "L2CAP channel readiness requires a remote channel",
        initial && complete && !L2capHidChannelState::ready(channel),
    );

    let mut state = HidL2capState::new();
    let empty = !HidL2capState::ready(state)
        && state.control.local_cid == 0x40
        && state.interrupt.local_cid == 0x41;
    let conn_control = [0x70, 0, 0x40, 0, 0, 0, 0, 0];
    let continuation = [0x40, 0, 1, 0];
    let config_control = [0x40, 0, 0, 0];
    let reply_control = [0x70, 0, 0, 0, 0, 0];
    let conn_interrupt = [0x71, 0, 0x41, 0, 0, 0, 0, 0];
    let config_interrupt = [0x41, 0, 0, 0];
    let reply_interrupt = [0x71, 0, 0, 0, 0, 0];
    let signal = |code, payload| L2capSignal {
        code,
        identifier: 1,
        payload,
    };
    let first = state.observe_signal(signal(3, &conn_control)) == Ok(())
        && state.control.remote_cid == 0x70
        && !HidL2capState::ready(state)
        && state.observe_signal(signal(4, &continuation)) == Ok(())
        && !state.control.remote_configured;
    let control = state.observe_signal(signal(4, &config_control)) == Ok(())
        && state.observe_signal(signal(5, &reply_control)) == Ok(())
        && L2capHidChannelState::ready(state.control)
        && !HidL2capState::ready(state);
    let interrupt = state.observe_signal(signal(3, &conn_interrupt)) == Ok(())
        && state.observe_signal(signal(4, &config_interrupt)) == Ok(())
        && state.observe_signal(signal(5, &reply_interrupt)) == Ok(())
        && HidL2capState::ready(state);
    let before = state;
    let malformed = state.observe_signal(signal(3, &[0x70])).is_err() && state == before;
    logger.record(
        "L2CAP HID state tracks both configured channels",
        empty && first && control && interrupt && malformed,
    );
}

fn probe_bt_discovery_values(logger: &mut ProbeLogger) {
    use ogc_bt_sync::{ControllerFamily as Family, Error, HciEndpointAddresses};

    let names = [
        (&b"Nintendo RVL-CNT-01-TR"[..], Family::WiiRemote),
        (&b"Joy-Con (L)\0suffix"[..], Family::JoyConLeft),
        (&b"Nintendo Joy-Con (R)"[..], Family::JoyConRight),
        (&b"Nintendo Pro Controller"[..], Family::SwitchPro),
        (&b"xbox wireless controller"[..], Family::Xbox),
        (&b"Fake Pro Controller"[..], Family::Generic),
        (&b""[..], Family::Generic),
    ];
    let classified = names
        .iter()
        .all(|(name, expected)| Family::from_name(name) == *expected);
    let switches = Family::is_switch(Family::SwitchPro)
        && Family::is_switch(Family::JoyConLeft)
        && Family::is_switch(Family::JoyConRight)
        && !Family::is_switch(Family::WiiRemote)
        && !Family::is_switch(Family::Xbox)
        && !Family::is_switch(Family::Generic);
    logger.record(
        "Bluetooth discovery classifies controller names",
        classified && switches,
    );

    let expected = HciEndpointAddresses {
        acl_out: 2,
        event_in: 0x81,
        acl_in: 0x82,
    };
    let valid = HciEndpointAddresses::new(2, 0x81, 0x82) == Ok(expected);
    let invalid = [
        (0, 0x81, 0x82),
        (0x82, 0x81, 0x82),
        (2, 1, 0x82),
        (2, 0x81, 2),
        (2, 0x81, 0x81),
        (0x12, 0x81, 0x82),
    ];
    logger.record(
        "Bluetooth HCI endpoints validate direction and distinct inputs",
        valid
            && invalid.iter().all(|&(out, event, input)| {
                HciEndpointAddresses::new(out, event, input) == Err(Error::InvalidEndpoint)
            }),
    );
}

fn probe_bt_input_queue(logger: &mut ProbeLogger) {
    use ogc_bt_sync::{
        BLUETOOTH_INPUT_QUEUE_CAPACITY, BluetoothAddress, BluetoothInputKind, BluetoothInputQueue,
        BluetoothInputQueueError, ControllerFamily,
    };

    let mut queue = BluetoothInputQueue::new();
    let initial = queue.is_empty()
        && !queue.is_full()
        && queue.is_empty()
        && queue.active_generation(0).is_none()
        && queue.pop().is_none();
    let address = BluetoothAddress::new([1, 2, 3, 4, 5, 6]);
    let generation = queue.push_connected(0, address, 0x123, ControllerFamily::Generic, None);
    let connected = generation == Ok(1)
        && queue.active_generation(0) == Some(1)
        && queue.len() == 1
        && queue.push_connected(0, address, 0x123, ControllerFamily::Generic, None)
            == Err(BluetoothInputQueueError::AlreadyConnected);
    let report = queue.push_report(0, 1, &[0x30, 0xff, 0x00]) == Ok(())
        && queue.push_report(0, 2, &[1]) == Err(BluetoothInputQueueError::StaleGeneration)
        && queue.len() == 2;
    let first = queue.pop();
    let second = queue.pop();
    let ordered = matches!(first, Some(event) if event.slot == 0 && event.generation == 1
        && matches!(event.kind, BluetoothInputKind::Connected { address: a, handle: 0x123, family: ControllerFamily::Generic, calibration: None } if a == address))
        && matches!(second, Some(event) if event.slot == 0 && event.generation == 1
            && event.kind == BluetoothInputKind::Report { len: 3 }
            && event.bytes[..3] == [0x30, 0xff, 0]
            && event.bytes[3..].iter().all(|byte| *byte == 0));
    let disconnected = queue.push_disconnected(0, 1, 0x13) == Ok(())
        && queue.active_generation(0).is_none()
        && matches!(queue.pop(), Some(event) if event.generation == 1
            && event.kind == BluetoothInputKind::Disconnected { reason: 0x13 })
        && queue.is_empty();
    logger.record(
        "Bluetooth queue preserves connection report and disconnect order",
        initial && connected && report && ordered && disconnected,
    );

    let next = queue.push_connected(0, address, 0x123, ControllerFamily::Generic, None);
    let mut filled = next == Ok(2);
    for value in 0..BLUETOOTH_INPUT_QUEUE_CAPACITY - 1 {
        filled &= queue.push_report(0, 2, &[value as u8]) == Ok(());
    }
    let full = filled
        && queue.is_full()
        && queue.len() == BLUETOOTH_INPUT_QUEUE_CAPACITY
        && queue.push_disconnected(0, 2, 0x13) == Err(BluetoothInputQueueError::Full)
        && queue.active_generation(0) == Some(2);
    let released = queue.pop().is_some()
        && queue.push_disconnected(0, 2, 0x13) == Ok(())
        && queue.active_generation(0).is_none()
        && queue.is_full();
    logger.record(
        "Bluetooth queue applies backpressure without losing state",
        full && released,
    );
}

fn probe_bt_device_classes(logger: &mut ProbeLogger) {
    use ogc_bt_sync::{BluetoothAddress, ClassOfDevice};

    let address = BluetoothAddress::new([0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc]);
    logger.record(
        "Bluetooth address preserves HCI byte order",
        BluetoothAddress::as_raw(&address) == [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc],
    );
    let controller = ClassOfDevice::new([0x5c, 0xa5, 0xff]);
    let phone = ClassOfDevice::new([0x94, 0x02, 0x00]);
    logger.record(
        "Bluetooth class extracts major and minor fields",
        ClassOfDevice::major(controller) == 5
            && ClassOfDevice::minor(controller) == 23
            && ClassOfDevice::major(phone) == 2
            && ClassOfDevice::minor(phone) == 37,
    );
    logger.record(
        "Bluetooth class recognizes peripheral devices",
        ClassOfDevice::likely_game_controller(controller)
            && !ClassOfDevice::likely_game_controller(phone),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_raw_udp(logger: &mut ProbeLogger) {
    use core::mem::size_of;
    use raw_network as net;

    logger.report_step("Raw UDP loopback operations");
    let initialized = net::net_init();
    logger.record(
        "Raw network initializes and reports status",
        initialized >= 0 && net::net_get_status() == initialized,
    );
    if initialized < 0 {
        return;
    }
    probe_network_mac_address(logger);
    #[cfg(feature = "dolphin-automation")]
    probe_network_interface_addresses(logger);
    probe_network_numeric_resolver(logger);
    let sender = net::net_socket(net::PF_INET, net::SOCK_DGRAM, net::IPPROTO_IP);
    let receiver = net::net_socket(net::PF_INET, net::SOCK_DGRAM, net::IPPROTO_IP);
    logger.note_i32("Network raw UDP sender descriptor", sender);
    logger.note_i32("Network raw UDP receiver descriptor", receiver);
    logger.record("Raw UDP sockets open", sender >= 0 && receiver >= 0);
    if sender >= 0 && receiver >= 0 {
        let mut bind = net::SockaddrIn {
            sin_len: size_of::<net::SockaddrIn>() as u8,
            sin_family: net::AF_INET as u8,
            sin_port: 0,
            sin_addr: net::InAddr {
                s_addr: 0x7f00_0001,
            },
            sin_zero: [0; 8],
        };
        let addrlen = size_of::<net::SockaddrIn>() as u32;
        // SAFETY: All address and data buffers remain live for each call.
        let bound = unsafe {
            net::net_bind(sender, (&mut bind as *mut net::SockaddrIn).cast(), addrlen) == 0
                && net::net_bind(
                    receiver,
                    (&mut bind as *mut net::SockaddrIn).cast(),
                    addrlen,
                ) == 0
        };
        logger.record("Raw UDP sockets bind loopback", bound);
        if bound {
            let mut source = net::SockaddrIn::default();
            let mut destination = net::SockaddrIn::default();
            let mut source_len = addrlen;
            let mut destination_len = addrlen;
            let names = unsafe {
                net::net_getsockname(
                    sender,
                    (&mut source as *mut net::SockaddrIn).cast(),
                    &mut source_len,
                ) == 0
                    && net::net_getsockname(
                        receiver,
                        (&mut destination as *mut net::SockaddrIn).cast(),
                        &mut destination_len,
                    ) == 0
            } && source.sin_addr.s_addr == 0x7f00_0001
                && destination.sin_addr.s_addr == 0x7f00_0001
                && source.sin_port != 0
                && destination.sin_port != 0
                && source.sin_port != destination.sin_port;
            logger.record("Raw UDP names report distinct loopback ports", names);
            if names {
                let invalid_payload = [0x17u8, 0x42, 0x80];
                let invalid_send = unsafe {
                    net::net_sendto(
                        -1,
                        invalid_payload.as_ptr().cast(),
                        invalid_payload.len() as i32,
                        0,
                        (&mut destination as *mut net::SockaddrIn).cast(),
                        addrlen,
                    )
                };
                logger.record(
                    "Raw UDP invalid descriptor rejects sendto",
                    invalid_send < 0,
                );
                let mut invalid_buffer = [0xa5u8; 8];
                let mut invalid_peer = net::SockaddrIn::default();
                let mut invalid_len = addrlen;
                let invalid_receive = unsafe {
                    net::net_recvfrom(
                        -1,
                        invalid_buffer.as_mut_ptr().cast(),
                        invalid_buffer.len() as i32,
                        net::MSG_DONTWAIT,
                        (&mut invalid_peer as *mut net::SockaddrIn).cast(),
                        &mut invalid_len,
                    )
                };
                logger.record(
                    "Raw UDP invalid descriptor preserves recvfrom outputs",
                    invalid_receive < 0
                        && invalid_buffer == [0xa5; 8]
                        && invalid_peer == net::SockaddrIn::default()
                        && invalid_len == addrlen,
                );
                probe_lwip_readiness(logger, sender, receiver, &mut destination);
                let mut empty = [0xa5; 16];
                let mut empty_peer = net::SockaddrIn::default();
                let mut empty_len = addrlen;
                // SAFETY: The data and address buffers are writable for the call.
                let empty_result = unsafe {
                    net::net_recvfrom(
                        receiver,
                        empty.as_mut_ptr().cast(),
                        empty.len() as i32,
                        net::MSG_DONTWAIT,
                        (&mut empty_peer as *mut net::SockaddrIn).cast(),
                        &mut empty_len,
                    )
                };
                logger.note_i32("Raw UDP empty recvfrom result", empty_result);
                logger.note_u32("Raw UDP empty recvfrom address length", empty_len);
                logger.record(
                    "Raw UDP recvfrom leaves outputs unchanged on would-block",
                    empty_result < 0
                        && empty == [0xa5; 16]
                        && empty_peer == net::SockaddrIn::default()
                        && empty_len == addrlen,
                );
                let payload = [0, 0xff, 0x52, 0x41, 0x57, 0x80];
                let sent = unsafe {
                    net::net_sendto(
                        sender,
                        payload.as_ptr().cast(),
                        payload.len() as i32,
                        0,
                        (&mut destination as *mut net::SockaddrIn).cast(),
                        addrlen,
                    )
                };
                let mut poll = net::PollSd {
                    socket: receiver,
                    events: 3,
                    revents: 0,
                };
                let ready = sent == payload.len() as i32
                    && unsafe { net::net_poll(&mut poll, 1, 3000) } == 1
                    && poll.revents & 3 != 0;
                logger.record("Raw UDP sendto and poll deliver readiness", ready);
                if ready {
                    let mut bytes = [0xa5; 32];
                    let mut peer = net::SockaddrIn::default();
                    let mut peer_len = addrlen;
                    let got = unsafe {
                        net::net_recvfrom(
                            receiver,
                            bytes.as_mut_ptr().cast(),
                            bytes.len() as i32,
                            0,
                            (&mut peer as *mut net::SockaddrIn).cast(),
                            &mut peer_len,
                        )
                    };
                    logger.note_i32("Raw UDP recvfrom count", got);
                    logger.note_u32("Raw UDP recvfrom peer length", peer_len);
                    logger.note_hex32("Raw UDP expected peer address", source.sin_addr.s_addr);
                    logger.note_hex32("Raw UDP actual peer address", peer.sin_addr.s_addr);
                    logger.note_u32("Raw UDP expected peer port", u32::from(source.sin_port));
                    logger.note_u32("Raw UDP actual peer port", u32::from(peer.sin_port));
                    logger.note_hex32(
                        "Raw UDP received first four bytes",
                        u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
                    );
                    logger.note_hex32(
                        "Raw UDP received next four bytes",
                        u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
                    );
                    logger.record(
                        "Raw UDP recvfrom preserves bytes and sender",
                        got == payload.len() as i32
                            && bytes[..payload.len()] == payload
                            && bytes[payload.len()..].iter().all(|b| *b == 0xa5)
                            && peer.sin_port == source.sin_port
                            && peer.sin_addr.s_addr == source.sin_addr.s_addr,
                    );
                }
                probe_lwip_udp_addressed(logger, sender, receiver, &source, &mut destination);
                let connected = unsafe {
                    net::net_connect(
                        sender,
                        (&mut destination as *mut net::SockaddrIn).cast(),
                        addrlen,
                    )
                } == 0;
                logger.record("Raw UDP connect succeeds", connected);
                if connected {
                    let payload = b"raw connected";
                    let sent = unsafe {
                        net::net_send(sender, payload.as_ptr().cast(), payload.len() as i32, 0)
                    };
                    let mut poll = net::PollSd {
                        socket: receiver,
                        events: 3,
                        revents: 0,
                    };
                    let ready = sent == payload.len() as i32
                        && unsafe { net::net_poll(&mut poll, 1, 3000) } == 1
                        && poll.revents & 3 != 0;
                    let mut bytes = [0xa5; 32];
                    let got = if ready {
                        unsafe {
                            net::net_recv(
                                receiver,
                                bytes.as_mut_ptr().cast(),
                                bytes.len() as i32,
                                0,
                            )
                        }
                    } else {
                        -1
                    };
                    logger.record(
                        "Raw UDP send and recv preserve connected datagram",
                        got == payload.len() as i32
                            && bytes[..payload.len()] == *payload
                            && bytes[payload.len()..].iter().all(|b| *b == 0xa5),
                    );
                    let payload = b"raw write";
                    let sent = unsafe {
                        net::net_write(sender, payload.as_ptr().cast(), payload.len() as i32)
                    };
                    let mut poll = net::PollSd {
                        socket: receiver,
                        events: 3,
                        revents: 0,
                    };
                    let ready = sent == payload.len() as i32
                        && unsafe { net::net_poll(&mut poll, 1, 3000) } == 1
                        && poll.revents & 3 != 0;
                    let mut bytes = [0xa5; 32];
                    let got = if ready {
                        unsafe {
                            net::net_read(receiver, bytes.as_mut_ptr().cast(), bytes.len() as i32)
                        }
                    } else {
                        -1
                    };
                    logger.record(
                        "Raw UDP write and read preserve connected datagram",
                        got == payload.len() as i32
                            && bytes[..payload.len()] == *payload
                            && bytes[payload.len()..].iter().all(|b| *b == 0xa5),
                    );
                    probe_lwip_udp_connected(logger, sender, receiver);
                }
            }
        }
    }
    if sender >= 0 {
        logger.record("Raw UDP sender closes", net::net_close(sender) == 0);
    }
    if receiver >= 0 {
        logger.record("Raw UDP receiver closes", net::net_close(receiver) == 0);
    }
    let deinitialized = net::net_deinit();
    logger.record(
        "Raw network deinitializes",
        deinitialized == 0 && net::net_get_status() == -100,
    );
    let closed = unsafe { net::net_gethostbyname(c"127.0.0.1".as_ptr()) };
    logger.record(
        "Network resolver requires an active session",
        deinitialized == 0 && closed.is_null(),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_network_mac_address(logger: &mut ProbeLogger) {
    use ogc_ipc as ipc;
    use raw_network as raw;
    let mut ios_mac = [0u8; 6];
    let mut status = [0u8; 32];
    let reference = match ipc::open_file(c"/dev/net/ncd/manage", 0) {
        Ok(fd) => {
            let rc = fd.ioctlv(
                8,
                0,
                [
                    ipc::IoctlvEntry::Out(&mut status),
                    ipc::IoctlvEntry::Out(&mut ios_mac),
                ],
            );
            let close = fd.close();
            rc == 0 && status[..4] == [0; 4] && close.is_ok()
        }
        Err(_) => false,
    };
    let mut guarded = [0xa5u8; 8];
    let rc = unsafe { raw::net_get_mac_address(guarded.as_mut_ptr().add(1).cast()) };
    logger.record(
        "Network MAC matches independent IOS response",
        reference
            && rc == 0
            && ios_mac != [0; 6]
            && ios_mac[0] & 1 == 0
            && guarded[1..7] == ios_mac
            && guarded[0] == 0xa5
            && guarded[7] == 0xa5,
    );
    let null_rc = unsafe { raw::net_get_mac_address(core::ptr::null_mut()) };
    logger.record("Network MAC rejects null output", null_rc == -22);
}

#[cfg(feature = "dolphin-automation")]
fn probe_ipc_ioctlv_mac(logger: &mut ProbeLogger) {
    use ogc_ipc as ipc;
    #[repr(align(32))]
    struct Vectors([ipc::Ioctlv; 2]);
    logger.report_step("IPC vector MAC queries");
    let invalid_reboot = unsafe {
        ipc::IOS_IoctlvReboot(-1, 0, -1, 0, core::ptr::null_mut()) == ipc::IPC_EINVAL
            && ipc::IOS_IoctlvRebootBackground(-1, 0, 0, -1, core::ptr::null_mut())
                == ipc::IPC_EINVAL
    };
    logger.record(
        "IPC C reboot vector calls reject negative counts",
        invalid_reboot,
    );
    let mut expected = [0; 6];
    let reference = unsafe { raw_network::net_get_mac_address(expected.as_mut_ptr().cast()) } == 0
        && expected != [0; 6];
    let Ok(fd) = ipc::open_file(c"/dev/net/ncd/manage", 0) else {
        for label in [
            "IPC ioctlv returns MAC",
            "IPC ioctlv_result returns MAC",
            "IPC ioctlv_raw returns MAC",
            "IPC ioctlv_async_raw returns MAC",
        ] {
            logger.record(label, false);
        }
        return;
    };
    let rust_reboot_invalid = fd.ioctlv_reboot(8, 2, [ipc::IoctlvEntry::OutNull])
        == ipc::IPC_EINVAL
        && unsafe {
            fd.ioctlv_reboot_background(8, 2, [ipc::IoctlvEntry::OutNull]) == ipc::IPC_EINVAL
        };
    logger.record(
        "IPC Rust reboot vector methods reject excessive input counts",
        rust_reboot_invalid,
    );
    let mut status = AlignedIsfsBytes([0xa5; 32]);
    let mut mac = AlignedIsfsBytes([0xa5; 32]);
    let valid = |status: &[u8; 32], mac: &[u8; 32]| {
        status[..4] == [0; 4] && mac[..6] == expected && mac[6..] == [0xa5; 26]
    };
    let rc = fd.ioctlv(
        8,
        0,
        [
            ipc::IoctlvEntry::Out(&mut status.0),
            ipc::IoctlvEntry::Out(&mut mac.0[..6]),
        ],
    );
    logger.record(
        "IPC ioctlv returns MAC",
        reference && rc == 0 && valid(&status.0, &mac.0),
    );
    status.0.fill(0xa5);
    mac.0.fill(0xa5);
    let rc = fd.ioctlv_result(
        8,
        0,
        [
            ipc::IoctlvEntry::Out(&mut status.0),
            ipc::IoctlvEntry::Out(&mut mac.0[..6]),
        ],
    );
    logger.record(
        "IPC ioctlv_result returns MAC",
        reference && rc == Ok(0) && valid(&status.0, &mac.0),
    );
    status.0.fill(0xa5);
    mac.0.fill(0xa5);
    let status_ptr = status.0.as_mut_ptr().cast();
    let mac_ptr = mac.0.as_mut_ptr().cast();
    let mut vectors = Vectors([
        ipc::Ioctlv {
            data: status_ptr,
            len: 32,
        },
        ipc::Ioctlv {
            data: mac_ptr,
            len: 6,
        },
    ]);
    #[cfg(feature = "dolphin-automation")]
    {
        ipc::FORMAT_PROBE_FAIL_ASYNC_SUBMISSION.store(true, Ordering::Release);
        let failed = unsafe {
            ipc::IOS_IoctlvAsync(
                fd.raw(),
                8,
                0,
                2,
                vectors.0.as_mut_ptr(),
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        };
        logger.record(
            "IPC C ioctlv async submission failure restores vectors",
            failed == ipc::IPC_EQUEUEFULL
                && vectors.0[0].data == status_ptr
                && vectors.0[1].data == mac_ptr,
        );
    }
    // SAFETY: Both DMA buffers and the vector list own complete aligned cache lines.
    let rc = unsafe { fd.ioctlv_raw(8, 0, 2, &mut vectors.0) };
    logger.record(
        "IPC ioctlv_raw returns MAC",
        reference
            && rc == 0
            && vectors.0[0].data == status_ptr
            && vectors.0[1].data == mac_ptr
            && valid(&status.0, &mac.0),
    );
    status.0.fill(0xa5);
    mac.0.fill(0xa5);
    let c_rc = unsafe { ipc::IOS_Ioctlv(fd.raw(), 8, 0, 2, vectors.0.as_mut_ptr()) };
    logger.record(
        "IPC C ioctlv returns MAC",
        reference
            && c_rc == 0
            && vectors.0[0].data == status_ptr
            && vectors.0[1].data == mac_ptr
            && valid(&status.0, &mac.0),
    );
    status.0.fill(0xa5);
    mac.0.fill(0xa5);
    let userdata = core::ptr::from_mut(&mut mac).cast();
    reset_isfs_callback();
    let rejected_sync = unsafe { ipc::IOS_Ioctlv(fd.raw(), 8, -1, 0, core::ptr::null_mut()) };
    let rejected_async = unsafe {
        ipc::IOS_IoctlvAsync(
            fd.raw(),
            8,
            -1,
            0,
            core::ptr::null_mut(),
            Some(isfs_probe_callback),
            userdata,
        )
    };
    lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 60).max(1));
    logger.record(
        "IPC C ioctlv rejects invalid arguments without a callback",
        rejected_sync == ipc::IPC_EINVAL
            && rejected_async == ipc::IPC_EINVAL
            && ISFS_CALLBACK_COUNT.load(Ordering::Acquire) == 0,
    );
    let (c_submit, c_reply) = run_isfs_async_and_wait(|| unsafe {
        ipc::IOS_IoctlvAsync(
            fd.raw(),
            8,
            0,
            2,
            vectors.0.as_mut_ptr(),
            Some(isfs_probe_callback),
            userdata,
        )
    });
    unsafe {
        ogc_cache::dc_invalidate_range(status.0.as_ptr().cast(), 32);
        ogc_cache::dc_invalidate_range(mac.0.as_ptr().cast(), 32);
    }
    logger.record(
        "IPC C ioctlv async returns MAC",
        ISFS_CALLBACK_COUNT.load(Ordering::Acquire) == 1
            && ISFS_CALLBACK_USERDATA.load(Ordering::Acquire) == userdata as usize
            && reference
            && c_submit == 0
            && c_reply == 0
            && valid(&status.0, &mac.0),
    );
    status.0.fill(0xa5);
    mac.0.fill(0xa5);
    let mut vectors = Vectors([
        ipc::Ioctlv {
            data: status_ptr,
            len: 32,
        },
        ipc::Ioctlv {
            data: mac_ptr,
            len: 6,
        },
    ]);
    // SAFETY: All aligned buffers stay live and exclusive through callback completion.
    let (submit, reply) = run_isfs_async_and_wait(|| unsafe {
        fd.ioctlv_async_raw(
            8,
            0,
            2,
            vectors.0.as_mut_ptr(),
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    });
    unsafe {
        ogc_cache::dc_invalidate_range(status.0.as_ptr().cast(), 32);
        ogc_cache::dc_invalidate_range(mac.0.as_ptr().cast(), 32);
    }
    let closed = fd.close().is_ok();
    logger.record(
        "IPC ioctlv_async_raw returns MAC",
        reference && submit >= 0 && reply == 0 && valid(&status.0, &mac.0) && closed,
    );
    let Ok(es) = ipc::open_file(c"/dev/es", ipc::IPC_OPEN_NONE) else {
        logger.record("IPC C mixed vector fixture opens ES", false);
        return;
    };
    for (command, expected_result) in [(0x1d, 0), (-1, ipc::IPC_EINVAL)] {
        let mut title = AlignedIsfsBytes([0; 32]);
        title.0[..8].copy_from_slice(&0x0000_0001_0000_0002u64.to_be_bytes());
        let original = title.0;
        let mut path = AlignedIsfsBytes([0xa5; 32]);
        let input = title.0.as_mut_ptr().cast();
        let output = path.0.as_mut_ptr().cast();
        let entries = [
            ipc::Ioctlv {
                data: input,
                len: 8,
            },
            ipc::Ioctlv {
                data: output,
                len: 30,
            },
        ];
        let mut vectors = Vectors(entries);
        let sync = unsafe { ipc::IOS_Ioctlv(es.raw(), command, 1, 1, vectors.0.as_mut_ptr()) };
        let sync_ok = vectors.0 == entries;
        let sync_bytes = path.0;
        path.0.fill(0xa5);
        let userdata = output;
        let (submitted, reply) = run_isfs_async_and_wait(|| unsafe {
            ipc::IOS_IoctlvAsync(
                es.raw(),
                command,
                1,
                1,
                vectors.0.as_mut_ptr(),
                Some(isfs_probe_callback),
                userdata,
            )
        });
        unsafe { ogc_cache::dc_invalidate_range(path.0.as_ptr().cast(), 32) };
        let async_pointers = vectors.0 == entries;
        logger.note_i32("IPC C mixed ioctlv sync reply", sync);
        logger.note_i32("IPC C mixed ioctlv async reply", reply);
        logger.record(
            if command == 0x1d {
                "IPC C mixed ioctlv returns the ES title directory"
            } else {
                "IPC C mixed ioctlv preserves buffers on IOS error"
            },
            sync == expected_result
                && submitted == 0
                && reply == expected_result
                && sync_ok
                && async_pointers
                && title.0 == original
                && sync_bytes == path.0
                && path.0[30..] == [0xa5; 2]
                && if command == 0x1d {
                    // Dolphin writes the path bytes and leaves the final byte intact.
                    path.0[..29] == *b"/title/00000001/00000002/data" && path.0[29] == 0xa5
                } else {
                    path.0 == [0xa5; 32]
                }
                && ISFS_CALLBACK_COUNT.load(Ordering::Acquire) == 1
                && ISFS_CALLBACK_USERDATA.load(Ordering::Acquire) == userdata as usize,
        );
    }
    logger.record("IPC C mixed vector fixture closes ES", es.close().is_ok());
}

#[cfg(feature = "dolphin-automation")]
fn probe_network_numeric_resolver(logger: &mut ProbeLogger) {
    use ogc_network as net;
    use raw_network as raw;
    let null_result = unsafe { raw::net_gethostbyname(core::ptr::null()) };
    let empty_result = unsafe { net::get_host_by_name(c"".as_ptr()) };
    logger.record(
        "Network resolver rejects null and empty names",
        null_result.is_null() && empty_result.is_null(),
    );
    let result = unsafe { raw::net_gethostbyname(c"127.0.0.1".as_ptr()) };
    logger.note_i32(
        "network raw numeric resolver null",
        i32::from(result.is_null()),
    );
    let matches = if result.is_null() {
        false
    } else {
        unsafe {
            let entry = &*result;
            if entry.h_addrtype != 2
                || entry.h_length != 4
                || entry.h_addr_list.is_null()
                || (*entry.h_addr_list).is_null()
            {
                logger.note_i32(
                    "network raw resolver address type",
                    i32::from(entry.h_addrtype),
                );
                logger.note_i32(
                    "network raw resolver address length",
                    i32::from(entry.h_length),
                );
                false
            } else {
                core::slice::from_raw_parts((*entry.h_addr_list).cast::<u8>(), 4) == [127, 0, 0, 1]
                    && (*entry.h_addr_list.add(1)).is_null()
            }
        }
    };
    logger.record("Network resolver returns numeric loopback address", matches);
    let result = unsafe { net::get_host_by_name(c"127.0.0.1".as_ptr()) };
    logger.note_i32(
        "network wrapper numeric resolver null",
        i32::from(result.is_null()),
    );
    let matches = if result.is_null() {
        false
    } else {
        unsafe {
            let entry = &*result;
            if entry.h_addrtype != 2
                || entry.h_length != 4
                || entry.h_addr_list.is_null()
                || (*entry.h_addr_list).is_null()
            {
                false
            } else {
                core::slice::from_raw_parts((*entry.h_addr_list).cast::<u8>(), 4) == [127, 0, 0, 1]
            }
        }
    };
    logger.record("Network resolver wrapper returns numeric loopback", matches);
}

#[cfg(feature = "dolphin-automation")]
fn probe_network_interface_addresses(logger: &mut ProbeLogger) {
    use ogc_network as net;
    use raw_network as raw;
    let mut address = raw::InAddr {
        s_addr: 0xa5a5_a5a5,
    };
    let mut mask = raw::InAddr {
        s_addr: 0xa5a5_a5a5,
    };
    let unsupported =
        unsafe { raw::if_configex(&mut address, &mut mask, core::ptr::null_mut(), false, 1) };
    logger.record(
        "Network static configuration rejects without writes",
        unsupported == -22 && address.s_addr == 0xa5a5_a5a5 && mask.s_addr == 0xa5a5_a5a5,
    );
    let result =
        unsafe { raw::if_configex(&mut address, &mut mask, core::ptr::null_mut(), true, 1) };
    let host = raw::net_gethostip();
    logger.note_i32("Network DHCP if_configex result", result);
    logger.note_hex32("Network DHCP address", address.s_addr);
    logger.note_hex32("Network IOS host address", host);
    logger.note_hex32("Network DHCP netmask", mask.s_addr);
    logger.record(
        "Network DHCP address matches IOS host address",
        result == 0 && address.s_addr != 0 && address.s_addr == host && mask.s_addr != 0,
    );
    let mut text = [0xa5u8; 16];
    let text_result = unsafe {
        raw::if_config(
            text.as_mut_ptr().cast(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            true,
            1,
        )
    };
    let parsed = if text.contains(&0) {
        unsafe { raw::inet_addr(text.as_ptr().cast()) }
    } else {
        u32::MAX
    };
    logger.note_i32("Network DHCP text result", text_result);
    logger.note_hex32("Network DHCP parsed text address", parsed);
    logger.record(
        "Network DHCP text address matches binary address",
        text_result == 0 && text.contains(&0) && parsed == address.s_addr && parsed != 0,
    );
    let mut wrapper_address = raw::InAddr::default();
    let mut wrapper_mask = raw::InAddr::default();
    let wrapper = unsafe {
        net::if_configex(
            &mut wrapper_address,
            &mut wrapper_mask,
            core::ptr::null_mut(),
            true,
            1,
        )
    };
    logger.note_i32("Network wrapper DHCP result", wrapper);
    logger.note_hex32("Network wrapper DHCP address", wrapper_address.s_addr);
    logger.note_hex32("Network wrapper DHCP netmask", wrapper_mask.s_addr);
    logger.record(
        "Network wrapper DHCP addresses match IOS",
        wrapper == 0
            && wrapper_address.s_addr == address.s_addr
            && wrapper_mask.s_addr == mask.s_addr
            && mask.s_addr != 0,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwip_readiness(
    logger: &mut ProbeLogger,
    sender: i32,
    receiver: i32,
    destination: &mut raw_network::SockaddrIn,
) {
    use lwip_sys as lwip;
    use raw_network as net;
    let mut enabled = 1u32;
    let set = unsafe { lwip::ioctl(receiver, lwip::FIONBIO, (&mut enabled as *mut u32).cast()) };
    let mut byte = [0xa5u8];
    let empty = if set == 0 {
        unsafe { lwip::recv(receiver, byte.as_mut_ptr().cast(), 1, 0) }
    } else {
        0
    };
    enabled = 0;
    let clear = unsafe { lwip::ioctl(receiver, lwip::FIONBIO, (&mut enabled as *mut u32).cast()) };
    logger.record(
        "lwIP ioctl toggles socket nonblocking mode",
        set == 0 && empty < 0 && byte == [0xa5] && clear == 0,
    );
    enabled = 1;
    let wrapper_set =
        unsafe { net::net_ioctl(receiver, net::FIONBIO, (&mut enabled as *mut u32).cast()) };
    let wrapper_flags = net::net_fcntl(receiver, net::F_GETFL, 0);
    enabled = 0;
    let wrapper_clear =
        unsafe { net::net_ioctl(receiver, net::FIONBIO, (&mut enabled as *mut u32).cast()) };
    let wrapper_restored = net::net_fcntl(receiver, net::F_GETFL, 0);
    logger.note_i32("Raw ioctl set result", wrapper_set);
    logger.note_i32("Raw fcntl flags after ioctl", wrapper_flags);
    logger.note_i32("Raw ioctl clear result", wrapper_clear);
    logger.note_i32("Raw fcntl flags after clear", wrapper_restored);
    logger.record(
        "Raw ioctl and fcntl agree on nonblocking mode",
        wrapper_set == 0
            && wrapper_flags == net::O_NONBLOCK as i32
            && wrapper_clear == 0
            && wrapper_restored == 0,
    );
    let mut pending = 0xa5a5_a5a5u32;
    let rc = unsafe { lwip::ioctl(receiver, lwip::FIONREAD, (&mut pending as *mut u32).cast()) };
    logger.record(
        "lwIP ioctl rejects FIONREAD and preserves output",
        rc == -22 && pending == 0xa5a5_a5a5,
    );

    let mut descriptor = lwip::PollFd {
        fd: receiver,
        events: lwip::POLLIN,
        revents: -1,
    };
    let empty_poll = unsafe { lwip::poll(&mut descriptor, 1, 0) };
    logger.record(
        "lwIP poll clears empty read readiness",
        empty_poll == 0 && descriptor.revents == 0,
    );
    let mut readset = lwip::FdSet::default();
    let fd = receiver as usize;
    if fd >= lwip::FD_SETSIZE {
        logger.record("lwIP select clears empty read readiness", false);
        logger.record("lwIP select reports queued read readiness", false);
        return;
    }
    readset.fd_bits[fd / 8] = 1 << (fd % 8);
    let mut timeout = lwip::TimeVal {
        tv_sec: 0,
        tv_usec: 0,
    };
    let empty_select = unsafe {
        lwip::select(
            receiver + 1,
            &mut readset,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            &mut timeout,
        )
    };
    logger.record(
        "lwIP select clears empty read readiness",
        empty_select == 0 && readset.fd_bits[fd / 8] & (1 << (fd % 8)) == 0,
    );
    let mut raw_set = net::FdSet::default();
    raw_set.fd_bits[fd / 8] = 1 << (fd % 8);
    let mut raw_timeout = net::Timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    let raw_empty = unsafe {
        net::net_select(
            receiver + 1,
            &mut raw_set,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            &mut raw_timeout,
        )
    };
    logger.record(
        "Raw select clears empty UDP readiness",
        raw_empty == 0 && raw_set.fd_bits[fd / 8] & (1 << (fd % 8)) == 0,
    );

    let payload = [0x21u8, 0x80, 0, 0xff];
    let sent = unsafe {
        net::net_sendto(
            sender,
            payload.as_ptr().cast(),
            payload.len() as i32,
            0,
            (destination as *mut net::SockaddrIn).cast(),
            16,
        )
    };
    descriptor.revents = 0;
    let ready_poll = if sent == payload.len() as i32 {
        unsafe { lwip::poll(&mut descriptor, 1, 3000) }
    } else {
        -1
    };
    logger.record(
        "lwIP poll reports queued read readiness",
        ready_poll == 1 && descriptor.revents & lwip::POLLIN != 0,
    );
    readset.fd_bits[fd / 8] = 1 << (fd % 8);
    let ready_select = unsafe {
        lwip::select(
            receiver + 1,
            &mut readset,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            &mut timeout,
        )
    };
    logger.record(
        "lwIP select reports queued read readiness",
        ready_select == 1 && readset.fd_bits[fd / 8] & (1 << (fd % 8)) != 0,
    );
    raw_set.fd_bits[fd / 8] = 1 << (fd % 8);
    let raw_ready = unsafe {
        net::net_select(
            receiver + 1,
            &mut raw_set,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            &mut raw_timeout,
        )
    };
    logger.record(
        "Raw select reports queued UDP readiness",
        raw_ready == 1 && raw_set.fd_bits[fd / 8] & (1 << (fd % 8)) != 0,
    );
    let mut bytes = [0xa5u8; 8];
    let got = if ready_poll == 1 {
        unsafe { net::net_recv(receiver, bytes.as_mut_ptr().cast(), bytes.len() as i32, 0) }
    } else {
        -1
    };
    logger.record(
        "lwIP readiness corresponds to queued datagram",
        got == 4 && bytes[..4] == payload && bytes[4..] == [0xa5; 4],
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwip_udp_addressed(
    logger: &mut ProbeLogger,
    sender: i32,
    receiver: i32,
    source: &raw_network::SockaddrIn,
    destination: &mut raw_network::SockaddrIn,
) {
    use lwip_sys as lwip;
    use raw_network as net;
    let data = [0x61u8, 0, 0xfe, 0x37, 0x80];
    let sent = unsafe {
        lwip::send_to(
            sender,
            data.as_ptr().cast(),
            data.len() as i32,
            0,
            (destination as *mut net::SockaddrIn).cast(),
            16,
        )
    };
    let mut output = [0xa5u8; 24];
    let mut peer = net::SockaddrIn {
        sin_zero: [0xa5; 8],
        ..Default::default()
    };
    let mut peer_len = 16;
    let received = if sent == data.len() as i32 && probe_lwip_udp_readable(receiver) {
        unsafe {
            lwip::receive_from(
                receiver,
                output.as_mut_ptr().cast(),
                output.len() as i32,
                0,
                (&mut peer as *mut net::SockaddrIn).cast(),
                &mut peer_len,
            )
        }
    } else {
        -1
    };
    logger.note_i32("lwIP datagram sent", sent);
    logger.note_i32("lwIP datagram received", received);
    logger.note_u32("lwIP datagram peer length", peer_len);
    logger.note_hex32("lwIP datagram peer address", peer.sin_addr.s_addr);
    logger.note_u32("lwIP datagram peer port", u32::from(peer.sin_port));
    logger.note_u32("lwIP datagram expected port", u32::from(source.sin_port));
    logger.note_hex32(
        "lwIP datagram first bytes",
        u32::from_be_bytes([output[0], output[1], output[2], output[3]]),
    );
    let exact_datagram = received == data.len() as i32
        && output[..data.len()] == data
        && output[data.len()..] == [0xa5; 19]
        && peer.sin_addr.s_addr == 0x7f00_0001
        && peer.sin_port == source.sin_port;
    logger.note(&alloc::format!(
        "lwIP original datagram length=16 predicate: {}",
        exact_datagram && peer_len == 16
    ));
    logger.record(
        "lwIP send_to and receive_from preserve datagram and source",
        exact_datagram
            && peer_len == 8
            && peer.sin_len == 8
            && peer.sin_family == net::AF_INET as u8
            && peer.sin_zero == [0xa5; 8],
    );

    let sent = unsafe {
        lwip::send_to(
            sender,
            data.as_ptr().cast(),
            data.len() as i32,
            0,
            (destination as *mut net::SockaddrIn).cast(),
            16,
        )
    };
    let mut output = [0xa5u8; 8];
    let mut peer = [0xa5u8; 16];
    let mut len = 4;
    // SAFETY: Both buffers have capacity for their advertised writable lengths.
    let received = if sent == data.len() as i32 && probe_lwip_udp_readable(receiver) {
        unsafe {
            lwip::receive_from(
                receiver,
                output.as_mut_ptr().cast(),
                3,
                0,
                peer.as_mut_ptr().cast(),
                &mut len,
            )
        }
    } else {
        -1
    };
    let port = source.sin_port.to_ne_bytes();
    let mut poll = net::PollSd {
        socket: receiver,
        events: 3,
        revents: 0,
    };
    let queue = unsafe { net::net_poll(&mut poll, 1, 0) };
    logger.record_with_detail(
        "lwIP truncated receive keeps address and payload tails intact",
        received == 3
            && output[..3] == data[..3]
            && output[3..] == [0xa5; 5]
            && peer[..4] == [8, net::AF_INET as u8, port[0], port[1]]
            && peer[4..] == [0xa5; 12]
            && len == 8
            && queue == 0 && poll.revents == 0,
        &alloc::format!("send={sent} receive={received} peer_len={len} peer={peer:02x?} output={output:02x?} queue={queue}"),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwip_udp_readable(receiver: i32) -> bool {
    let mut poll = raw_network::PollSd {
        socket: receiver,
        events: 3,
        revents: 0,
    };
    unsafe { raw_network::net_poll(&mut poll, 1, 3000) == 1 && poll.revents & 3 != 0 }
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwip_udp_connected(logger: &mut ProbeLogger, sender: i32, receiver: i32) {
    use lwip_sys as lwip;
    let mut output = [0xa5u8; 24];
    let data = b"lwip send recv";
    let sent = unsafe { lwip::send(sender, data.as_ptr().cast(), data.len() as i32, 0) };
    output.fill(0xa5);
    let received = if sent == data.len() as i32 && probe_lwip_udp_readable(receiver) {
        unsafe { lwip::recv(receiver, output.as_mut_ptr().cast(), output.len() as i32, 0) }
    } else {
        -1
    };
    logger.record(
        "lwIP send and recv preserve connected datagram",
        received == data.len() as i32
            && output[..data.len()] == *data
            && output[data.len()..].iter().all(|byte| *byte == 0xa5),
    );

    let data = b"lwip write read";
    let sent = unsafe { lwip::write(sender, data.as_ptr().cast(), data.len() as i32) };
    output.fill(0xa5);
    let received = if sent == data.len() as i32 && probe_lwip_udp_readable(receiver) {
        unsafe { lwip::read(receiver, output.as_mut_ptr().cast(), output.len() as i32) }
    } else {
        -1
    };
    logger.record(
        "lwIP write and read preserve connected datagram",
        received == data.len() as i32
            && output[..data.len()] == *data
            && output[data.len()..].iter().all(|byte| *byte == 0xa5),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_raw_tcp(logger: &mut ProbeLogger) {
    use core::mem::size_of;
    use raw_network as net;

    logger.report_step("Raw TCP loopback operations");
    let initialized = net::net_init();
    logger.record("Raw TCP network initializes", initialized >= 0);
    if initialized < 0 {
        return;
    }
    let listener = net::net_socket(net::PF_INET, net::SOCK_STREAM, net::IPPROTO_IP);
    let client = net::net_socket(net::PF_INET, net::SOCK_STREAM, net::IPPROTO_IP);
    logger.note_i32("Raw TCP listener descriptor", listener);
    logger.note_i32("Raw TCP client descriptor", client);
    logger.record("Raw TCP sockets open", listener >= 0 && client >= 0);
    if listener >= 0 && client >= 0 {
        probe_lwip_socket_options(logger, listener);
        let value: u32 = 1;
        let mut actual: u32 = 0;
        let mut length = size_of::<u32>() as u32;
        // SAFETY: The option buffers and address structures are live and sized for each call.
        let options = unsafe {
            net::net_setsockopt(
                listener,
                net::SOL_SOCKET,
                net::SO_REUSEADDR,
                (&value as *const u32).cast(),
                length,
            ) == 0
                && net::net_getsockopt(
                    listener,
                    net::SOL_SOCKET,
                    net::SO_REUSEADDR,
                    (&mut actual as *mut u32).cast(),
                    &mut length,
                ) == 0
        };
        logger.note_u32("Raw TCP reuse option", actual);
        logger.record(
            "Raw TCP reuse option is enabled",
            options && length == 4 && actual != 0,
        );
        let disabled = 0u32;
        actual = u32::MAX;
        length = size_of::<u32>() as u32;
        let disabled_ok = unsafe {
            net::net_setsockopt(
                listener,
                net::SOL_SOCKET,
                net::SO_REUSEADDR,
                (&disabled as *const u32).cast(),
                length,
            ) == 0
                && net::net_getsockopt(
                    listener,
                    net::SOL_SOCKET,
                    net::SO_REUSEADDR,
                    (&mut actual as *mut u32).cast(),
                    &mut length,
                ) == 0
        };
        logger.record(
            "Raw TCP reuse option can be cleared",
            disabled_ok && length == 4 && actual == 0,
        );
        let flags = net::net_fcntl(listener, net::F_GETFL, 0) == 0
            && net::net_fcntl(listener, net::F_SETFL, net::O_NONBLOCK) == 0
            && net::net_fcntl(listener, net::F_GETFL, 0) == net::O_NONBLOCK as i32
            && net::net_fcntl(listener, net::F_SETFL, 0) == 0
            && net::net_fcntl(listener, net::F_GETFL, 0) == 0;
        logger.record("Raw TCP nonblocking flags set and clear", flags);
        let mut address = net::SockaddrIn {
            sin_len: size_of::<net::SockaddrIn>() as u8,
            sin_family: net::AF_INET as u8,
            sin_port: 0,
            sin_addr: net::InAddr {
                s_addr: 0x7f00_0001,
            },
            sin_zero: [0; 8],
        };
        let mut addrlen = size_of::<net::SockaddrIn>() as u32;
        let bound = unsafe {
            net::net_bind(
                listener,
                (&mut address as *mut net::SockaddrIn).cast(),
                addrlen,
            ) == 0
                && net::net_getsockname(
                    listener,
                    (&mut address as *mut net::SockaddrIn).cast(),
                    &mut addrlen,
                ) == 0
        };
        let listening = bound && address.sin_port != 0 && lwip_sys::listen(listener, 1) == 0;
        logger.record("Raw TCP listener binds and listens", listening);
        if listening {
            probe_lwip_unconnected_peer(logger, client);
            let connected = unsafe {
                net::net_connect(
                    client,
                    (&mut address as *mut net::SockaddrIn).cast(),
                    addrlen,
                )
            } == 0;
            logger.record("Raw TCP client connects", connected);
            let mut poll = net::PollSd {
                socket: listener,
                events: 3,
                revents: 0,
            };
            let ready = connected
                && unsafe { net::net_poll(&mut poll, 1, 3000) } == 1
                && poll.revents & 3 != 0;
            logger.record("Raw TCP listener becomes ready", ready);
            if ready {
                let mut peer = net::SockaddrIn::default();
                let mut peer_len = size_of::<net::SockaddrIn>() as u32;
                let accepted = unsafe {
                    lwip_sys::accept(
                        listener,
                        (&mut peer as *mut net::SockaddrIn).cast(),
                        &mut peer_len,
                    )
                };
                logger.record(
                    "Raw TCP accept reports loopback peer",
                    accepted >= 0 && peer.sin_addr.s_addr == 0x7f00_0001 && peer.sin_port != 0,
                );
                if accepted >= 0 {
                    probe_lwip_socket_names(logger, listener, client, accepted, &address, &peer);
                    let payload = b"tcp probe";
                    let sent = unsafe {
                        net::net_send(client, payload.as_ptr().cast(), payload.len() as i32, 0)
                    };
                    let mut poll = net::PollSd {
                        socket: accepted,
                        events: 3,
                        revents: 0,
                    };
                    let ready = sent == payload.len() as i32
                        && unsafe { net::net_poll(&mut poll, 1, 3000) } == 1
                        && poll.revents & 3 != 0;
                    let mut bytes = [0xa5; 32];
                    let got = if ready {
                        unsafe {
                            net::net_recv(
                                accepted,
                                bytes.as_mut_ptr().cast(),
                                bytes.len() as i32,
                                0,
                            )
                        }
                    } else {
                        -1
                    };
                    logger.record(
                        "Raw TCP accepted socket receives bytes",
                        got == payload.len() as i32
                            && bytes[..payload.len()] == *payload
                            && bytes[payload.len()..].iter().all(|b| *b == 0xa5),
                    );
                    let shutdown = net::net_shutdown(client, 1) == 0;
                    let mut poll = net::PollSd {
                        socket: accepted,
                        events: 3,
                        revents: 0,
                    };
                    let ready = shutdown
                        && unsafe { net::net_poll(&mut poll, 1, 3000) } == 1
                        && poll.revents & 3 != 0;
                    let eof = if ready {
                        unsafe {
                            net::net_recv(
                                accepted,
                                bytes.as_mut_ptr().cast(),
                                bytes.len() as i32,
                                0,
                            )
                        }
                    } else {
                        -1
                    };
                    logger.record("Raw TCP write shutdown delivers EOF", shutdown && eof == 0);
                    logger.record(
                        "Raw TCP accepted socket closes",
                        net::net_close(accepted) == 0,
                    );
                }
                let relisten = net::net_listen(listener, 1) == 0;
                let second = net::net_socket(net::PF_INET, net::SOCK_STREAM, net::IPPROTO_IP);
                let connected = second >= 0
                    && relisten
                    && unsafe {
                        net::net_connect(
                            second,
                            (&mut address as *mut net::SockaddrIn).cast(),
                            addrlen,
                        )
                    } == 0;
                let mut poll = net::PollSd {
                    socket: listener,
                    events: 3,
                    revents: 0,
                };
                let ready = connected
                    && unsafe { net::net_poll(&mut poll, 1, 3000) } == 1
                    && poll.revents & 3 != 0;
                let mut second_peer = net::SockaddrIn::default();
                let mut second_len = size_of::<net::SockaddrIn>() as u32;
                let second_accepted = if ready {
                    unsafe {
                        net::net_accept(
                            listener,
                            (&mut second_peer as *mut net::SockaddrIn).cast(),
                            &mut second_len,
                        )
                    }
                } else {
                    -1
                };
                logger.record(
                    "Raw TCP wrapper relistens and accepts",
                    second_accepted >= 0
                        && second_peer.sin_addr.s_addr == 0x7f00_0001
                        && second_peer.sin_port != 0,
                );
                let mut second_local = net::SockaddrIn::default();
                let mut second_local_len = size_of::<net::SockaddrIn>() as u32;
                let second_name = if second_accepted >= 0 {
                    unsafe {
                        net::net_getsockname(
                            second,
                            (&mut second_local as *mut net::SockaddrIn).cast(),
                            &mut second_local_len,
                        )
                    }
                } else {
                    -1
                };
                logger.record(
                    "Raw TCP accepted peer matches second client",
                    second_name == 0
                        && second_local.sin_addr.s_addr == 0x7f00_0001
                        && second_local.sin_port != 0
                        && second_peer.sin_addr == second_local.sin_addr
                        && second_peer.sin_port == second_local.sin_port,
                );
                if second_accepted >= 0 {
                    logger.record(
                        "Raw TCP second accepted socket closes",
                        net::net_close(second_accepted) == 0,
                    );
                }
                if second >= 0 {
                    logger.record("Raw TCP second client closes", net::net_close(second) == 0);
                }
            }
        }
    }
    if listener >= 0 {
        logger.record("Raw TCP listener closes", net::net_close(listener) == 0);
    }
    if client >= 0 {
        logger.record("Raw TCP client closes", net::net_close(client) == 0);
    }
    logger.record("Raw TCP network deinitializes", net::net_deinit() == 0);
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwip_unconnected_peer(logger: &mut ProbeLogger, socket: i32) {
    use lwip_sys as lwip;
    let mut name = lwip::SockAddrIn {
        sin_len: 0xa5,
        sin_family: 0xa5,
        sin_port: 0xa5a5,
        sin_addr: lwip::InAddr {
            s_addr: 0xa5a5_a5a5,
        },
        sin_zero: [0xa5; 8],
    };
    let mut len = core::mem::size_of::<lwip::SockAddrIn>() as u32;
    let result = unsafe {
        lwip::get_peer_name(
            socket,
            (&mut name as *mut lwip::SockAddrIn).cast(),
            &mut len,
        )
    };
    logger.record(
        "lwIP unconnected peer query preserves output",
        result < 0
            && len == 16
            && name.sin_len == 0xa5
            && name.sin_family == 0xa5
            && name.sin_port == 0xa5a5
            && name.sin_addr.s_addr == 0xa5a5_a5a5
            && name.sin_zero == [0xa5; 8],
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwip_socket_names(
    logger: &mut ProbeLogger,
    listener: i32,
    client: i32,
    accepted: i32,
    expected_server: &raw_network::SockaddrIn,
    expected_client: &raw_network::SockaddrIn,
) {
    use lwip_sys as lwip;
    let mut local = lwip::SockAddrIn::default();
    let mut len = core::mem::size_of::<lwip::SockAddrIn>() as u32;
    let result = unsafe {
        lwip::get_socket_name(
            listener,
            (&mut local as *mut lwip::SockAddrIn).cast(),
            &mut len,
        )
    };
    logger.record(
        "lwIP listener local address matches bind",
        result == 0
            && len == 8
            && local.sin_family == 2
            && local.sin_addr.s_addr == 0x7f00_0001
            && local.sin_port == expected_server.sin_port
            && local.sin_port != 0,
    );
    let mut remote = lwip::SockAddrIn::default();
    len = core::mem::size_of::<lwip::SockAddrIn>() as u32;
    let result = unsafe {
        lwip::get_peer_name(
            client,
            (&mut remote as *mut lwip::SockAddrIn).cast(),
            &mut len,
        )
    };
    logger.record(
        "lwIP client peer matches listener",
        result == 0
            && len == 8
            && remote.sin_family == 2
            && remote.sin_addr.s_addr == 0x7f00_0001
            && remote.sin_port == expected_server.sin_port,
    );
    len = core::mem::size_of::<lwip::SockAddrIn>() as u32;
    let result = unsafe {
        lwip::get_socket_name(
            client,
            (&mut local as *mut lwip::SockAddrIn).cast(),
            &mut len,
        )
    };
    logger.record(
        "lwIP client local address matches accepted peer",
        result == 0
            && len == 8
            && local.sin_family == 2
            && local.sin_addr.s_addr == 0x7f00_0001
            && local.sin_port != 0
            && local.sin_port == expected_client.sin_port,
    );
    len = core::mem::size_of::<lwip::SockAddrIn>() as u32;
    let result = unsafe {
        lwip::get_peer_name(
            accepted,
            (&mut remote as *mut lwip::SockAddrIn).cast(),
            &mut len,
        )
    };
    logger.record(
        "lwIP accepted peer matches client",
        result == 0
            && len == 8
            && remote.sin_family == 2
            && remote.sin_addr.s_addr == 0x7f00_0001
            && remote.sin_port == expected_client.sin_port
            && remote.sin_port != 0,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwip_socket_options(logger: &mut ProbeLogger, socket: i32) {
    use core::mem::size_of;
    use lwip_sys as lwip;

    let mut actual = 0x1234_5678u32;
    let mut length = size_of::<u32>() as u32;
    let enabled = 1u32;
    // SAFETY: All option buffers are live and their lengths match their types.
    let set = unsafe {
        lwip::set_socket_option(
            socket,
            lwip::SOL_SOCKET,
            lwip::SO_REUSEADDR,
            (&enabled as *const u32).cast(),
            length,
        )
    };
    let get = unsafe {
        lwip::get_socket_option(
            socket,
            lwip::SOL_SOCKET,
            lwip::SO_REUSEADDR,
            (&mut actual as *mut u32).cast(),
            &mut length,
        )
    };
    logger.record(
        "lwIP reuse option set and read",
        set == 0 && get == 0 && length == 4 && actual != 0,
    );

    let disabled = 0u32;
    let set = unsafe {
        lwip::set_socket_option(
            socket,
            lwip::SOL_SOCKET,
            lwip::SO_REUSEADDR,
            (&disabled as *const u32).cast(),
            4,
        )
    };
    actual = 0x1234_5678;
    length = 4;
    let get = unsafe {
        lwip::get_socket_option(
            socket,
            lwip::SOL_SOCKET,
            lwip::SO_REUSEADDR,
            (&mut actual as *mut u32).cast(),
            &mut length,
        )
    };
    logger.record(
        "lwIP reuse option clears",
        set == 0 && get == 0 && length == 4 && actual == 0,
    );

    actual = 0x1234_5678;
    length = 0;
    let get = unsafe {
        lwip::get_socket_option(
            socket,
            lwip::SOL_SOCKET,
            lwip::SO_REUSEADDR,
            (&mut actual as *mut u32).cast(),
            &mut length,
        )
    };
    logger.record(
        "lwIP zero-length option read preserves output",
        get == -22 && actual == 0x1234_5678 && length == 0,
    );
    let oversized = [0u8; 21];
    let set = unsafe {
        lwip::set_socket_option(
            socket,
            lwip::SOL_SOCKET,
            lwip::SO_REUSEADDR,
            oversized.as_ptr().cast(),
            oversized.len() as u32,
        )
    };
    logger.record("lwIP oversized option write rejected", set == -22);
}

#[cfg(feature = "dolphin-automation")]
fn probe_network_attach_active(logger: &mut ProbeLogger) {
    use ogc_network as net;

    let initial = net::init();
    let closed = net::deinit();
    let attached = raw_network::net_attach_active();
    let host = raw_network::net_gethostip();
    let socket = raw_network::net_socket(net::PF_INET, net::SOCK_DGRAM, 0);
    let socket_closed = socket >= 0 && raw_network::net_close(socket) == 0;
    logger.record(
        "raw network attach opens active IOS socket service",
        initial == 0 && closed == 0 && attached == 0 && host != 0 && socket_closed,
    );
    let raw_detached = raw_network::net_deinit();
    let wrapper_attached = net::attach_active();
    let wrapper_socket = net::socket(net::PF_INET, net::SOCK_DGRAM, 0);
    let wrapper_closed = wrapper_socket >= 0 && net::close(wrapper_socket) == 0;
    logger.record(
        "network wrapper attaches and opens a socket",
        raw_detached == 0 && wrapper_attached == 0 && net::get_host_ip() != 0 && wrapper_closed,
    );
    logger.record("network attach probe deinitializes", net::deinit() == 0);
}

#[cfg(feature = "dolphin-automation")]
fn probe_network_wc24_cleanup(logger: &mut ProbeLogger) {
    use ogc_network as net;

    let cleaned = raw_network::net_wc24cleanup();
    logger.note_i32("WC24 cleanup result", cleaned);
    let initialized = net::init();
    let socket = net::socket(net::PF_INET, net::SOCK_DGRAM, 0);
    let closed = socket >= 0 && net::close(socket) == 0;
    logger.record(
        "WC24 cleanup permits network startup and socket use",
        cleaned == 0 && initialized == 0 && net::get_host_ip() != 0 && closed,
    );
    logger.record("WC24 cleanup probe deinitializes", net::deinit() == 0);
}

#[cfg(feature = "dolphin-automation")]
fn probe_debugger_network_lifecycle(logger: &mut ProbeLogger) {
    use libdb_sys::wii_network::{CooperativeControl, DebuggerState, WiiNetworkTransport};
    use ogc_network as net;

    static CONTROL: CooperativeControl = CooperativeControl::new();
    const PORT: u16 = 43871;
    let initialized = net::init() == 0;
    let mut plain = WiiNetworkTransport::bind(PORT).ok();
    let plain_ok = plain
        .as_ref()
        .is_some_and(|transport| transport.state() == DebuggerState::Listening);
    let plain_closed = plain
        .as_mut()
        .is_some_and(|transport| transport.close().is_ok());
    logger.record(
        "debugger network binds and closes listener",
        initialized && plain_ok && plain_closed,
    );

    let transport = WiiNetworkTransport::bind_with_control(PORT, &CONTROL);
    if let Ok(mut transport) = transport {
        let listening = transport.state() == DebuggerState::Listening && transport.arm().is_err();
        let client = net::socket(net::PF_INET, net::SOCK_STREAM, 0);
        let address = net::SockaddrIn {
            sin_len: 16,
            sin_family: net::AF_INET as u8,
            sin_port: PORT.to_be(),
            sin_addr: net::InAddr {
                s_addr: net::get_host_ip(),
            },
            sin_zero: [0; 8],
        };
        let connected = client >= 0 && net::connect_addr(client, &address) == 0;
        let mut accepted = false;
        for tick in 0..100 {
            if transport
                .poll(tick)
                .is_ok_and(|report| report.accepted_client)
            {
                accepted = true;
                break;
            }
            ogc_lwp::yield_now();
        }
        logger.record(
            "debugger network accepts local client",
            listening && connected && accepted && transport.state() == DebuggerState::Connected,
        );
        let sent = connected && net::send_slice(client, b"$?#3f", 0) == 5;
        let nonblocking = net::fcntl(client, raw_network::F_SETFL, net::O_NONBLOCK) == 0;
        let mut reply = [0u8; 5];
        let mut received = 0usize;
        for tick in 100..200 {
            if transport.poll(tick).is_err() {
                break;
            }
            if received < reply.len() {
                let count = net::recv_slice(client, &mut reply[received..], 0);
                if count > 0 {
                    received += count as usize;
                }
            }
            if received == reply.len() {
                break;
            }
            ogc_lwp::yield_now();
        }
        logger.record(
            "debugger network exchanges a framed packet",
            sent && nonblocking && received == 5 && reply == *b"+$#00",
        );
        let armed = transport.arm().is_ok() && transport.state() == DebuggerState::Armed;
        transport.disarm();
        logger.record(
            "debugger network arm and disarm change state",
            armed && transport.state() == DebuggerState::Connected,
        );
        let closed = transport.close().is_ok() && transport.state() == DebuggerState::Closed;
        let client_closed = client >= 0 && net::close(client) == 0;
        logger.record(
            "debugger network closes connected transport",
            closed && client_closed,
        );
    } else {
        logger.record("debugger network accepts local client", false);
        logger.record("debugger network exchanges a framed packet", false);
        logger.record("debugger network arm and disarm change state", false);
        logger.record("debugger network closes connected transport", false);
    }
    logger.record("debugger network probe deinitializes", net::deinit() == 0);
}

#[cfg(feature = "dolphin-automation")]
fn probe_lwip_network_descriptor(logger: &mut ProbeLogger) {
    use lwip_sys as lwip;
    use ogc_network as net;

    let started = net::init() == 0;
    let stopped = net::deinit() == 0;
    lwip::set_network_top_fd(-1);
    let without_descriptor = lwip::socket(net::PF_INET as i32, net::SOCK_DGRAM as i32, 0);
    let descriptor = ogc_ipc::open_file(c"/dev/net/ip/top", ogc_ipc::IPC_OPEN_NONE);
    if let Ok(descriptor) = descriptor {
        lwip::set_network_top_fd(descriptor.raw());
        let socket = lwip::socket(net::PF_INET as i32, net::SOCK_DGRAM as i32, 0);
        let socket_closed = socket >= 0 && lwip::close(socket) == 0;
        lwip::set_network_top_fd(-1);
        let after_clear = lwip::socket(net::PF_INET as i32, net::SOCK_DGRAM as i32, 0);
        let descriptor_closed = descriptor.close().is_ok();
        logger.record(
            "lwIP network descriptor gates IOS socket creation",
            started
                && stopped
                && without_descriptor == -6
                && socket_closed
                && after_clear == -6
                && descriptor_closed,
        );
    } else {
        logger.record("lwIP network descriptor gates IOS socket creation", false);
    }
    let restored = net::init() == 0 && net::deinit() == 0;
    logger.record("lwIP descriptor probe restores network lifecycle", restored);
}

#[cfg(feature = "dolphin-automation")]
fn probe_network_udp(logger: &mut ProbeLogger) {
    use ogc_network as net;

    const LOOPBACK: u32 = 0x7f00_0001;
    const ADDR_LEN: u32 = 16;
    const PAYLOAD: &[u8] = &[0x00, 0xff, 0x55, 0x44, 0x50, 0x80];

    logger.report_step("Network UDP wrapper operations");
    let initialized = net::init() >= 0;
    logger.record("UDP wrapper initializes", initialized);
    if !initialized {
        return;
    }
    let sender = net::socket(net::PF_INET, net::SOCK_DGRAM, 0);
    let receiver = net::socket(net::PF_INET, net::SOCK_DGRAM, 0);
    logger.record("UDP wrapper sockets open", sender >= 0 && receiver >= 0);

    let bind = net::SockaddrIn {
        sin_len: ADDR_LEN as u8,
        sin_family: net::AF_INET as u8,
        sin_port: 0,
        sin_addr: net::InAddr { s_addr: LOOPBACK },
        sin_zero: [0; 8],
    };
    let mut socket_name = |fd| {
        let mut name = net::SockaddrIn::default();
        let mut len = ADDR_LEN;
        // SAFETY: The address and length have writable storage for the call.
        let result =
            unsafe { net::getsockname(fd, (&mut name as *mut net::SockaddrIn).cast(), &mut len) };
        logger.note_i32("UDP getsockname result", result);
        logger.note_u32("UDP getsockname address length", len);
        logger.note_u32("UDP getsockname address family", u32::from(name.sin_family));
        logger.note_hex32("UDP getsockname address", name.sin_addr.s_addr);
        logger.note_u32("UDP getsockname port", u32::from(name.sin_port));
        (result == 0
            // getsockname reports the compact IOS IPv4 address length.
            && len == 8
            && name.sin_family == bind.sin_family
            && name.sin_addr.s_addr == LOOPBACK
            && name.sin_port != 0)
            .then_some(name)
    };
    let bound = sender >= 0
        && receiver >= 0
        && net::bind_addr(sender, &bind) == 0
        && net::bind_addr(receiver, &bind) == 0;
    let names = if bound {
        socket_name(sender).zip(socket_name(receiver))
    } else {
        None
    };
    logger.record("UDP wrapper binds loopback sockets", bound);
    let mut bytes = [0xa5; 16];
    let mut peer = net::SockaddrIn::default();
    let mut peer_len = ADDR_LEN;
    let send = |fd, to: &mut net::SockaddrIn| {
        // SAFETY: The payload and address are readable for the supplied lengths.
        unsafe {
            net::sendto(
                fd,
                PAYLOAD.as_ptr().cast(),
                PAYLOAD.len() as i32,
                0,
                (to as *mut net::SockaddrIn).cast(),
                ADDR_LEN,
            )
        }
    };
    let recv = |fd, bytes: &mut [u8], peer: &mut net::SockaddrIn, len: &mut u32| {
        // SAFETY: The caller supplies writable data and address storage and its length.
        unsafe {
            net::recvfrom(
                fd,
                bytes.as_mut_ptr().cast(),
                bytes.len() as i32,
                0,
                (peer as *mut net::SockaddrIn).cast(),
                len,
            )
        }
    };
    let rejected = recv(-1, &mut bytes, &mut peer, &mut peer_len);
    logger.record(
        "UDP recvfrom rejects an invalid handle and preserves output",
        rejected == net::SOCKET_ERROR
            && bytes == [0xa5; 16]
            && peer == net::SockaddrIn::default()
            && peer_len == ADDR_LEN,
    );

    let distinct_names = names.is_some_and(|(from, to)| from.sin_port != to.sin_port);
    logger.record("UDP wrapper binds distinct loopback ports", distinct_names);
    if let Some((from, mut to)) = names.filter(|_| distinct_names) {
        logger.record(
            "UDP sendto rejects an invalid handle",
            send(-1, &mut to) == net::SOCKET_ERROR,
        );
        let sent = send(sender, &mut to);
        let ready = sent == PAYLOAD.len() as i32 && wrapper_readable(receiver);
        logger.record("UDP sendto reports byte count and queues datagram", ready);
        if ready {
            peer.sin_zero = [0xa5; 8];
            let received = recv(receiver, &mut bytes, &mut peer, &mut peer_len);
            logger.note_i32("UDP wrapper received byte count", received);
            logger.note_u32("UDP wrapper received address length", peer_len);
            logger.note_u32("UDP wrapper expected source port", u32::from(from.sin_port));
            logger.note_u32("UDP wrapper received source port", u32::from(peer.sin_port));
            let exact_datagram = received == PAYLOAD.len() as i32
                && bytes[..PAYLOAD.len()] == *PAYLOAD
                && bytes[PAYLOAD.len()..] == [0xa5; 16 - PAYLOAD.len()]
                && peer.sin_family == bind.sin_family
                && peer.sin_addr.s_addr == LOOPBACK
                && peer.sin_port == from.sin_port;
            logger.note(&alloc::format!(
                "UDP wrapper original datagram length=16 predicate: {}",
                exact_datagram && peer_len == ADDR_LEN
            ));
            logger.record_with_detail(
                "UDP recvfrom returns the payload and source address",
                exact_datagram && peer_len == 8 && peer.sin_len == 8 && peer.sin_zero == [0xa5; 8],
                &alloc::format!(
                    "receive={received} peer_len={peer_len} family={} ip={:08x} port={} bytes={bytes:02x?} padding={:02x?}",
                    peer.sin_family, peer.sin_addr.s_addr, peer.sin_port, peer.sin_zero
                ),
            );
        }
    }
    if sender >= 0 {
        logger.record("UDP wrapper sender closes", net::close(sender) == 0);
    }
    if receiver >= 0 {
        logger.record("UDP wrapper receiver closes", net::close(receiver) == 0);
    }
    logger.record("UDP wrapper deinitializes", net::deinit() == 0);
}

#[cfg(feature = "dolphin-automation")]
fn probe_network_tcp(logger: &mut ProbeLogger) {
    use core::mem::size_of;
    use ogc_network as net;

    logger.report_step("Network TCP wrapper operations");
    let initialized = net::init();
    logger.record("TCP wrapper initializes", initialized >= 0);
    if initialized < 0 {
        return;
    }
    let listener = net::socket(net::PF_INET, net::SOCK_STREAM, 0);
    let client = net::socket(net::PF_INET, net::SOCK_STREAM, 0);
    logger.record("TCP wrapper sockets open", listener >= 0 && client >= 0);
    if listener >= 0 && client >= 0 {
        let raw = net::socket_raw_fd(listener);
        let flags = net::fcntl(listener, raw_network::F_GETFL, 0) == 0
            && net::fcntl(listener, raw_network::F_SETFL, net::O_NONBLOCK) == 0
            && net::fcntl(listener, raw_network::F_GETFL, 0) == net::O_NONBLOCK as i32
            && net::fcntl(listener, raw_network::F_SETFL, 0) == 0;
        logger.record("TCP wrapper changes socket flags", flags);
        let mut address = net::SockaddrIn {
            sin_len: size_of::<net::SockaddrIn>() as u8,
            sin_family: net::AF_INET as u8,
            sin_port: 0,
            sin_addr: net::InAddr {
                s_addr: 0x7f00_0001,
            },
            sin_zero: [0; 8],
        };
        let mut len = size_of::<net::SockaddrIn>() as u32;
        // SAFETY: The address buffers and lengths are valid for these calls.
        let bound = net::bind_addr(listener, &address) == 0
            && unsafe {
                net::getsockname(
                    listener,
                    (&mut address as *mut net::SockaddrIn).cast(),
                    &mut len,
                )
            } == 0;
        let mut raw_address = raw_network::SockaddrIn::default();
        let mut raw_len = size_of::<raw_network::SockaddrIn>() as u32;
        let raw_matches = raw.is_some_and(|fd| {
            // SAFETY: The address and length are writable for this call.
            unsafe {
                raw_network::net_getsockname(
                    fd,
                    (&mut raw_address as *mut raw_network::SockaddrIn).cast(),
                    &mut raw_len,
                ) == 0
            }
        });
        logger.record(
            "TCP wrapper resolves raw socket",
            bound
                && raw_matches
                && net::soc_get_fd(listener) == raw.unwrap_or(-1)
                && raw_address.sin_port == address.sin_port
                && raw_address.sin_addr.s_addr == 0x7f00_0001,
        );
        let listening = bound && address.sin_port != 0 && net::listen(listener, 2) == 0;
        logger.record("TCP wrapper binds and listens", listening);
        if listening {
            let connected = net::connect_addr(client, &address) == 0;
            logger.record("TCP wrapper typed connect", connected);
            if connected && wrapper_readable(listener) {
                let mut peer = net::SockaddrIn::default();
                let accepted = net::accept_addr(listener, &mut peer);
                logger.record(
                    "TCP wrapper typed accept",
                    accepted >= 0 && peer.sin_addr.s_addr == 0x7f00_0001 && peer.sin_port != 0,
                );
                if accepted >= 0 {
                    let a = b"send slice";
                    let sent = net::send_slice(client, a, 0);
                    probe_socket_readiness(logger, accepted);
                    let mut bytes = [0xa5; 32];
                    let got = if sent == a.len() as i32 && wrapper_readable(accepted) {
                        net::recv_slice(accepted, &mut bytes, 0)
                    } else {
                        -1
                    };
                    logger.record(
                        "TCP wrapper slice send and receive",
                        got == a.len() as i32
                            && bytes[..a.len()] == *a
                            && bytes[a.len()..].iter().all(|b| *b == 0xa5),
                    );
                    probe_socket_select_empty(logger, accepted);
                    probe_socket_ioctl(logger, accepted);
                    let b = b"write slice";
                    let sent = net::write_slice(accepted, b);
                    let mut bytes = [0xa5; 32];
                    let got = if sent == b.len() as i32 && wrapper_readable(client) {
                        net::read_slice(client, &mut bytes)
                    } else {
                        -1
                    };
                    logger.record(
                        "TCP wrapper slice write and read",
                        got == b.len() as i32
                            && bytes[..b.len()] == *b
                            && bytes[b.len()..].iter().all(|b| *b == 0xa5),
                    );
                    let c = b"raw send";
                    let sent = unsafe { net::send(client, c.as_ptr().cast(), c.len() as i32, 0) };
                    let mut bytes = [0xa5; 32];
                    let got = if sent == c.len() as i32 && wrapper_readable(accepted) {
                        unsafe {
                            net::recv(accepted, bytes.as_mut_ptr().cast(), bytes.len() as i32, 0)
                        }
                    } else {
                        -1
                    };
                    logger.record(
                        "TCP wrapper raw send and receive",
                        got == c.len() as i32
                            && bytes[..c.len()] == *c
                            && bytes[c.len()..].iter().all(|b| *b == 0xa5),
                    );
                    let d = b"raw write";
                    let sent = unsafe { net::write(accepted, d.as_ptr().cast(), d.len() as i32) };
                    let mut bytes = [0xa5; 32];
                    let got = if sent == d.len() as i32 && wrapper_readable(client) {
                        unsafe { net::read(client, bytes.as_mut_ptr().cast(), bytes.len() as i32) }
                    } else {
                        -1
                    };
                    logger.record(
                        "TCP wrapper raw write and read",
                        got == d.len() as i32
                            && bytes[..d.len()] == *d
                            && bytes[d.len()..].iter().all(|b| *b == 0xa5),
                    );
                    logger.record(
                        "TCP wrapper releases accepted socket",
                        net::socket_release_fd(accepted) == 0
                            && net::socket_raw_fd(accepted).is_none(),
                    );
                }
            } else {
                logger.record("TCP wrapper listener ready", false);
            }
            let client2 = net::socket(net::PF_INET, net::SOCK_STREAM, 0);
            let connected2 = client2 >= 0 && net::connect_addr(client2, &address) == 0;
            let accepted2 = if connected2 && wrapper_readable(listener) {
                net::accept_socket(listener)
            } else {
                -1
            };
            logger.record("TCP wrapper accepts without peer output", accepted2 >= 0);
            if accepted2 >= 0 {
                logger.record(
                    "TCP wrapper second accepted socket closes",
                    net::close(accepted2) == 0,
                );
            }
            if client2 >= 0 {
                logger.record("TCP wrapper second client closes", net::close(client2) == 0);
            }

            let client3 = net::socket(net::PF_INET, net::SOCK_STREAM, 0);
            let mut peer = net::SockaddrIn::default();
            let mut peer_len = size_of::<net::SockaddrIn>() as u32;
            let accepted3 = if client3 >= 0
                && net::connect_addr(client3, &address) == 0
                && wrapper_readable(listener)
            {
                // SAFETY: The peer storage and length are valid writable outputs.
                unsafe {
                    net::accept(
                        listener,
                        (&mut peer as *mut net::SockaddrIn).cast(),
                        &mut peer_len,
                    )
                }
            } else {
                -1
            };
            logger.record(
                "TCP pointer accept returns loopback peer",
                accepted3 >= 0 && peer.sin_addr.s_addr == 0x7f00_0001 && peer.sin_port != 0,
            );
            if accepted3 >= 0 {
                logger.record(
                    "TCP pointer accepted socket closes",
                    net::close(accepted3) == 0,
                );
            }
            if client3 >= 0 {
                logger.record("TCP pointer accept client closes", net::close(client3) == 0);
            }
        }
    }
    if listener >= 0 {
        logger.record("TCP wrapper listener closes", net::close(listener) == 0);
    }
    let client_was_open = client >= 0 && net::socket_raw_fd(client).is_some();
    let exited = net::soc_exit() == 0;
    logger.record(
        "Socket table exit closes a live handle",
        client_was_open && exited && net::socket_raw_fd(client).is_none() && net::close(client) < 0,
    );
    let reinitialized = net::soc_init() == 0;
    let fresh = net::socket(net::PF_INET, net::SOCK_STREAM, 0);
    logger.record(
        "Socket table init permits fresh sockets",
        reinitialized && fresh >= 0,
    );
    if fresh >= 0 {
        logger.record("Fresh socket closes", net::close(fresh) == 0);
    }
    logger.record("TCP wrapper deinitializes", net::deinit() == 0);
}

#[cfg(feature = "dolphin-automation")]
fn probe_socket_readiness(logger: &mut ProbeLogger, fd: i32) {
    use ogc_network as net;

    let Some(raw) = net::socket_raw_fd(fd) else {
        logger.record("Readiness probe maps a live socket", false);
        return;
    };
    let events = net::POLLIN as u32;
    let mut readset = net::FdSet::default();
    net::fd_set(&mut readset, fd as usize);
    let mut timeout = net::Timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    // SAFETY: The descriptor set and timeout are writable for the call.
    let selected = unsafe {
        net::select(
            fd + 1,
            &mut readset,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            &mut timeout,
        )
    };
    logger.record(
        "Select reports queued stream data",
        selected == 1 && net::fd_is_set(&readset, fd as usize),
    );
    let mut descriptor = net::PollSd {
        socket: raw,
        events,
        revents: 0,
    };
    // SAFETY: The single descriptor remains live and writable.
    let count = unsafe { net::poll_raw(&mut descriptor, 1, 3000) };
    logger.record(
        "Pointer poll reports queued stream data",
        count == 1 && descriptor.revents & events != 0,
    );
    descriptor.revents = 0;
    let count = net::poll_raw_slice(core::slice::from_mut(&mut descriptor), 0);
    logger.record(
        "Slice poll reports queued stream data",
        count == 1 && descriptor.revents & events != 0,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_socket_select_empty(logger: &mut ProbeLogger, fd: i32) {
    use ogc_network as net;
    let mut readset = net::FdSet::default();
    net::fd_set(&mut readset, fd as usize);
    let mut timeout = net::Timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    // SAFETY: The descriptor set and timeout are writable for the call.
    let selected = unsafe {
        net::select(
            fd + 1,
            &mut readset,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            &mut timeout,
        )
    };
    logger.record(
        "Select clears an empty stream",
        selected == 0 && !net::fd_is_set(&readset, fd as usize),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_socket_ioctl(logger: &mut ProbeLogger, fd: i32) {
    use ogc_network as net;

    let mut pending = u32::MAX;
    // SAFETY: This ioctl accepts a pointer to one writable u32.
    let rc = unsafe { net::ioctl(fd, net::FIONREAD, (&mut pending as *mut u32).cast()) };
    logger.record(
        "TCP FIONREAD is rejected without writing output",
        rc == -1 && pending == u32::MAX,
    );

    let mut enabled = 1u32;
    // SAFETY: FIONBIO reads a u32 from live storage.
    let rc = unsafe { net::ioctl(fd, net::FIONBIO, (&mut enabled as *mut u32).cast()) };
    logger.record("TCP FIONBIO enables nonblocking mode", rc == 0);
    if rc == 0 {
        let mut byte = [0xa5];
        let empty = net::recv_slice(fd, &mut byte, 0);
        logger.note_i32("TCP empty nonblocking receive result", empty);
        logger.record(
            "TCP nonblocking receive leaves empty buffer unchanged",
            empty < 0 && byte == [0xa5],
        );
        enabled = 0;
        // SAFETY: FIONBIO reads a u32 from live storage.
        let restored = unsafe { net::ioctl(fd, net::FIONBIO, (&mut enabled as *mut u32).cast()) };
        logger.record("TCP FIONBIO restores blocking mode", restored == 0);
    }
}

#[cfg(feature = "dolphin-automation")]
fn wrapper_readable(socket: i32) -> bool {
    use ogc_network as net;
    let mut fd = net::PollFd {
        fd: socket,
        events: net::POLLIN,
        revents: 0,
    };
    // SAFETY: The single descriptor remains writable for the duration of the call.
    (unsafe { net::poll(&mut fd, 1, 3000) == 1 }) && fd.revents & net::POLLIN != 0
}

fn probe_hci_events(logger: &mut ProbeLogger) {
    use ogc_bt_sync as bt;
    let complete = [0x0e, 6, 1, 3, 0x0c, 0, 0x12, 0x34, 0xee];
    let status = [0x0f, 4, 0x0c, 1, 3, 0x0c];
    let command_ok = matches!(bt::parse_event(&complete), Ok(bt::HciEvent::CommandComplete {
        opcode, status: 0, params: [0x12, 0x34] }) if opcode.raw() == 0x0c03)
        && matches!(bt::parse_event(&status), Ok(bt::HciEvent::CommandStatus {
            opcode, status: 0x0c }) if opcode.raw() == 0x0c03);
    let short_complete =
        (2..8).all(|n| bt::parse_event(&complete[..n]) == Err(bt::Error::MalformedEvent));
    let short_status =
        (2..6).all(|n| bt::parse_event(&status[..n]) == Err(bt::Error::MalformedEvent));
    logger.record(
        "HCI command events and truncated packets",
        command_ok && short_complete && short_status,
    );

    let connection = [3, 11, 0, 0x34, 0x02, 1, 2, 3, 4, 5, 6, 1, 0];
    let request = [4, 10, 1, 2, 3, 4, 5, 6, 0x11, 0x22, 0x33, 1];
    let disconnect = [5, 4, 0, 0x34, 0x02, 0x13];
    let connection_ok = matches!(bt::parse_event(&connection), Ok(bt::HciEvent::ConnectionComplete {
        status: 0, address, handle: 0x234, link_type: 1, encryption: 0 })
        if address.bytes == [1, 2, 3, 4, 5, 6]);
    let request_ok = matches!(bt::parse_event(&request), Ok(bt::HciEvent::ConnectionRequest {
        address, class_of_device: [0x11, 0x22, 0x33], link_type: 1 })
        if address.bytes == [1, 2, 3, 4, 5, 6]);
    let disconnect_ok = matches!(
        bt::parse_event(&disconnect),
        Ok(bt::HciEvent::DisconnectionComplete {
            status: 0,
            handle: 0x234,
            reason: 0x13
        })
    );
    logger.record(
        "HCI connection and disconnection events",
        connection_ok && request_ok && disconnect_ok,
    );

    let unknown = [0xfe, 2, 0xaa, 0xbb, 0xcc];
    let malformed = [3, 1, 0];
    logger.record(
        "HCI unknown and malformed events",
        matches!(
            bt::parse_event(&unknown),
            Ok(bt::HciEvent::Unknown {
                event_code: 0xfe,
                payload: [0xaa, 0xbb]
            })
        ) && bt::parse_event(&[]) == Err(bt::Error::EventBufferTooSmall)
            && bt::parse_event(&[3]) == Err(bt::Error::EventBufferTooSmall)
            && bt::parse_event(&malformed) == Err(bt::Error::MalformedEvent),
    );
}

fn probe_l2cap_parsers(logger: &mut ProbeLogger) {
    use ogc_bt_sync as bt;

    // These bytes are fixed independently of the packet builders.
    let acl = [
        0x23, 0xa1, 12, 0, 8, 0, 1, 0, 2, 7, 4, 0, 0x11, 0, 0x40, 0, 0xee,
    ];
    let parsed_acl = bt::parse_acl_packet(&acl);
    let acl_ok = matches!(parsed_acl, Ok(p) if p.handle == 0x123
        && p.packet_boundary == 2 && p.broadcast == 2 && p.payload == &acl[4..16]);
    let acl_truncated =
        (0..16).all(|n| bt::parse_acl_packet(&acl[..n]) == Err(bt::Error::MalformedAcl));
    logger.record("ACL parsing fields and truncation", acl_ok && acl_truncated);

    let l2cap = &acl[4..16];
    let l2cap_ok = matches!(bt::parse_l2cap_packet(l2cap), Ok(p)
        if p.length == 8 && p.channel_id == 1 && p.payload == &acl[8..16]);
    let l2cap_truncated =
        (0..12).all(|n| bt::parse_l2cap_packet(&l2cap[..n]) == Err(bt::Error::MalformedL2cap));
    logger.record(
        "L2CAP parsing fields and truncation",
        l2cap_ok && l2cap_truncated,
    );

    let signal_bytes = &acl[8..16];
    let signal_ok = matches!(bt::parse_l2cap_signal(signal_bytes), Ok(s)
        if s.code == 2 && s.identifier == 7 && s.payload == [0x11, 0, 0x40, 0]);
    let signal_truncated = (0..8)
        .all(|n| bt::parse_l2cap_signal(&signal_bytes[..n]) == Err(bt::Error::MalformedL2cap));
    let request = bt::L2capSignal {
        code: 2,
        identifier: 7,
        payload: &[0x11, 0, 0x40, 0],
    };
    let request_ok = bt::parse_l2cap_signal_payload(request)
        == Ok(bt::L2capSignalPayload::ConnectionRequest {
            psm: 0x11,
            source_cid: 0x40,
        });
    let short = bt::L2capSignal {
        payload: &[0x11, 0, 0x40],
        ..request
    };
    let short_rejected = bt::parse_l2cap_signal_payload(short) == Err(bt::Error::MalformedL2cap);
    logger.record(
        "L2CAP signal parsing and payload",
        signal_ok && signal_truncated && request_ok && short_rejected,
    );

    let commands = [2, 7, 4, 0, 0x11, 0, 0x40, 0, 6, 9, 0, 0];
    let mut remaining = &commands[..];
    let first = bt::parse_next_l2cap_signal(&mut remaining);
    let second = bt::parse_next_l2cap_signal(&mut remaining);
    let end = bt::parse_next_l2cap_signal(&mut remaining);
    let mut incomplete = &commands[..7];
    let rejected = bt::parse_next_l2cap_signal(&mut incomplete);
    logger.record("L2CAP signal iteration and error cursor",
        matches!(first, Ok(Some(s)) if s == request)
        && matches!(second, Ok(Some(s)) if s.code == 6 && s.identifier == 9 && s.payload.is_empty())
        && end == Ok(None) && rejected == Err(bt::Error::MalformedL2cap)
        && incomplete == &commands[..7]);

    let hidp = [0xa1, 0x12, 0x34];
    logger.record(
        "HIDP parsing fields and empty input",
        matches!(bt::parse_hidp_packet(&hidp), Ok(p)
            if p.transaction == 0xa0 && p.parameter == 1 && p.payload == [0x12, 0x34])
            && bt::parse_hidp_packet(&[]) == Err(bt::Error::MalformedL2cap),
    );
}

fn probe_owned_audio_buffer(logger: &mut ProbeLogger) {
    logger.section("OWNED AUDIO BUFFER");
    let mut source = [0u8; 65];
    for (index, byte) in source.iter_mut().enumerate() {
        *byte = index as u8 ^ 0x5a;
    }
    let mut valid = true;
    for len in [0, 1, 31, 32, 33, 64, 65] {
        let expected = source;
        let buffer = match aesnd::OwnedAudioBuffer::copy_from_slice(&source[..len]) {
            Ok(buffer) => buffer,
            Err(_) => {
                valid = false;
                continue;
            }
        };
        source.fill(0);
        valid &= buffer.len() == len as u32
            && buffer.is_empty() == (len == 0)
            && buffer.as_bytes() == &expected[..len]
            && (buffer.as_bytes().as_ptr() as usize & 31) == 0;
        source = expected;
    }
    logger.record("owned audio buffers preserve aligned copied bytes", valid);
    let handle = aesnd::VoiceHandle::default();
    let null = handle.is_null() && handle.as_ptr().is_null() && handle.into_raw().is_null();
    logger.record("default audio voice handle is null", null);
}

fn probe_l2cap_packets(logger: &mut ProbeLogger) {
    use ogc_bt_sync as bt;
    let mut bytes = [0xa5; 32];
    let n = bt::build_l2cap_connection_request(&mut bytes, 0x123, 7, 0x11, 0x40);
    logger.record(
        "L2CAP connection request bytes",
        n == Ok(16)
            && bytes[..16] == [0x23, 0x21, 12, 0, 8, 0, 1, 0, 2, 7, 4, 0, 0x11, 0, 0x40, 0]
            && bytes[16] == 0xa5,
    );
    bytes.fill(0xa5);
    let n = bt::build_l2cap_configuration_request(&mut bytes, 0x123, 8, 0x41);
    logger.record(
        "L2CAP configuration request bytes",
        n == Ok(16)
            && bytes[..16] == [0x23, 0x21, 12, 0, 8, 0, 1, 0, 4, 8, 4, 0, 0x41, 0, 0, 0]
            && bytes[16] == 0xa5,
    );
    bytes.fill(0xa5);
    let n = bt::build_l2cap_configuration_request_with_mtu(&mut bytes, 0x123, 9, 0x41, 0x2a0);
    logger.record(
        "L2CAP configuration MTU bytes",
        n == Ok(20)
            && bytes[..20]
                == [
                    0x23, 0x21, 16, 0, 12, 0, 1, 0, 4, 9, 8, 0, 0x41, 0, 0, 0, 1, 2, 0xa0, 2,
                ]
            && bytes[20] == 0xa5,
    );
    bytes.fill(0xa5);
    let n = bt::build_l2cap_connection_response(&mut bytes, 0x123, 10, 0x40, 0x50, 0);
    logger.record(
        "L2CAP connection response bytes and errors",
        n == Ok(20)
            && bytes[..20]
                == [
                    0x23, 0x21, 16, 0, 12, 0, 1, 0, 3, 10, 8, 0, 0x40, 0, 0x50, 0, 0, 0, 0, 0,
                ]
            && bytes[20] == 0xa5
            && bt::build_l2cap_connection_response(&mut bytes[..19], 0x123, 10, 0x40, 0x50, 0)
                == Err(bt::Error::BufferTooSmall)
            && bt::build_l2cap_connection_response(&mut bytes, 0x1000, 10, 0x40, 0x50, 0)
                == Err(bt::Error::MalformedAcl),
    );
    bytes.fill(0xa5);
    let n = bt::build_l2cap_configuration_response(&mut bytes, 0x123, 11, 0x40, 0);
    logger.record(
        "L2CAP configuration response bytes and errors",
        n == Ok(18)
            && bytes[..18]
                == [
                    0x23, 0x21, 14, 0, 10, 0, 1, 0, 5, 11, 6, 0, 0x40, 0, 0, 0, 0, 0,
                ]
            && bytes[18] == 0xa5
            && bt::build_l2cap_configuration_response(&mut bytes[..17], 0x123, 11, 0x40, 0)
                == Err(bt::Error::BufferTooSmall)
            && bt::build_l2cap_configuration_response(&mut bytes, 0x1000, 11, 0x40, 0)
                == Err(bt::Error::MalformedAcl),
    );
    bytes.fill(0xa5);
    let n = bt::build_l2cap_disconnection_response(&mut bytes, 0x123, 12, 0x40, 0x50);
    logger.record(
        "L2CAP disconnection response bytes and errors",
        n == Ok(16)
            && bytes[..16] == [0x23, 0x21, 12, 0, 8, 0, 1, 0, 7, 12, 4, 0, 0x40, 0, 0x50, 0]
            && bytes[16] == 0xa5
            && bt::build_l2cap_disconnection_response(&mut bytes[..15], 0x123, 12, 0x40, 0x50)
                == Err(bt::Error::BufferTooSmall)
            && bt::build_l2cap_disconnection_response(&mut bytes, 0x1000, 12, 0x40, 0x50)
                == Err(bt::Error::MalformedAcl),
    );
    bytes.fill(0xa5);
    let n = bt::build_l2cap_command_reject(&mut bytes, 0x123, 13, 2);
    logger.record(
        "L2CAP command reject bytes and errors",
        n == Ok(14)
            && bytes[..14] == [0x23, 0x21, 10, 0, 6, 0, 1, 0, 1, 13, 2, 0, 2, 0]
            && bytes[14] == 0xa5
            && bt::build_l2cap_command_reject(&mut bytes[..13], 0x123, 13, 2)
                == Err(bt::Error::BufferTooSmall)
            && bt::build_l2cap_command_reject(&mut bytes, 0x1000, 13, 2)
                == Err(bt::Error::MalformedAcl),
    );
    bytes.fill(0xa5);
    let n = bt::build_l2cap_invalid_cid_reject(&mut bytes, 0x123, 14, 0x40);
    logger.record(
        "L2CAP invalid CID reject bytes and errors",
        n == Ok(18)
            && bytes[..18]
                == [
                    0x23, 0x21, 14, 0, 10, 0, 1, 0, 1, 14, 6, 0, 2, 0, 0x40, 0, 0, 0,
                ]
            && bytes[18] == 0xa5
            && bt::build_l2cap_invalid_cid_reject(&mut bytes[..17], 0x123, 14, 0x40)
                == Err(bt::Error::BufferTooSmall)
            && bt::build_l2cap_invalid_cid_reject(&mut bytes, 0x1000, 14, 0x40)
                == Err(bt::Error::MalformedAcl),
    );
    bytes.fill(0xa5);
    let n = bt::build_l2cap_data(&mut bytes, 0x123, 0x42, &[0xaa, 0xbb]);
    logger.record(
        "L2CAP data bytes and errors",
        n == Ok(10)
            && bytes[..10] == [0x23, 0x21, 6, 0, 2, 0, 0x42, 0, 0xaa, 0xbb]
            && bytes[10] == 0xa5
            && bt::build_l2cap_data(&mut bytes[..9], 0x123, 0x42, &[0xaa, 0xbb])
                == Err(bt::Error::BufferTooSmall)
            && bt::build_l2cap_data(&mut bytes, 0x1000, 0x42, &[]) == Err(bt::Error::MalformedAcl),
    );
}

fn probe_ui_adapters(logger: &mut ProbeLogger) {
    use ogc_ui::{Direction, PadInputAdapter, UiInput, WpadInputAdapter};
    logger.section("UI INPUT ADAPTERS");
    let mut adapter = PadInputAdapter::default();
    let mut pad = ogc_input::PadStatus {
        button: ogc_input::PAD_BUTTON_A | ogc_input::PAD_BUTTON_UP,
        ..Default::default()
    };
    let first = adapter.update(&pad);
    let held = adapter.update(&pad);
    adapter.reset();
    let reset = adapter.update(&pad);
    pad.err = -1;
    let disconnected = adapter.update(&pad);
    pad.err = ogc_input::PAD_ERR_NONE as i8;
    let reconnected = adapter.update(&pad);
    logger.record(
        "UI PAD edges reset and reconnect",
        first.activate
            && first.direction == Some(Direction::Up)
            && held == UiInput::default()
            && reset == first
            && disconnected == UiInput::default()
            && reconnected == first,
    );

    let invalid = WpadInputAdapter::new(0, 480).is_err() && WpadInputAdapter::new(640, 0).is_err();
    let adapter = WpadInputAdapter::new(640, 480).expect("valid UI viewport");
    let mut sample = wpad_sys::WpadData {
        btns_d: wpad_sys::WPAD_BUTTON_A | wpad_sys::WPAD_BUTTON_LEFT,
        data_present: wpad_sys::WPAD_DATA_IR,
        ..Default::default()
    };
    sample.ir.valid = 1;
    sample.ir.x = 320.0;
    sample.ir.y = 240.0;
    sample.ir.vres = [640, 480];
    let mapped = adapter.update(&sample);
    sample.err = -1;
    let disconnected = adapter.update(&sample);
    logger.record(
        "UI WPAD edges pointer and errors",
        invalid
            && mapped.activate
            && mapped.direction == Some(Direction::Left)
            && mapped.pointer == Some((320, 240))
            && mapped.pointer_activate
            && disconnected == UiInput::default(),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_sram_getters(logger: &mut ProbeLogger) {
    logger.report_step("System SRAM getter values");
    // SAFETY: The probe holds the SRAM lock while copying and changing the
    // shared buffer. Unlock without writeback before calling the getters.
    let sram = unsafe { system::lock_sram() };
    if sram.is_null() {
        logger.record("System SRAM lock acquired", false);
        return;
    }
    let original = unsafe { *sram };
    unsafe {
        (*sram).counter_bias = 0x1234_5678;
        (*sram).display_offset_h = -7;
        (*sram).ntd = 0x40;
        (*sram).lang = 4;
        (*sram).flags = 0x86;
        system::unlock_sram(false);
    }
    let fixture = system::SysSram {
        counter_bias: 0x89ab_cdef,
        display_offset_h: -120,
        lang: 0xfe,
        ..system::SysSram::default()
    };
    let other = system::SysSram {
        counter_bias: 0x1020_3040,
        display_offset_h: 75,
        lang: 3,
        ..system::SysSram::default()
    };
    logger.record(
        "SRAM field getters read supplied signed and unsigned values",
        system::sram_counter_bias(&fixture) == 0x89ab_cdef
            && system::sram_display_offset_h(&fixture) == -120
            && system::sram_language(&fixture) == 0xfe
            && system::sram_counter_bias(&other) == 0x1020_3040
            && system::sram_display_offset_h(&other) == 75
            && system::sram_language(&other) == 3,
    );
    logger.record(
        "System counter bias reads SRAM",
        system::get_counter_bias() == 0x1234_5678,
    );
    logger.record(
        "System display offset reads signed SRAM",
        system::get_display_offset_h() == -7,
    );
    logger.record("System RGB60 reads SRAM bit", system::get_eu_rgb60() == 1);
    logger.record("System language reads SRAM", system::get_language() == 4);
    logger.record(
        "System progressive scan reads SRAM bit",
        system::get_progressive_scan() == 1,
    );
    logger.record(
        "System sound mode reads SRAM bit",
        system::get_sound_mode() == 1,
    );
    logger.record(
        "System video mode reads SRAM bits",
        system::get_video_mode() == 2,
    );
    logger.record(
        "System SRAM getter snapshots record calls",
        raw_system::snapshot_counter_bias_probe().get_called
            && raw_system::snapshot_display_offset_probe().get_called
            && raw_system::snapshot_eu_rgb60_probe().get_called
            && raw_system::snapshot_language_probe().get_called
            && raw_system::snapshot_progressive_scan_probe().get_called,
    );
    logger.record(
        "System SRAM checksum wraps both sums",
        raw_system::sram_checksum_words([0xffff, 2, 0x1234, 0xedcc]) == (1, 0xfffb)
            && raw_system::sram_checksum_words([0; 4]) == (0, 0xfffc),
    );
    let config = system::snapshot_config();
    logger.record(
        "System configuration snapshot reflects SRAM fixture",
        config.counter_bias == 0x1234_5678
            && config.display_offset_h == -7
            && config.eu_rgb60 == 1
            && config.language == 4
            && config.progressive_scan == 1
            && config.sound_mode == 1
            && config.video_mode == 2
            && config.counter_bias_get_called
            && config.display_offset_get_called
            && config.eu_rgb60_get_called
            && config.language_get_called
            && config.progressive_scan_get_called,
    );

    // SAFETY: Reacquire before restoring all original fields. No writeback is
    // requested; a failed lock is recorded and prevents dereferencing null.
    let sram = unsafe { system::lock_sram() };
    let restored = if sram.is_null() {
        false
    } else {
        unsafe {
            *sram = original;
            system::unlock_sram(false);
        }
        let check = unsafe { system::lock_sram() };
        if check.is_null() {
            false
        } else {
            let matches = unsafe { *check == original };
            unsafe {
                system::unlock_sram(false);
            }
            matches
        }
    };
    logger.record("System SRAM buffer is restored", restored);
}

fn probe_ipv4_values(logger: &mut ProbeLogger) {
    use ogc_network as net;

    logger.report_step("Raw IPv4 address and type-of-service values");
    for (bytes, word) in [
        ([1, 2, 3, 4], 0x0102_0304),
        ([255, 0, 128, 254], 0xff00_80fe),
        ([0, 0, 0, 0], 0),
    ] {
        logger.record(
            "IPv4 wrapper packs and reads fixed network-order values",
            net::ip4_addr(bytes[0], bytes[1], bytes[2], bytes[3]) == word
                && net::ip4_addr1(word) == u32::from(bytes[0])
                && net::ip4_addr2(word) == u32::from(bytes[1])
                && net::ip4_addr3(word) == u32::from(bytes[2])
                && net::ip4_addr4(word) == u32::from(bytes[3]),
        );
        let packed = raw_network::ip4_addr(bytes[0], bytes[1], bytes[2], bytes[3]);
        logger.record(
            "Raw IPv4 packing matches fixed network-order word",
            packed == word,
        );
        logger.record(
            "Raw IPv4 octet getters match fixed bytes",
            raw_network::ip4_addr1(word) == u32::from(bytes[0])
                && raw_network::ip4_addr2(word) == u32::from(bytes[1])
                && raw_network::ip4_addr3(word) == u32::from(bytes[2])
                && raw_network::ip4_addr4(word) == u32::from(bytes[3]),
        );
    }
    for (input, tos, precedence) in [(0xff, 0x1e, 0xe0), (0x95, 0x14, 0x80), (0, 0, 0)] {
        logger.record(
            "IPv4 wrapper masks type of service and precedence",
            net::iptost(input) == tos && net::iptos_prec(input) == precedence,
        );
        logger.record(
            "Raw IPv4 TOS and precedence masks",
            raw_network::iptost(input) == tos && raw_network::iptos_prec(input) == precedence,
        );
    }
    // SAFETY: Each byte string has a terminating NUL and remains live.
    let parsed = unsafe {
        raw_network::inet_addr(c"192.0.2.1".as_ptr()) == 0xc000_0201
            && raw_network::inet_addr(c"127.0.0.1".as_ptr()) == 0x7f00_0001
            && raw_network::inet_addr(c"256.0.0.1".as_ptr()) == u32::MAX
            && raw_network::inet_addr(core::ptr::null()) == u32::MAX
    };
    logger.record(
        "Raw IPv4 parser accepts valid and rejects invalid input",
        parsed,
    );
    // SAFETY: These C strings remain live and are NUL-terminated.
    let parsed = unsafe {
        net::inet_addr(c"192.0.2.1".as_ptr()) == 0xc000_0201
            && net::inet_addr(c"127.0.0.1".as_ptr()) == 0x7f00_0001
            && net::inet_addr(c"256.0.0.1".as_ptr()) == u32::MAX
    };
    logger.record("IPv4 wrapper parses valid and invalid input", parsed);

    logger.record(
        "Network resolver error text matches known and unknown codes",
        [
            (-3, c"temporary failure in name resolution"),
            (42, c"unknown error"),
        ]
        .into_iter()
        .all(|(code, expected)| {
            let text = net::gai_strerror(code);
            // SAFETY: This API returns a pointer to a static NUL-terminated string.
            !text.is_null() && unsafe { core::ffi::CStr::from_ptr(text) } == expected
        }),
    );

    let mut set = net::FdSet { fd_bits: [0xff; 2] };
    net::fd_zero(&mut set);
    logger.record("Descriptor set clears both bytes", set.fd_bits == [0, 0]);
    for fd in [0, 7, 8, 15] {
        net::fd_set(&mut set, fd);
    }
    logger.record(
        "Descriptor set preserves bits across byte boundaries",
        set.fd_bits == [0x81, 0x81]
            && (0..16).all(|fd| net::fd_is_set(&set, fd) == [0, 7, 8, 15].contains(&fd)),
    );
    net::fd_clear(&mut set, 7);
    net::fd_clear(&mut set, 8);
    logger.record(
        "Descriptor clear leaves neighboring bits unchanged",
        set.fd_bits == [1, 0x80]
            && (0..16).all(|fd| net::fd_is_set(&set, fd) == [0, 15].contains(&fd)),
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_alarms(logger: &mut ProbeLogger) {
    logger.report_step("System alarm callbacks and cancellation");
    ALARM_COUNT.store(0, Ordering::Relaxed);
    let mut alarm = 0;
    let created = system::create_alarm(&mut alarm) == 0 && alarm != 0;
    logger.record("System alarm creation returns a handle", created);
    if !created {
        return;
    }
    let delay = system::TimeSpec {
        tv_sec: 0,
        tv_nsec: 30_000_000,
    };
    let arg = core::ptr::without_provenance_mut::<core::ffi::c_void>(0x1234);
    // SAFETY: The callback treats its argument only as an opaque token.
    let scheduled =
        unsafe { system::set_alarm(alarm, &delay, Some(probe_alarm_callback), arg) } == 0;
    for _ in 0..30 {
        if ALARM_COUNT.load(Ordering::Acquire) >= 1 {
            break;
        }
        if !ogc_video::wait_vsync_timeout_us(100_000) {
            break;
        }
    }
    let fired = scheduled
        && ALARM_COUNT.load(Ordering::Acquire) == 1
        && ALARM_ID.load(Ordering::Relaxed) == alarm
        && ALARM_ARG.load(Ordering::Relaxed) == 0x1234;
    logger.record("System one-shot alarm delivers handle and argument", fired);
    let periodic = unsafe {
        system::set_periodic_alarm(alarm, &delay, &delay, Some(probe_alarm_callback), arg)
    } == 0;
    let alarm_snapshot = system::snapshot_alarms();
    logger.record(
        "System alarm snapshot records handle and callbacks",
        scheduled
            && periodic
            && alarm_snapshot.alarm == alarm as usize
            && alarm_snapshot.callback == probe_alarm_callback as *const () as usize
            && alarm_snapshot.periodic_callback == probe_alarm_callback as *const () as usize,
    );
    for _ in 0..30 {
        if ALARM_COUNT.load(Ordering::Acquire) >= 4 {
            break;
        }
        if !ogc_video::wait_vsync_timeout_us(100_000) {
            break;
        }
    }
    let repeated = periodic && ALARM_COUNT.load(Ordering::Acquire) >= 4;
    logger.record(
        "System periodic alarm delivers repeated callbacks",
        repeated,
    );
    let canceled = system::cancel_alarm(alarm) == 0;
    let after_cancel = ALARM_COUNT.load(Ordering::Acquire);
    let mut waited = true;
    for _ in 0..8 {
        waited &= ogc_video::wait_vsync_timeout_us(100_000);
    }
    logger.record(
        "System alarm cancellation stops callbacks",
        canceled && waited && ALARM_COUNT.load(Ordering::Acquire) == after_cancel,
    );
    logger.record(
        "System alarm removal succeeds",
        system::remove_alarm(alarm) == 0,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_alarm_workspace_pressure(logger: &mut ProbeLogger) {
    use ogc_lwp_driver as driver;

    logger.report_step("Raw system alarms under workspace allocation pressure");
    let irq = ogc_irq::irq_disable();
    // SAFETY: No other thread or callback can run while the hooks are swapped.
    let (alloc, free) = unsafe { driver::swap_workspace_allocator_for_probe(None, None) };
    unsafe { driver::swap_workspace_allocator_for_probe(alloc, free) };
    let mut alarms = [0; 8];
    let mut created = alloc.is_some() && free.is_some();
    if created {
        for alarm in &mut alarms {
            // SAFETY: Each output points at writable and aligned local storage.
            created &= unsafe { raw_system::sys_create_alarm(alarm) } == 0 && *alarm != 0;
        }
    }
    let delay = raw_system::TimeSpec {
        tv_sec: 20,
        tv_nsec: 0,
    };
    let arg = core::ptr::null_mut();
    // Disable allocation only; removal below can still free an already-live alarm.
    unsafe { driver::swap_workspace_allocator_for_probe(None, free) };
    let mut arm_without_alloc = created;
    let mut cancel_rearm_without_alloc = created;
    for alarm in alarms.into_iter().filter(|alarm| *alarm != 0) {
        // SAFETY: This alarm is live, the timespec remains valid, and the callback
        // treats arg as opaque. IRQ lock prevents execution during the test.
        let armed =
            unsafe { raw_system::sys_set_alarm(alarm, &delay, Some(probe_alarm_callback), arg) };
        arm_without_alloc &= armed == 0;
    }
    for alarm in alarms.into_iter().filter(|alarm| *alarm != 0) {
        // SAFETY: Each live alarm is cancelled, rearmed, cancelled, and removed once.
        let cancelled = unsafe { raw_system::sys_cancel_alarm(alarm) };
        let inactive_cancel = unsafe { raw_system::sys_cancel_alarm(alarm) };
        let rearmed = unsafe {
            raw_system::sys_set_periodic_alarm(
                alarm,
                &delay,
                &delay,
                Some(probe_alarm_callback),
                arg,
            )
        };
        let removed = unsafe { raw_system::sys_remove_alarm(alarm) };
        cancel_rearm_without_alloc &=
            cancelled == 0 && inactive_cancel == 0 && rearmed == 0 && removed == 0;
    }
    unsafe { driver::swap_workspace_allocator_for_probe(alloc, free) };
    ogc_irq::irq_restore(irq);
    logger.record(
        "Raw system alarms reserve storage before first arm",
        arm_without_alloc,
    );
    logger.record(
        "Raw system alarms cancel and rearm without allocating",
        cancel_rearm_without_alloc,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_raw_system_alarms(logger: &mut ProbeLogger) {
    logger.report_step("Raw system alarm callbacks and state");
    ALARM_COUNT.store(0, Ordering::Relaxed);
    let mut alarm = 0;
    // SAFETY: The output pointer is valid and the callback uses its argument
    // only as an opaque token. A created alarm is cancelled and removed below.
    let created = unsafe { raw_system::sys_create_alarm(&mut alarm) } == 0 && alarm != 0;
    logger.record("Raw system alarm creation returns a handle", created);
    if !created {
        return;
    }
    let delay = raw_system::TimeSpec {
        tv_sec: 0,
        tv_nsec: 30_000_000,
    };
    let arg = core::ptr::without_provenance_mut::<core::ffi::c_void>(0x5678);
    let invalid = unsafe {
        raw_system::sys_create_alarm(core::ptr::null_mut()) == -1
            && raw_system::sys_set_alarm(alarm, core::ptr::null(), Some(probe_alarm_callback), arg)
                == -1
            && raw_system::sys_set_periodic_alarm(
                alarm,
                &delay,
                core::ptr::null(),
                Some(probe_alarm_callback),
                arg,
            ) == -1
    };
    logger.record("Raw system alarms reject invalid inputs", invalid);
    let scheduled =
        unsafe { raw_system::sys_set_alarm(alarm, &delay, Some(probe_alarm_callback), arg) } == 0;
    for _ in 0..30 {
        if ALARM_COUNT.load(Ordering::Acquire) >= 1 {
            break;
        }
        if !ogc_video::wait_vsync_timeout_us(100_000) {
            break;
        }
    }
    let once = scheduled
        && ALARM_COUNT.load(Ordering::Acquire) == 1
        && ALARM_ID.load(Ordering::Relaxed) == alarm
        && ALARM_ARG.load(Ordering::Relaxed) == 0x5678;
    logger.record(
        "Raw system one-shot alarm delivers handle and argument",
        once,
    );
    let periodic = unsafe {
        raw_system::sys_set_periodic_alarm(alarm, &delay, &delay, Some(probe_alarm_callback), arg)
    } == 0;
    for _ in 0..30 {
        if ALARM_COUNT.load(Ordering::Acquire) >= 4 {
            break;
        }
        if !ogc_video::wait_vsync_timeout_us(100_000) {
            break;
        }
    }
    logger.record(
        "Raw system periodic alarm repeats",
        periodic && ALARM_COUNT.load(Ordering::Acquire) >= 4,
    );
    let canceled = unsafe { raw_system::sys_cancel_alarm(alarm) } == 0;
    let after_cancel = ALARM_COUNT.load(Ordering::Acquire);
    let mut waited = true;
    for _ in 0..8 {
        waited &= ogc_video::wait_vsync_timeout_us(100_000);
    }
    logger.record(
        "Raw system alarm cancellation stops callbacks",
        canceled && waited && ALARM_COUNT.load(Ordering::Acquire) == after_cancel,
    );
    let removed = unsafe { raw_system::sys_remove_alarm(alarm) } == 0;
    let state = raw_system::snapshot_alarms();
    logger.record(
        "Raw system alarm removal and state snapshot",
        removed
            && state.created
            && state.cancelled
            && state.removed
            && state.alarm == alarm
            && state.callback == probe_alarm_callback as *const () as usize
            && state.periodic_callback == probe_alarm_callback as *const () as usize,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_system_sram_locks(logger: &mut ProbeLogger) {
    logger.report_step("System SRAM lock exclusivity");
    // SAFETY: The successful lock is paired with one unlock. Competing lock
    // attempts return null and are not unlocked. No writeback is requested.
    let first = unsafe { system::lock_sram() };
    if first.is_null() {
        logger.record("System standard SRAM lock acquired", false);
        return;
    }
    let standard_busy =
        unsafe { system::lock_sram().is_null() && system::lock_sram_ex().is_null() };
    let expected_standard = unsafe { *first };
    let snapshots_busy = system::snapshot_sram().is_none() && system::snapshot_sram_ex().is_none();
    let standard_release = unsafe { system::unlock_sram(false) };
    logger.record(
        "System standard SRAM lock excludes both lock types",
        standard_busy,
    );
    logger.record("System standard SRAM unlock completes", standard_release);
    logger.record("SRAM snapshots reject a held lock", snapshots_busy);
    let standard_snapshot = system::snapshot_sram();
    let standard_unlock = system::snapshot_sram_unlock().standard;
    logger.record(
        "Standard SRAM snapshot matches locked data",
        standard_snapshot == Some(expected_standard) && standard_unlock,
    );

    let extended = unsafe { system::lock_sram_ex() };
    if extended.is_null() {
        logger.record("System extended SRAM lock acquired after release", false);
        return;
    }
    let extended_busy =
        unsafe { system::lock_sram().is_null() && system::lock_sram_ex().is_null() };
    let expected_extended = unsafe { *extended };
    let extended_release = unsafe { system::unlock_sram_ex(false) };
    logger.record(
        "System extended SRAM lock excludes both lock types",
        extended_busy,
    );
    logger.record("System extended SRAM unlock completes", extended_release);
    let extended_snapshot = system::snapshot_sram_ex();
    let extended_unlock = system::snapshot_sram_unlock().extended;
    logger.record(
        "Extended SRAM snapshot matches locked data",
        extended_snapshot == Some(expected_extended) && extended_unlock,
    );
    let sync_result = system::sync_sram();
    let sync_snapshot = system::snapshot_sram_sync();
    logger.record(
        "SRAM sync snapshot reports the actual result",
        sync_snapshot.called && sync_snapshot.last_result == sync_result,
    );
    let reacquired = unsafe { system::lock_sram() };
    let released = if reacquired.is_null() {
        false
    } else {
        unsafe { system::unlock_sram(false) }
    };
    logger.record(
        "System SRAM lock can be reacquired after release",
        !reacquired.is_null() && released,
    );
}

fn probe_system(logger: &mut ProbeLogger) {
    #[cfg(feature = "dolphin-automation")]
    {
        let arenas = system::snapshot_arenas();
        // SAFETY: These calls read the runtime arena bounds.
        let raw = unsafe {
            (
                raw_system::sys_get_arena1_lo(),
                raw_system::sys_get_arena1_hi(),
                raw_system::sys_get_arena2_lo(),
                raw_system::sys_get_arena2_hi(),
            )
        };
        logger.record(
            "System arena snapshot matches runtime bounds",
            arenas.arena1_lo == raw.0
                && arenas.arena1_hi == raw.1
                && arenas.arena2_lo == raw.2
                && arenas.arena2_hi == raw.3
                && (raw.0 as usize) < raw.1 as usize
                && (raw.2 as usize) < raw.3 as usize,
        );
    }
    // The runtime has already initialized IOS. Repeating pre_main closes
    // live descriptors and invalidates the services this probe must test.
    logger.note_hex32("hollywood revision", system::get_hollywood_revision());
    let revision = ogc_core::powerpc::hollywood_revision();
    logger.record(
        "core hollywood revision matches system",
        revision == system::get_hollywood_revision(),
    );
    #[cfg(feature = "dolphin-automation")]
    {
        let proof = system::hardware_proof();
        let snapshot = system::snapshot_hardware();
        logger.record(
            "System hardware getters match Dolphin default values",
            system::get_font_encoding() == 0
                && system::reset_button_down() == 0
                && system::get_hollywood_revision() == 0x11
                && system::get_hollywood_revision() == revision,
        );
        let hardware = raw_system::snapshot_hardware_probe();
        logger.record(
            "Raw system hardware snapshot records getter calls",
            hardware.reset_button_called && hardware.hollywood_revision_called,
        );
        // SAFETY: The time query reads the monotonic system clock.
        let before = unsafe { raw_system::sys_time() };
        let after = unsafe { raw_system::sys_time() };
        logger.record(
            "Raw system clock advances monotonically",
            before > 0 && after >= before && raw_system::snapshot_time_probe().called,
        );
        logger.note_u32("Proof font encoding", proof.font_encoding);
        logger.note_u32("Proof reset button", proof.reset_button_down);
        logger.note_hex32("Proof Hollywood revision", proof.hollywood_revision);
        logger.note_u32(
            "Snapshot font queried",
            u32::from(snapshot.font_encoding_read_called),
        );
        logger.note_u32(
            "Snapshot reset queried",
            u32::from(snapshot.reset_button_read_called),
        );
        logger.note_u32(
            "Snapshot Hollywood queried",
            u32::from(snapshot.hollywood_revision_read_called),
        );
        logger.record(
            "System hardware proof records Dolphin observations",
            proof.hollywood_revision == 0x11
                && proof.hollywood_revision == revision
                && proof.font_encoding == 0
                && proof.reset_button_down == 0
                && proof.time_monotonic
                && proof.time_after >= proof.time_before
                && snapshot.hollywood_revision == 0x11
                && snapshot.font_encoding == 0
                && snapshot.reset_button_down == 0
                && snapshot.hollywood_revision_read_called
                && snapshot.font_encoding_read_called
                && snapshot.reset_button_read_called,
        );
    }
    let timebase_before = ogc_core::powerpc::read_timebase();
    let immediate = ogc_core::powerpc::read_timebase();
    // A timebase tick need not occur between adjacent reads. Bound polling by
    // iterations so a stopped timebase cannot hang its own test.
    let mut timebase_after = immediate;
    for _ in 0..100_000 {
        if timebase_after != timebase_before {
            break;
        }
        core::hint::spin_loop();
        timebase_after = ogc_core::powerpc::read_timebase();
    }
    let timebase_delta = timebase_after.wrapping_sub(timebase_before);
    logger.note_u64(
        "PowerPC immediate delta",
        immediate.wrapping_sub(timebase_before),
    );
    logger.note_u64("PowerPC timebase", timebase_after);
    logger.note_u64("PowerPC timebase delta", timebase_delta);
    logger.record(
        "PowerPC timebase advances",
        timebase_delta > 0 && timebase_delta < (1u64 << 63),
    );
    logger.note_u32("font encoding", system::get_font_encoding());
    logger.note_u32("arena1 size", system::get_arena1_size());
    logger.note_u32("arena2 size", system::get_arena2_size());
    logger.note_u64("system time", system::time());
    system::dump_pmc();
    let pmc = system::sys::snapshot_pmc();
    logger.record("performance counters read", pmc.dumped);
    logger.note_u32("pmc load/stores", pmc.pmc1);
    logger.note_u32("pmc miss cycles", pmc.pmc2);
    logger.note_u32("pmc cycles", pmc.pmc3);
    logger.note_u32("pmc instructions", pmc.pmc4);
}

#[cfg(feature = "dolphin-automation")]
fn probe_ios_version_queries(logger: &mut ProbeLogger) {
    use ogc_ios::sys as raw_ios;
    logger.report_step("IOS version and preferred title");
    // SAFETY: The uncached alias reads the IOS-owned low-memory version word.
    let word = unsafe { core::ptr::read_volatile(0xc000_3140 as *const u32) };
    let version = (word >> 16) as i32;
    let revision = (word & 0xffff) as i32;
    let valid = (1..=255).contains(&version) && revision > 0;
    logger.record(
        "IOS version matches low memory",
        valid && raw_ios::get_version() == version,
    );
    logger.record(
        "IOS revision matches low memory",
        valid && raw_ios::get_revision() == revision,
    );
    logger.record(
        "IOS revision major matches low memory",
        valid && raw_ios::get_revision_major() == (revision >> 8),
    );
    logger.record(
        "IOS revision minor matches low memory",
        valid && raw_ios::get_revision_minor() == (revision & 0xff),
    );

    #[repr(align(32))]
    struct Tmd([u8; 4096]);
    let mut size = 0;
    let title = 0x0000_0001_0000_003a;
    let size_rc = unsafe { es::sys::get_stored_tmd_size(title, &mut size) };
    let mut tmd = Tmd([0; 4096]);
    let tmd_rc = if size_rc == 0 && (12..=4096).contains(&size) {
        unsafe { es::sys::get_stored_tmd(title, tmd.0.as_mut_ptr().cast(), size) }
    } else {
        -1
    };
    logger.record(
        "IOS preferred version selects installed IOS 58",
        size_rc == 0
            && tmd_rc == 0
            && tmd.0[4..12].iter().any(|byte| *byte != 0)
            && raw_ios::get_preferred_version() == 58,
    );
}

fn probe_ios_stm(logger: &mut ProbeLogger) {
    logger.section("IOS STM PROBE");
    let es_init = es::init();
    logger.record(
        "ES service initializes before the IOS preferred-version query",
        es_init == 0,
    );
    logger.note_i32("ios preferred", ios::get_preferred_version());
    logger.note_i32("ios version", ios::get_version());
    logger.note_i32("ios revision", ios::get_revision());
    logger.note_i32("ios revision major", ios::get_revision_major());
    logger.note_i32("ios revision minor", ios::get_revision_minor());

    let led = stm::set_led_mode(0);
    logger.note_i32("stm led rc", led);
    logger.record("stm reachable", led == 0);
}

fn probe_conf(logger: &mut ProbeLogger) {
    logger.section("CONF PROBE");
    let init = conf::init();
    logger.note_i32("conf init rc", init);
    if init != conf::CONF_ERR_OK {
        return;
    }

    logger.note_i32("conf video", conf::get_video());
    logger.note_i32("conf region", conf::get_region());
    logger.note_i32("conf area", conf::get_area());
    logger.note_i32("conf language", conf::get_language());
    logger.note_i32("conf sound", conf::get_sound_mode());
    logger.note_i32("conf aspect", conf::get_aspect_ratio());
    logger.note_i32("conf progressive", conf::get_progressive_scan());
    logger.note_i32("conf sensorbar", conf::get_sensor_bar_position());

    let mut bias = 0u32;
    let bias_rc = conf::get_counter_bias(&mut bias);
    logger.note_i32("conf counter bias rc", bias_rc);
    logger.note_u32("conf counter bias", bias);

    let mut offset = 0i8;
    let offset_rc = conf::get_display_offset_h(&mut offset);
    logger.note_i32("conf display offset rc", offset_rc);
    logger.note_i32("conf display offset", offset as i32);

    let mut pads = conf::ConfPads::default();
    let pads_rc = conf::get_pad_devices(&mut pads);
    logger.note_i32("conf pad devices rc", pads_rc);
    logger.note_u32("conf registered pads", pads.num_registered as u32);
}

#[cfg(feature = "dolphin-automation")]
fn probe_conf_fixture(logger: &mut ProbeLogger) {
    logger.report_step("Wii configuration fixture values and mutation");
    let initialized = conf::init() == conf::CONF_ERR_OK;
    logger.record("CONF initialization is repeatable", initialized);
    if !initialized {
        return;
    }

    let keys = [
        "IPL.LNG", "IPL.SND", "IPL.AR", "IPL.PGS", "IPL.E60", "BT.BAR", "BT.SPKV", "BT.MOT",
        "IPL.SSV",
    ];
    let expected = [4u8, 2, 0, 1, 1, 0, 42, 0, 0];
    let mut original = [0u8; 9];
    let mut readable = true;
    for (index, key) in keys.iter().enumerate() {
        readable &= conf::get(key, &mut original[index..index + 1]) == 1;
    }
    logger.record("CONF byte settings are readable", readable);
    if !readable {
        return;
    }
    let mut value = [0xa5; 1];
    let metadata = conf::get_length("IPL.LNG") == 1
        && conf::get_type("IPL.LNG") == i32::from(conf::CONF_BYTE)
        && conf::get("IPL.LNG", &mut value) == 1
        && value[0] == original[0];
    logger.record("CONF generic length type and value", metadata);
    let mut empty = [];
    let missing = conf::get_length("NO.SUCH.KEY") == conf::CONF_ENOENT
        && conf::get_type("NO.SUCH.KEY") == conf::CONF_ENOENT
        && conf::get("NO.SUCH.KEY", &mut value) == conf::CONF_ENOENT
        && conf::get("IPL.LNG", &mut empty) == conf::CONF_ETOOBIG
        && conf::set("IPL.LNG", &[]) == conf::CONF_EBADVALUE;
    logger.record("CONF missing and wrong length inputs fail", missing);

    let mut changed = true;
    for (key, byte) in keys.iter().zip(expected) {
        changed &= conf::set(key, &[byte]) == 1;
    }
    logger.record("CONF known byte values are set in memory", changed);
    logger.record(
        "CONF language reads selected value",
        conf::get_language() == 4,
    );
    logger.record(
        "CONF sound mode reads selected value",
        conf::get_sound_mode() == 2,
    );
    logger.record(
        "CONF aspect ratio reads selected value",
        conf::get_aspect_ratio() == 0,
    );
    logger.record(
        "CONF progressive mode reads selected value",
        conf::get_progressive_scan() == 1,
    );
    logger.record(
        "CONF RGB60 mode reads selected value",
        conf::get_eu_rgb60() == 1,
    );
    logger.record(
        "CONF sensor bar reads selected value",
        conf::get_sensor_bar_position() == 0,
    );
    logger.record(
        "CONF speaker volume reads selected value",
        conf::get_pad_speaker_volume() == 42,
    );
    logger.record(
        "CONF motor mode reads selected value",
        conf::get_pad_motor_mode() == 0,
    );
    logger.record(
        "CONF screen saver reads selected value",
        conf::get_screen_saver_mode() == 0,
    );

    // Restore every value, including after a failed check. Do not save changes.
    let mut restored = true;
    for (key, byte) in keys.iter().zip(original) {
        restored &= conf::set(key, &[byte]) == 1;
        let mut current = [0];
        restored &= conf::get(key, &mut current) == 1 && current == [byte];
    }
    logger.record("CONF in-memory settings are restored", restored);
}

#[cfg(feature = "dolphin-automation")]
fn check_conf_temporary(key: &str, value: &[u8], check: impl FnOnce() -> bool) -> bool {
    let mut original = [0u8; 74];
    if value.len() > original.len()
        || conf::get(key, &mut original[..value.len()]) != value.len() as i32
    {
        return false;
    }
    let changed = conf::set(key, value) == value.len() as i32;
    let checked = check();
    let restored = conf::set(key, &original[..value.len()]) == value.len() as i32;
    let mut actual = [0u8; 74];
    let verified = conf::get(key, &mut actual[..value.len()]) == value.len() as i32
        && actual[..value.len()] == original[..value.len()];
    changed && checked && restored && verified
}

#[cfg(feature = "dolphin-automation")]
fn probe_conf_typed_values(logger: &mut ProbeLogger) {
    logger.report_step("Wii configuration typed values");
    let idle = check_conf_temporary("IPL.IDL", &[1, 2], || {
        conf::get_shutdown_mode() == 1 && conf::get_idle_led_mode() == 2
    });
    logger.record("CONF shutdown and LED decode two-byte setting", idle);
    let bias = check_conf_temporary("IPL.CB", &[0x12, 0x34, 0x56, 0x78], || {
        let mut value = 0;
        conf::get_counter_bias(&mut value) == 0 && value == 0x1234_5678
    });
    logger.record("CONF counter bias decodes big endian word", bias);
    let sensitivity = check_conf_temporary("BT.SENS", &[1, 2, 3, 4], || {
        conf::get_ir_sensitivity() == 0x0102_0304
    });
    logger.record("CONF IR sensitivity decodes big endian word", sensitivity);
    let network = check_conf_temporary("NET.WCFG", &[0x12, 0x34, 0x56, 0x78], || {
        conf::get_wii_connect24() == 0x1234_5678
    });
    logger.record("CONF WiiConnect24 decodes big endian word", network);
    let offset = check_conf_temporary("IPL.DH", &[0xfb], || {
        let mut value = 0;
        conf::get_display_offset_h(&mut value) == 0 && value == -5
    });
    logger.record("CONF horizontal display offset is signed", offset);
    let eula = check_conf_temporary("IPL.EULA", &[1], || conf::get_eula() == 1);
    logger.record("CONF EULA decodes boolean", eula);
    let nickname = [
        0, b'A', 0, b'B', 0, b'C', 0, b'D', 0, b'E', 0, b'F', 0, b'G', 0, b'H', 0, b'I', 0, b'J',
        0, 0,
    ];
    let named = check_conf_temporary("IPL.NIK", &nickname, || {
        let mut value = [0xa5; 11];
        conf::get_nick_name(&mut value) == 22 && value == *b"ABCDEFGHIJ\0"
    });
    logger.record("CONF nickname decodes ten big endian characters", named);
    let empty = check_conf_temporary("IPL.NIK", &[0; 22], || {
        let mut value = [0x5a; 11];
        conf::get_nick_name(&mut value) == conf::CONF_EBADVALUE && value == [0x5a; 11]
    });
    logger.record(
        "CONF rejects an empty nickname without output changes",
        empty,
    );
    let parental = check_conf_temporary("IPL.PC", &[0x41; 74], || {
        let mut password = [7; 5];
        let mut answer = [7; 33];
        conf::get_parental_password(&mut password) == conf::CONF_EBADVALUE
            && conf::get_parental_answer(&mut answer) == conf::CONF_EBADVALUE
            && password == [7; 5]
            && answer == [7; 33]
    });
    logger.record("CONF parental length error preserves outputs", parental);
}

#[cfg(feature = "dolphin-automation")]
fn probe_conf_pad_records(logger: &mut ProbeLogger) {
    logger.report_step("Wii configuration controller records");
    let mut original = conf::ConfPads::default();
    let mut original_guests = conf::ConfPadGuests::default();
    let ready = conf::get_pad_devices(&mut original) == 0
        && conf::get_pad_guest_devices(&mut original_guests) == 0;
    logger.record("CONF controller records are readable", ready);
    if !ready {
        return;
    }

    let mut pads = conf::ConfPads {
        num_registered: conf::CONF_PAD_MAX_REGISTERED as u8,
        ..Default::default()
    };
    pads.registered[0].bdaddr = [1, 2, 3, 4, 5, 6];
    pads.registered[0].name[0..4].copy_from_slice(b"TEST");
    pads.active[3].bdaddr = [9, 8, 7, 6, 5, 4];
    let mut actual = conf::ConfPads::default();
    let set = conf::set_pad_devices(&pads) == core::mem::size_of::<conf::ConfPads>() as i32;
    let read = conf::get_pad_devices(&mut actual) == 0 && actual == pads;
    let mut raw = [0u8; core::mem::size_of::<conf::ConfPads>()];
    let bytes = conf::get("BT.DINF", &mut raw) == raw.len() as i32
        && raw[0] == 10
        && raw[1..7] == [1, 2, 3, 4, 5, 6]
        && raw[7..11] == *b"TEST";
    logger.record(
        "CONF registered controller records and byte layout",
        set && read && bytes,
    );
    let mut invalid = pads;
    invalid.num_registered = 11;
    let rejected = conf::set_pad_devices(&invalid) == conf::CONF_EBADVALUE
        && conf::get_pad_devices(&mut actual) == 0
        && actual == pads;
    logger.record("CONF rejects too many registered controllers", rejected);
    let restored = conf::set_pad_devices(&original) == raw.len() as i32
        && conf::get_pad_devices(&mut actual) == 0
        && actual == original;
    logger.record("CONF registered controller record is restored", restored);

    let mut guests = conf::ConfPadGuests {
        num_guests: conf::CONF_PAD_MAX_ACTIVE as u8,
        ..Default::default()
    };
    guests.guests[0].bdaddr = [6, 5, 4, 3, 2, 1];
    guests.guests[0].name[0..4].copy_from_slice(b"GUES");
    guests.guests[0].link_key = [0x5a; 16];
    let mut actual_guests = conf::ConfPadGuests::default();
    let size = core::mem::size_of::<conf::ConfPadGuests>();
    let set = conf::set_pad_guest_devices(Some(&guests)) == size as i32;
    let read = conf::get_pad_guest_devices(&mut actual_guests) == 0 && actual_guests == guests;
    let mut raw_guests = [0u8; core::mem::size_of::<conf::ConfPadGuests>()];
    let bytes = conf::get("BT.CDIF", &mut raw_guests) == size as i32
        && raw_guests[0] == 4
        && raw_guests[1..7] == [6, 5, 4, 3, 2, 1]
        && raw_guests[7..11] == *b"GUES"
        && raw_guests[71..87] == [0x5a; 16];
    logger.record(
        "CONF guest controller records and byte layout",
        set && read && bytes,
    );
    let mut invalid_guests = guests;
    invalid_guests.num_guests = 5;
    let rejected = conf::set_pad_guest_devices(Some(&invalid_guests)) == conf::CONF_EBADVALUE
        && conf::get_pad_guest_devices(&mut actual_guests) == 0
        && actual_guests == guests;
    logger.record("CONF rejects too many guest controllers", rejected);
    let cleared = conf::set_pad_guest_devices(None) == size as i32
        && conf::get_pad_guest_devices(&mut actual_guests) == 0
        && actual_guests == conf::ConfPadGuests::default();
    logger.record("CONF null guest input clears guest records", cleared);
    let restored = conf::set_pad_guest_devices(Some(&original_guests)) == size as i32
        && conf::get_pad_guest_devices(&mut actual_guests) == 0
        && actual_guests == original_guests;
    logger.record("CONF guest controller record is restored", restored);
}

#[cfg(feature = "dolphin-automation")]
fn probe_conf_text_settings(logger: &mut ProbeLogger) {
    logger.report_step("Wii configuration text settings");
    #[repr(align(32))]
    struct Settings([u8; 256]);
    let Ok(file) = conf::ipc::open_file(
        c"/title/00000001/00000002/data/setting.txt",
        conf::ipc::IPC_OPEN_READ,
    ) else {
        logger.record("CONF text settings file opens", false);
        return;
    };
    let mut bytes = Settings([0; 256]);
    let read = file.read(&mut bytes.0) == Ok(256);
    let closed = file.close().is_ok();
    logger.record("CONF text settings file reads and closes", read && closed);
    if !read || !closed {
        return;
    }

    // Decode an independent IOS read, rather than using the cached parser.
    let mut key = 0x73b5_dbfau32;
    for byte in &mut bytes.0 {
        *byte ^= key as u8;
        key = key.rotate_left(1);
    }
    let field = |prefix: &[u8]| {
        bytes.0.split(|byte| *byte == b'\n').find_map(|line| {
            let value = line.strip_prefix(prefix)?;
            Some(
                value
                    .split(|byte| *byte == b'\r' || *byte == 0)
                    .next()
                    .unwrap_or(&[]),
            )
        })
    };
    let region = match field(b"GAME=") {
        Some(b"JP") => Some(0),
        Some(b"US") => Some(1),
        Some(b"EU") => Some(2),
        Some(b"KR") => Some(4),
        Some(b"CN") => Some(5),
        _ => None,
    };
    let area = match field(b"AREA=") {
        Some(b"JPN") => Some(0),
        Some(b"USA") => Some(1),
        Some(b"EUR") => Some(2),
        Some(b"AUS") => Some(3),
        Some(b"BRA") => Some(4),
        Some(b"TWN") => Some(5),
        Some(b"ROC") => Some(6),
        Some(b"KOR") => Some(7),
        Some(b"HKG") => Some(8),
        Some(b"ASI") => Some(9),
        Some(b"LTN") => Some(10),
        Some(b"SAF") => Some(11),
        Some(b"CHN") => Some(12),
        _ => None,
    };
    let video = match field(b"VIDEO=") {
        Some(b"NTSC") => Some(0),
        Some(b"PAL") => Some(1),
        Some(b"MPAL") => Some(2),
        _ => None,
    };
    logger.record(
        "CONF region matches decoded GAME field",
        region == Some(conf::get_region()),
    );
    logger.record(
        "CONF area matches decoded AREA field",
        area == Some(conf::get_area()),
    );
    logger.record(
        "CONF video matches decoded VIDEO field",
        video == Some(conf::get_video()),
    );
}

fn probe_es(logger: &mut ProbeLogger) {
    logger.section("ES PROBE");
    let init = es::init();
    logger.note_i32("es init rc", init);
    if init < 0 {
        return;
    }

    let mut title_id = 0u64;
    // SAFETY: each argument below is a valid unique output reference.
    logger.note_i32("es title id rc", unsafe { es::get_title_id(&mut title_id) });
    logger.note_hex32("es title hi", (title_id >> 32) as u32);
    logger.note_hex32("es title lo", title_id as u32);

    let mut device_id = 0u32;
    logger.note_i32("es device id rc", unsafe {
        es::get_device_id(&mut device_id)
    });
    logger.note_hex32("es device id", device_id);

    let mut boot2 = 0u32;
    logger.note_i32("es boot2 rc", unsafe { es::get_boot2_version(&mut boot2) });
    logger.note_u32("es boot2", boot2);
    logger.note_i32("es korean key rc", es::check_has_korean_key());
    logger.note_i32("es close rc", es::close());
}

#[cfg(feature = "dolphin-automation")]
fn probe_es_closed_service(logger: &mut ProbeLogger) {
    logger.section("ES CLOSED SERVICE");
    let closed = raw_es::close() == 0;
    logger.record("ES service closes before guard checks", closed);
    if !closed {
        return;
    }
    let mut word = 0u32;
    let signed = &word as *const u32 as *const raw_es::SignedBlob;
    logger.record(
        "ES add_content_start rejects a closed service",
        raw_es::add_content_start(0, 0) == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES add_content_finish rejects a closed service",
        raw_es::add_content_finish(0) == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES add_title_cancel rejects a closed service",
        raw_es::add_title_cancel() == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES add_title_start checks closed service before TMD",
        unsafe { raw_es::add_title_start(signed, 0, signed, 0, core::ptr::null(), 0) }
            == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES add_title_finish rejects a closed service",
        raw_es::add_title_finish() == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES add_content_data checks closed service before data",
        unsafe { raw_es::add_content_data(0, &word as *const u32 as *const u8, 0) }
            == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES add_ticket checks closed service before ticket",
        unsafe { raw_es::add_ticket(signed, 0, signed, 0, core::ptr::null(), 0) }
            == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES export_content_begin rejects a closed service",
        raw_es::export_content_begin(0, 0) == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES export_title_init checks closed service before output",
        unsafe { raw_es::export_title_init(0, &mut word as *mut u32 as *mut _, 0) }
            == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES export_content_data checks closed service before output",
        unsafe { raw_es::export_content_data(0, &mut word as *mut u32 as *mut u8, 0) }
            == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES export_content_end rejects a closed service",
        raw_es::export_content_end(0) == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES export_title_done rejects a closed service",
        raw_es::export_title_done() == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES reimport_title_init checks closed service before TMD",
        unsafe { raw_es::reimport_title_init(signed, 0) } == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES delete_title rejects a closed service",
        raw_es::delete_title(0) == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES delete_title_content rejects a closed service",
        raw_es::delete_title_content(0) == raw_es::ES_ENOTINIT,
    );
    let ticket_view = raw_es::Tikview::default();
    logger.record(
        "ES delete_ticket checks closed service before ticket view",
        unsafe { raw_es::delete_ticket(&ticket_view) } == raw_es::ES_ENOTINIT,
    );
    logger.record(
        "ES set_uid rejects a closed service",
        raw_es::set_uid(0) == raw_es::ES_ENOTINIT,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_raw_es_catalog(logger: &mut ProbeLogger) {
    use es::sys;
    const MENU: u64 = 0x0000_0001_0000_0002;
    logger.section("RAW ES CATALOG");
    let initialized = sys::init();
    logger.record("Raw ES initializes", initialized == 0);
    if initialized != 0 {
        return;
    }
    let mut count = 0u32;
    // SAFETY: Each buffer is writable for its stated capacity.
    let rc = unsafe { sys::get_num_titles(&mut count) };
    logger.note_u32("Raw ES title count", count);
    logger.record(
        "Raw ES title count is bounded and nonzero",
        rc == 0 && count > 0 && count <= 512,
    );
    if rc == 0 && count > 0 && count <= 512 {
        let mut titles = [u64::MAX; 513];
        let list = unsafe { sys::get_titles(titles.as_mut_ptr(), count) };
        logger.record(
            "Raw ES title list includes system menu",
            list == 0
                && titles[..count as usize].contains(&MENU)
                && titles[count as usize..].iter().all(|x| *x == u64::MAX),
        );
    }
    let mut owned_count = 0u32;
    let rc = unsafe { sys::get_num_owned_titles(&mut owned_count) };
    logger.note_u32("Raw ES owned title count", owned_count);
    logger.record(
        "Raw ES owned title count is bounded and nonzero",
        rc == 0 && owned_count > 0 && owned_count <= 512,
    );
    if rc == 0 && owned_count > 0 && owned_count <= 512 {
        let mut titles = [u64::MAX; 513];
        let list = unsafe { sys::get_owned_titles(titles.as_mut_ptr(), owned_count) };
        logger.record(
            "Raw ES owned title list includes system menu",
            list == 0
                && titles[..owned_count as usize].contains(&MENU)
                && titles[owned_count as usize..]
                    .iter()
                    .all(|x| *x == u64::MAX),
        );
    }
    let mut path = [0xa5u8; 32];
    let dir = unsafe { sys::get_data_dir(MENU, path.as_mut_ptr()) };
    logger.note_i32("Raw ES data path result", dir);
    for chunk in path.as_chunks::<4>().0 {
        logger.note_hex32(
            "Raw ES data path bytes",
            u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]),
        );
    }
    logger.record(
        "Raw ES Dolphin writes 29 path bytes without terminator",
        dir == 0 && &path[..29] == b"/title/00000001/00000002/data" && path[29..] == [0xa5; 3],
    );
    let mut size = 0u32;
    let rc = unsafe { sys::get_stored_tmd_size(MENU, &mut size) };
    logger.note_i32("Raw ES stored TMD size result", rc);
    logger.note_u32("Raw ES stored TMD size", size);
    logger.record(
        "Raw ES system menu TMD size matches NAND fixture",
        rc == 0 && size == 808,
    );
    let mut content_count = 0u32;
    let rc = unsafe { sys::get_title_contents_count(MENU, &mut content_count) };
    logger.note_i32("Raw ES title contents count result", rc);
    logger.note_u32("Raw ES title contents count", content_count);
    logger.record(
        "Raw ES system menu content count matches TMD",
        rc == 0 && content_count == 9,
    );
    if rc == 0 && content_count == 9 {
        let mut ids = [u32::MAX; 10];
        let listed = unsafe { sys::get_title_contents(MENU, ids.as_mut_ptr(), 9) };
        logger.record(
            "Raw ES system menu content IDs match TMD",
            listed == 0
                && ids[..9] == [0x96, 0x97, 9, 10, 11, 12, 0x59, 0x5a, 0x98]
                && ids[9] == u32::MAX,
        );
    }
    #[repr(align(64))]
    struct TmdBytes([u8; 832]);
    let mut tmd = TmdBytes([0xa5; 832]);
    let tmd_rc = unsafe { sys::get_stored_tmd(MENU, tmd.0.as_mut_ptr().cast(), 808) };
    logger.note_i32("Raw ES stored TMD result", tmd_rc);
    let mut digest = [0u8; 20];
    let hash_init = sha::init();
    let hashed = hash_init == 0 && sha::calculate(&tmd.0[..808], &mut digest) == 0;
    let hash_close = if hash_init == 0 { sha::close() } else { -1 };
    // The relaunch fixture restores the stock TMD. The older fixture uses the
    // Priiloader-modified TMD. Both must match a known full SHA-1 digest.
    let modified_tmd = digest
        == [
            0x8f, 0x9e, 0x05, 0xf8, 0xd8, 0xd0, 0xb3, 0x41, 0x9e, 0xa4, 0xb8, 0x7e, 0x37, 0xa4,
            0x07, 0x4a, 0x3a, 0x32, 0x9a, 0xeb,
        ];
    let stock_tmd = digest
        == [
            0xe8, 0xf9, 0x65, 0x7d, 0x59, 0x1b, 0x30, 0x5e, 0x30, 0x0c, 0x10, 0x9b, 0x56, 0x41,
            0x63, 0x0a, 0xa4, 0xe2, 0x31, 0x8b,
        ];
    logger.note(if stock_tmd {
        "Raw ES stock System Menu fixture"
    } else if modified_tmd {
        "Raw ES modified System Menu fixture"
    } else {
        "Raw ES unknown System Menu fixture"
    });
    logger.record(
        "Raw ES stored TMD matches fixture digest and guard",
        tmd_rc == 0
            && hashed
            && hash_close == 0
            && (modified_tmd || stock_tmd)
            && tmd.0[808..].iter().all(|b| *b == 0xa5),
    );
    if tmd_rc == 0 {
        let mut stored_count = u32::MAX;
        let rc = unsafe {
            sys::get_num_stored_tmd_contents(tmd.0.as_ptr().cast(), 808, &mut stored_count)
        };
        logger.note_i32("Raw ES stored content count result", rc);
        logger.note_u32("Raw ES stored content count", stored_count);
        logger.record(
            "Raw ES stored content count matches NAND files",
            rc == 0 && stored_count == 9,
        );
        if rc == 0 && stored_count == 9 {
            let mut ids = [u32::MAX; 10];
            let listed = unsafe {
                sys::get_stored_tmd_contents(tmd.0.as_ptr().cast(), 808, ids.as_mut_ptr(), 9)
            };
            logger.note_i32("Raw ES stored content list result", listed);
            for id in ids {
                logger.note_hex32("Raw ES stored content ID", id);
            }
            if stock_tmd {
                logger.record(
                    "Raw ES stock TMD returns stored IDs and preserves guard",
                    listed == 0
                        && ids[..9] == [0x96, 0x97, 9, 10, 11, 12, 0x59, 0x5a, 0x98]
                        && ids[9] == u32::MAX,
                );
            } else {
                logger.record(
                    "Raw ES rejected TMD leaves stored ID buffer unchanged",
                    modified_tmd && listed == -2011 && ids.iter().all(|id| *id == u32::MAX),
                );
            }
        }
    }
    let mut shared_count = u32::MAX;
    let rc = unsafe { sys::get_num_shared_contents(&mut shared_count) };
    logger.note_i32("Raw ES shared content count result", rc);
    logger.note_u32("Raw ES shared content count", shared_count);
    logger.record(
        "Raw ES shared content count matches NAND files",
        rc == 0 && shared_count == 120,
    );
    if rc == 0 && shared_count == 120 {
        #[repr(align(32))]
        struct Hashes([[u8; 20]; 121]);
        let mut hashes = Hashes([[0xa5; 20]; 121]);
        let listed = unsafe { sys::get_shared_contents(hashes.0.as_mut_ptr(), 120) };
        logger.record(
            "Raw ES shared content list matches fixture and guard",
            listed == 0
                && hashes.0[0]
                    == [
                        0xfb, 0x30, 0x8a, 0x9a, 0x1d, 0x93, 0x41, 0xdf, 0x95, 0x17, 0xdb, 0x15,
                        0x5f, 0x43, 0x83, 0x16, 0x23, 0x25, 0xdc, 0xc0,
                    ]
                && hashes.0[120] == [0xa5; 20],
        );
    }
    let mut views_count = 0u32;
    let ticket_rc = unsafe { sys::get_num_ticket_views(MENU, &mut views_count) };
    logger.note_i32("Raw ES ticket count result", ticket_rc);
    logger.note_u32("Raw ES ticket count", views_count);
    logger.record(
        "Raw ES system menu has one ticket view",
        ticket_rc == 0 && views_count == 1,
    );
    if ticket_rc == 0 && views_count == 1 {
        #[repr(align(32))]
        struct View(sys::Tikview);
        let mut view = View(sys::Tikview::default());
        let rc = unsafe { sys::get_ticket_views(MENU, &mut view.0, 1) };
        let title = view.0.titleid;
        logger.record(
            "Raw ES ticket view identifies system menu",
            rc == 0 && title == MENU,
        );
    }
    let mut view_size = 0u32;
    let view_rc = unsafe { sys::get_tmd_view_size(MENU, &mut view_size) };
    logger.note_i32("Raw ES TMD view size result", view_rc);
    logger.note_u32("Raw ES TMD view size", view_size);
    logger.record(
        "Raw ES TMD view size fits system menu",
        view_rc == 0 && view_size == 236,
    );
    if view_rc == 0 && view_size == 236 {
        #[repr(align(32))]
        struct ViewBytes([u8; 256]);
        let mut view = ViewBytes([0xa5; 256]);
        let rc = unsafe { sys::get_tmd_view(MENU, view.0.as_mut_ptr().cast(), view_size) };
        logger.record(
            "Raw ES TMD view identifies menu and content count",
            rc == 0
                && view.0[12..20] == MENU.to_be_bytes()
                && view.0[90..92] == [0, 9]
                && view.0[236..].iter().all(|b| *b == 0xa5),
        );
    }
    let mut boot2 = 0u32;
    let rc = unsafe { sys::get_boot2_version(&mut boot2) };
    logger.record(
        "Raw ES boot2 version matches Dolphin fixture",
        rc == 0 && boot2 == 4,
    );
    logger.record("Raw ES closes", sys::close() == 0);
}

fn probe_crypto(logger: &mut ProbeLogger) {
    logger.section("CRYPTO PROBE");

    let sha_init = sha::init();
    logger.record("sha init", sha_init == 0);

    let mut context = sha::AlignedShaContext::new();
    let aligned = (context.as_ptr() as usize) & 31 == 0;
    let mutable_pointer_matches = context.as_mut_ptr() == &mut context.context;
    let mut plain_context = sha::ShaContext::new();
    plain_context.set_bit_length(u64::MAX);
    let length_roundtrip = plain_context.bit_length() == u64::MAX;

    let mut context_digest = [0u8; 20];
    let full_block = [b'a'; 64];
    let context_rc = sha::initialize_context(&mut context);
    let input_rc = sha::input(&mut context, &full_block);
    let length_updated = context.context.bit_length() == 512;
    let finalize_rc = sha::finalize(&mut context, b"x", &mut context_digest);
    let expected_digest = [
        0x8e, 0x18, 0x94, 0x0b, 0x19, 0xbe, 0xf3, 0x15, 0xd3, 0x42, 0x61, 0xeb, 0xf8, 0x26, 0x6d,
        0xd2, 0x9a, 0x1f, 0x3e, 0x66,
    ];
    logger.record(
        "sha context helpers",
        aligned
            && mutable_pointer_matches
            && length_roundtrip
            && context_rc == 0
            && input_rc == 0
            && length_updated
            && finalize_rc == 0
            && context_digest == expected_digest,
    );

    let mut digest = [0u8; 20];
    logger.record("sha calculate", sha::calculate(b"abc", &mut digest) == 0);
    logger.record(
        "sha abc vector",
        digest
            == [
                0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e, 0x25, 0x71, 0x78, 0x50,
                0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d,
            ],
    );
    logger.record("sha close", sha::close() == 0);

    let key = Align16([0; 16]);
    let mut iv = Align16([0; 16]);
    let input = Align16([0; 16]);
    let mut output = Align16([0; 16]);
    // SAFETY: all buffers are 16-byte aligned, correctly sized, live for the
    // call, and occupy distinct storage.
    let aes_rc = unsafe {
        aes::aes_encrypt(aes::AesCommandConfig {
            key: key.0.as_ptr().cast(),
            key_size: 15,
            iv: iv.0.as_mut_ptr().cast(),
            iv_size: 16,
            in_data: input.0.as_ptr().cast(),
            out_data: output.0.as_mut_ptr().cast(),
            data_size: 16,
        })
    };
    logger.note_i32("aes bad key rc", aes_rc);
    logger.record("aes rejects bad key size", aes_rc == -4);

    let init = aes::aes_init();
    logger.note_i32("aes init rc", init);
    if init == 0 {
        let mut encrypt_iv = Align16([0; 16]);
        let mut decrypt_iv = Align16([0; 16]);
        let mut ciphertext = Align16([0; 16]);
        let mut decrypted = Align16([0; 16]);
        let plaintext = Align16(*b"Rust AES test!!!");
        // SAFETY: all buffers are 16-byte aligned, correctly sized, live for
        // each call, and writable buffers do not alias other arguments.
        let encrypt_rc = unsafe {
            aes::aes_encrypt(aes::AesCommandConfig {
                key: key.0.as_ptr().cast(),
                key_size: 16,
                iv: encrypt_iv.0.as_mut_ptr().cast(),
                iv_size: 16,
                in_data: plaintext.0.as_ptr().cast(),
                out_data: ciphertext.0.as_mut_ptr().cast(),
                data_size: 16,
            })
        };
        let decrypt_rc = if encrypt_rc == 0 {
            // SAFETY: the inputs and outputs meet the same requirements as
            // the encrypt call above, with a reset IV for the block.
            unsafe {
                aes::aes_decrypt(aes::AesCommandConfig {
                    key: key.0.as_ptr().cast(),
                    key_size: 16,
                    iv: decrypt_iv.0.as_mut_ptr().cast(),
                    iv_size: 16,
                    in_data: ciphertext.0.as_ptr().cast(),
                    out_data: decrypted.0.as_mut_ptr().cast(),
                    data_size: 16,
                })
            }
        } else {
            -1
        };
        logger.record(
            "aes encrypt/decrypt roundtrip",
            encrypt_rc == 0 && decrypt_rc == 0 && decrypted.0 == plaintext.0,
        );
        logger.note_i32("aes close rc", aes::aes_close());
    }
}

// A controlled read-only medium exercises the production mount path.
static ISO_CASE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static ISFS_CALLBACK_DONE: AtomicBool = AtomicBool::new(false);
static ISFS_CALLBACK_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);

static ISFS_CALLBACK_COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static ISFS_CALLBACK_USERDATA: core::sync::atomic::AtomicUsize =
    core::sync::atomic::AtomicUsize::new(0);

unsafe extern "C" fn isfs_probe_callback(result: i32, userdata: *mut core::ffi::c_void) -> i32 {
    ISFS_CALLBACK_USERDATA.store(userdata as usize, Ordering::Relaxed);
    ISFS_CALLBACK_COUNT.fetch_add(1, Ordering::Relaxed);
    ISFS_CALLBACK_RESULT.store(result, Ordering::Release);
    ISFS_CALLBACK_DONE.store(true, Ordering::Release);
    filesystem::ISFS_OK
}

fn reset_isfs_callback() {
    ISFS_CALLBACK_COUNT.store(0, Ordering::Relaxed);
    ISFS_CALLBACK_USERDATA.store(0, Ordering::Relaxed);
    ISFS_CALLBACK_RESULT.store(i32::MIN, Ordering::Release);
    ISFS_CALLBACK_DONE.store(false, Ordering::Release);
}

fn wait_isfs_callback() -> bool {
    for _ in 0..1000 {
        if ISFS_CALLBACK_DONE.load(Ordering::Acquire) {
            return true;
        }
        lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 100).max(1));
    }
    ISFS_CALLBACK_DONE.load(Ordering::Acquire)
}

fn run_isfs_async_and_wait(start: impl FnOnce() -> i32) -> (i32, i32) {
    reset_isfs_callback();
    let submission = start();
    if submission < 0 {
        return (submission, i32::MIN);
    }
    while !ISFS_CALLBACK_DONE.load(Ordering::Acquire) {
        lwp::sleep_ticks(1);
    }
    (submission, ISFS_CALLBACK_RESULT.load(Ordering::Acquire))
}

fn run_isfs_async_and_wait_bounded(start: impl FnOnce() -> i32) -> (i32, bool, i32) {
    reset_isfs_callback();
    let submission = start();
    if submission < 0 {
        return (submission, false, i32::MIN);
    }
    let completed = wait_isfs_callback();
    let result = if completed {
        ISFS_CALLBACK_RESULT.load(Ordering::Acquire)
    } else {
        i32::MIN
    };
    (submission, completed, result)
}

fn isfs_file_exists(path: &core::ffi::CStr) -> Option<bool> {
    match filesystem::open(path, filesystem::ISFS_OPEN_READ) {
        Ok(file) => Some(file.close() == filesystem::ISFS_OK),
        Err(filesystem::ISFS_ENOENT) => Some(false),
        Err(_) => None,
    }
}

fn isfs_directory_exists(path: &core::ffi::CStr) -> Option<bool> {
    let mut usage_a = 0;
    let mut usage_b = 0;
    match filesystem::get_usage(path, &mut usage_a, &mut usage_b) {
        filesystem::ISFS_OK => Some(true),
        filesystem::ISFS_ENOENT => Some(false),
        _ => None,
    }
}

fn cleanup_isfs_test_tree(directory: &core::ffi::CStr, file: &core::ffi::CStr) -> bool {
    let file_removed = match isfs_file_exists(file) {
        Some(true) => filesystem::delete(file) == filesystem::ISFS_OK,
        Some(false) => true,
        None => false,
    };
    let directory_removed = match isfs_directory_exists(directory) {
        Some(true) if file_removed => filesystem::delete(directory) == filesystem::ISFS_OK,
        Some(false) => true,
        _ => false,
    };
    file_removed && directory_removed
}

unsafe extern "C" fn iso_ready() -> bool {
    true
}

fn write_iso_directory_record(
    bytes: &mut [u8],
    offset: &mut usize,
    sector: u32,
    size: u32,
    flags: u8,
    name: &[u8],
) -> bool {
    let record_len = 33 + name.len() + usize::from(name.len().is_multiple_of(2));
    let Some(record_end) = offset.checked_add(record_len) else {
        return false;
    };
    if name.len() > u8::MAX as usize || record_end > bytes.len() {
        return false;
    }

    bytes[*offset] = record_len as u8;
    bytes[*offset + 2..*offset + 6].copy_from_slice(&sector.to_le_bytes());
    bytes[*offset + 6..*offset + 10].copy_from_slice(&sector.to_be_bytes());
    bytes[*offset + 10..*offset + 14].copy_from_slice(&size.to_le_bytes());
    bytes[*offset + 14..*offset + 18].copy_from_slice(&size.to_be_bytes());
    bytes[*offset + 25] = flags;
    bytes[*offset + 28..*offset + 30].copy_from_slice(&1u16.to_le_bytes());
    bytes[*offset + 30..*offset + 32].copy_from_slice(&1u16.to_be_bytes());
    bytes[*offset + 32] = name.len() as u8;
    bytes[*offset + 33..*offset + 33 + name.len()].copy_from_slice(name);
    *offset = record_end;
    true
}

unsafe extern "C" fn iso_read(sector: u32, count: u32, buffer: *mut core::ffi::c_void) -> bool {
    use core::sync::atomic::Ordering;
    let case = ISO_CASE.load(Ordering::Relaxed);
    if count != 1
        || buffer.is_null()
        || (case == 1 && sector == 16)
        || (case == 2 && sector == 20)
        || (case == 5 && sector == 21)
    {
        return false;
    }
    // SAFETY: the disc interface requests one writable 2048-byte sector.
    let bytes = unsafe { core::slice::from_raw_parts_mut(buffer.cast::<u8>(), 2048) };
    bytes.fill(0);
    match sector {
        16 => {
            bytes[0] = 1;
            bytes[1..6].copy_from_slice(b"CD001");
            bytes[6] = 1;
            bytes[40..47].copy_from_slice(b"TESTVOL");
            if case == 2 || case == 3 {
                bytes[136..140]
                    .copy_from_slice(&(if case == 3 { 7u32 } else { 8u32 }).to_be_bytes());
                bytes[148..152].copy_from_slice(&20u32.to_be_bytes());
            } else if case == 4 {
                bytes[136..140].copy_from_slice(&10u32.to_be_bytes());
                bytes[148..152].copy_from_slice(&20u32.to_be_bytes());
                let mut root_record = 156;
                if !write_iso_directory_record(bytes, &mut root_record, 21, 2048, 2, &[0]) {
                    return false;
                }
            }
        }
        17 => {
            bytes[0] = 0xff;
            bytes[1..6].copy_from_slice(b"CD001");
            bytes[6] = 1;
        }
        20 if case == 4 => {
            bytes[0] = 1;
            bytes[2..6].copy_from_slice(&21u32.to_le_bytes());
            bytes[6..8].copy_from_slice(&1u16.to_be_bytes());
        }
        20 => {}
        21 if case == 4 => {
            let mut offset = 0;
            let root_records = write_iso_directory_record(bytes, &mut offset, 21, 2048, 2, &[0])
                && write_iso_directory_record(bytes, &mut offset, 21, 2048, 2, &[1])
                && write_iso_directory_record(bytes, &mut offset, 22, 5, 0, b"HELLO.TXT;1");
            if !root_records {
                return false;
            }
        }
        22 if case == 4 => bytes[..5].copy_from_slice(b"hello"),
        _ => return false,
    }
    true
}

fn probe_iso9660(logger: &mut ProbeLogger) {
    use core::sync::atomic::Ordering;
    logger.section("ISO9660 PROBE");
    let disc = filesystem::DiscInterface {
        io_type: 0,
        features: 0,
        startup: Some(iso_ready),
        is_inserted: Some(iso_ready),
        read_sectors: Some(iso_read),
        write_sectors: None,
        clear_status: None,
        shutdown: None,
    };
    let name = c"iso_test";
    let null_arguments_rejected = unsafe {
        !iso9660::ISO9660_Mount(core::ptr::null(), &disc)
            && !iso9660::ISO9660_Mount(name.as_ptr(), core::ptr::null())
            && !iso9660::ISO9660_Unmount(core::ptr::null())
            && iso9660::ISO9660_GetVolumeLabel(core::ptr::null()).is_null()
            && !iso9660::iso9660_mount(core::ptr::null(), &disc)
            && !iso9660::iso9660_mount(name.as_ptr(), core::ptr::null())
            && !iso9660::iso9660_unmount(core::ptr::null())
            && iso9660::iso9660_get_volume_label(core::ptr::null()).is_null()
    };
    logger.record(
        "ISO9660 C exports reject null arguments",
        null_arguments_rejected,
    );
    for (case, label) in [
        (1, "iso descriptor read failure"),
        (2, "iso path table read failure"),
        (3, "iso truncated path table"),
    ] {
        ISO_CASE.store(case, Ordering::Relaxed);
        let rejected = unsafe { !iso9660::ISO9660_Mount(name.as_ptr(), &disc) };
        let absent = unsafe { iso9660::ISO9660_GetVolumeLabel(name.as_ptr()).is_null() };
        let cleanup = if rejected {
            true
        } else {
            unsafe { iso9660::ISO9660_Unmount(name.as_ptr()) }
        };
        logger.record(label, rejected && absent && cleanup);
    }
    ISO_CASE.store(4, Ordering::Relaxed);
    let rust_c_mounted = unsafe { iso9660::iso9660_mount(name.as_ptr(), &disc) };
    let rust_c_label = unsafe { iso9660::iso9660_get_volume_label(name.as_ptr()) };
    let rust_c_label_matches = !rust_c_label.is_null()
        && unsafe { core::ffi::CStr::from_ptr(rust_c_label).to_bytes() } == b"TESTVOL";
    let rust_c_unmounted = unsafe { iso9660::iso9660_unmount(name.as_ptr()) };
    let rust_c_label_cleared =
        unsafe { iso9660::iso9660_get_volume_label(name.as_ptr()) }.is_null();
    logger.record(
        "ISO9660 Rust C wrappers mount read the label and unmount the volume",
        rust_c_mounted && rust_c_label_matches && rust_c_unmounted && rust_c_label_cleared,
    );
    let mounted = unsafe { iso9660::ISO9660_Mount(name.as_ptr(), &disc) };
    let label = unsafe { iso9660::ISO9660_GetVolumeLabel(name.as_ptr()) };
    let label_ok =
        !label.is_null() && unsafe { core::ffi::CStr::from_ptr(label).to_bytes() } == b"TESTVOL";
    if mounted {
        probe_iso9660_files(logger, name);
    }
    let removed = mounted && unsafe { iso9660::ISO9660_Unmount(name.as_ptr()) };
    logger.record(
        "iso mount after failures",
        mounted
            && label_ok
            && removed
            && unsafe { iso9660::ISO9660_GetVolumeLabel(name.as_ptr()).is_null() },
    );

    let rust_name = c"isfs";
    let rust_mounted = filesystem::mount(rust_name, &disc);
    let rust_label = filesystem::volume_label(rust_name);
    let rust_label_ok = !rust_label.is_null()
        && unsafe { core::ffi::CStr::from_ptr(rust_label).to_bytes() } == b"TESTVOL";
    if rust_mounted {
        probe_iso9660_files(logger, rust_name);
    }
    let rust_removed = filesystem::unmount(rust_name);
    let rust_label_cleared = filesystem::volume_label(rust_name).is_null();
    logger.note_i32("Rust filesystem ISO mount", rust_mounted as i32);
    logger.note_i32("Rust filesystem ISO volume label", rust_label_ok as i32);
    logger.note_i32("Rust filesystem ISO unmount", rust_removed as i32);
    logger.note_i32(
        "Rust filesystem ISO label cleared",
        rust_label_cleared as i32,
    );
    logger.record("Rust filesystem ISO mount", rust_mounted);
    logger.record("Rust filesystem ISO volume label", rust_label_ok);
    logger.record("Rust filesystem ISO unmount", rust_removed);
    logger.record("Rust filesystem ISO cleanup", rust_label_cleared);
    logger.record(
        "ISO tail path table mounts without out-of-volume requests",
        crate::iso_tail_fixture::run().passed(),
    );
    probe_isfs_uninitialized(logger);
    probe_isfs_successful_file_cycle(logger);
}

fn isfs_file_contents_after_reopen(path: &core::ffi::CStr, expected: &[u8]) -> bool {
    if expected.len() > 32 {
        return false;
    }
    let Ok(file) = filesystem::open(path, filesystem::ISFS_OPEN_READ) else {
        return false;
    };
    let mut bytes = AlignedIsfsBytes([0; 32]);
    let read = file.read(&mut bytes.0[..expected.len()]);
    let close = file.close();
    read == Ok(expected.len())
        && &bytes.0[..expected.len()] == expected
        && close == filesystem::ISFS_OK
}

fn probe_isfs_successful_file_cycle(logger: &mut ProbeLogger) {
    logger.section("ISFS SUCCESSFUL FILE CYCLE");
    let directory = c"/tmp/ogc-rs-isfs-verify";
    let file_path = c"/tmp/ogc-rs-isfs-verify/file";
    let renamed_path = c"/tmp/ogc-rs-isfs-verify/renamed";
    let initialized = filesystem::initialize() == filesystem::ISFS_OK;
    let mut service_stats = filesystem::IsfsStats {
        a: u32::MAX,
        b: u32::MAX,
        c: u32::MAX,
        d: u32::MAX,
        e: u32::MAX,
        f: u32::MAX,
        g: u32::MAX,
    };
    let service_stats_result = if initialized {
        filesystem::get_stats(&mut service_stats)
    } else {
        filesystem::ISFS_EINVAL
    };
    logger.record(
        "ISFS get volume stats",
        service_stats_result == filesystem::ISFS_OK
            && service_stats
                != filesystem::IsfsStats {
                    a: u32::MAX,
                    b: u32::MAX,
                    c: u32::MAX,
                    d: u32::MAX,
                    e: u32::MAX,
                    f: u32::MAX,
                    g: u32::MAX,
                },
    );
    let directory_created =
        initialized && filesystem::create_dir(directory, 0, 3, 3, 3) == filesystem::ISFS_OK;
    logger.record("ISFS create test directory", directory_created);

    let file_created =
        directory_created && filesystem::create_file(file_path, 0, 3, 3, 3) == filesystem::ISFS_OK;
    logger.record("ISFS create test file", file_created);

    let mut aligned_write = AlignedIsfsBytes([0; 32]);
    aligned_write.0[..8].copy_from_slice(b"ISFS-rs!");
    let file = if file_created {
        filesystem::open(file_path, filesystem::ISFS_OPEN_RW).ok()
    } else {
        None
    };
    let write_result = file.as_ref().map_or(Err(filesystem::ISFS_EINVAL), |file| {
        file.write_all(&aligned_write.0[..8])
    });
    let seek_result = file
        .as_ref()
        .map_or(Err(filesystem::ISFS_EINVAL), |file| file.seek(0, 0));
    let mut aligned_read = AlignedIsfsBytes([0; 32]);
    let read_result = file.as_ref().map_or(Err(filesystem::ISFS_EINVAL), |file| {
        file.read(&mut aligned_read.0[..8])
    });
    let mut stats = AlignedFstats(filesystem::Fstats::default());
    let stats_result = file.as_ref().map_or(filesystem::ISFS_EINVAL, |file| {
        filesystem::get_file_stats(file, &mut stats.0)
    });
    let file_closed = file.is_none_or(|file| file.close() == filesystem::ISFS_OK);
    logger.record(
        "ISFS file write seek read stats and close",
        write_result == Ok(())
            && seek_result == Ok(0)
            && read_result == Ok(8)
            && aligned_read.0[..8] == *b"ISFS-rs!"
            && stats_result == filesystem::ISFS_OK
            && stats.0
                == filesystem::Fstats {
                    file_length: 8,
                    file_pos: 8,
                }
            && file_closed,
    );
    logger.record(
        "ISFS sync file data persists after close and reopen",
        file_created && file_closed && isfs_file_contents_after_reopen(file_path, b"ISFS-rs!"),
    );

    let mut owner_id = u32::MAX;
    let mut group_id = u16::MAX;
    let mut attributes = u8::MAX;
    let mut owner_perm = u8::MAX;
    let mut group_perm = u8::MAX;
    let mut other_perm = u8::MAX;
    let get_attr_result = if file_created {
        filesystem::get_attr(
            file_path,
            &mut owner_id,
            &mut group_id,
            &mut attributes,
            &mut owner_perm,
            &mut group_perm,
            &mut other_perm,
        )
    } else {
        filesystem::ISFS_EINVAL
    };
    let set_attr_result = if get_attr_result == filesystem::ISFS_OK {
        filesystem::set_attr(file_path, owner_id, group_id, attributes, 3, 1, 1)
    } else {
        filesystem::ISFS_EINVAL
    };
    let mut changed_owner_id = u32::MAX;
    let mut changed_group_id = u16::MAX;
    let mut changed_attributes = u8::MAX;
    let mut changed_owner_perm = u8::MAX;
    let mut changed_group_perm = u8::MAX;
    let mut changed_other_perm = u8::MAX;
    let changed_attr_result = if set_attr_result == filesystem::ISFS_OK {
        filesystem::get_attr(
            file_path,
            &mut changed_owner_id,
            &mut changed_group_id,
            &mut changed_attributes,
            &mut changed_owner_perm,
            &mut changed_group_perm,
            &mut changed_other_perm,
        )
    } else {
        filesystem::ISFS_EINVAL
    };
    let mut usage_blocks = u32::MAX;
    let mut usage_inodes = u32::MAX;
    let usage_result = if directory_created {
        filesystem::get_usage(directory, &mut usage_blocks, &mut usage_inodes)
    } else {
        filesystem::ISFS_EINVAL
    };
    logger.record(
        "ISFS get set get attributes and usage",
        get_attr_result == filesystem::ISFS_OK
            && set_attr_result == filesystem::ISFS_OK
            && changed_attr_result == filesystem::ISFS_OK
            && changed_owner_id == owner_id
            && changed_group_id == group_id
            && changed_attributes == attributes
            && changed_owner_perm == 3
            && changed_group_perm == 1
            && changed_other_perm == 1
            && usage_result == filesystem::ISFS_OK
            && usage_blocks != u32::MAX
            && usage_inodes != u32::MAX,
    );

    let mut directory_count = 4;
    let mut directory_names = AlignedIsfsBytes([0; 32 * 4]);
    let read_dir_result = if directory_created {
        filesystem::read_dir(
            directory,
            Some(&mut directory_names.0),
            &mut directory_count,
        )
    } else {
        filesystem::ISFS_EINVAL
    };
    let entry_present = directory_names
        .0
        .split(|byte| *byte == 0)
        .any(|entry| entry == b"file");
    logger.note_i32("ISFS successful readdir result", read_dir_result);
    logger.note_i32("ISFS successful readdir count", directory_count as i32);
    logger.note_i32("ISFS successful readdir file entry", entry_present as i32);
    logger.record(
        "ISFS read directory lists test file",
        read_dir_result == filesystem::ISFS_OK && directory_count > 0 && entry_present,
    );
    probe_isfs_async_file_cycle(directory, logger);
    probe_ipc_file_cycle(logger);
    probe_isfs_async_directory_cycle(directory, logger);
    probe_isfs_directory_rename_cycles(logger);
    probe_isfs_async_rename_cycle(logger);

    let rename_result = if file_created {
        filesystem::rename(file_path, renamed_path)
    } else {
        filesystem::ISFS_EINVAL
    };
    logger.note_i32("ISFS successful rename result", rename_result);
    logger.record(
        "ISFS sync rename result matches file state",
        file_created && isfs_rename_result_matches_paths(file_path, renamed_path, rename_result),
    );
    let renamed_open = if rename_result == filesystem::ISFS_OK {
        filesystem::open(renamed_path, filesystem::ISFS_OPEN_READ).ok()
    } else {
        None
    };
    let renamed_file_exists = renamed_open.is_some();
    let renamed_file_closed = renamed_open.is_none_or(|file| file.close() == filesystem::ISFS_OK);
    if rename_result == filesystem::ISFS_OK {
        logger.record(
            "ISFS open renamed file and close",
            renamed_file_exists && renamed_file_closed,
        );
    } else {
        logger.note("ISFS renamed-file reopen skipped because Dolphin rejected rename");
    }

    let rename_paths_removed = cleanup_isfs_rename_paths(file_path, renamed_path);
    let directory_delete_result = if directory_created {
        filesystem::delete(directory)
    } else {
        filesystem::ISFS_OK
    };
    let source_after_cleanup = filesystem::open(file_path, filesystem::ISFS_OPEN_READ);
    let destination_after_cleanup = filesystem::open(renamed_path, filesystem::ISFS_OPEN_READ);
    let mut deleted_directory_usage_a = u32::MAX;
    let mut deleted_directory_usage_b = u32::MAX;
    let deleted_directory_usage =
        if directory_delete_result == filesystem::ISFS_OK && directory_created {
            filesystem::get_usage(
                directory,
                &mut deleted_directory_usage_a,
                &mut deleted_directory_usage_b,
            )
        } else {
            filesystem::ISFS_EINVAL
        };
    logger.note_i32(
        "ISFS usage after directory delete result",
        deleted_directory_usage,
    );
    logger.record(
        "ISFS delete test file and directory",
        file_created && rename_paths_removed && directory_delete_result == filesystem::ISFS_OK,
    );
    logger.record(
        "ISFS file and directory are absent after delete",
        source_after_cleanup.is_err_and(|error| error == filesystem::ISFS_ENOENT)
            && destination_after_cleanup.is_err_and(|error| error == filesystem::ISFS_ENOENT)
            && deleted_directory_usage == filesystem::ISFS_ENOENT
            && deleted_directory_usage_a == u32::MAX
            && deleted_directory_usage_b == u32::MAX,
    );
    probe_isfs_format_apis(logger);
}

fn probe_isfs_format_apis(logger: &mut ProbeLogger) {
    logger.section("ISFS FORMAT API PROBE");
    if !cfg!(feature = "dolphin-automation") {
        logger.note("UNTESTED ISFS format: requires the runner's private Dolphin NAND");
        return;
    }
    let authorized = isfs_file_contents_after_reopen(
        c"/title/00000001/00000002/data/ogc-nand.ok",
        b"libogc-rs private Dolphin NAND",
    );
    logger.record(
        "ISFS format authorized by the private Dolphin NAND marker",
        authorized,
    );
    if !authorized {
        return;
    }
    let directory = c"/tmp/ogc-rs-format-verify";
    let marker = c"/tmp/ogc-rs-format-verify/marker";

    let initialized = filesystem::initialize() == filesystem::ISFS_OK;
    let directory_created =
        initialized && filesystem::create_dir(directory, 0, 3, 3, 3) == filesystem::ISFS_OK;
    let marker_created =
        directory_created && filesystem::create_file(marker, 0, 3, 3, 3) == filesystem::ISFS_OK;
    let (submission, completed, result) = if marker_created {
        run_isfs_async_and_wait_bounded(|| unsafe {
            filesystem::format_async(Some(isfs_probe_callback), core::ptr::null_mut())
        })
    } else {
        (-1, false, i32::MIN)
    };
    logger.note_i32("ISFS format_async submission result", submission);
    logger.note_i32("ISFS format_async callback result", result);
    let deinitialize = filesystem::deinitialize();
    let reinitialize = filesystem::initialize();
    let file_exists = isfs_file_exists(marker);
    let directory_exists = isfs_directory_exists(directory);
    logger.record(
        "ISFS format_async removes the marker file",
        file_exists == Some(false),
    );
    logger.record(
        "ISFS format_async removes the marker directory",
        directory_exists == Some(false),
    );
    logger.record(
        "ISFS format_async completes and removes marker state",
        marker_created
            && submission >= 0
            && completed
            && result == filesystem::ISFS_OK
            && deinitialize == filesystem::ISFS_OK
            && reinitialize == filesystem::ISFS_OK
            && file_exists == Some(false)
            && directory_exists == Some(false),
    );
    let cleanup = cleanup_isfs_test_tree(directory, marker);
    logger.record("ISFS format_async marker cleanup", cleanup);
    probe_isfs_format_sync(logger);
}

fn probe_isfs_format_sync(logger: &mut ProbeLogger) {
    logger.section("ISFS SYNCHRONOUS FORMAT PROBE");
    let temp_root = c"/tmp";
    let directory = c"/tmp/ogc-rs-format-sync-verify";
    let marker = c"/tmp/ogc-rs-format-sync-verify/marker";

    let initialize_result = filesystem::initialize();
    let temp_root_exists = if initialize_result == filesystem::ISFS_OK {
        isfs_directory_exists(temp_root)
    } else {
        None
    };
    let temp_root_ready = match temp_root_exists {
        Some(true) => true,
        Some(false) => filesystem::create_dir(temp_root, 0, 3, 3, 3) == filesystem::ISFS_OK,
        None => false,
    };
    let stale_state_removed = initialize_result == filesystem::ISFS_OK
        && temp_root_ready
        && cleanup_isfs_test_tree(directory, marker);
    let directory_result = if stale_state_removed {
        filesystem::create_dir(directory, 0, 3, 3, 3)
    } else {
        filesystem::ISFS_EINVAL
    };
    let directory_created = directory_result == filesystem::ISFS_OK;
    let marker_result = if directory_created {
        filesystem::create_file(marker, 0, 3, 3, 3)
    } else {
        filesystem::ISFS_EINVAL
    };
    let marker_created = marker_result == filesystem::ISFS_OK;
    let format_result = if marker_created {
        filesystem::format()
    } else {
        filesystem::ISFS_EINVAL
    };
    let deinitialize = filesystem::deinitialize();
    let reinitialize = filesystem::initialize();
    let file_exists = isfs_file_exists(marker);
    let directory_exists = isfs_directory_exists(directory);
    logger.note_i32(
        "ISFS synchronous format initialize result",
        initialize_result,
    );
    logger.record(
        "ISFS synchronous format prepares the temporary root",
        temp_root_ready,
    );
    logger.note_i32(
        "ISFS synchronous format marker directory result",
        directory_result,
    );
    logger.note_i32("ISFS synchronous format marker file result", marker_result);
    logger.note_i32("ISFS synchronous format result", format_result);
    logger.note_i32("ISFS synchronous format deinitialize result", deinitialize);
    logger.note_i32("ISFS synchronous format reinitialize result", reinitialize);
    logger.record(
        "ISFS synchronous format creates isolated marker state",
        initialize_result == filesystem::ISFS_OK
            && stale_state_removed
            && directory_created
            && marker_created,
    );
    logger.record(
        "ISFS synchronous format clears marker state after service restart",
        format_result == filesystem::ISFS_OK
            && deinitialize == filesystem::ISFS_OK
            && reinitialize == filesystem::ISFS_OK
            && file_exists == Some(false)
            && directory_exists == Some(false),
    );
    let cleanup = reinitialize == filesystem::ISFS_OK && cleanup_isfs_test_tree(directory, marker);
    logger.record("ISFS synchronous format cleanup succeeds", cleanup);
}

fn probe_isfs_async_file_cycle(directory: &core::ffi::CStr, logger: &mut ProbeLogger) {
    logger.section("ISFS ASYNC FILE CYCLE");
    let path = c"/tmp/ogc-rs-isfs-verify/async-file";
    let (create_submit, create_result) = run_isfs_async_and_wait(|| unsafe {
        filesystem::create_file_async(
            path,
            0,
            3,
            3,
            3,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    });
    logger.record(
        "ISFS create_file_async completes successfully",
        create_submit >= 0 && create_result == filesystem::ISFS_OK,
    );

    let (open_submit, open_result) = if create_result == filesystem::ISFS_OK {
        run_isfs_async_and_wait(|| unsafe {
            filesystem::open_async(
                path,
                filesystem::ISFS_OPEN_RW,
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        })
    } else {
        (-1, i32::MIN)
    };
    let mut file =
        (open_submit >= 0 && open_result >= 0).then(|| filesystem::IsfsFile::from_raw(open_result));
    logger.record("ISFS open_async returns an open descriptor", file.is_some());

    let mut write_buffer = AlignedIsfsBytes([0; 32]);
    write_buffer.0[..8].copy_from_slice(b"async-rs");
    let (write_submit, write_result) = if let Some(file) = file.as_ref() {
        run_isfs_async_and_wait(|| unsafe {
            file.write_async(
                &write_buffer.0[..8],
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        })
    } else {
        (-1, i32::MIN)
    };
    let (seek_submit, seek_result) = if let Some(file) = file.as_ref() {
        run_isfs_async_and_wait(|| unsafe {
            file.seek_async(0, 0, Some(isfs_probe_callback), core::ptr::null_mut())
        })
    } else {
        (-1, i32::MIN)
    };
    let mut read_buffer = AlignedIsfsBytes([0; 32]);
    let (read_submit, read_result) = if let Some(file) = file.as_ref() {
        run_isfs_async_and_wait(|| unsafe {
            file.read_async(
                &mut read_buffer.0[..8],
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        })
    } else {
        (-1, i32::MIN)
    };
    let mut stats = AlignedFstats(filesystem::Fstats::default());
    let (stats_submit, stats_result) = if let Some(file) = file.as_ref() {
        run_isfs_async_and_wait(|| unsafe {
            file.get_stats_async(
                &mut stats.0,
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        })
    } else {
        (-1, i32::MIN)
    };
    logger.record(
        "ISFS async write seek read and file stats",
        write_submit >= 0
            && write_result == 8
            && seek_submit >= 0
            && seek_result == 0
            && read_submit >= 0
            && read_result == 8
            && read_buffer.0[..8] == *b"async-rs"
            && stats_submit >= 0
            && stats_result == filesystem::ISFS_OK
            && stats.0
                == filesystem::Fstats {
                    file_length: 8,
                    file_pos: 8,
                },
    );

    let mut owner_id = u32::MAX;
    let mut group_id = u16::MAX;
    let mut attributes = u8::MAX;
    let mut owner_perm = u8::MAX;
    let mut group_perm = u8::MAX;
    let mut other_perm = u8::MAX;
    let (get_attr_submit, get_attr_result) = run_isfs_async_and_wait(|| unsafe {
        filesystem::get_attr_async(
            path,
            filesystem::FsAttributeOutputs {
                owner_id: &mut owner_id,
                group_id: &mut group_id,
                attributes: &mut attributes,
                owner_perm: &mut owner_perm,
                group_perm: &mut group_perm,
                other_perm: &mut other_perm,
            },
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    });
    let (set_attr_submit, set_attr_result) = if get_attr_result == filesystem::ISFS_OK {
        run_isfs_async_and_wait(|| unsafe {
            filesystem::set_attr_async(
                path,
                filesystem::FsAttributes {
                    owner_id,
                    group_id,
                    attributes,
                    owner_perm: 3,
                    group_perm: 1,
                    other_perm: 1,
                },
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        })
    } else {
        (-1, i32::MIN)
    };
    let mut changed_owner_id = u32::MAX;
    let mut changed_group_id = u16::MAX;
    let mut changed_attributes = u8::MAX;
    let mut changed_owner_perm = u8::MAX;
    let mut changed_group_perm = u8::MAX;
    let mut changed_other_perm = u8::MAX;
    let (changed_attr_submit, changed_attr_result) = if set_attr_result == filesystem::ISFS_OK {
        run_isfs_async_and_wait(|| unsafe {
            filesystem::get_attr_async(
                path,
                filesystem::FsAttributeOutputs {
                    owner_id: &mut changed_owner_id,
                    group_id: &mut changed_group_id,
                    attributes: &mut changed_attributes,
                    owner_perm: &mut changed_owner_perm,
                    group_perm: &mut changed_group_perm,
                    other_perm: &mut changed_other_perm,
                },
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        })
    } else {
        (-1, i32::MIN)
    };

    let mut usage_a = u32::MAX;
    let mut usage_b = u32::MAX;
    let (usage_submit, usage_result) = run_isfs_async_and_wait(|| unsafe {
        filesystem::get_usage_async(
            directory,
            &mut usage_a,
            &mut usage_b,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    });
    let mut num = 4;
    let mut names = AlignedIsfsBytes([0; 32 * 4]);
    let (readdir_submit, readdir_result) = run_isfs_async_and_wait(|| unsafe {
        filesystem::read_dir_async(
            directory,
            Some(&mut names.0),
            &mut num,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    });
    let async_entry_present = names
        .0
        .split(|byte| *byte == 0)
        .any(|entry| entry == b"async-file");
    logger.record(
        "ISFS async attributes usage and directory listing",
        get_attr_submit >= 0
            && get_attr_result == filesystem::ISFS_OK
            && set_attr_submit >= 0
            && set_attr_result == filesystem::ISFS_OK
            && changed_attr_submit >= 0
            && changed_attr_result == filesystem::ISFS_OK
            && changed_owner_id == owner_id
            && changed_group_id == group_id
            && changed_attributes == attributes
            && changed_owner_perm == 3
            && changed_group_perm == 1
            && changed_other_perm == 1
            && usage_submit >= 0
            && usage_result == filesystem::ISFS_OK
            && usage_a != u32::MAX
            && usage_b != u32::MAX
            && readdir_submit >= 0
            && readdir_result == filesystem::ISFS_OK
            && num > 0
            && async_entry_present,
    );

    let mut closed = false;
    if let Some(file) = file.take() {
        let (close_submit, close_result) = run_isfs_async_and_wait(|| unsafe {
            file.close_async(Some(isfs_probe_callback), core::ptr::null_mut())
        });
        closed = close_submit >= 0 && close_result == filesystem::ISFS_OK;
    }
    logger.record(
        "ISFS async file data persists after close and reopen",
        closed && isfs_file_contents_after_reopen(path, b"async-rs"),
    );
    let (delete_submit, delete_result) = run_isfs_async_and_wait(|| unsafe {
        filesystem::delete_async(path, Some(isfs_probe_callback), core::ptr::null_mut())
    });
    let deleted_file_open = filesystem::open(path, filesystem::ISFS_OPEN_READ);
    logger.record(
        "ISFS async close delete and cleanup",
        closed
            && delete_submit >= 0
            && delete_result == filesystem::ISFS_OK
            && deleted_file_open.is_err_and(|error| error == filesystem::ISFS_ENOENT),
    );
}

fn probe_ipc_file_cycle(logger: &mut ProbeLogger) {
    use ogc_ipc as ipc;

    logger.report_step("IPC synchronous and asynchronous file cycle");
    let path = c"/tmp/ogc-rs-isfs-verify/ipc";
    let created = filesystem::create_file(path, 0, 3, 3, 3) == filesystem::ISFS_OK;
    let file = if created {
        ipc::open_file(path, ipc::IPC_OPEN_RW).ok()
    } else {
        None
    };
    let Some(file) = file else {
        for label in [
            "IPC write persists bytes",
            "IPC exact write persists bytes",
            "IPC async write completes and persists",
            "IPC async seek selects offset",
            "IPC async read returns bytes",
            "IPC async close completes and persists",
        ] {
            logger.record(label, false);
        }
        if created {
            logger.record(
                "IPC test file cleanup",
                filesystem::delete(path) == filesystem::ISFS_OK,
            );
        }
        return;
    };
    let raw = file.raw();
    let first = AlignedIsfsBytes([0x13; 32]);
    let second = AlignedIsfsBytes([0x57; 32]);
    let third = AlignedIsfsBytes([0xa9; 32]);
    let c_write = unsafe { ipc::IOS_Write(raw, first.0.as_ptr().cast(), first.0.len() as i32) }
        == first.0.len() as i32;
    let c_seek = ipc::IOS_Seek(raw, 0, 0) == 0;
    let mut c_read = AlignedIsfsBytes([0; 32]);
    let c_read_ok =
        unsafe { ipc::IOS_Read(raw, c_read.0.as_mut_ptr().cast(), c_read.0.len() as i32) }
            == c_read.0.len() as i32
            && c_read.0 == first.0;
    let reset = ipc::IOS_Seek(raw, 0, 0) == 0;
    let write = c_write && c_seek && c_read_ok && reset && file.write(&first.0) == Ok(32);
    let exact = file.write_exact(&second.0) == Ok(());
    // SAFETY: The buffer and callback remain valid until completion.
    let (write_submit, write_result) = run_isfs_async_and_wait(|| unsafe {
        ipc::IOS_WriteAsync(
            raw,
            third.0.as_ptr().cast(),
            third.0.len() as i32,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    });
    let (seek_submit, seek_result) = run_isfs_async_and_wait(|| unsafe {
        ipc::IOS_SeekAsync(raw, 32, 0, Some(isfs_probe_callback), core::ptr::null_mut())
    });
    let mut read = AlignedIsfsBytes([0; 32]);
    let (read_submit, read_result) = run_isfs_async_and_wait(|| unsafe {
        ipc::IOS_ReadAsync(
            raw,
            read.0.as_mut_ptr().cast(),
            read.0.len() as i32,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    });
    let (close_submit, close_result) = run_isfs_async_and_wait(|| unsafe {
        ipc::IOS_CloseAsync(raw, Some(isfs_probe_callback), core::ptr::null_mut())
    });
    let close_ok = close_submit >= 0 && close_result == 0;
    let fallback_close = close_ok || ipc::FileDescriptor::new(raw).close().is_ok();
    let (rust_close_submit, rust_close_result) = run_isfs_async_and_wait(|| {
        let Ok(file) = ipc::open_file(path, ipc::IPC_OPEN_RW) else {
            return ipc::IPC_EINVAL;
        };
        // SAFETY: The callback uses static atomics and remains valid until completion.
        unsafe { file.close_async(Some(isfs_probe_callback), core::ptr::null_mut()) }
    });

    let mut persisted = AlignedIsfsBytes([0; 96]);
    let reopened = filesystem::open(path, filesystem::ISFS_OPEN_READ);
    let persisted_ok = if let Ok(reopened) = reopened {
        let result = reopened.read(&mut persisted.0) == Ok(96);
        let closed = reopened.close() == filesystem::ISFS_OK;
        result && closed
    } else {
        false
    };
    let fourth = AlignedIsfsBytes([0xc3; 32]);
    let mut rust_read = AlignedIsfsBytes([0; 32]);
    let (rust_write_submit, rust_write_result, rust_seek_end) =
        if let Ok(file) = ipc::open_file(path, ipc::IPC_OPEN_RW) {
            let seek_end = file.seek(0, 2) == Ok(96);
            let (write_submit, write_result) = run_isfs_async_and_wait(|| unsafe {
                file.write_async(&fourth.0, Some(isfs_probe_callback), core::ptr::null_mut())
            });
            let closed = file.close().is_ok();
            (write_submit, write_result, seek_end && closed)
        } else {
            (ipc::IPC_EINVAL, ipc::IPC_EINVAL, false)
        };
    let rust_read_result = if let Ok(file) = ipc::open_file(path, ipc::IPC_OPEN_READ) {
        let (seek_submit, seek_result) = run_isfs_async_and_wait(|| unsafe {
            file.seek_async(96, 0, Some(isfs_probe_callback), core::ptr::null_mut())
        });
        let (read_async_submit, read_async_result) = run_isfs_async_and_wait(|| unsafe {
            file.read_async(
                &mut rust_read.0,
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        });
        let close_result = run_isfs_async_and_wait(|| unsafe {
            file.close_async(Some(isfs_probe_callback), core::ptr::null_mut())
        });
        seek_submit >= 0
            && seek_result == 96
            && read_async_submit >= 0
            && read_async_result == 32
            && rust_read.0 == fourth.0
            && close_result.0 >= 0
            && close_result.1 == 0
    } else {
        false
    };
    logger.record(
        "IPC Rust asynchronous file methods remain covered beside the C ABI",
        rust_seek_end && rust_write_submit >= 0 && rust_write_result == 32 && rust_read_result,
    );
    logger.record(
        "IPC write persists bytes",
        write && persisted_ok && persisted.0[..32] == first.0,
    );
    logger.record(
        "IPC exact write persists bytes",
        exact && persisted_ok && persisted.0[32..64] == second.0,
    );
    logger.record(
        "IPC async write completes and persists",
        write_submit >= 0 && write_result == 32 && persisted_ok && persisted.0[64..] == third.0,
    );
    logger.record(
        "IPC async seek selects offset",
        seek_submit >= 0 && seek_result == 32 && read_result == 32 && read.0 == second.0,
    );
    logger.record(
        "IPC async read returns bytes",
        read_submit >= 0 && read_result == 32 && read.0 == second.0,
    );
    logger.record(
        "IPC async close completes and persists",
        close_ok && persisted_ok && rust_close_submit >= 0 && rust_close_result == 0,
    );
    let deleted = filesystem::delete(path) == filesystem::ISFS_OK;
    logger.record("IPC test file cleanup", fallback_close && deleted);
}

fn probe_isfs_async_directory_cycle(directory: &core::ffi::CStr, logger: &mut ProbeLogger) {
    logger.section("ISFS ASYNC DIRECTORY CYCLE");
    let path = c"/tmp/ogc-rs-isfs-verify/async-dir";
    let mut stats = filesystem::IsfsStats {
        a: u32::MAX,
        b: u32::MAX,
        c: u32::MAX,
        d: u32::MAX,
        e: u32::MAX,
        f: u32::MAX,
        g: u32::MAX,
    };
    let (stats_submit, stats_result) = run_isfs_async_and_wait(|| unsafe {
        filesystem::get_stats_async(&mut stats, Some(isfs_probe_callback), core::ptr::null_mut())
    });
    logger.record(
        "ISFS get_stats_async returns service stats",
        stats_submit >= 0
            && stats_result == filesystem::ISFS_OK
            && stats
                != filesystem::IsfsStats {
                    a: u32::MAX,
                    b: u32::MAX,
                    c: u32::MAX,
                    d: u32::MAX,
                    e: u32::MAX,
                    f: u32::MAX,
                    g: u32::MAX,
                },
    );

    let (create_submit, create_result) = run_isfs_async_and_wait(|| unsafe {
        filesystem::create_dir_async(
            path,
            0,
            3,
            3,
            3,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    });
    let mut usage_a = u32::MAX;
    let mut usage_b = u32::MAX;
    let (usage_submit, usage_result) = if create_result == filesystem::ISFS_OK {
        run_isfs_async_and_wait(|| unsafe {
            filesystem::get_usage_async(
                path,
                &mut usage_a,
                &mut usage_b,
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        })
    } else {
        (-1, i32::MIN)
    };

    let mut count = 8;
    let mut names = AlignedIsfsBytes([0; 32 * 8]);
    let (read_dir_submit, read_dir_result) = run_isfs_async_and_wait(|| unsafe {
        filesystem::read_dir_async(
            directory,
            Some(&mut names.0),
            &mut count,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    });
    let directory_entry_present = names
        .0
        .split(|byte| *byte == 0)
        .any(|entry| entry == b"async-dir");
    logger.record(
        "ISFS create_dir_async usage and read_dir_async",
        create_submit >= 0
            && create_result == filesystem::ISFS_OK
            && usage_submit >= 0
            && usage_result == filesystem::ISFS_OK
            && usage_a != u32::MAX
            && usage_b != u32::MAX
            && read_dir_submit >= 0
            && read_dir_result == filesystem::ISFS_OK
            && count > 0
            && directory_entry_present,
    );

    let (delete_submit, delete_result) = if create_result == filesystem::ISFS_OK {
        run_isfs_async_and_wait(|| unsafe {
            filesystem::delete_async(path, Some(isfs_probe_callback), core::ptr::null_mut())
        })
    } else {
        (-1, i32::MIN)
    };
    let mut absent_usage_a = u32::MAX;
    let mut absent_usage_b = u32::MAX;
    let (absent_usage_submit, absent_usage_result) = if delete_result == filesystem::ISFS_OK {
        run_isfs_async_and_wait(|| unsafe {
            filesystem::get_usage_async(
                path,
                &mut absent_usage_a,
                &mut absent_usage_b,
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        })
    } else {
        (-1, i32::MIN)
    };
    logger.record(
        "ISFS delete_async removes directory and preserves error outputs",
        delete_submit >= 0
            && delete_result == filesystem::ISFS_OK
            && absent_usage_submit >= 0
            && absent_usage_result == filesystem::ISFS_ENOENT
            && absent_usage_a == u32::MAX
            && absent_usage_b == u32::MAX,
    );
}

fn probe_isfs_async_rename_cycle(logger: &mut ProbeLogger) {
    logger.section("ISFS ASYNC RENAME CYCLE");
    let source = c"/tmp/ogc-rs-isfs-verify/async-rename-source";
    let destination = c"/tmp/ogc-rs-isfs-verify/async-rename-destination";
    let source_created = filesystem::create_file(source, 0, 3, 3, 3) == filesystem::ISFS_OK;
    let (rename_submit, rename_result) = if source_created {
        run_isfs_async_and_wait(|| unsafe {
            filesystem::rename_async(
                source,
                destination,
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        })
    } else {
        (-1, i32::MIN)
    };
    logger.note_i32("ISFS rename_async callback result", rename_result);
    logger.record(
        "ISFS rename_async callback matches file state",
        source_created
            && rename_submit >= 0
            && isfs_rename_result_matches_paths(source, destination, rename_result),
    );
    logger.record(
        "ISFS async rename test files are cleaned up",
        cleanup_isfs_rename_paths(source, destination),
    );
}

fn probe_isfs_directory_rename_cycles(logger: &mut ProbeLogger) {
    logger.section("ISFS DIRECTORY RENAME CYCLES");
    let source = c"/tmp/ogc-rs-isfs-verify/rename-dir-source";
    let destination = c"/tmp/ogc-rs-isfs-verify/rename-dir-destination";
    let stale_cleanup = cleanup_isfs_directory_paths(source, destination);
    let create_result = if stale_cleanup {
        filesystem::create_dir(source, 0, 3, 3, 3)
    } else {
        filesystem::ISFS_EINVAL
    };
    let rename_result = if create_result == filesystem::ISFS_OK {
        filesystem::rename(source, destination)
    } else {
        filesystem::ISFS_EINVAL
    };
    let source_after_sync = isfs_directory_exists(source);
    let destination_after_sync = isfs_directory_exists(destination);
    logger.note_i32("ISFS sync directory rename result", rename_result);
    logger.record(
        "ISFS sync rename moves an empty directory",
        stale_cleanup
            && create_result == filesystem::ISFS_OK
            && rename_result == filesystem::ISFS_OK
            && source_after_sync == Some(false)
            && destination_after_sync == Some(true),
    );
    let sync_cleanup = cleanup_isfs_directory_paths(source, destination);
    logger.record(
        "ISFS sync directory rename cleanup removes both paths",
        sync_cleanup,
    );

    let async_source = c"/tmp/ogc-rs-isfs-verify/async-rename-dir-source";
    let async_destination = c"/tmp/ogc-rs-isfs-verify/async-rename-dir-destination";
    let async_stale_cleanup = cleanup_isfs_directory_paths(async_source, async_destination);
    let async_create_result = if async_stale_cleanup {
        filesystem::create_dir(async_source, 0, 3, 3, 3)
    } else {
        filesystem::ISFS_EINVAL
    };
    let (rename_submit, rename_result) = if async_create_result == filesystem::ISFS_OK {
        run_isfs_async_and_wait(|| unsafe {
            filesystem::rename_async(
                async_source,
                async_destination,
                Some(isfs_probe_callback),
                core::ptr::null_mut(),
            )
        })
    } else {
        (-1, i32::MIN)
    };
    let async_source_after = isfs_directory_exists(async_source);
    let async_destination_after = isfs_directory_exists(async_destination);
    logger.note_i32("ISFS async directory rename submit result", rename_submit);
    logger.note_i32("ISFS async directory rename callback result", rename_result);
    logger.record(
        "ISFS async rename completes and moves an empty directory",
        async_stale_cleanup
            && async_create_result == filesystem::ISFS_OK
            && rename_submit >= 0
            && rename_result == filesystem::ISFS_OK
            && async_source_after == Some(false)
            && async_destination_after == Some(true),
    );
    let async_cleanup = cleanup_isfs_directory_paths(async_source, async_destination);
    logger.record(
        "ISFS async directory rename cleanup removes both paths",
        async_cleanup,
    );
}

fn cleanup_isfs_directory_paths(source: &core::ffi::CStr, destination: &core::ffi::CStr) -> bool {
    let remove_path = |path: &core::ffi::CStr| match isfs_directory_exists(path) {
        Some(true) => filesystem::delete(path) == filesystem::ISFS_OK,
        Some(false) => true,
        None => false,
    };
    let source_removed = remove_path(source);
    let destination_removed = remove_path(destination);
    source_removed
        && destination_removed
        && isfs_directory_exists(source) == Some(false)
        && isfs_directory_exists(destination) == Some(false)
}

fn isfs_rename_result_matches_paths(
    source: &core::ffi::CStr,
    destination: &core::ffi::CStr,
    result: i32,
) -> bool {
    let source_open = filesystem::open(source, filesystem::ISFS_OPEN_READ);
    let destination_open = filesystem::open(destination, filesystem::ISFS_OPEN_READ);
    let source_exists = source_open.is_ok();
    let source_absent = source_open
        .as_ref()
        .is_err_and(|error| *error == filesystem::ISFS_ENOENT);
    let destination_exists = destination_open.is_ok();
    let destination_absent = destination_open
        .as_ref()
        .is_err_and(|error| *error == filesystem::ISFS_ENOENT);
    let source_closed = match source_open {
        Ok(file) => file.close() == filesystem::ISFS_OK,
        Err(error) => error == filesystem::ISFS_ENOENT,
    };
    let destination_closed = match destination_open {
        Ok(file) => file.close() == filesystem::ISFS_OK,
        Err(error) => error == filesystem::ISFS_ENOENT,
    };

    match result {
        filesystem::ISFS_OK => {
            source_absent && destination_exists && source_closed && destination_closed
        }
        filesystem::ISFS_EINVAL => {
            source_exists && destination_absent && source_closed && destination_closed
        }
        _ => false,
    }
}

fn cleanup_isfs_rename_paths(source: &core::ffi::CStr, destination: &core::ffi::CStr) -> bool {
    let remove_path =
        |path: &core::ffi::CStr| match filesystem::open(path, filesystem::ISFS_OPEN_READ) {
            Ok(file) => {
                let close_result = file.close();
                let delete_result = filesystem::delete(path);
                close_result == filesystem::ISFS_OK && delete_result == filesystem::ISFS_OK
            }
            Err(error) => error == filesystem::ISFS_ENOENT,
        };
    let source_removed = remove_path(source);
    let destination_removed = remove_path(destination);
    source_removed
        && destination_removed
        && filesystem::open(source, filesystem::ISFS_OPEN_READ)
            .is_err_and(|error| error == filesystem::ISFS_ENOENT)
        && filesystem::open(destination, filesystem::ISFS_OPEN_READ)
            .is_err_and(|error| error == filesystem::ISFS_ENOENT)
}

fn probe_iso9660_files(logger: &mut ProbeLogger, mount_name: &core::ffi::CStr) {
    let file_path = if mount_name.to_bytes() == b"iso_test" {
        c"iso_test:/HELLO.TXT"
    } else {
        c"isfs:/HELLO.TXT"
    };
    let convenience = sysbase::DeviceFile::open_read(file_path);
    let mut convenience_bytes = [0u8; 2];
    let convenience_ok = convenience.as_ref().is_some_and(|file| {
        file.read(&mut convenience_bytes) == Ok(2)
            && convenience_bytes == *b"he"
            && file.seek(1, sysbase::SEEK_SET) == Ok(1)
    });
    let convenience_closed = convenience.is_some_and(|file| file.close().is_ok());
    logger.record(
        "ISO9660 convenience open and seek work",
        convenience_ok && convenience_closed,
    );
    let device_found = sysbase::device_op_tab(file_path).is_some();
    let (file, open_error) = match sysbase::DeviceFile::open_checked(file_path, sysbase::O_RDONLY) {
        Ok(file) => (Some(file), 0),
        Err(error) => (None, error),
    };
    logger.note_i32("ISO9660 mounted device lookup", device_found as i32);
    logger.note_i32("ISO9660 file open error", open_error);
    let file_opened = file.is_some();
    let mut bytes = [0xA5; 8];
    let file_read = file
        .as_ref()
        .and_then(|file| file.read(&mut bytes).ok())
        .is_some_and(|count| count == 5 && bytes[..5] == *b"hello");
    let file_seek = file
        .as_ref()
        .and_then(|file| file.seek_off_t(1, sysbase::SEEK_SET).ok())
        == Some(1);
    let mut suffix = [0; 4];
    let file_seek_read = file
        .as_ref()
        .and_then(|file| file.read(&mut suffix).ok())
        .is_some_and(|count| count == 4 && suffix == *b"ello");
    let mut eof_bytes = [0xa5; 4];
    let eof_preserved = file
        .as_ref()
        .is_some_and(|file| file.read(&mut eof_bytes) == Ok(0) && eof_bytes == [0xa5; 4]);
    let write_rejected = file
        .as_ref()
        .is_some_and(|file| file.write_all(b"x") == Err(-sysbase::ENOTSUP));
    let file_closed = file.is_some_and(|file| file.close().is_ok());
    let missing_path = if mount_name.to_bytes() == b"iso_test" {
        c"iso_test:/MISSING.TXT"
    } else {
        c"isfs:/MISSING.TXT"
    };
    let missing_rejected = matches!(
        sysbase::DeviceFile::open_checked(missing_path, sysbase::O_RDONLY),
        Err(error) if error == -sysbase::ENOENT
    );

    let stat_fn = sysbase::device_op_tab(file_path).and_then(|tab| unsafe { (*tab).stat_r });
    let mut stat = sysbase::Stat::default();
    let stat_result = stat_fn.map_or(-1, |callback| unsafe {
        callback(
            sysbase::current_reent(),
            file_path.as_ptr(),
            (&mut stat as *mut sysbase::Stat).cast(),
        )
    });
    logger.note_i32("ISO9660 stat callback result", stat_result);
    let stat_ok = stat_result == 0
        && stat.st_ino == 22
        && stat.st_size == 5
        && stat.st_blocks == 1
        && stat.st_mode & 0o170000 == 0o100000;

    let root_path = if mount_name.to_bytes() == b"iso_test" {
        c"iso_test:/"
    } else {
        c"isfs:/"
    };
    let chdir_fn = sysbase::device_op_tab(root_path).and_then(|tab| unsafe { (*tab).chdir_r });
    let chdir_ok = chdir_fn.is_some_and(|callback| unsafe {
        callback(sysbase::current_reent(), root_path.as_ptr()) == 0
    });

    logger.record("ISO9660 mounted file opens", file_opened);
    logger.record("ISO9660 file read returns expected bytes", file_read);
    logger.record("ISO9660 file seek returns expected position", file_seek);
    logger.record(
        "ISO9660 read after seek returns expected bytes",
        file_seek_read,
    );
    logger.record("ISO9660 EOF preserves the output buffer", eof_preserved);
    logger.record("ISO9660 rejects writes to a mounted file", write_rejected);
    logger.record("ISO9660 missing file returns ENOENT", missing_rejected);
    logger.record("ISO9660 file close completes", file_closed);
    logger.record("ISO9660 stat reports file metadata", stat_ok);
    logger.record("ISO9660 chdir accepts the root directory", chdir_ok);
    let chdir_rejects_unreadable_directory = chdir_fn.is_some_and(|callback| {
        use core::sync::atomic::Ordering;
        let reent = sysbase::current_reent();
        ISO_CASE.store(5, Ordering::Relaxed);
        // SAFETY: reent is owned by this thread and root_path is NUL-terminated.
        let rejected = unsafe {
            sysbase::set_reent_errno(reent, 0);
            callback(reent, root_path.as_ptr()) == -1 && (*reent)._errno == sysbase::ENOENT
        };
        ISO_CASE.store(4, Ordering::Relaxed);
        // SAFETY: the same live mounted device and callback remain in scope.
        let recovered = unsafe { callback(reent, root_path.as_ptr()) == 0 };
        rejected && recovered
    });
    logger.record(
        "ISO9660 chdir rejects an unreadable root and recovers",
        chdir_rejects_unreadable_directory,
    );
    let stat_rejects_unreadable_directory = stat_fn.is_some_and(|callback| {
        use core::sync::atomic::Ordering;
        let reent = sysbase::current_reent();
        let mut info = sysbase::Stat {
            st_ino: 0xfeed,
            ..sysbase::Stat::default()
        };
        let out = (&mut info as *mut sysbase::Stat).cast();
        ISO_CASE.store(5, Ordering::Relaxed);
        // SAFETY: The mount and callback are live; the path and output are valid.
        let rejected = unsafe {
            sysbase::set_reent_errno(reent, 0);
            callback(reent, root_path.as_ptr(), out) == -1
                && (*reent)._errno == sysbase::ENOENT
                && info.st_ino == 0xfeed
        };
        ISO_CASE.store(4, Ordering::Relaxed);
        // SAFETY: The same mount and writable output remain live after recovery.
        let recovered = unsafe { callback(reent, root_path.as_ptr(), out) } == 0;
        rejected && recovered && info.st_ino == 21 && info.st_mode & 0o170000 == 0o040000
    });
    logger.record(
        "ISO9660 stat leaves output unchanged for an unreadable directory",
        stat_rejects_unreadable_directory,
    );
}

fn probe_isfs_uninitialized(logger: &mut ProbeLogger) {
    logger.section("ISFS INVALID-STATE API PROBE");

    // The probe logger can hold a file handle, but it does not use the shared
    // /dev/fs service descriptor. Close that descriptor to exercise safe
    // pre-initialization results without issuing an IOS write operation.
    let init_before_deinit = filesystem::initialize();
    let mut owner = 31;
    let mut group = 32;
    let mut attributes = 33;
    let mut owner_perm = 34;
    let mut group_perm = 35;
    let mut other_perm = 36;
    let mut long_path_bytes = [b'P'; 65];
    long_path_bytes[64] = 0;
    let long_path = core::ffi::CStr::from_bytes_with_nul(&long_path_bytes)
        .expect("fixed overlong ISFS path is NUL terminated");
    let mut long_path_count = 41;
    let long_read_dir = filesystem::read_dir(long_path, None, &mut long_path_count);
    let long_create_dir = filesystem::create_dir(long_path, 0, 0, 0, 0);
    let long_create_file = filesystem::create_file(long_path, 0, 0, 0, 0);
    let long_get_attr = filesystem::get_attr(
        long_path,
        &mut owner,
        &mut group,
        &mut attributes,
        &mut owner_perm,
        &mut group_perm,
        &mut other_perm,
    );
    let long_set_attr = filesystem::set_attr(long_path, 0, 0, 0, 0, 0, 0);
    let mut long_usage_a = 42;
    let mut long_usage_b = 43;
    let long_get_usage = filesystem::get_usage(long_path, &mut long_usage_a, &mut long_usage_b);
    let long_delete = filesystem::delete(long_path);
    let long_rename_old = filesystem::rename(long_path, c"/tmp/short");
    let long_rename_new = filesystem::rename(c"/tmp/short", long_path);
    let long_open = filesystem::open(long_path, filesystem::ISFS_OPEN_READ);

    reset_isfs_callback();
    // SAFETY: every call must reject the overlong path before IOS submission.
    let long_read_dir_async = unsafe {
        filesystem::read_dir_async(
            long_path,
            None,
            &mut long_path_count,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    };
    let long_create_dir_async = unsafe {
        filesystem::create_dir_async(
            long_path,
            0,
            0,
            0,
            0,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    };
    let long_create_file_async = unsafe {
        filesystem::create_file_async(
            long_path,
            0,
            0,
            0,
            0,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    };
    let long_get_attr_async = unsafe {
        filesystem::get_attr_async(
            long_path,
            filesystem::FsAttributeOutputs {
                owner_id: &mut owner,
                group_id: &mut group,
                attributes: &mut attributes,
                owner_perm: &mut owner_perm,
                group_perm: &mut group_perm,
                other_perm: &mut other_perm,
            },
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    };
    let long_set_attr_async = unsafe {
        filesystem::set_attr_async(
            long_path,
            filesystem::FsAttributes::default(),
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    };
    let long_get_usage_async = unsafe {
        filesystem::get_usage_async(
            long_path,
            &mut long_usage_a,
            &mut long_usage_b,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    };
    let long_delete_async = unsafe {
        filesystem::delete_async(long_path, Some(isfs_probe_callback), core::ptr::null_mut())
    };
    let long_rename_old_async = unsafe {
        filesystem::rename_async(
            long_path,
            c"/tmp/short",
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    };
    let long_rename_new_async = unsafe {
        filesystem::rename_async(
            c"/tmp/short",
            long_path,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    };
    let long_open_async = unsafe {
        filesystem::open_async(
            long_path,
            filesystem::ISFS_OPEN_READ,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    };
    let long_path_async_callback_not_called = !ISFS_CALLBACK_DONE.load(Ordering::Acquire)
        && ISFS_CALLBACK_RESULT.load(Ordering::Acquire) == i32::MIN;
    logger.record(
        "ISFS sync path APIs reject overlong paths and preserve outputs",
        [
            long_read_dir,
            long_create_dir,
            long_create_file,
            long_get_attr,
            long_set_attr,
            long_get_usage,
            long_delete,
            long_rename_old,
            long_rename_new,
        ]
        .iter()
        .all(|result| *result == filesystem::ISFS_EINVAL)
            && matches!(long_open, Err(filesystem::ISFS_EINVAL))
            && long_path_count == 41
            && long_usage_a == 42
            && long_usage_b == 43
            && owner == 31
            && group == 32
            && attributes == 33
            && owner_perm == 34
            && group_perm == 35
            && other_perm == 36,
    );
    logger.record(
        "ISFS async path APIs reject overlong paths before callback",
        [
            long_read_dir_async,
            long_create_dir_async,
            long_create_file_async,
            long_get_attr_async,
            long_set_attr_async,
            long_get_usage_async,
            long_delete_async,
            long_rename_old_async,
            long_rename_new_async,
            long_open_async,
        ]
        .iter()
        .all(|result| *result == filesystem::ISFS_EINVAL)
            && long_path_async_callback_not_called
            && long_path_count == 41
            && long_usage_a == 42
            && long_usage_b == 43
            && owner == 31
            && group == 32
            && attributes == 33
            && owner_perm == 34
            && group_perm == 35
            && other_perm == 36,
    );
    let deinit = filesystem::deinitialize();
    let repeated_deinit = filesystem::deinitialize();

    let mut stats = filesystem::IsfsStats {
        a: 1,
        b: 2,
        c: 3,
        d: 4,
        e: 5,
        f: 6,
        g: 7,
    };
    let get_stats = filesystem::get_stats(&mut stats);
    reset_isfs_callback();
    // SAFETY: the initialized service is closed, so the call must return
    // before it can submit an IOS request or retain the output buffer.
    let get_stats_async = unsafe {
        filesystem::get_stats_async(&mut stats, Some(isfs_probe_callback), core::ptr::null_mut())
    };
    let get_stats_async_callback_not_called = !ISFS_CALLBACK_DONE.load(Ordering::Acquire)
        && ISFS_CALLBACK_RESULT.load(Ordering::Acquire) == i32::MIN;
    // SAFETY: the initialized service is closed, so this call returns before
    // it can submit the destructive format ioctl.
    let format_async = unsafe { filesystem::format_async(None, core::ptr::null_mut()) };
    let format = filesystem::format();

    let path = c"/tmp/libogc-fs-probe";
    let mut directory_count = 11;
    let read_dir = filesystem::read_dir(path, None, &mut directory_count);
    // SAFETY: the uninitialized service returns an error before submission.
    let read_dir_async = unsafe {
        filesystem::read_dir_async(
            path,
            None,
            &mut directory_count,
            None,
            core::ptr::null_mut(),
        )
    };
    let mut usage_a = 21;
    let mut usage_b = 22;
    let get_usage = filesystem::get_usage(path, &mut usage_a, &mut usage_b);
    // SAFETY: the uninitialized service returns an error before submission.
    let get_usage_async = unsafe {
        filesystem::get_usage_async(
            path,
            &mut usage_a,
            &mut usage_b,
            None,
            core::ptr::null_mut(),
        )
    };
    let create_dir = filesystem::create_dir(path, 0, 0, 0, 0);
    // SAFETY: the uninitialized service returns an error before submission.
    let create_dir_async =
        unsafe { filesystem::create_dir_async(path, 0, 0, 0, 0, None, core::ptr::null_mut()) };
    let create_file = filesystem::create_file(path, 0, 0, 0, 0);
    // SAFETY: the uninitialized service returns an error before submission.
    let create_file_async =
        unsafe { filesystem::create_file_async(path, 0, 0, 0, 0, None, core::ptr::null_mut()) };
    let delete = filesystem::delete(path);
    // SAFETY: the uninitialized service returns an error before submission.
    let delete_async = unsafe { filesystem::delete_async(path, None, core::ptr::null_mut()) };
    let rename = filesystem::rename(path, c"/tmp/libogc-fs-probe-renamed");
    // SAFETY: the uninitialized service returns an error before submission.
    let rename_async = unsafe {
        filesystem::rename_async(
            path,
            c"/tmp/libogc-fs-probe-renamed",
            None,
            core::ptr::null_mut(),
        )
    };

    let get_attr = filesystem::get_attr(
        path,
        &mut owner,
        &mut group,
        &mut attributes,
        &mut owner_perm,
        &mut group_perm,
        &mut other_perm,
    );
    // SAFETY: the uninitialized service returns an error before submission.
    let get_attr_async = unsafe {
        filesystem::get_attr_async(
            path,
            filesystem::FsAttributeOutputs {
                owner_id: &mut owner,
                group_id: &mut group,
                attributes: &mut attributes,
                owner_perm: &mut owner_perm,
                group_perm: &mut group_perm,
                other_perm: &mut other_perm,
            },
            None,
            core::ptr::null_mut(),
        )
    };
    let set_attr = filesystem::set_attr(path, 0, 0, 0, 0, 0, 0);
    // SAFETY: the uninitialized service returns an error before submission.
    let set_attr_async = unsafe {
        filesystem::set_attr_async(
            path,
            filesystem::FsAttributes::default(),
            None,
            core::ptr::null_mut(),
        )
    };

    let open = filesystem::open(path, filesystem::ISFS_OPEN_READ);
    // SAFETY: the uninitialized service returns before it submits an IOS open.
    let open_async = unsafe {
        filesystem::open_async(
            path,
            filesystem::ISFS_OPEN_READ,
            None,
            core::ptr::null_mut(),
        )
    };
    let file = filesystem::IsfsFile::from_raw(-1);
    let raw = file.raw();
    let empty_write = file.write(&[]);
    let empty_write_all = file.write_all(&[]);
    let empty_read = file.read(&mut []);
    // SAFETY: these empty slices hit validation errors before IOS submission.
    let empty_read_async = unsafe { file.read_async(&mut [], None, core::ptr::null_mut()) };
    // SAFETY: the empty slice hits validation before IOS submission.
    let empty_write_async = unsafe { file.write_async(&[], None, core::ptr::null_mut()) };
    let seek = file.seek(0, 0);
    reset_isfs_callback();
    // SAFETY: the callback uses atomics and remains valid until IOS completes.
    let seek_async =
        unsafe { file.seek_async(0, 0, Some(isfs_probe_callback), core::ptr::null_mut()) };
    let seek_async_done = wait_isfs_callback();
    let seek_async_result = ISFS_CALLBACK_RESULT.load(Ordering::Acquire);
    let mut file_stats = AlignedFstats(filesystem::Fstats::default());
    let get_file_stats = filesystem::get_file_stats(&file, &mut file_stats.0);
    reset_isfs_callback();
    // SAFETY: the callback uses atomics. The API owns its request context and
    // frees it after IOS reports the failed descriptor.
    let get_file_stats_async = unsafe {
        file.get_stats_async(
            &mut file_stats.0,
            Some(isfs_probe_callback),
            core::ptr::null_mut(),
        )
    };
    let get_file_stats_async_done = wait_isfs_callback();
    let get_file_stats_async_result = ISFS_CALLBACK_RESULT.load(Ordering::Acquire);
    // SAFETY: a negative raw descriptor is rejected by the ownership guard.
    let close_async = unsafe { file.close_async(None, core::ptr::null_mut()) };
    let close_invalid = filesystem::IsfsFile::from_raw(-1).close();

    let init = filesystem::initialize();
    logger.note_i32("ISFS deinitialize result", deinit);
    logger.note_i32("ISFS repeated deinitialize result", repeated_deinit);
    logger.note_i32("ISFS reinitialize result", init);
    logger.record(
        "ISFS service deinitialize and reinitialize",
        init_before_deinit == filesystem::ISFS_OK
            && deinit == filesystem::ISFS_OK
            && repeated_deinit == filesystem::ISFS_EINVAL
            && init == filesystem::ISFS_OK,
    );
    logger.record(
        "ISFS uninitialized synchronous APIs reject and preserve outputs",
        [
            get_stats,
            format,
            read_dir,
            get_usage,
            create_dir,
            create_file,
            delete,
            rename,
            get_attr,
            set_attr,
        ]
        .iter()
        .all(|result| *result == filesystem::ISFS_EINVAL)
            && stats
                == filesystem::IsfsStats {
                    a: 1,
                    b: 2,
                    c: 3,
                    d: 4,
                    e: 5,
                    f: 6,
                    g: 7,
                }
            && directory_count == 11
            && usage_a == 21
            && usage_b == 22
            && owner == 31
            && group == 32
            && attributes == 33
            && owner_perm == 34
            && group_perm == 35
            && other_perm == 36
            && matches!(open, Err(filesystem::ISFS_EINVAL))
            && seek.is_err()
            && get_file_stats < 0
            && close_invalid == filesystem::ISFS_OK,
    );
    logger.record(
        "ISFS get_stats_async rejects a closed service and preserves output",
        get_stats_async == filesystem::ISFS_EINVAL
            && get_stats_async_callback_not_called
            && stats
                == filesystem::IsfsStats {
                    a: 1,
                    b: 2,
                    c: 3,
                    d: 4,
                    e: 5,
                    f: 6,
                    g: 7,
                },
    );
    logger.record(
        "ISFS uninitialized async APIs reject without destructive submission",
        [
            format_async,
            read_dir_async,
            get_usage_async,
            create_dir_async,
            create_file_async,
            delete_async,
            rename_async,
            get_attr_async,
            set_attr_async,
            open_async,
        ]
        .iter()
        .all(|result| *result == filesystem::ISFS_EINVAL)
            && close_async == filesystem::ISFS_OK
            && raw == -1
            && empty_write == Err(filesystem::ISFS_EINVAL)
            && empty_write_all == Err(filesystem::ISFS_EINVAL)
            && empty_read == Err(filesystem::ISFS_EINVAL)
            && empty_read_async == filesystem::ISFS_EINVAL
            && empty_write_async == filesystem::ISFS_EINVAL
            && seek_async >= 0
            && seek_async_done
            && seek_async_result < 0
            && get_file_stats_async >= 0
            && get_file_stats_async_done
            && get_file_stats_async_result < 0,
    );
}

#[repr(align(32))]
struct AlignedFstats(filesystem::Fstats);

#[repr(align(32))]
struct AlignedIsfsBytes<const N: usize>([u8; N]);

fn probe_socket_address_layout(logger: &mut ProbeLogger) {
    use network::SocketAddress;
    use ogc_network as network;

    let mut address = network::Sockaddr::default();
    let mut ipv4 = network::SockaddrIn::default();
    let address_ptr = core::ptr::addr_of_mut!(address).cast::<u8>();
    let ipv4_ptr = core::ptr::addr_of_mut!(ipv4).cast::<u8>();
    logger.record(
        "socket address pointers address their original values",
        address.as_sockaddr_mut_ptr().cast::<u8>() == address_ptr
            && ipv4.as_sockaddr_mut_ptr().cast::<u8>() == ipv4_ptr,
    );
    logger.record(
        "socket address ABI lengths are sixteen bytes",
        network::Sockaddr::socket_address_len() == 16
            && network::SockaddrIn::socket_address_len() == 16,
    );
}
