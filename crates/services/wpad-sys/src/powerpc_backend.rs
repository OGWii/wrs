extern crate alloc;

use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};

use ogc_bt_sync::{self as bt};
use ogc_conf as conf;
use ogc_ipc::poll as ipc_poll;
use ogc_lwp_driver as lwp;
use wiiuse_rs::{
    AckCompletion, BalanceBoardCalibration, CommandEnqueue, CommandTag, ExpansionSetup,
    ExpansionSetupAction, HandshakeAction, InitialHandshake, InitialHandshakeError,
    NunchukCalibration, RemoteStatusReport, StatusReporting, WII_COMMAND_MAX_BYTES,
    WiiCommandQueue, encode_wii_read_command, encode_wii_write_command,
};

use crate::{
    Accel, Vec3w, WPAD_CHAN_ALL, WPAD_CONNECTED, WPAD_DATA_EXPANSION, WPAD_DATA_STATE,
    WPAD_ERR_BAD_CHANNEL, WPAD_ERR_BADCONF, WPAD_ERR_BADVALUE, WPAD_ERR_NO_CONTROLLER,
    WPAD_ERR_NONE, WPAD_ERR_NOT_READY, WPAD_ERR_TRANSFER, WPAD_EXP_NONE, WPAD_EXP_NUNCHUK,
    WPAD_EXP_UNKNOWN, WPAD_FMT_BTNS_ACC_IR, WPAD_FORMAT, WPAD_GLOBAL_STATUS, WPAD_IDLE_ACCEL,
    WPAD_IDLE_BTNS, WPAD_IDLE_IR, WPAD_IDLE_JS, WPAD_IDLE_MP, WPAD_IDLE_WB, WPAD_MAX_DEVICES,
    WPAD_RUMBLE, WPAD_SPEAKER, WPAD_STATE_DISABLED, WPAD_STATE_ENABLED, WPAD_STREAM_LEN, WpadData,
    reset_data, set_connected, valid_chan,
    wii_remote::{
        ReadAssembly, ReadFragmentResult, apply_read_report_buttons, decode_ack_report,
        decode_expansion_calibration, finish_nunchuk_orientation, ir_aspect_vres,
        ir_mode_for_expansion, ir_position_offset, ir_sensitivity_blocks, report_type_for_format,
        shape_wiimote_input_report, wiimote_calibration_or_default,
    },
};

static mut BT_HOST: MaybeUninit<bt::WiiHidHost> = MaybeUninit::uninit();
static DISCONNECT_REQUESTS: AtomicU32 = AtomicU32::new(0);
static mut HID_INPUT: [crate::BluetoothHidState; bt::HID_SLOTS] =
    [crate::BluetoothHidState::EMPTY; bt::HID_SLOTS];
struct HidInputQueueCell(UnsafeCell<bt::BluetoothInputQueue>);
// Access is serialized by ServiceGuard in with_bt_input_queue.
unsafe impl Sync for HidInputQueueCell {}
static BT_INPUT_QUEUE: HidInputQueueCell =
    HidInputQueueCell(UnsafeCell::new(bt::BluetoothInputQueue::new()));
// Wiiuse owns each channel's raw dot sizes for the whole WPAD service, not
// a connection or the public event queue. Access under the service guard.
static mut RAW_IR_HISTORY: crate::raw_ir_history::RawIrHistory<WPAD_MAX_DEVICES> =
    crate::raw_ir_history::RawIrHistory::NEW;

static BT_HOST_READY: AtomicBool = AtomicBool::new(false);
static BT_WORKER_STARTED: AtomicBool = AtomicBool::new(false);
struct GuestConfigCell(UnsafeCell<MaybeUninit<conf::ConfPadGuests>>);
unsafe impl Sync for GuestConfigCell {}
static GUEST_CONFIG: GuestConfigCell = GuestConfigCell(UnsafeCell::new(MaybeUninit::uninit()));
static GUEST_CONFIG_READY: AtomicBool = AtomicBool::new(false);
static GUEST_CONFIG_PERSISTABLE: AtomicBool = AtomicBool::new(false);
static GUEST_CONFIG_DIRTY: AtomicBool = AtomicBool::new(false);
const BT_WORKER_STACK_BYTES: usize = 32 * 1024;
const DISCONNECT_WAIT_POLLS: usize = 3_000;
const DISCONNECT_POLL_TICKS: u64 = lwp::TICKS_PER_SECOND / 20_000;
#[repr(align(32))]
struct BluetoothWorkerStack([u8; BT_WORKER_STACK_BYTES]);
static mut BT_WORKER_STACK: BluetoothWorkerStack = BluetoothWorkerStack([0; BT_WORKER_STACK_BYTES]);
static mut BT_WORKER_THREAD: lwp::LwpThread = lwp::LWP_THREAD_NULL;

// Keep the USB read endpoints active independently of rendering. A frame-based
// poll cannot consume the Remote's 200 Hz stream and can lose status replies
// behind queued input reports. All host access uses the same critical section;
// only the application thread consumes events and updates WPAD slot state.
unsafe extern "C" fn bluetooth_worker(_argument: *mut c_void) -> *mut c_void {
    loop {
        ipc_poll();
        if with_host(|host| host.poll(now_ms())).is_none() {
            WPAD_GLOBAL_STATUS.store(WPAD_STATE_DISABLED, Ordering::Release);
        }
        lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 1000).max(1));
    }
}

fn start_bluetooth_worker() -> Result<(), i32> {
    let _guard = ServiceGuard(lwp::critical_enter());
    if BT_WORKER_STARTED.load(Ordering::Relaxed) {
        return Ok(());
    }
    // The thread and its stack live for the application's lifetime. After
    // adapter shutdown the worker services close completion, then remains idle
    // until init starts the same host again. Reinitialization creates no thread.
    let result = unsafe {
        lwp::create_thread(
            addr_of_mut!(BT_WORKER_THREAD),
            Some(bluetooth_worker),
            core::ptr::null_mut(),
            addr_of_mut!(BT_WORKER_STACK.0).cast(),
            BT_WORKER_STACK_BYTES as u32,
            80,
        )
    };
    if result != lwp::LWP_SUCCESSFUL {
        return Err(result);
    }
    BT_WORKER_STARTED.store(true, Ordering::Release);
    Ok(())
}
static BT_POLL_HOOK: AtomicUsize = AtomicUsize::new(0);
const BT_GUEST_SLOTS: usize = 4;

fn reverse_bytes(bytes: [u8; 6]) -> [u8; 6] {
    [bytes[5], bytes[4], bytes[3], bytes[2], bytes[1], bytes[0]]
}

fn reverse_key(key: [u8; 16]) -> [u8; 16] {
    let mut reversed = key;
    reversed.reverse();
    reversed
}

fn guest_at(guests: &conf::ConfPadGuests, index: usize) -> conf::ConfPadGuestDevice {
    if index < 4 {
        guests.guests[index]
    } else {
        guests.unknown[index - 4]
    }
}

fn guest_at_mut(guests: &mut conf::ConfPadGuests, index: usize) -> &mut conf::ConfPadGuestDevice {
    if index < 4 {
        &mut guests.guests[index]
    } else {
        &mut guests.unknown[index - 4]
    }
}

fn load_guest_keys() -> Option<conf::ConfPadGuests> {
    let mut guests = conf::ConfPadGuests::default();
    if conf::get_pad_guest_devices(&mut guests) < 0 || guests.num_guests > BT_GUEST_SLOTS as u8 {
        // Guest records are not used for a previously registered Remote's
        // primary keys; those come from the adapter's own persistent store.
        return None;
    }
    Some(guests)
}

fn store_volatile_guests(guests: Option<conf::ConfPadGuests>) {
    let _guard = ServiceGuard(lwp::critical_enter());
    unsafe {
        (*GUEST_CONFIG.0.get()).write(guests.unwrap_or_default());
    }
    GUEST_CONFIG_PERSISTABLE.store(guests.is_some(), Ordering::Relaxed);
    GUEST_CONFIG_DIRTY.store(false, Ordering::Relaxed);
    GUEST_CONFIG_READY.store(true, Ordering::Release);
}

fn with_volatile_guests<T>(f: impl FnOnce(&mut conf::ConfPadGuests) -> T) -> Result<T, i32> {
    let _guard = ServiceGuard(lwp::critical_enter());
    if !GUEST_CONFIG_READY.load(Ordering::Acquire) {
        return Err(WPAD_ERR_NOT_READY as i32);
    }
    // The state is initialized before adapter startup and is serialized by the
    // same critical section as WPAD host operations.
    let guests = unsafe { (*GUEST_CONFIG.0.get()).assume_init_mut() };
    Ok(f(guests))
}

fn save_registered_remote(address: bt::BluetoothAddress, name: [u8; 64]) -> Result<(), i32> {
    let mut pads = conf::ConfPads::default();
    let result = conf::get_pad_devices(&mut pads);
    if result < 0 {
        return Err(result);
    }
    if crate::registered_remote::insert(&mut pads, reverse_bytes(address.bytes), name)? {
        let result = conf::set_pad_devices(&pads);
        if result < 0 {
            return Err(result);
        }
    }
    // A previous save may have failed after updating the in-memory record.
    let result = conf::save_changes();
    if result < 0 {
        return Err(result);
    }
    let config_address = reverse_bytes(address.bytes);
    with_volatile_guests(|guests| {
        let count = usize::from(guests.num_guests).min(guests.guests.len());
        if let Some(index) = guests.guests[..count]
            .iter()
            .position(|entry| entry.bdaddr == config_address)
        {
            guests.guests.copy_within(index + 1..count, index);
            guests.guests[count - 1] = conf::ConfPadGuestDevice::default();
            guests.num_guests -= 1;
            GUEST_CONFIG_DIRTY.store(true, Ordering::Relaxed);
        }
    })
}

fn record_guest_pairing(address: bt::BluetoothAddress, key: [u8; 16]) -> Result<(), i32> {
    let config_address = reverse_bytes(address.bytes);
    with_volatile_guests(|guests| {
        if let Some(index) =
            (0..BT_GUEST_SLOTS).find(|&index| guest_at(guests, index).bdaddr == config_address)
        {
            let mut guest = guest_at(guests, index);
            guest.link_key = reverse_key(key);
            *guest_at_mut(guests, index) = guest;
        } else {
            for index in (1..BT_GUEST_SLOTS).rev() {
                *guest_at_mut(guests, index) = guest_at(guests, index - 1);
            }
            *guest_at_mut(guests, 0) = conf::ConfPadGuestDevice {
                bdaddr: config_address,
                link_key: reverse_key(key),
                ..conf::ConfPadGuestDevice::default()
            };
            guests.num_guests = guests.num_guests.saturating_add(1).min(4);
        }
        GUEST_CONFIG_DIRTY.store(true, Ordering::Relaxed);
    })
}

pub(crate) fn set_bluetooth_poll_hook(hook: Option<fn(&'static str)>) {
    BT_POLL_HOOK.store(hook.map_or(0, |hook| hook as usize), Ordering::Release);
}
fn bluetooth_poll_mark(stage: &'static str) {
    let hook = BT_POLL_HOOK.load(Ordering::Acquire);
    if hook != 0 {
        // Only the setter above publishes a function pointer with this signature.
        let hook: fn(&'static str) = unsafe { core::mem::transmute(hook) };
        hook(stage);
    }
}
static mut SLOTS: [ControllerSlot; MAX_POWERPC_SLOTS] =
    [const { ControllerSlot::new() }; MAX_POWERPC_SLOTS];

#[derive(Copy, Clone)]
struct ActivitySnapshot {
    buttons: u32,
    ir: [crate::IrDot; 4],
    accel: Vec3w,
    joystick: [u8; 4],
    board: [i16; 4],
    motion_plus: [i16; 3],
}

impl ActivitySnapshot {
    const fn new() -> Self {
        Self {
            buttons: 0,
            ir: [crate::IrDot {
                visible: 0,
                rx: 0,
                ry: 0,
                size: 0,
            }; 4],
            accel: Vec3w { x: 0, y: 0, z: 0 },
            joystick: [0; 4],
            board: [0; 4],
            motion_plus: [0; 3],
        }
    }
}

static mut LAST_ACTIVITY: [ActivitySnapshot; MAX_POWERPC_SLOTS] =
    [const { ActivitySnapshot::new() }; MAX_POWERPC_SLOTS];

const WM_CMD_RUMBLE: u8 = 0x10;
const WM_CMD_LED: u8 = 0x11;
const WM_CMD_REPORT_TYPE: u8 = 0x12;
const WM_CMD_IR: u8 = 0x13;
const WM_CMD_SPEAKER_ENABLE: u8 = 0x14;
const WM_CMD_CTRL_STATUS: u8 = 0x15;
const WM_CMD_READ_DATA: u8 = 0x17;
const WM_CMD_STREAM_DATA: u8 = 0x18;
const WM_CMD_SPEAKER_MUTE: u8 = 0x19;
const WM_CMD_IR_2: u8 = 0x1a;
const WM_REG_IR: u32 = 0x04b0_0030;
const WM_REG_IR_BLOCK1: u32 = 0x04b0_0000;
const WM_REG_IR_BLOCK2: u32 = 0x04b0_001a;
const WM_REG_IR_MODENUM: u32 = 0x04b0_0033;
const WM_EXP_MOTION_PLUS_ENABLE: u32 = 0x04a6_00f0;
const WM_EXP_MOTION_PLUS_MODE: u32 = 0x04a6_00fe;
const WM_MEM_OFFSET_CALIBRATION: u32 = 0x0000_0016;
const WM_EXP_ID: u32 = 0x04a4_00fa;
const WM_EXP_MEM_ENABLE1: u32 = 0x04a4_00f0;
const WM_EXP_MEM_ENABLE2: u32 = 0x04a4_00fb;
const WM_EXP_MEM_CALIBR: u32 = 0x04a4_0020;
const WM_REG_SPEAKER_REG1: u32 = 0x04a2_0001;
const WM_REG_SPEAKER_REG2: u32 = 0x04a2_0008;
const WM_REG_SPEAKER_REG3: u32 = 0x04a2_0009;
const WM_REG_SPEAKER_BLOCK: u32 = 0x04a2_0001;
const IDLE_TIMER_KEY: usize = 0x5750_4144;
const STREAM_TIMER_KEY_BASE: usize = 0x5750_4150;
const STREAM_DATA_BYTES: usize = 20;
const STREAM_INTERVAL_NS: u64 = 6_666_667;
const STREAM_SLOT_BITS: usize = 3;
const STREAM_SLOT_MASK: usize = (1 << STREAM_SLOT_BITS) - 1;
const STREAM_GENERATION_MASK: u32 = (1 << (usize::BITS as usize - STREAM_SLOT_BITS)) - 1;

const MAX_POWERPC_SLOTS: usize = WPAD_MAX_DEVICES;
const SPEAKER_REPORTED: u32 = 1;
const SPEAKER_HANDSHAKE_COMPLETE: u32 = 2;
// The receiver owns these bits. Keep them separate from submitted commands.
static SPEAKER_OBSERVATION: [AtomicU32; MAX_POWERPC_SLOTS] =
    [const { AtomicU32::new(0) }; MAX_POWERPC_SLOTS];

pub(crate) fn speaker_confirmed(slot_idx: usize) -> bool {
    SPEAKER_OBSERVATION[slot_idx].load(Ordering::Acquire)
        == (SPEAKER_REPORTED | SPEAKER_HANDSHAKE_COMPLETE)
}

// The WPAD channel owns this request across remote disconnects. The physical
// link and its submitted speaker state are reset separately at disconnect.
static SPEAKER_PREFERENCE: [AtomicBool; MAX_POWERPC_SLOTS] =
    [const { AtomicBool::new(false) }; MAX_POWERPC_SLOTS];

static IR_GENERATION: [AtomicU32; MAX_POWERPC_SLOTS] =
    [const { AtomicU32::new(0) }; MAX_POWERPC_SLOTS];

static IR_RESOLUTION_SET: [AtomicBool; MAX_POWERPC_SLOTS] =
    [const { AtomicBool::new(false) }; MAX_POWERPC_SLOTS];
static IR_RESOLUTION_X: [AtomicU32; MAX_POWERPC_SLOTS] =
    [const { AtomicU32::new(0) }; MAX_POWERPC_SLOTS];
static IR_RESOLUTION_Y: [AtomicU32; MAX_POWERPC_SLOTS] =
    [const { AtomicU32::new(0) }; MAX_POWERPC_SLOTS];
use crate::idle_timeout_policy::IdleAge;

// Only accessed under the scheduler interrupt guard, including in the
// decrementer callback. That callback never borrows a controller slot.
static mut IDLE_AGES: [IdleAge; MAX_POWERPC_SLOTS] = [IdleAge::DISARMED; MAX_POWERPC_SLOTS];
static IDLE_ALARM_ALLOWED: AtomicBool = AtomicBool::new(false);
static IDLE_ALARM_STARTED: AtomicBool = AtomicBool::new(false);

#[derive(Copy, Clone, Eq, PartialEq)]
enum ControllerKind {
    Unknown,
    Generic,
    Switch,
    WiiRemote,
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum PendingReadKind {
    None,
    InitialExpansionId,
    WiiRemoteCalibration,
    ExpansionCalibration,
    UserRead,
}

fn complete_initial_expansion_id(
    slot: &mut ControllerSlot,
    id: u32,
) -> Result<HandshakeAction, InitialHandshakeError> {
    let action = slot.initial_handshake.expansion_id(id)?;
    slot.wii_u_pro = action == HandshakeAction::RefreshStatus;
    if slot.wii_u_pro {
        // C zeroes the expansion-ID buffer and decodes that buffer as calibration.
        slot.accel_calib.cal_zero = Vec3w::default();
        slot.accel_calib.cal_g = Vec3w::default();
    }
    Ok(action)
}

fn request_initial_handshake_action(slot_idx: usize, action: HandshakeAction) -> bool {
    let sent = match action {
        HandshakeAction::ReadExpansionId => request_initial_expansion_id(slot_idx),
        HandshakeAction::ReadCalibration => request_wii_calibration(slot_idx),
        HandshakeAction::RefreshStatus => {
            let submitted = request_wii_status(slot_idx);
            if submitted {
                SPEAKER_OBSERVATION[slot_idx]
                    .fetch_or(SPEAKER_HANDSHAKE_COMPLETE, Ordering::AcqRel);
                apply_initial_speaker_preference(slot_idx);
            }
            submitted
        }
    };
    if sent {
        return true;
    }
    if action == HandshakeAction::RefreshStatus {
        return false;
    }
    let Some(()) = with_slot_mut(slot_idx, |slot| slot.initial_handshake.retry()) else {
        return false;
    };
    request_wii_status(slot_idx)
}

#[derive(Copy, Clone)]
struct ControllerSlot {
    active: bool,
    search_disconnect_pending: bool,
    kind: ControllerKind,
    accel_calib: Accel,
    read_orientation: crate::Orient,
    read_nunchuk_orientation: Option<crate::Orient>,
    nunchuk_calibration_seed: (f32, f32, f32),
    read: ReadAssembly,
    pending_read: PendingReadKind,
    command_queue: WiiCommandQueue,
    expansion_setup: ExpansionSetup,
    wii_initialized: bool,
    player_led_mask: Option<u8>,
    initial_handshake: InitialHandshake,
    wii_u_pro: bool,
    expansion_handshake_active: bool,
    closed_hid_channels: u8,
    awaiting_wii_disconnect_reason: bool,
    attachment_present: bool,
    ir_enabled: bool,
    reporting_configured: bool,
    user_read_result: Option<Result<usize, u8>>,
    user_write_pending: bool,
    user_write_result: Option<Result<(), u8>>,
}

#[derive(Copy, Clone)]
struct StreamState {
    data: *const u8,
    len: usize,
    offset: usize,
    generation: u32,
}

impl StreamState {
    const EMPTY: Self = Self {
        data: core::ptr::null(),
        len: 0,
        offset: 0,
        generation: 0,
    };
}

static mut STREAMS: [StreamState; MAX_POWERPC_SLOTS] = [StreamState::EMPTY; MAX_POWERPC_SLOTS];

const fn encode_stream_timer_token(slot_idx: usize, generation: u32) -> usize {
    ((generation as usize) << STREAM_SLOT_BITS) | slot_idx
}

const fn decode_stream_timer_token(token: usize) -> (usize, u32) {
    (token & STREAM_SLOT_MASK, (token >> STREAM_SLOT_BITS) as u32)
}

impl ControllerSlot {
    fn configure_nunchuk_packet_seed(&mut self) {
        // C copies the remote's filter seed at expansion calibration. Each
        // later queue entry receives that same live expansion calibration.
        self.nunchuk_calibration_seed = (
            self.accel_calib.st_roll,
            self.accel_calib.st_pitch,
            self.accel_calib.st_alpha,
        );
    }

    const fn new() -> Self {
        Self {
            active: false,
            search_disconnect_pending: false,
            kind: ControllerKind::Unknown,
            accel_calib: Accel {
                cal_zero: Vec3w {
                    x: 499,
                    y: 509,
                    z: 507,
                },
                cal_g: Vec3w {
                    x: 703,
                    y: 709,
                    z: 709,
                },
                st_roll: 0.0,
                st_pitch: 0.0,
                st_alpha: 0.3,
            },
            read_orientation: crate::Orient {
                roll: 0.0,
                pitch: 0.0,
                yaw: 0.0,
                a_roll: 0.0,
                a_pitch: 0.0,
            },
            read_nunchuk_orientation: None,
            nunchuk_calibration_seed: (0.0, 0.0, crate::wii_remote::DEFAULT_SMOOTH_ALPHA),
            read: ReadAssembly::new(0, 0),
            pending_read: PendingReadKind::None,
            command_queue: WiiCommandQueue::new(),
            expansion_setup: ExpansionSetup::new(),
            wii_initialized: false,
            player_led_mask: None,
            initial_handshake: InitialHandshake::new(),
            wii_u_pro: false,
            expansion_handshake_active: false,
            closed_hid_channels: 0,
            awaiting_wii_disconnect_reason: false,
            attachment_present: false,
            ir_enabled: false,
            reporting_configured: false,
            user_read_result: None,
            user_write_pending: false,
            user_write_result: None,
        }
    }

    fn owns_wpad_channel(&self) -> bool {
        self.active && self.kind == ControllerKind::WiiRemote
    }

    fn is_wii_remote(&self) -> bool {
        self.owns_wpad_channel() && !self.search_disconnect_pending
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
struct WencStatus {
    predictor: i32,
    step_index: i16,
    step: i32,
    prev_sample: i32,
    sample1: i16,
    sample2: i16,
    coeff1: i32,
    coeff2: i32,
    idelta: i32,
}

const WENC_DIFF_LOOKUP: [i32; 16] = [1, 3, 5, 7, 9, 11, 13, 15, -1, -3, -5, -7, -9, -11, -13, -15];

const WENC_INDEX_SCALE: [i32; 16] = [
    230, 230, 230, 230, 307, 409, 512, 614, 230, 230, 230, 230, 307, 409, 512, 614,
];

#[inline]
fn wenc_clip_short(value: i32) -> i16 {
    if (value + 32768) & !65535 != 0 {
        ((value >> 31) ^ 32767) as i16
    } else {
        value as i16
    }
}

#[inline]
fn wenc_clip(value: i32, min: i32, max: i32) -> i32 {
    if value < min {
        min
    } else if value > max {
        max
    } else {
        value
    }
}

fn wencdata(info: &mut WencStatus, sample: i16) -> u8 {
    if info.step == 0 {
        info.predictor = 0;
        info.step = 127;
    }

    let delta = sample as i32 - info.predictor;
    let magnitude = ((delta.abs() * 4) / info.step).min(7);
    let nibble = (magnitude + if delta < 0 { 8 } else { 0 }) as usize;

    info.predictor += (info.step * WENC_DIFF_LOOKUP[nibble]) / 8;
    info.predictor = i32::from(wenc_clip_short(info.predictor));
    info.step = (info.step * WENC_INDEX_SCALE[nibble]) >> 8;
    info.step = wenc_clip(info.step, 127, 24_576);
    nibble as u8
}

fn with_wenc_status(info: *mut crate::WpadEncStatus, f: impl FnOnce(&mut WencStatus)) {
    if info.is_null() {
        return;
    }
    let ptr = info.cast::<WencStatus>();
    let mut status = unsafe { core::ptr::read_unaligned(ptr) };
    f(&mut status);
    unsafe {
        core::ptr::write_unaligned(ptr, status);
    }
}

const SENSOR_BAR_CTRL_REG: *mut u32 = 0xcd00_00c0 as *mut u32;

unsafe fn sensorbar_enable(enable: bool) {
    unsafe {
        let mut value = read_volatile(SENSOR_BAR_CTRL_REG);
        value &= !0x100;
        if enable {
            value |= 0x100;
        }
        write_volatile(SENSOR_BAR_CTRL_REG, value);
    }
}

fn with_slot<T>(slot_idx: usize, f: impl FnOnce(&ControllerSlot) -> T) -> Option<T> {
    if slot_idx >= MAX_POWERPC_SLOTS {
        return None;
    }
    let slots = core::ptr::addr_of!(SLOTS).cast::<ControllerSlot>();
    Some(unsafe { f(&*slots.add(slot_idx)) })
}

fn with_slot_mut<T>(slot_idx: usize, f: impl FnOnce(&mut ControllerSlot) -> T) -> Option<T> {
    if slot_idx >= MAX_POWERPC_SLOTS {
        return None;
    }
    let slots = core::ptr::addr_of_mut!(SLOTS).cast::<ControllerSlot>();
    Some(unsafe { f(&mut *slots.add(slot_idx)) })
}

fn slot_is_wii_remote(slot_idx: usize) -> bool {
    with_slot(slot_idx, ControllerSlot::is_wii_remote).unwrap_or(false)
}

fn slot_is_search_disconnect_pending(slot_idx: usize) -> bool {
    with_slot(slot_idx, |slot| slot.search_disconnect_pending).unwrap_or(false)
}

fn should_accept_connected_event(slot: &ControllerSlot) -> bool {
    !slot.search_disconnect_pending
}

fn mark_search_disconnect(slot: &mut ControllerSlot) -> bool {
    if slot.owns_wpad_channel() {
        slot.search_disconnect_pending = true;
        true
    } else {
        false
    }
}

fn close_hid_channel(closed: &mut u8, channel: bt::HidChannel) -> bool {
    let bit = match channel {
        bt::HidChannel::Control => 1,
        bt::HidChannel::Interrupt => 2,
    };
    *closed |= bit;
    *closed == 3
}

const fn probe_status(status: i32, connected: bool, handshake_complete: bool) -> i32 {
    if status == WPAD_STATE_DISABLED {
        WPAD_ERR_NOT_READY as i32
    } else if !connected {
        WPAD_ERR_NO_CONTROLLER as i32
    } else if !handshake_complete {
        WPAD_ERR_NOT_READY as i32
    } else {
        WPAD_ERR_NONE as i32
    }
}

fn send_wii_raw_command(slot_idx: usize, raw: &mut [u8]) -> bool {
    send_wii_raw_command_tagged(slot_idx, raw, CommandTag::General)
}

fn send_wii_raw_command_tagged(slot_idx: usize, raw: &mut [u8], tag: CommandTag) -> bool {
    if !slot_is_wii_remote(slot_idx) {
        return false;
    }
    let Some(enqueue) = with_slot_mut(slot_idx, |slot| slot.command_queue.enqueue_tagged(raw, tag))
    else {
        return false;
    };
    match enqueue {
        Ok(CommandEnqueue::Queued) => true,
        Ok(CommandEnqueue::Started) => send_active_wii_command(slot_idx),
        Err(_) => false,
    }
}

fn send_active_wii_command(slot_idx: usize) -> bool {
    let Some(command) = with_slot(slot_idx, |slot| slot.command_queue.active().copied()) else {
        return false;
    };
    let Some(command) = command else {
        return true;
    };
    let mut bytes = [0u8; WII_COMMAND_MAX_BYTES];
    let command_bytes = command.bytes();
    bytes[..command_bytes.len()].copy_from_slice(command_bytes);
    if command_bytes.len() > 1 && WPAD_RUMBLE[slot_idx].load(Ordering::Acquire) {
        bytes[1] |= 0x01;
    }
    if with_host(|host| host.send_report(slot_idx, &bytes[..command_bytes.len()])).unwrap_or(false)
    {
        return true;
    }
    if !abort_wii_command_queue(slot_idx) {
        return false;
    }
    false
}

fn abort_wii_command_queue(slot_idx: usize) -> bool {
    with_slot_mut(slot_idx, |slot| {
        let expansion_was_pending = slot.expansion_handshake_active;
        if slot
            .command_queue
            .active()
            .is_some_and(|command| command.tag() == CommandTag::SpeakerSetup)
        {
            clear_stream(slot_idx);
        }
        slot.command_queue.clear();
        slot.pending_read = PendingReadKind::None;
        slot.user_read_result = None;
        slot.user_write_pending = false;
        slot.user_write_result = None;
        slot.expansion_handshake_active = false;
        slot.expansion_setup.complete();
        if !slot.initial_handshake.is_complete() {
            slot.initial_handshake.retry();
        }
        if expansion_was_pending {
            unsafe {
                WPAD_DATA_STATE[slot_idx].exp.type_ = WPAD_EXP_NONE as i32;
                WPAD_DATA_STATE[slot_idx].data_present &= !WPAD_DATA_EXPANSION;
            }
        }
    })
    .is_some()
}

fn complete_wii_response(slot_idx: usize, command: u8) -> bool {
    let Some(completion) = with_slot_mut(slot_idx, |slot| {
        let Some(active) = slot.command_queue.active().copied() else {
            return Ok(None);
        };
        if active.command() != command {
            return Ok(None);
        }
        slot.command_queue
            .complete_response(command)
            .map(|next| Some((active.tag(), next.is_some())))
    }) else {
        return false;
    };
    match completion {
        Err(_) => false,
        Ok(None) => true,
        Ok(Some((tag, has_next))) => {
            let sent = !has_next || send_active_wii_command(slot_idx);
            if tag == CommandTag::PublicStatus {
                crate::notify_status(slot_idx);
            }
            sent
        }
    }
}

fn complete_wii_ack(slot_idx: usize, ack: wiiuse_rs::AckReport) -> bool {
    let status = [WM_CMD_CTRL_STATUS, 0];
    let Some(completion) = with_slot_mut(slot_idx, |slot| {
        slot.command_queue.complete_ack_report(ack, &status)
    }) else {
        return false;
    };
    match completion {
        Ok(AckCompletion::Ignored) => true,
        Err(_) => {
            if !abort_wii_command_queue(slot_idx) {
                return false;
            }
            false
        }
        Ok(AckCompletion::Completed {
            completed,
            next,
            failed,
            ..
        }) => {
            if failed && completed.tag() == CommandTag::SpeakerSetup {
                clear_stream(slot_idx);
            }
            if completed.command() == 0x16 && completed.tag() == CommandTag::General {
                let _ = with_slot_mut(slot_idx, |slot| {
                    if slot.user_write_pending {
                        slot.user_write_pending = false;
                        slot.user_write_result =
                            Some(if failed { Err(ack.status) } else { Ok(()) });
                    }
                });
            }
            let action = if matches!(
                completed.tag(),
                CommandTag::ExpansionEnableOne | CommandTag::ExpansionEnableTwo
            ) {
                with_slot_mut(slot_idx, |slot| slot.expansion_setup.acknowledge(ack)).flatten()
            } else {
                None
            };
            if let Some(action) = action
                && !submit_expansion_action(slot_idx, action)
            {
                if !abort_wii_command_queue(slot_idx) {
                    return false;
                }
                return false;
            }
            if next.is_some() {
                send_active_wii_command(slot_idx)
            } else {
                true
            }
        }
    }
}

fn send_wii_simple_command(slot_idx: usize, cmd: u8, params: &[u8], set_report_flag: bool) -> bool {
    let mut raw = [0u8; 4];
    raw[0] = cmd;
    let len = 1 + params.len();
    if len > raw.len() {
        return false;
    }
    raw[1..len].copy_from_slice(params);
    if set_report_flag && len > 1 {
        raw[1] |= 0x02;
    }
    send_wii_raw_command(slot_idx, &mut raw[..len])
}

fn encode_wii_write(addr: u32, data: &[u8]) -> Option<[u8; 22]> {
    encode_wii_write_command(addr, data)
}

fn send_wii_write(slot_idx: usize, addr: u32, data: &[u8]) -> bool {
    send_wii_write_tagged(slot_idx, addr, data, CommandTag::General)
}

fn send_wii_write_tagged(slot_idx: usize, addr: u32, data: &[u8], tag: CommandTag) -> bool {
    let Some(mut raw) = encode_wii_write(addr, data) else {
        return false;
    };
    send_wii_raw_command_tagged(slot_idx, &mut raw, tag)
}

fn send_wii_read(slot_idx: usize, addr: u32, len: u16) -> bool {
    let Some(mut raw) = encode_wii_read_command(addr, len) else {
        return false;
    };
    send_wii_raw_command(slot_idx, &mut raw)
}

fn request_wii_status(slot_idx: usize) -> bool {
    send_wii_simple_command(slot_idx, WM_CMD_CTRL_STATUS, &[0x00], false)
}

fn with_idle_ages<R>(f: impl FnOnce(&mut [IdleAge; MAX_POWERPC_SLOTS]) -> R) -> R {
    let _guard = ServiceGuard(lwp::critical_enter());
    // The callback and normal callers use this single-CPU IRQ guard.
    unsafe { f(&mut *addr_of_mut!(IDLE_AGES)) }
}

fn stop_counting_idle(slot_idx: usize) {
    with_idle_ages(|ages| {
        ages[slot_idx] = IdleAge::DISARMED;
        DISCONNECT_REQUESTS.fetch_and(!(1 << slot_idx), Ordering::AcqRel);
    });
}

unsafe fn idle_timeout_cb(_arg: *mut c_void) {
    if WPAD_GLOBAL_STATUS.load(Ordering::Acquire) == WPAD_STATE_ENABLED {
        let threshold = super::WPAD_IDLE_TIMEOUT.load(Ordering::Acquire);
        if threshold == 0 {
            return; // Rust API's documented Off selection.
        }
        let requested = with_idle_ages(|ages| {
            ages.iter_mut().enumerate().fold(0, |mask, (index, age)| {
                mask | (u32::from(age.tick(threshold)) << index)
            })
        });
        DISCONNECT_REQUESTS.fetch_or(requested, Ordering::Release);
    }
}

fn ensure_idle_alarm() {
    let _guard = ServiceGuard(lwp::critical_enter());
    if IDLE_ALARM_ALLOWED.load(Ordering::Relaxed) && !IDLE_ALARM_STARTED.load(Ordering::Relaxed) {
        // The callback has no borrowed context. It only updates idle ages
        // and notifies the thread-side disconnect service.
        let status = unsafe {
            lwp::timer_start(
                IDLE_TIMER_KEY,
                Some(idle_timeout_cb),
                core::ptr::null_mut(),
                lwp::TICKS_PER_SECOND,
                lwp::TICKS_PER_SECOND,
            )
        };
        IDLE_ALARM_STARTED.store(status == lwp::LWP_SUCCESSFUL, Ordering::Relaxed);
    }
}

fn begin_idle_alarm() {
    let _guard = ServiceGuard(lwp::critical_enter());
    IDLE_ALARM_ALLOWED.store(true, Ordering::Relaxed);
    ensure_idle_alarm();
}

fn stop_idle_alarm() {
    let _guard = ServiceGuard(lwp::critical_enter());
    IDLE_ALARM_ALLOWED.store(false, Ordering::Relaxed);
    if IDLE_ALARM_STARTED.swap(false, Ordering::Relaxed) {
        lwp::timer_cancel(IDLE_TIMER_KEY);
    }
}

pub(crate) fn set_idle_timeout(seconds: u32) {
    with_idle_ages(|ages| {
        let previous = super::WPAD_IDLE_TIMEOUT.swap(seconds, Ordering::AcqRel);
        if previous == 0 && seconds != 0 {
            // After a deliberate Off interval, start an enabled interval
            // from zero, preserving the existing user-facing setting.
            for age in ages {
                age.activity();
            }
        }
    });
}

pub(crate) fn mark_activity(slot_idx: usize) {
    with_idle_ages(|ages| {
        if let Some(age) = ages.get_mut(slot_idx) {
            age.activity();
        }
    });
}

fn expansion_activity(data: &WpadData) -> ([u8; 4], [i16; 4], [i16; 3]) {
    let mut joystick = [0; 4];
    let mut board = [0; 4];
    let mut motion_plus = [0; 3];
    unsafe {
        match data.exp.type_ {
            x if x == crate::WPAD_EXP_NUNCHUK as i32 => {
                let js = data.exp.u.nunchuk.js;
                joystick[..2].copy_from_slice(&[js.pos.x, js.pos.y]);
            }
            x if x == crate::WPAD_EXP_CLASSIC as i32 => {
                let classic = data.exp.u.classic;
                joystick.copy_from_slice(&[
                    classic.ljs.pos.x,
                    classic.ljs.pos.y,
                    classic.rjs.pos.x,
                    classic.rjs.pos.y,
                ]);
            }
            x if x == crate::WPAD_EXP_GUITARHERO3 as i32 => {
                let js = data.exp.u.gh3.js;
                joystick[..2].copy_from_slice(&[js.pos.x, js.pos.y]);
            }
            x if x == crate::WPAD_EXP_WIIBOARD as i32 => {
                let wb = data.exp.u.wb;
                board = [wb.rtl, wb.rtr, wb.rbl, wb.rbr];
            }
            x if x == crate::WPAD_EXP_UNKNOWN as i32 => {
                let mp = data.exp.u.mp;
                motion_plus = [mp.rx, mp.ry, mp.rz];
            }
            _ => {}
        }
    }
    (joystick, board, motion_plus)
}

pub(crate) fn mark_activity_for_data(slot_idx: usize, data: &WpadData) {
    if slot_idx >= MAX_POWERPC_SLOTS {
        return;
    }

    use wiiuse_rs::idle_activity::{exceeds_threshold, observed_change, refresh_baseline};
    let previous = unsafe { LAST_ACTIVITY[slot_idx] };
    let present = |mask| data.data_present & mask != 0;
    let threshold = |value: &AtomicI32| value.load(Ordering::Acquire);
    let (joystick, board, motion_plus) = expansion_activity(data);
    let ir_threshold = threshold(&WPAD_IDLE_IR[slot_idx]);
    let max_delta = |values: &[i16], old: &[i16]| {
        values
            .iter()
            .zip(old)
            .map(|(a, b)| u32::from(a.abs_diff(*b)))
            .max()
            .unwrap_or(0)
    };
    let ir_activity = present(crate::WPAD_DATA_IR)
        && data.ir.dot.iter().zip(previous.ir).any(|(dot, old)| {
            observed_change(dot.visible != old.visible, ir_threshold)
                || exceeds_threshold(
                    u32::from(dot.rx.abs_diff(old.rx).max(dot.ry.abs_diff(old.ry))),
                    ir_threshold,
                )
        });
    let active = present(crate::WPAD_DATA_BUTTONS)
        && observed_change(
            data.btns_h != previous.buttons,
            threshold(&WPAD_IDLE_BTNS[slot_idx]),
        )
        || ir_activity
        || present(crate::WPAD_DATA_ACCEL)
            && exceeds_threshold(
                u32::from(
                    data.accel
                        .x
                        .abs_diff(previous.accel.x)
                        .max(data.accel.y.abs_diff(previous.accel.y))
                        .max(data.accel.z.abs_diff(previous.accel.z)),
                ),
                threshold(&WPAD_IDLE_ACCEL[slot_idx]),
            )
        || present(crate::WPAD_DATA_EXPANSION)
            && (exceeds_threshold(
                joystick
                    .iter()
                    .zip(previous.joystick)
                    .map(|(a, b)| u32::from(a.abs_diff(b)))
                    .max()
                    .unwrap_or(0),
                threshold(&WPAD_IDLE_JS[slot_idx]),
            ) || exceeds_threshold(
                max_delta(&board, &previous.board),
                threshold(&WPAD_IDLE_WB[slot_idx]),
            ) || exceeds_threshold(
                max_delta(&motion_plus, &previous.motion_plus),
                threshold(&WPAD_IDLE_MP[slot_idx]),
            ));
    if refresh_baseline(
        // SAFETY: only the WPAD report consumer updates this slot's baseline.
        unsafe { &mut *core::ptr::addr_of_mut!(LAST_ACTIVITY[slot_idx]) },
        ActivitySnapshot {
            buttons: data.btns_h,
            ir: data.ir.dot,
            accel: data.accel,
            joystick,
            board,
            motion_plus,
        },
        active,
    ) {
        mark_activity(slot_idx);
    }
}

pub(crate) fn reset_activity(slot_idx: usize) {
    if slot_idx < MAX_POWERPC_SLOTS {
        unsafe {
            LAST_ACTIVITY[slot_idx] = ActivitySnapshot::new();
        }
    }
}

fn speaker_volume() -> u8 {
    let vol = conf::get_pad_speaker_volume();
    if (0..=255).contains(&vol) {
        vol as u8
    } else {
        0x40
    }
}

fn speaker_config_bytes(format: super::SpeakerFormat) -> [u8; 7] {
    let (mode, divisor) = match format {
        super::SpeakerFormat::Adpcm6000 => (0, 2000u16),
        super::SpeakerFormat::Pcm3000 => (0x40, 4000u16),
    };
    let [low, high] = divisor.to_le_bytes();
    [0, mode, low, high, speaker_volume(), 0x0c, 0x0e]
}

fn send_wii_stream_data(slot_idx: usize, data: &[u8]) -> bool {
    let Some(raw) = encode_wii_stream_data(data) else {
        return false;
    };
    // Stream data has no success ACK and must not occupy the command queue.
    let mut raw = raw;
    if WPAD_RUMBLE[slot_idx].load(Ordering::Acquire) {
        raw[1] |= 0x01;
    }
    with_host(|host| host.send_report(slot_idx, &raw)).unwrap_or(false)
}

fn encode_wii_stream_data(data: &[u8]) -> Option<[u8; 22]> {
    if data.is_empty() || data.len() > STREAM_DATA_BYTES {
        return None;
    }
    let mut raw = [0u8; 22];
    raw[0] = WM_CMD_STREAM_DATA;
    raw[1] = (data.len() as u8) << 3;
    raw[2..2 + data.len()].copy_from_slice(data);
    Some(raw)
}

fn copy_stream_chunk(data: &[u8], offset: usize) -> Option<[u8; STREAM_DATA_BYTES]> {
    let remaining = data.get(offset..)?;
    if remaining.is_empty() {
        return None;
    }
    let mut chunk = [0; STREAM_DATA_BYTES];
    let count = remaining.len().min(STREAM_DATA_BYTES);
    chunk[..count].copy_from_slice(&remaining[..count]);
    Some(chunk)
}

static STREAM_BYTES_SENT: [AtomicU32; MAX_POWERPC_SLOTS] =
    [const { AtomicU32::new(0) }; MAX_POWERPC_SLOTS];

pub(crate) fn speaker_stream_bytes_sent(slot_idx: usize) -> u32 {
    STREAM_BYTES_SENT[slot_idx].load(Ordering::Acquire)
}

fn with_stream_state<T>(slot_idx: usize, f: impl FnOnce(&mut StreamState) -> T) -> Option<T> {
    if slot_idx >= MAX_POWERPC_SLOTS {
        return None;
    }
    let _guard = ServiceGuard(lwp::critical_enter());
    let streams = core::ptr::addr_of_mut!(STREAMS).cast::<StreamState>();
    Some(unsafe { f(&mut *streams.add(slot_idx)) })
}

fn clear_stream(slot_idx: usize) {
    if slot_idx >= MAX_POWERPC_SLOTS {
        return;
    }
    lwp::timer_cancel(STREAM_TIMER_KEY_BASE + slot_idx);
    let _ = with_stream_state(slot_idx, |stream| {
        let generation = stream.generation.wrapping_add(1) & STREAM_GENERATION_MASK;
        *stream = StreamState {
            generation,
            ..StreamState::EMPTY
        };
    });
    WPAD_STREAM_LEN[slot_idx].store(0, Ordering::Release);
}

pub(crate) fn stop_stream_data(slot_idx: usize) {
    clear_stream(slot_idx);
}

unsafe fn stream_timer_callback(arg: *mut c_void) {
    let token = arg as usize;
    let (slot_idx, generation) = decode_stream_timer_token(token);
    if !with_slot(slot_idx, |slot| slot.command_queue.active().is_none()).unwrap_or(false) {
        return;
    }
    let Some(result) = with_stream_state(slot_idx, |stream| {
        if stream.generation != generation {
            return None;
        }
        if stream.data.is_null() || stream.offset >= stream.len {
            return Some(None);
        }
        // SAFETY: the public unsafe WPAD stream API requires the caller to
        // keep the complete input buffer readable until all scheduled chunks
        // have been copied by this callback.
        let chunk = unsafe {
            let data = core::slice::from_raw_parts(stream.data, stream.len);
            copy_stream_chunk(data, stream.offset).unwrap_or([0; STREAM_DATA_BYTES])
        };
        let count = (stream.len - stream.offset).min(STREAM_DATA_BYTES);
        stream.offset += count;
        Some(Some((chunk, count)))
    }) else {
        return;
    };
    let Some(chunk) = result else {
        return;
    };
    let Some((chunk, count)) = chunk else {
        clear_stream(slot_idx);
        return;
    };

    if send_wii_stream_data(slot_idx, &chunk) {
        STREAM_BYTES_SENT[slot_idx].fetch_add(count as u32, Ordering::Release);
    }
}

fn enable_speaker(slot_idx: usize, format: super::SpeakerFormat, test: bool) -> bool {
    let conf = speaker_config_bytes(format);
    let tag = if test {
        CommandTag::SpeakerSetup
    } else {
        CommandTag::General
    };
    let command =
        |cmd, value: u8| send_wii_raw_command_tagged(slot_idx, &mut [cmd, value | 0x02], tag);
    let write = |addr, bytes: &[u8]| send_wii_write_tagged(slot_idx, addr, bytes, tag);
    let configured = command(WM_CMD_SPEAKER_MUTE, 0x04)
        && command(WM_CMD_SPEAKER_ENABLE, 0x04)
        && write(WM_REG_SPEAKER_REG3, &[0x01])
        && write(WM_REG_SPEAKER_REG1, &[if test { 0x80 } else { 0x08 }])
        && write(WM_REG_SPEAKER_BLOCK, &conf);
    // Reborn clears mute before the play register write. Retain the existing
    // order for the compatibility API.
    configured
        && (!test || command(WM_CMD_SPEAKER_MUTE, 0x00))
        && write(WM_REG_SPEAKER_REG2, &[0x01])
        && (test || command(WM_CMD_SPEAKER_MUTE, 0x00))
}

pub(crate) fn configure_speaker_stream(slot_idx: usize, format: super::SpeakerFormat) -> i32 {
    let _guard = ServiceGuard(lwp::critical_enter());
    if !slot_is_wii_remote(slot_idx) {
        return WPAD_ERR_NO_CONTROLLER as i32;
    }
    clear_stream(slot_idx);
    // Power down first so a new ADPCM stream starts with a fresh decoder.
    if (WPAD_SPEAKER[slot_idx].load(Ordering::Acquire) && !disable_speaker(slot_idx))
        || !enable_speaker(slot_idx, format, true)
    {
        return WPAD_ERR_TRANSFER as i32;
    }
    WPAD_SPEAKER[slot_idx].store(true, Ordering::Release);
    mark_activity(slot_idx);
    WPAD_ERR_NONE as i32
}

fn disable_speaker(slot_idx: usize) -> bool {
    send_wii_simple_command(slot_idx, WM_CMD_SPEAKER_MUTE, &[0x04], true)
        && send_wii_write(slot_idx, WM_REG_SPEAKER_REG1, &[0x01])
        && send_wii_write(slot_idx, WM_REG_SPEAKER_REG3, &[0x00])
        && send_wii_simple_command(slot_idx, WM_CMD_SPEAKER_ENABLE, &[0x00], true)
}

enum SpeakerSubmissionError {
    QueueFull,
    Transfer,
}

// Called under the service guard by both public control and automatic setup.
fn submit_speaker_request(
    slot_idx: usize,
    enable: bool,
    change: bool,
) -> Result<(), SpeakerSubmissionError> {
    if change {
        if enable {
            // Seven enable commands plus the following status request must
            // fit before enqueueing anything, including on a retry.
            const ENABLE_SLOTS: usize = 8;
            let room = with_slot(slot_idx, |slot| slot.command_queue.remaining_capacity());
            if room.is_none_or(|room| room < ENABLE_SLOTS) {
                return Err(SpeakerSubmissionError::QueueFull);
            }
        }
        let ok = if enable {
            enable_speaker(slot_idx, super::SpeakerFormat::Adpcm6000, false)
        } else {
            disable_speaker(slot_idx)
        };
        if !ok {
            return Err(SpeakerSubmissionError::Transfer);
        }
        // Keep submitted stream state separate from the status observation.
        WPAD_SPEAKER[slot_idx].store(enable, Ordering::Release);
    }
    if !request_wii_status(slot_idx) {
        return Err(SpeakerSubmissionError::Transfer);
    }
    mark_activity(slot_idx);
    Ok(())
}

fn control_speaker(slot_idx: usize, enable: bool) -> i32 {
    if !slot_is_wii_remote(slot_idx) {
        return WPAD_ERR_NO_CONTROLLER as i32;
    }
    let reported = SPEAKER_OBSERVATION[slot_idx].load(Ordering::Acquire) & SPEAKER_REPORTED != 0;
    match submit_speaker_request(slot_idx, enable, enable != reported) {
        Ok(()) => WPAD_ERR_NONE as i32,
        Err(_) => WPAD_ERR_TRANSFER as i32,
    }
}

pub(crate) fn control_speaker_if_present(slot_idx: usize, enable: bool) -> i32 {
    let _guard = ServiceGuard(lwp::critical_enter());
    if WPAD_GLOBAL_STATUS.load(Ordering::Acquire) == WPAD_STATE_DISABLED {
        return WPAD_ERR_NOT_READY as i32;
    }
    SPEAKER_PREFERENCE[slot_idx].store(enable, Ordering::Release);
    let ready = with_slot(slot_idx, |slot| {
        slot.is_wii_remote() && slot.initial_handshake.is_complete()
    })
    .unwrap_or(false);
    if !ready {
        return WPAD_ERR_NONE as i32;
    }
    control_speaker(slot_idx, enable)
}

fn apply_initial_speaker_preference(slot_idx: usize) {
    let _guard = ServiceGuard(lwp::critical_enter());
    if !SPEAKER_PREFERENCE[slot_idx].load(Ordering::Acquire)
        || WPAD_SPEAKER[slot_idx].load(Ordering::Acquire)
    {
        return;
    }
    // This is the deferred initial request, not an ordinary retry decision.
    // The accepted base-handshake status remains independent of this result.
    match submit_speaker_request(slot_idx, true, true) {
        Ok(()) => {}
        Err(SpeakerSubmissionError::QueueFull) => {
            bluetooth_poll_mark("WPAD deferred speaker setup queue full");
        }
        Err(SpeakerSubmissionError::Transfer) => {
            bluetooth_poll_mark("WPAD deferred speaker setup failed");
        }
    }
}

/// Restore controllers to their resting output without dropping acknowledgments
/// needed by a setup or extension transaction.
pub(super) fn restore_remote_output(slot_idx: usize) -> i32 {
    let _guard = ServiceGuard(lwp::critical_enter());
    let Some(idle) = with_slot(slot_idx, |slot| {
        slot.initial_handshake.is_complete()
            && !slot.expansion_handshake_active
            && slot.command_queue.active().is_none()
            && !slot.wii_u_pro
    }) else {
        return WPAD_ERR_NO_CONTROLLER as i32;
    };
    if !slot_is_wii_remote(slot_idx) || !idle || super::speaker_stream_pending(slot_idx as i32) {
        return WPAD_ERR_NOT_READY as i32;
    }
    // The service guard prevents IRQ/poll publication between the flush and
    // submitting resting state. The output queue's normal ACK path is used.
    if super::flush(slot_idx as i32) < 0 || rumble(slot_idx, false) != WPAD_ERR_NONE as i32 {
        return WPAD_ERR_TRANSFER as i32;
    }
    let mut led = with_slot(slot_idx, |slot| slot.player_led_mask)
        .flatten()
        .map_or_else(
            || wii_remote_led_command(slot_idx),
            wii_remote_led_mask_command,
        );
    if !send_wii_raw_command(slot_idx, &mut led) || !refresh_wii_remote_reporting(slot_idx) {
        return WPAD_ERR_TRANSFER as i32;
    }
    WPAD_ERR_NONE as i32
}

pub(crate) fn rumble_if_present(slot_idx: usize, enabled: bool) -> i32 {
    if !slot_is_wii_remote(slot_idx) {
        return WPAD_ERR_NONE as i32;
    }
    rumble(slot_idx, enabled)
}

pub(crate) fn rumble(slot_idx: usize, enabled: bool) -> i32 {
    if !slot_is_wii_remote(slot_idx) {
        return WPAD_ERR_NO_CONTROLLER as i32;
    }

    let previous = WPAD_RUMBLE[slot_idx].swap(enabled, Ordering::AcqRel);
    // Rumble is also unacknowledged. In particular, stopping pointer rumble
    // when HOME opens must not block every speaker setup command behind it.
    let report = [WM_CMD_RUMBLE, u8::from(enabled)];
    let ok = with_host(|host| host.send_report(slot_idx, &report)).unwrap_or(false);
    if !ok {
        WPAD_RUMBLE[slot_idx].store(previous, Ordering::Release);
        return WPAD_ERR_TRANSFER as i32;
    }
    mark_activity(slot_idx);
    WPAD_ERR_NONE as i32
}

pub(crate) fn set_motion_plus(slot_idx: usize, enable: bool) -> i32 {
    let slot_state = with_slot(slot_idx, |slot| {
        (slot.active, slot.kind == ControllerKind::WiiRemote)
    })
    .unwrap_or((false, false));
    if let Some(result) = motion_plus_preflight(
        WPAD_GLOBAL_STATUS.load(Ordering::Acquire),
        slot_state.0,
        slot_state.1,
    ) {
        return result;
    }
    let ok = if enable {
        send_wii_write(slot_idx, WM_EXP_MOTION_PLUS_MODE, &[0x04])
            && send_wii_write(slot_idx, WM_EXP_MOTION_PLUS_ENABLE, &[0x55])
    } else {
        send_wii_write(slot_idx, WM_EXP_MEM_ENABLE1, &[0x55])
            && send_wii_write(slot_idx, WM_EXP_MEM_ENABLE1, &[0x00])
    };
    if !ok {
        return WPAD_ERR_TRANSFER as i32;
    }
    if with_slot_mut(slot_idx, |slot| {
        if enable {
            slot.expansion_handshake_active = false;
            slot.attachment_present = false;
            unsafe {
                WPAD_DATA_STATE[slot_idx].exp.type_ = WPAD_EXP_UNKNOWN as i32;
                WPAD_DATA_STATE[slot_idx].exp.u.mp = crate::MotionPlus {
                    rx: 0,
                    ry: 0,
                    rz: 0,
                    status: 1,
                    ext: 1,
                };
                WPAD_DATA_STATE[slot_idx].data_present |= WPAD_DATA_EXPANSION;
            }
        } else {
            slot.expansion_handshake_active = false;
            unsafe {
                WPAD_DATA_STATE[slot_idx].exp.type_ = WPAD_EXP_NONE as i32;
                WPAD_DATA_STATE[slot_idx].exp.u.mp = crate::MotionPlus::default();
                WPAD_DATA_STATE[slot_idx].data_present &= !WPAD_DATA_EXPANSION;
            }
        }
    })
    .is_none()
    {
        return WPAD_ERR_NOT_READY as i32;
    }
    if !request_wii_status(slot_idx) || !refresh_wii_remote_reporting(slot_idx) {
        return WPAD_ERR_TRANSFER as i32;
    }
    mark_activity(slot_idx);
    WPAD_ERR_NONE as i32
}

const fn motion_plus_preflight(
    status: i32,
    slot_active: bool,
    slot_is_wii_remote: bool,
) -> Option<i32> {
    if status == WPAD_STATE_DISABLED {
        Some(WPAD_ERR_NOT_READY as i32)
    } else if !slot_active || !slot_is_wii_remote {
        // C calls the void controller routine for any allocated slot, then returns success.
        Some(WPAD_ERR_NONE as i32)
    } else {
        None
    }
}

pub(crate) fn set_motion_plus_if_present(slot_idx: usize, enable: bool) -> i32 {
    if !slot_is_wii_remote(slot_idx) {
        return WPAD_ERR_NONE as i32;
    }
    set_motion_plus(slot_idx, enable)
}

pub(crate) fn send_stream_data(slot_idx: usize, data: &[u8]) -> i32 {
    if !slot_is_wii_remote(slot_idx) {
        // C treats a valid channel without a connected, speaker-enabled
        // Remote as a successful no-op.
        return WPAD_ERR_NONE as i32;
    }
    if !WPAD_SPEAKER[slot_idx].load(Ordering::Acquire) {
        return WPAD_ERR_NONE as i32;
    }
    if data.is_empty() {
        return WPAD_ERR_BADVALUE as i32;
    }

    lwp::timer_cancel(STREAM_TIMER_KEY_BASE + slot_idx);
    let generation = with_stream_state(slot_idx, |stream| {
        let generation = stream.generation.wrapping_add(1) & STREAM_GENERATION_MASK;
        *stream = StreamState {
            data: data.as_ptr(),
            len: data.len(),
            offset: 0,
            generation,
        };
        generation
    });
    let Some(generation) = generation else {
        return WPAD_ERR_NOT_READY as i32;
    };
    STREAM_BYTES_SENT[slot_idx].store(0, Ordering::Release);
    WPAD_STREAM_LEN[slot_idx].store(data.len() as u32, Ordering::Release);

    let period = lwp::TICKS_PER_SECOND.saturating_mul(STREAM_INTERVAL_NS) / 1_000_000_000;
    // SAFETY: the public unsafe WPAD stream API requires `data` to stay valid
    // until each scheduled callback has copied its next chunk.
    let rc = unsafe {
        lwp::timer_start(
            STREAM_TIMER_KEY_BASE + slot_idx,
            Some(stream_timer_callback),
            encode_stream_timer_token(slot_idx, generation) as *mut c_void,
            period,
            period,
        )
    };
    if rc != lwp::LWP_SUCCESSFUL {
        clear_stream(slot_idx);
        return WPAD_ERR_NOT_READY as i32;
    }
    mark_activity(slot_idx);
    WPAD_ERR_NONE as i32
}

pub(crate) fn pad_status(chan: i32) {
    if chan == WPAD_CHAN_ALL {
        for slot_idx in 0..MAX_POWERPC_SLOTS {
            if slot_is_wii_remote(slot_idx) && request_public_wii_status(slot_idx) {
                mark_activity(slot_idx);
            }
        }
        return;
    }
    let Some(slot_idx) = valid_chan(chan) else {
        return;
    };
    if slot_is_wii_remote(slot_idx) && request_public_wii_status(slot_idx) {
        mark_activity(slot_idx);
    }
}

fn request_public_wii_status(slot_idx: usize) -> bool {
    send_wii_raw_command_tagged(
        slot_idx,
        &mut [WM_CMD_CTRL_STATUS, 0],
        CommandTag::PublicStatus,
    )
}

pub(crate) fn wipe_saved_controllers() -> i32 {
    if conf::set_pad_devices(&conf::ConfPads::default()) < 0 {
        return WPAD_ERR_BADCONF as i32;
    }
    if conf::set_pad_guest_devices(Some(&conf::ConfPadGuests::default())) < 0 {
        return WPAD_ERR_BADCONF as i32;
    }
    if conf::save_changes() < 0 {
        return WPAD_ERR_BADCONF as i32;
    }
    WPAD_ERR_NONE as i32
}

pub(crate) fn encode_data(
    info: *mut crate::WpadEncStatus,
    flag: u32,
    pcm_samples: *const i16,
    num_samples: i32,
    enc_data: *mut u8,
) {
    if info.is_null()
        || num_samples < 0
        || (num_samples > 0 && (enc_data.is_null() || pcm_samples.is_null()))
    {
        return;
    }
    if flag & crate::WPAD_ENC_CONT == 0 {
        let status = info.cast::<WencStatus>();
        // SAFETY: The status is writable. The C ABI permits unaligned storage.
        unsafe { core::ptr::addr_of_mut!((*status).step).write_unaligned(0) };
    }
    if num_samples == 0 {
        return;
    }
    let samples = unsafe { core::slice::from_raw_parts(pcm_samples, num_samples as usize) };
    let pair_count = samples.len().div_ceil(2);
    with_wenc_status(info, |status| {
        for index in 0..pair_count {
            let left = samples.get(index * 2).copied().unwrap_or(0);
            let right = samples.get(index * 2 + 1).copied().unwrap_or(0);
            let hi = wencdata(status, left);
            let lo = wencdata(status, right);
            unsafe {
                *enc_data.add(index) = (hi << 4) | lo;
            }
        }
    });
}

fn disconnect_slot(slot_idx: usize) -> i32 {
    if slot_idx >= MAX_POWERPC_SLOTS {
        return WPAD_ERR_BAD_CHANNEL as i32;
    }
    if WPAD_GLOBAL_STATUS.load(Ordering::Acquire) != WPAD_STATE_ENABLED {
        return WPAD_ERR_NOT_READY as i32;
    }
    let Some(active) = with_slot(slot_idx, |slot| slot.active) else {
        return WPAD_ERR_BAD_CHANNEL as i32;
    };
    if !active {
        return WPAD_ERR_NONE as i32;
    }
    let Some(connected) = with_host(|host| host.has_link(slot_idx)) else {
        return WPAD_ERR_NOT_READY as i32;
    };
    if !connected {
        return WPAD_ERR_NONE as i32;
    }
    let Some(result) = with_host(|host| host.request_disconnect(slot_idx)) else {
        return WPAD_ERR_NOT_READY as i32;
    };
    if result.is_err() {
        return WPAD_ERR_TRANSFER as i32;
    }
    for _ in 0..DISCONNECT_WAIT_POLLS {
        match with_host(|host| host.has_link(slot_idx)) {
            Some(false) => return WPAD_ERR_NONE as i32,
            Some(true) => lwp::sleep_ticks(DISCONNECT_POLL_TICKS),
            None => return WPAD_ERR_NOT_READY as i32,
        }
    }
    match with_host(|host| host.has_link(slot_idx)) {
        Some(false) => WPAD_ERR_NONE as i32,
        Some(true) => WPAD_ERR_TRANSFER as i32,
        None => WPAD_ERR_NOT_READY as i32,
    }
}

fn current_ir_aspect() -> i32 {
    match conf::get_aspect_ratio() {
        x if x == conf::CONF_ASPECT_16_9 as i32 => 1,
        _ => 0,
    }
}

fn current_sensorbar_bottom() -> bool {
    match conf::get_sensor_bar_position() {
        x if x == conf::CONF_SENSORBAR_BOTTOM as i32 => true,
        x if x == conf::CONF_SENSORBAR_TOP as i32 => false,
        _ => false,
    }
}

fn current_ir_sensitivity() -> i32 {
    let sensitivity = conf::get_ir_sensitivity();
    if (1..=5).contains(&sensitivity) {
        sensitivity
    } else {
        3
    }
}

pub(super) fn set_ir_resolution(slot_idx: usize, width: u32, height: u32) -> i32 {
    let _guard = ServiceGuard(lwp::critical_enter());
    if WPAD_GLOBAL_STATUS.load(Ordering::Acquire) == WPAD_STATE_DISABLED {
        return WPAD_ERR_NOT_READY as i32;
    }
    IR_RESOLUTION_X[slot_idx].store(width, Ordering::Relaxed);
    IR_RESOLUTION_Y[slot_idx].store(height, Ordering::Relaxed);
    IR_RESOLUTION_SET[slot_idx].store(true, Ordering::Release);
    IR_GENERATION[slot_idx].fetch_add(1, Ordering::Relaxed);
    crate::stale_queued_ir(slot_idx);
    crate::invalidate_ir_sample(unsafe { &mut WPAD_DATA_STATE[slot_idx] });
    unsafe {
        WPAD_DATA_STATE[slot_idx].ir.vres = [width, height];
        WPAD_DATA_STATE[slot_idx].data_present |= crate::WPAD_DATA_IR;
    }
    mark_activity(slot_idx);
    WPAD_ERR_NONE as i32
}

// Keep configuration out of the FIFO's authority. Called under the IRQ guard.
pub(super) fn retain_ir_config(chan: usize, sample: &mut crate::WpadData) {
    let live = unsafe { WPAD_DATA_STATE[chan].ir };
    sample.ir.vres = if IR_RESOLUTION_SET[chan].load(Ordering::Relaxed) {
        [
            IR_RESOLUTION_X[chan].load(Ordering::Relaxed),
            IR_RESOLUTION_Y[chan].load(Ordering::Relaxed),
        ]
    } else {
        live.vres
    };
    sample.ir.aspect = live.aspect;
    sample.ir.offset = live.offset;
    sample.ir.pos = live.pos;
}

fn sync_ir_config(slot_idx: usize) {
    let aspect = current_ir_aspect();
    let (aspect, default_vres) = ir_aspect_vres(aspect);
    // WPAD_SetVRes configures the caller's coordinate system before a Remote
    // connects. Camera/connection setup must not replace it with aspect defaults.
    let offset = ir_position_offset(aspect, current_sensorbar_bottom());
    publish_ir_geometry(slot_idx, aspect, default_vres, offset);
}

fn publish_ir_geometry(slot: usize, aspect: i32, default_vres: [u32; 2], offset: [i32; 2]) {
    let _guard = ServiceGuard(lwp::critical_enter());
    let vres = if IR_RESOLUTION_SET[slot].load(Ordering::Relaxed) {
        [
            IR_RESOLUTION_X[slot].load(Ordering::Relaxed),
            IR_RESOLUTION_Y[slot].load(Ordering::Relaxed),
        ]
    } else {
        default_vres
    };
    let state = unsafe { &mut WPAD_DATA_STATE[slot] };
    if (state.ir.aspect, state.ir.vres, state.ir.offset) != (aspect, vres, offset) {
        IR_GENERATION[slot].fetch_add(1, Ordering::Relaxed);
        crate::stale_queued_ir(slot);
        crate::invalidate_ir_sample(state);
        state.ir.aspect = aspect;
        state.ir.vres = vres;
        state.ir.offset = offset;
    }
}

fn wii_reporting_format(slot_idx: usize) -> Option<(i32, bool)> {
    let fmt = WPAD_FORMAT.get(slot_idx)?.load(Ordering::Acquire);
    let has_expansion = slot_is_wii_remote(slot_idx)
        && unsafe { WPAD_DATA_STATE[slot_idx].exp.type_ != WPAD_EXP_NONE as i32 };
    Some((fmt, has_expansion))
}

fn send_wii_report_type(slot_idx: usize, fmt: i32, has_expansion: bool) -> bool {
    let Some((continuous, report_type)) = report_type_for_format(fmt, has_expansion) else {
        return false;
    };
    let flags = if continuous { 0x06 } else { 0x02 };
    send_wii_raw_command(slot_idx, &mut [WM_CMD_REPORT_TYPE, flags, report_type])
}

fn refresh_wii_remote_reporting(slot_idx: usize) -> bool {
    let Some((fmt, has_expansion)) = wii_reporting_format(slot_idx) else {
        return false;
    };
    let configured = if fmt == WPAD_FMT_BTNS_ACC_IR {
        enable_wii_ir(slot_idx, has_expansion)
    } else {
        disable_wii_ir(slot_idx)
    };
    // The setup queues a status request. Like Wiiuse, reselect the input
    // mode in that status handler after the camera has switched mode.
    if !configured {
        return false;
    }
    with_slot_mut(slot_idx, |slot| slot.reporting_configured = true).is_some()
}

fn enable_wii_ir(slot_idx: usize, has_expansion: bool) -> bool {
    let wii_u_pro = with_slot(slot_idx, |slot| slot.wii_u_pro).unwrap_or(false);
    if wii_u_pro {
        return request_wii_status(slot_idx);
    }
    sync_ir_config(slot_idx);
    let sensitivity = ir_sensitivity_blocks(current_ir_sensitivity());
    if !send_wii_simple_command(slot_idx, WM_CMD_IR, &[0x04], true) {
        return false;
    }
    if !send_wii_simple_command(slot_idx, WM_CMD_IR_2, &[0x04], true) {
        return false;
    }
    if !send_wii_write(slot_idx, WM_REG_IR, &[0x08]) {
        return false;
    }
    if !send_wii_write(slot_idx, WM_REG_IR_BLOCK1, &sensitivity.block1) {
        return false;
    }
    if !send_wii_write(slot_idx, WM_REG_IR_BLOCK2, &sensitivity.block2) {
        return false;
    }
    if !send_wii_write(
        slot_idx,
        WM_REG_IR_MODENUM,
        &[ir_mode_for_expansion(has_expansion)],
    ) {
        return false;
    }
    if !request_wii_status(slot_idx) {
        return false;
    }
    with_slot_mut(slot_idx, |slot| {
        slot.ir_enabled = true;
    });
    true
}

fn disable_wii_ir(slot_idx: usize) -> bool {
    let was_enabled = with_slot(slot_idx, |slot| slot.ir_enabled).unwrap_or(false);
    if should_send_ir_disable_commands(was_enabled) {
        if !send_wii_simple_command(slot_idx, WM_CMD_IR, &[0x00], true) {
            return false;
        }
        if !send_wii_simple_command(slot_idx, WM_CMD_IR_2, &[0x00], true) {
            return false;
        }
    }
    if !request_wii_status(slot_idx) {
        return false;
    }
    with_slot_mut(slot_idx, |slot| {
        slot.ir_enabled = false;
    });
    true
}

const fn should_send_ir_disable_commands(ir_enabled: bool) -> bool {
    ir_enabled
}

fn request_initial_expansion_id(slot_idx: usize) -> bool {
    let Some(()) = with_slot_mut(slot_idx, |slot| {
        slot.pending_read = PendingReadKind::InitialExpansionId;
        slot.read = ReadAssembly::new(WM_EXP_ID, 6);
    }) else {
        return false;
    };
    if send_wii_read(slot_idx, WM_EXP_ID, 6) {
        true
    } else {
        let _ = with_slot_mut(slot_idx, |slot| {
            slot.pending_read = PendingReadKind::None;
        });
        false
    }
}

fn request_wii_calibration(slot_idx: usize) -> bool {
    let Some(()) = with_slot_mut(slot_idx, |slot| {
        slot.pending_read = PendingReadKind::WiiRemoteCalibration;
        slot.read = ReadAssembly::new(WM_MEM_OFFSET_CALIBRATION, 8);
    }) else {
        return false;
    };
    if send_wii_read(slot_idx, WM_MEM_OFFSET_CALIBRATION, 8) {
        true
    } else {
        let _ = with_slot_mut(slot_idx, |slot| {
            slot.pending_read = PendingReadKind::None;
        });
        false
    }
}

fn begin_expansion_handshake(slot_idx: usize) -> bool {
    let Some(action) = with_slot_mut(slot_idx, |slot| {
        slot.expansion_handshake_active = true;
        slot.expansion_setup.start()
    }) else {
        return false;
    };
    let Some(action) = action else {
        return false;
    };
    if !submit_expansion_action(slot_idx, action) {
        if !abort_wii_command_queue(slot_idx) {
            return false;
        }
        return false;
    }
    true
}

fn submit_expansion_action(slot_idx: usize, action: ExpansionSetupAction) -> bool {
    match action {
        ExpansionSetupAction::WriteEnableOne => send_wii_write_tagged(
            slot_idx,
            WM_EXP_MEM_ENABLE1,
            &[0x55],
            CommandTag::ExpansionEnableOne,
        ),
        ExpansionSetupAction::WriteEnableTwo => send_wii_write_tagged(
            slot_idx,
            WM_EXP_MEM_ENABLE2,
            &[0x00],
            CommandTag::ExpansionEnableTwo,
        ),
        ExpansionSetupAction::ReadCalibration => {
            let Some(()) = with_slot_mut(slot_idx, |slot| {
                slot.pending_read = PendingReadKind::ExpansionCalibration;
                slot.read = ReadAssembly::new(WM_EXP_MEM_CALIBR, 224);
            }) else {
                return false;
            };
            send_wii_read(slot_idx, WM_EXP_MEM_CALIBR, 224)
        }
    }
}

fn initialize_wii_remote(slot_idx: usize) -> bool {
    if !with_slot_mut(slot_idx, |slot| {
        slot.kind = ControllerKind::WiiRemote;
        slot.wii_initialized = true;
        slot.pending_read = PendingReadKind::None;
        slot.expansion_handshake_active = false;
        slot.ir_enabled = false;
        slot.reporting_configured = false;
    })
    .is_some()
    {
        return false;
    }

    sync_ir_config(slot_idx);
    // Keep the periodic timer phase; only start counting for this slot.
    with_idle_ages(|ages| ages[slot_idx].start());

    let mut led_command = wii_remote_led_command(slot_idx);
    if !send_wii_raw_command(slot_idx, &mut led_command) {
        return false;
    }

    // libogc serializes the initial handshake: status, optional expansion ID,
    // accelerometer calibration, then a final status/report refresh.
    request_wii_status(slot_idx)
}

const fn wii_remote_led_command(channel: usize) -> [u8; 2] {
    wii_remote_led_mask_command(1 << (channel % 4))
}

const fn wii_remote_led_mask_command(mask: u8) -> [u8; 2] {
    [WM_CMD_LED, (mask << 4) | 0x02]
}

/// Set a player indicator without changing the WPAD channel or pairing.
pub(super) fn set_remote_player_led(slot_idx: usize, player: Option<u8>) -> i32 {
    let _guard = ServiceGuard(lwp::critical_enter());
    let mask = player.map_or(0, |player| 1 << player);
    let Some((ready, previous)) = with_slot(slot_idx, |slot| {
        (
            slot.is_wii_remote() && !slot.wii_u_pro && slot.initial_handshake.is_complete(),
            slot.player_led_mask,
        )
    }) else {
        return WPAD_ERR_NO_CONTROLLER as i32;
    };
    if !ready {
        return WPAD_ERR_NOT_READY as i32;
    }
    if previous.unwrap_or(1 << (slot_idx % 4)) != mask
        && !send_wii_raw_command(slot_idx, &mut wii_remote_led_mask_command(mask))
    {
        return WPAD_ERR_TRANSFER as i32;
    }
    let _ = with_slot_mut(slot_idx, |slot| slot.player_led_mask = Some(mask));
    WPAD_ERR_NONE as i32
}

fn handle_wii_status_report(slot_idx: usize, report: &[u8]) -> bool {
    let Some(status) = RemoteStatusReport::decode(report) else {
        return false;
    };
    let Some(chan) = valid_chan(slot_idx as i32) else {
        return false;
    };

    if status.speaker {
        SPEAKER_OBSERVATION[chan].fetch_or(SPEAKER_REPORTED, Ordering::AcqRel);
    } else {
        SPEAKER_OBSERVATION[chan].fetch_and(!SPEAKER_REPORTED, Ordering::AcqRel);
    }

    let mut needs_init = false;
    let mut handshake_complete = false;
    let mut reporting = StatusReporting::Defer;
    let mut pending_read = PendingReadKind::None;
    let Some(()) = with_slot_mut(slot_idx, |slot| unsafe {
        slot.kind = ControllerKind::WiiRemote;
        let attachment_changed = slot.attachment_present != status.attachment;
        reporting = slot
            .initial_handshake
            .status_reporting(slot.reporting_configured, attachment_changed);
        slot.attachment_present = status.attachment;
        slot.ir_enabled = status.ir;
        needs_init = !slot.wii_initialized;
        handshake_complete = slot.initial_handshake.is_complete();
        pending_read = slot.pending_read;
        if !status.attachment && handshake_complete {
            slot.expansion_handshake_active = false;
            slot.expansion_setup.complete();
            if !matches!(pending_read, PendingReadKind::UserRead) {
                slot.pending_read = PendingReadKind::None;
            }
            WPAD_DATA_STATE[chan].exp.type_ = WPAD_EXP_NONE as i32;
            WPAD_DATA_STATE[chan].data_present &= !WPAD_DATA_EXPANSION;
        }
        WPAD_DATA_STATE[chan].battery_level = status.battery_level;
        super::WPAD_BATTERY_CRITICAL[chan].store(status.battery_critical, Ordering::Release);
    }) else {
        return false;
    };

    if needs_init {
        return initialize_wii_remote(slot_idx);
    }

    if !handshake_complete {
        if !matches!(pending_read, PendingReadKind::None) {
            return true;
        }
        let Some(action) = with_slot_mut(slot_idx, |slot| {
            slot.initial_handshake.status_report(status.attachment)
        })
        .and_then(Result::ok) else {
            return false;
        };
        return request_initial_handshake_action(slot_idx, action);
    }

    let Some(expansion_handshake_available) = with_slot(slot_idx, |slot| {
        !slot.expansion_handshake_active && matches!(slot.pending_read, PendingReadKind::None)
    }) else {
        return false;
    };
    let needs_expansion = status.attachment
        && expansion_handshake_available
        && unsafe { WPAD_DATA_STATE[chan].exp.type_ == WPAD_EXP_NONE as i32 };
    if needs_expansion {
        return begin_expansion_handshake(slot_idx);
    }
    match reporting {
        StatusReporting::Defer => true,
        StatusReporting::Configure => refresh_wii_remote_reporting(slot_idx),
        StatusReporting::ReportType => wii_reporting_format(slot_idx)
            .is_some_and(|(fmt, has_expansion)| send_wii_report_type(slot_idx, fmt, has_expansion)),
    }
}

fn handle_wii_read_report(slot_idx: usize, report: &[u8]) -> bool {
    let Some(chan) = valid_chan(slot_idx as i32) else {
        return false;
    };
    if !apply_read_report_buttons(unsafe { &mut WPAD_DATA_STATE[chan] }, report) {
        return false;
    }
    let Some(pending) = with_slot(slot_idx, |slot| slot.pending_read) else {
        return true;
    };
    if matches!(pending, PendingReadKind::None) {
        return true;
    }

    let outcome = with_slot_mut(slot_idx, |slot| slot.read.apply_report(report));
    let Some(outcome) = outcome else {
        return false;
    };

    match outcome {
        ReadFragmentResult::Incomplete => true,
        ReadFragmentResult::Error(_) => {
            let retry_status = matches!(
                pending,
                PendingReadKind::InitialExpansionId | PendingReadKind::WiiRemoteCalibration
            );
            let reset = with_slot_mut(slot_idx, |slot| {
                slot.pending_read = PendingReadKind::None;
                if matches!(pending, PendingReadKind::UserRead) {
                    slot.user_read_result = Some(Err(0xff));
                }
                slot.expansion_handshake_active = false;
                slot.expansion_setup.complete();
                if retry_status {
                    slot.initial_handshake.retry();
                }
            });
            if reset.is_none() {
                return false;
            }
            let requested = if retry_status {
                request_wii_status(slot_idx)
            } else {
                true
            };
            let completed = complete_wii_response(slot_idx, WM_CMD_READ_DATA);
            requested && completed
        }
        ReadFragmentResult::Complete(_) => {
            let mut need_refresh = false;
            let mut initial_followup = None;
            let mut invalid_handshake_transition = false;
            let mut retry_expansion_calibration = false;
            let Some(()) = with_slot_mut(slot_idx, |slot| {
                match pending {
                    PendingReadKind::InitialExpansionId => {
                        if slot.read.requested() < 6 {
                            slot.initial_handshake.retry();
                            invalid_handshake_transition = true;
                        } else {
                            let buffer = slot.read.buffer();
                            let id =
                                u32::from_be_bytes([buffer[2], buffer[3], buffer[4], buffer[5]]);
                            match complete_initial_expansion_id(slot, id) {
                                Ok(action) => initial_followup = Some(action),
                                Err(_) => {
                                    slot.initial_handshake.retry();
                                    invalid_handshake_transition = true;
                                }
                            }
                        }
                    }
                    PendingReadKind::WiiRemoteCalibration => {
                        slot.accel_calib = wiimote_calibration_or_default(
                            &slot.read.buffer()[..slot.read.requested()],
                        );
                        match slot.initial_handshake.calibration_complete() {
                            Ok(action) => initial_followup = Some(action),
                            Err(_) => {
                                slot.initial_handshake.retry();
                                invalid_handshake_transition = true;
                            }
                        }
                    }
                    PendingReadKind::ExpansionCalibration => {
                        let calibration_data = slot.read.buffer();
                        let is_wiiboard = calibration_data
                            .get(220..224)
                            .is_some_and(|id| id == 0xa4200402u32.to_be_bytes());
                        let is_nunchuk = calibration_data
                            .get(220..224)
                            .is_some_and(|id| id == 0xa4200000u32.to_be_bytes());
                        let retry_board = is_wiiboard
                            && BalanceBoardCalibration::requires_retry(calibration_data);
                        let retry_nunchuk =
                            is_nunchuk && NunchukCalibration::requires_retry(calibration_data);
                        if retry_board || retry_nunchuk {
                            slot.read = ReadAssembly::new(WM_EXP_MEM_CALIBR, 224);
                            retry_expansion_calibration = true;
                        } else {
                            unsafe {
                                if decode_expansion_calibration(
                                    calibration_data,
                                    &mut WPAD_DATA_STATE[chan].exp,
                                ) {
                                    if is_nunchuk {
                                        slot.configure_nunchuk_packet_seed();
                                    }
                                    WPAD_DATA_STATE[chan].data_present |= WPAD_DATA_EXPANSION;
                                    need_refresh = true;
                                } else {
                                    WPAD_DATA_STATE[chan].exp.type_ = WPAD_EXP_NONE as i32;
                                    WPAD_DATA_STATE[chan].data_present &= !WPAD_DATA_EXPANSION;
                                }
                            }
                            slot.expansion_handshake_active = false;
                            slot.expansion_setup.complete();
                        }
                    }
                    PendingReadKind::UserRead => {
                        slot.user_read_result = Some(Ok(slot.read.received()));
                    }
                    PendingReadKind::None => {}
                }
                if pending != PendingReadKind::ExpansionCalibration || !retry_expansion_calibration
                {
                    slot.pending_read = PendingReadKind::None;
                }
            }) else {
                return false;
            };
            if invalid_handshake_transition {
                if !complete_wii_response(slot_idx, WM_CMD_READ_DATA) {
                    return false;
                }
                return false;
            }
            let followup = match pending {
                PendingReadKind::InitialExpansionId | PendingReadKind::WiiRemoteCalibration => {
                    initial_followup
                        .is_some_and(|action| request_initial_handshake_action(slot_idx, action))
                }
                PendingReadKind::ExpansionCalibration => {
                    if retry_expansion_calibration {
                        if send_wii_read(slot_idx, WM_EXP_MEM_CALIBR, 224) {
                            true
                        } else {
                            let Some(()) = with_slot_mut(slot_idx, |slot| {
                                slot.pending_read = PendingReadKind::None;
                                slot.expansion_handshake_active = false;
                                unsafe {
                                    WPAD_DATA_STATE[chan].exp.type_ = WPAD_EXP_NONE as i32;
                                    WPAD_DATA_STATE[chan].data_present &= !WPAD_DATA_EXPANSION;
                                }
                            }) else {
                                return false;
                            };
                            false
                        }
                    } else if need_refresh {
                        refresh_wii_remote_reporting(slot_idx)
                    } else {
                        true
                    }
                }
                PendingReadKind::UserRead | PendingReadKind::None => true,
            };
            let completed = complete_wii_response(slot_idx, WM_CMD_READ_DATA);
            followup && completed
        }
    }
}

fn handle_wii_remote_report(slot_idx: usize, report: &[u8]) -> bool {
    handle_wii_remote_report_guarded(slot_idx, report, None)
}

fn handle_wii_remote_report_guarded(
    slot_idx: usize,
    report: &[u8],
    held: Option<&ServiceGuard>,
) -> bool {
    let Some(report_type) = report.first().copied() else {
        return false;
    };
    if !(0x20..=0x37).contains(&report_type) {
        return false;
    }

    if !slot_is_wii_remote(slot_idx) {
        return false;
    }

    match report_type {
        0x20 => {
            handle_wii_status_report(slot_idx, report)
                && complete_wii_response(slot_idx, WM_CMD_CTRL_STATUS)
        }
        0x21 => handle_wii_read_report(slot_idx, report),
        0x22 => {
            let Some(ack) = decode_ack_report(report) else {
                return false;
            };
            let Some(chan) = valid_chan(slot_idx as i32) else {
                return false;
            };
            if !apply_read_report_buttons(unsafe { &mut WPAD_DATA_STATE[chan] }, report) {
                return false;
            }
            complete_wii_ack(slot_idx, ack)
        }
        0x30..=0x37 => {
            let Some(chan) = valid_chan(slot_idx as i32) else {
                return false;
            };
            let (prev, generation, explicit, mut native_ir) = {
                let _guard = held.is_none().then(|| ServiceGuard(lwp::critical_enter()));
                if matches!(report_type, 0x33 | 0x36 | 0x37) && !slot_is_wii_remote(slot_idx) {
                    return false;
                }
                let mut prev = unsafe { WPAD_DATA_STATE[chan] };
                retain_ir_config(chan, &mut prev);
                (
                    prev,
                    IR_GENERATION[chan].load(Ordering::Relaxed),
                    IR_RESOLUTION_SET[chan].load(Ordering::Relaxed),
                    unsafe { (&*core::ptr::addr_of!(RAW_IR_HISTORY)).snapshot(chan) },
                )
            };
            let mut current = prev;
            let Some((accel_calib, nunchuk_seed)) = with_slot(slot_idx, |slot| {
                (slot.accel_calib, slot.nunchuk_calibration_seed)
            }) else {
                return false;
            };
            if shape_wiimote_input_report(
                &prev,
                &mut current,
                &accel_calib,
                report,
                &mut native_ir.sizes,
            ) {
                if explicit && current.data_present & crate::WPAD_DATA_IR != 0 {
                    let maxima = current.ir.vres.map(|size| size.saturating_sub(1));
                    crate::wii_remote::project_ir(&mut current.ir, maxima);
                }
                let queued = {
                    let _guard = held.is_none().then(|| ServiceGuard(lwp::critical_enter()));
                    if IR_GENERATION[chan].load(Ordering::Relaxed) != generation {
                        crate::invalidate_ir_sample(&mut current);
                    }
                    if matches!(report_type, 0x33 | 0x36 | 0x37)
                        && (!slot_is_wii_remote(slot_idx)
                            || !unsafe { (&mut *addr_of_mut!(RAW_IR_HISTORY)).commit(native_ir) })
                    {
                        // Link ownership vanished or fresh WPAD initialization
                        // occurred while decoding outside the IRQ section.
                        return false;
                    }
                    retain_ir_config(chan, &mut current);
                    unsafe {
                        if current.exp.type_ == WPAD_EXP_NUNCHUK as i32
                            && current.data_present & WPAD_DATA_EXPANSION != 0
                        {
                            // A delivered event can write back its filter result to
                            // the data snapshot. Never reuse it as a packet seed.
                            let calibration = &mut current.exp.u.nunchuk.accel_calib;
                            (
                                calibration.st_roll,
                                calibration.st_pitch,
                                calibration.st_alpha,
                            ) = nunchuk_seed;
                        }
                        WPAD_DATA_STATE[chan] = current;
                    }
                    let queued = wii_handshake_complete(chan);
                    if queued {
                        crate::enqueue_event(chan, current);
                    }
                    queued
                };
                if queued {
                    mark_activity_for_data(chan, &current);
                }
            }
            true
        }
        _ => false,
    }
}

fn finish_hid_disconnect(slot: usize, reason: Option<u8>) {
    let (owned_wii, awaiting_reason) = with_slot(slot, |state| {
        (
            state.owns_wpad_channel(),
            state.awaiting_wii_disconnect_reason,
        )
    })
    .unwrap_or((false, false));
    // A closing L2CAP pair can retire input before ACL supplies its reason.
    if owned_wii {
        crate::retire_event_bufs(slot);
    }
    clear_slot(slot);
    clear_hid_snapshot(slot);
    if reason.is_none() && (owned_wii || awaiting_reason) {
        let _ = with_slot_mut(slot, |state| state.awaiting_wii_disconnect_reason = true);
    } else if let Some(reason) = reason
        && (owned_wii || awaiting_reason)
        && WPAD_GLOBAL_STATUS.load(Ordering::Acquire) == WPAD_STATE_ENABLED
    {
        crate::notify_remote_disconnect(slot, reason);
    }
}

fn clear_slot(slot_idx: usize) {
    stop_counting_idle(slot_idx);
    clear_stream(slot_idx);
    reset_activity(slot_idx);
    let _ = with_slot_mut(slot_idx, |slot| *slot = ControllerSlot::new());
    if let Some(chan) = valid_chan(slot_idx as i32) {
        WPAD_SPEAKER[chan].store(false, Ordering::Release);
        SPEAKER_OBSERVATION[chan].store(0, Ordering::Release);
        WPAD_RUMBLE[chan].store(false, Ordering::Release);
        WPAD_STREAM_LEN[chan].store(0, Ordering::Release);
        set_connected(chan, false);
        reset_data(chan);
    }
}

fn hide_searching_wii_remote(slot_idx: usize) {
    let hidden = with_slot_mut(slot_idx, mark_search_disconnect).unwrap_or(false);
    if !hidden {
        return;
    }
    stop_counting_idle(slot_idx);
    clear_stream(slot_idx);
    if let Some(chan) = valid_chan(slot_idx as i32) {
        WPAD_SPEAKER[chan].store(false, Ordering::Release);
        SPEAKER_OBSERVATION[chan].store(0, Ordering::Release);
        WPAD_RUMBLE[chan].store(false, Ordering::Release);
        WPAD_STREAM_LEN[chan].store(0, Ordering::Release);
        set_connected(chan, false);
        reset_data(chan);
    }
}

fn clear_all_slots() {
    for idx in 0..MAX_POWERPC_SLOTS {
        clear_slot(idx);
    }
}

struct ServiceGuard(u32);
impl Drop for ServiceGuard {
    fn drop(&mut self) {
        lwp::critical_exit(self.0);
    }
}
fn with_bt_input_queue<T>(f: impl FnOnce(&mut bt::BluetoothInputQueue) -> T) -> T {
    let _guard = ServiceGuard(lwp::critical_enter());
    // SAFETY: this is the only access to BT_INPUT_QUEUE, and the guard
    // serializes the producer, consumer, and compatibility-state updates.
    unsafe { f(&mut *BT_INPUT_QUEUE.0.get()) }
}
fn with_host<T>(f: impl FnOnce(&mut bt::WiiHidHost) -> T) -> Option<T> {
    let _guard = ServiceGuard(lwp::critical_enter());
    if !BT_HOST_READY.load(Ordering::Acquire) {
        return None;
    }
    // All service access is serialized. IOS callbacks only own request state.
    Some(unsafe { f(&mut *addr_of_mut!(BT_HOST).cast::<bt::WiiHidHost>()) })
}
fn now_ms() -> u64 {
    lwp::now_ticks() / (lwp::TICKS_PER_SECOND / 1000)
}

pub(crate) fn bluetooth_diagnostics() -> bt::HostDiagnostics {
    with_host(|host| host.diagnostics()).unwrap_or_else(|| bt::HidHost::new().diagnostics())
}
pub(crate) fn set_joycon_peer_auth_probe(peer_first: bool) -> bool {
    with_host(|host| host.set_joycon_peer_auth_probe(peer_first)) == Some(true)
}

pub(crate) fn set_joycon_peripheral_probe(peripheral: bool) -> bool {
    with_host(|host| host.set_joycon_peripheral_probe(peripheral)) == Some(true)
}

pub(crate) fn bluetooth_switch_idle_seconds() -> Option<u32> {
    with_host(|host| host.switch_idle_seconds())
}

pub(crate) fn set_bluetooth_switch_idle_seconds(seconds: u32) -> bool {
    with_host(|host| host.set_switch_idle_seconds(seconds, now_ms())).is_some()
}

pub(crate) fn bluetooth_switch_calibration(slot: usize) -> Option<bt::switch::SwitchCalibration> {
    with_host(|host| host.switch_calibration(slot)).flatten()
}
pub(crate) fn bluetooth_switch_colors(
    slot: usize,
    generation: u32,
    handle: u16,
) -> Option<bt::switch::SwitchColors> {
    with_current_hid_link(slot, generation, handle, |host, state| {
        host.switch_colors(slot, handle, state.address)
    })
    .flatten()
}
fn with_current_hid_link<T>(
    slot: usize,
    generation: u32,
    handle: u16,
    submit: impl FnOnce(&mut bt::WiiHidHost, crate::BluetoothHidState) -> T,
) -> Option<T> {
    with_host(|host| {
        if slot >= bt::HID_SLOTS {
            return None;
        }
        // SAFETY: with_host holds the service critical section for HID_INPUT.
        let state = unsafe { HID_INPUT[slot] };
        (state.connected && state.generation == generation && state.handle == handle)
            .then(|| submit(host, state))
    })
    .flatten()
}
pub(crate) fn bluetooth_disconnect_bonded_joycon(
    slot: usize,
    generation: u32,
    handle: u16,
) -> Result<(), bt::Failure> {
    with_current_hid_link(slot, generation, handle, |host, _| {
        host.disconnect_bonded_joycon(slot)
    })
    .ok_or(bt::Failure::Protocol)?
}
pub(crate) fn bluetooth_switch_player_lights(
    slot: usize,
    generation: u32,
    handle: u16,
    mask: u8,
) -> bool {
    with_current_hid_link(slot, generation, handle, |host, _| {
        host.set_switch_player_lights(slot, handle, mask)
    })
    .unwrap_or(false)
}
pub(crate) fn bluetooth_switch_locator(
    slot: usize,
    generation: u32,
    handle: u16,
    mask: u8,
    active: bool,
) -> bool {
    with_current_hid_link(slot, generation, handle, |host, _| {
        host.set_switch_locator(slot, handle, mask, active)
    })
    .unwrap_or(false)
}
pub(crate) fn bluetooth_hid_state(slot: usize) -> crate::BluetoothHidState {
    let _guard = ServiceGuard(lwp::critical_enter());
    if slot >= bt::HID_SLOTS {
        return crate::BluetoothHidState::EMPTY;
    }
    unsafe { HID_INPUT[slot] }
}
pub(crate) fn bluetooth_hid_next_event() -> Option<bt::BluetoothInputEvent> {
    with_bt_input_queue(|queue| queue.pop())
}

fn hid_queue_error_code(error: bt::BluetoothInputQueueError) -> i32 {
    match error {
        bt::BluetoothInputQueueError::Full => crate::WPAD_ERR_HID_QUEUE_FULL,
        bt::BluetoothInputQueueError::InvalidSlot
        | bt::BluetoothInputQueueError::AlreadyConnected
        | bt::BluetoothInputQueueError::NotConnected
        | bt::BluetoothInputQueueError::StaleGeneration
        | bt::BluetoothInputQueueError::ReportTooLarge
        | bt::BluetoothInputQueueError::GenerationExhausted => WPAD_ERR_TRANSFER as i32,
    }
}

/// Queue one disconnection before clearing the compatibility snapshot. A
/// repeated host disconnection after a local disconnect is an expected
/// duplicate and does not create a second input event.
fn enqueue_hid_disconnect(slot: usize, reason: u8) -> Result<bool, i32> {
    if slot >= bt::HID_SLOTS {
        return Err(WPAD_ERR_TRANSFER as i32);
    }
    with_bt_input_queue(|queue| {
        let state = unsafe {
            core::ptr::addr_of!(HID_INPUT)
                .cast::<crate::BluetoothHidState>()
                .add(slot)
                .read()
        };
        if !state.connected || state.family == Some(bt::ControllerFamily::WiiRemote) {
            return Ok(false);
        }
        let Some(generation) = queue.active_generation(slot) else {
            return Err(WPAD_ERR_TRANSFER as i32);
        };
        queue
            .push_disconnected(slot, generation, reason)
            .map_err(hid_queue_error_code)?;
        unsafe {
            addr_of_mut!(HID_INPUT)
                .cast::<crate::BluetoothHidState>()
                .add(slot)
                .write(crate::BluetoothHidState::EMPTY);
        }
        Ok(true)
    })
}

fn clear_hid_snapshot(slot: usize) {
    if slot < bt::HID_SLOTS {
        let _guard = ServiceGuard(lwp::critical_enter());
        unsafe {
            addr_of_mut!(HID_INPUT)
                .cast::<crate::BluetoothHidState>()
                .add(slot)
                .write(crate::BluetoothHidState::EMPTY);
        }
    }
}

fn process_hid_event(event: bt::HidEvent, registration_save_failed: &mut bool) -> Result<(), i32> {
    // Shutdown has already published disconnections and cleared input slots.
    // Reports accepted before shutdown must not recreate a connection or enter
    // the generic HID queue without a live generation. Consume only those
    // obsolete input events; terminal events and stored keys still run below.
    if matches!(
        &event,
        bt::HidEvent::Connected { .. } | bt::HidEvent::Report { .. }
    ) && bluetooth_diagnostics().stage == bt::HostStage::Closing
    {
        return Ok(());
    }
    match event {
        bt::HidEvent::Connected {
            slot,
            address,
            handle,
            family,
            calibration,
            guest_pairing,
            guest_key,
        } => {
            if slot >= bt::HID_SLOTS {
                return Err(WPAD_ERR_TRANSFER as i32);
            }
            // A disconnected event can be queued after Connected before this
            // thread drains either event. Do not initialize a controller from
            // an obsolete Connected event; its following Disconnected event
            // will clear the WPAD slot.
            if !with_host(|host| host.has_link(slot)).unwrap_or(false) {
                return Ok(());
            }
            // WPAD_Search may race with a Connected event that the adapter
            // worker queued before the disconnect request. Do not republish a
            // controller that the search has already hidden.
            if !with_slot(slot, should_accept_connected_event).unwrap_or(false) {
                return Ok(());
            }
            let kind = if family == bt::ControllerFamily::WiiRemote {
                ControllerKind::WiiRemote
            } else if family.is_switch() {
                ControllerKind::Switch
            } else {
                ControllerKind::Generic
            };
            if family.is_switch() && calibration.is_none() {
                return Err(WPAD_ERR_TRANSFER as i32);
            }
            if guest_pairing
                && family == bt::ControllerFamily::WiiRemote
                && let Some(key) = guest_key
            {
                record_guest_pairing(address, key)?;
            }
            with_bt_input_queue(|queue| {
                let generation = if family == bt::ControllerFamily::WiiRemote {
                    0
                } else {
                    queue
                        .push_connected(slot, address, handle, family, calibration)
                        .map_err(hid_queue_error_code)?
                };
                unsafe {
                    HID_INPUT[slot] = crate::BluetoothHidState {
                        connected: true,
                        address,
                        handle,
                        family: Some(family),
                        generation,
                        ..crate::BluetoothHidState::EMPTY
                    };
                }
                Ok::<(), i32>(())
            })?;
            let _ = with_slot_mut(slot, |state| {
                *state = ControllerSlot {
                    active: true,
                    kind,
                    ..ControllerSlot::new()
                };
            });
            if kind == ControllerKind::WiiRemote {
                SPEAKER_OBSERVATION[slot].store(0, Ordering::Release);
                set_connected(slot, true);
                if !initialize_wii_remote(slot) {
                    if !with_host(|host| host.has_link(slot)).unwrap_or(false) {
                        clear_slot(slot);
                        clear_hid_snapshot(slot);
                        return Ok(());
                    }
                    // The event won't be replayed; don't leave a ghost slot.
                    let _ = with_host(|host| host.disconnect(slot));
                    clear_slot(slot);
                    clear_hid_snapshot(slot);
                    return Err(WPAD_ERR_TRANSFER as i32);
                }
            }
        }
        bt::HidEvent::RegisteredWiiRemote { address, name } => {
            *registration_save_failed |= save_registered_remote(address, name).is_err();
        }
        bt::HidEvent::Report { slot, data } => {
            if slot >= bt::HID_SLOTS {
                return Err(WPAD_ERR_TRANSFER as i32);
            }
            if slot_is_search_disconnect_pending(slot) {
                return Ok(());
            }
            if slot_is_wii_remote(slot) {
                if !handle_wii_remote_report(slot, &data) {
                    return Err(WPAD_ERR_TRANSFER as i32);
                }
            } else {
                with_bt_input_queue(|queue| unsafe {
                    let generation = queue
                        .active_generation(slot)
                        .ok_or(WPAD_ERR_TRANSFER as i32)?;
                    queue
                        .push_report(slot, generation, &data)
                        .map_err(hid_queue_error_code)?;
                    let state = &mut HID_INPUT[slot];
                    state.report[..data.len()].copy_from_slice(&data);
                    state.report_len = data.len() as u16;
                    state.report_count = state.report_count.wrapping_add(1);
                    Ok::<(), i32>(())
                })?;
            }
        }
        bt::HidEvent::Disconnected { slot, reason } => {
            if slot >= bt::HID_SLOTS {
                return Err(WPAD_ERR_TRANSFER as i32);
            }
            enqueue_hid_disconnect(slot, reason)?;
            finish_hid_disconnect(slot, Some(reason));
        }
        bt::HidEvent::ChannelDisconnected { slot, channel } => {
            if slot >= bt::HID_SLOTS {
                return Err(WPAD_ERR_TRANSFER as i32);
            }
            let bit = match channel {
                bt::HidChannel::Control => 1,
                bt::HidChannel::Interrupt => 2,
            };
            let will_close_last_channel =
                with_slot(slot, |state| (state.closed_hid_channels | bit) == 3).unwrap_or(false);
            if will_close_last_channel {
                enqueue_hid_disconnect(slot, 0)?;
            }
            let all_closed = with_slot_mut(slot, |state| {
                close_hid_channel(&mut state.closed_hid_channels, channel)
            })
            .unwrap_or(false);
            if all_closed {
                finish_hid_disconnect(slot, None);
            }
        }
        bt::HidEvent::HostSyncButton { held } => {
            // WPAD drains events on the application thread without the host lock.
            if let Some(callback) = unsafe { crate::HOSTSYNC_CB } {
                unsafe { callback(u32::from(held)) };
            } else if !held {
                // Never erase saved pairings on a long press. That operation
                // must remain explicit.
                let _ = start_pairing();
            }
        }
        bt::HidEvent::Failed { .. } => {}
    }
    Ok(())
}

pub(crate) fn set_data_format(chan: i32, fmt: i32) -> i32 {
    let all_channels = chan == WPAD_CHAN_ALL;
    if all_channels {
        for idx in 0..WPAD_MAX_DEVICES {
            let ret = set_data_format(idx as i32, fmt);
            if ret < WPAD_ERR_NONE as i32 {
                return ret;
            }
        }
        return WPAD_ERR_NONE as i32;
    }
    let Some(chan) = valid_chan(chan) else {
        return WPAD_ERR_BAD_CHANNEL as i32;
    };
    let connected = WPAD_CONNECTED[chan].load(Ordering::Acquire);
    let result = crate::store_data_format(
        &WPAD_FORMAT[chan],
        WPAD_GLOBAL_STATUS.load(Ordering::Acquire),
        fmt,
    );
    if result != WPAD_ERR_NONE as i32 || !connected {
        return result;
    }
    if slot_is_wii_remote(chan)
        && with_slot(chan, |slot| slot.initial_handshake.is_complete()).unwrap_or(false)
        && !refresh_wii_remote_reporting(chan)
    {
        return WPAD_ERR_TRANSFER as i32;
    }
    WPAD_ERR_NONE as i32
}

fn wii_handshake_complete(chan: usize) -> bool {
    with_slot(chan, |slot| slot.initial_handshake.is_complete()).unwrap_or(false)
}

pub(super) fn finish_event_orientation(chan: usize, event: &mut WpadData) {
    if event.err != WPAD_ERR_NONE {
        return;
    }
    let _ = with_slot_mut(chan, |slot| {
        if slot.is_wii_remote() {
            crate::wii_remote::smooth_remote_orientation(
                &mut slot.accel_calib,
                &mut slot.read_orientation,
                event,
            );
            finish_nunchuk_orientation(&mut slot.read_nunchuk_orientation, event);
        }
    });
}

#[cfg(feature = "dolphin-probe-hooks")]
pub(super) fn discard_probe_slot_unused(chan: usize) -> bool {
    with_slot(chan, |slot| !slot.active).unwrap_or(false)
}

pub(super) fn native_handshake_pending(chan: usize) -> bool {
    with_slot(chan, |slot| {
        slot.is_wii_remote() && !slot.initial_handshake.is_complete()
    })
    .unwrap_or(false)
}

pub(crate) fn probe(chan: i32, type_: *mut u32) -> i32 {
    let Some(chan) = valid_chan(chan) else {
        return WPAD_ERR_BAD_CHANNEL as i32;
    };
    let status = probe_status(
        WPAD_GLOBAL_STATUS.load(Ordering::Acquire),
        WPAD_CONNECTED[chan].load(Ordering::Acquire),
        with_slot(chan, |slot| slot.initial_handshake.is_complete()).unwrap_or(false),
    );
    if status != WPAD_ERR_NONE as i32 {
        return probe_result(status, type_, 0);
    }
    let expansion_type =
        unsafe { crate::probe_expansion_type_for_wii(WPAD_DATA_STATE[chan].exp.type_) };
    probe_result(status, type_, expansion_type)
}

fn probe_result(status: i32, type_: *mut u32, expansion_type: u32) -> i32 {
    if status == WPAD_ERR_NONE as i32 && !type_.is_null() {
        unsafe { *type_ = expansion_type };
    }
    status
}

fn start_native_ir_service(_guard: &ServiceGuard) {
    unsafe { (&mut *addr_of_mut!(RAW_IR_HISTORY)).start_service() };
}

pub(crate) fn init() -> i32 {
    {
        let guard = ServiceGuard(lwp::critical_enter());
        start_native_ir_service(&guard);
        for preference in &SPEAKER_PREFERENCE {
            preference.store(false, Ordering::Release);
        }
        if !BT_HOST_READY.load(Ordering::Acquire) {
            unsafe {
                addr_of_mut!(BT_HOST).write(MaybeUninit::new(bt::WiiHidHost::new()));
            }
            BT_HOST_READY.store(true, Ordering::Release);
        }
    }
    let _ = conf::init();
    let paired_keys = load_guest_keys();
    // Startup is read-only. In particular, don't stage a cleared BT.CDIF that
    // an unrelated SYSCONF save could write to NAND during this session.
    store_volatile_guests(paired_keys);
    let mut pads = conf::ConfPads::default();
    // A missing or unsupported BT.DINF must not take down generic Bluetooth
    // or emulated controllers. An empty table keeps the original inquiry path.
    if conf::get_pad_devices(&mut pads) < 0 {
        pads = conf::ConfPads::default();
    }
    let saved_remotes = crate::registered_remote::saved_wii_remotes(&pads);
    let (active_remotes, balance_board) = crate::registered_remote::saved_wii_slots(&pads);
    match with_host(|host| {
        host.start(now_ms())?;
        host.set_saved_wii_remotes(&saved_remotes);
        host.set_saved_wii_slots(active_remotes, balance_board);
        let paired_keys = paired_keys.unwrap_or_default();
        for index in 0..usize::from(paired_keys.num_guests.min(BT_GUEST_SLOTS as u8)) {
            let guest = guest_at(&paired_keys, index);
            if guest.bdaddr != [0; 6] {
                host.load_guest_link_key(
                    bt::BluetoothAddress::new(reverse_bytes(guest.bdaddr)),
                    reverse_key(guest.link_key),
                );
            }
        }
        Ok::<(), bt::Error>(())
    }) {
        Some(Ok(())) => {
            unsafe {
                sensorbar_enable(true);
            }
            begin_idle_alarm();
            WPAD_ERR_NONE as i32
        }
        _ => WPAD_ERR_NOT_READY as i32,
    }
}

/// Starts inquiry. Completion and connections are serviced by scan_pads.
pub(crate) fn search() -> i32 {
    begin_search(true)
}
pub(crate) fn start_pairing() -> i32 {
    if with_host(|host| host.pair_wii_remote(now_ms())) != Some(true) {
        return WPAD_ERR_NOT_READY as i32;
    }
    crate::powerpc_runtime_begin_search();
    WPAD_ERR_NONE as i32
}
pub(crate) fn retry_failed_adapter() -> i32 {
    with_host(|host| match host.retry_failed_adapter(now_ms()) {
        Ok(()) => {
            crate::powerpc_runtime_mark_initialized();
            WPAD_ERR_NONE as i32
        }
        Err(bt::Error::Ipc(code)) => code,
        Err(_) => WPAD_ERR_NOT_READY as i32,
    })
    .unwrap_or(WPAD_ERR_NOT_READY as i32)
}

pub(crate) fn reconnect_hid(address: [u8; 6]) -> bool {
    with_host(|host| host.reconnect_hid(bt::BluetoothAddress::new(address), now_ms()))
        .unwrap_or(false)
}

pub(crate) fn search_bluetooth_hid() -> i32 {
    begin_search(false)
}
fn begin_search(guest: bool) -> i32 {
    let search = with_host(|host| {
        let disconnects = if guest {
            host.wii_remote_link_mask()
        } else {
            0
        };
        let started = if guest {
            host.search_wii_guest(now_ms())
        } else {
            host.search(now_ms())
        };
        if guest && started {
            with_volatile_guests(|guests| *guests = conf::ConfPadGuests::default())?;
        }
        Ok::<_, i32>((started, disconnects))
    });
    if let Some(Ok((true, disconnects))) = search {
        for slot in 0..bt::HID_SLOTS {
            if disconnects & (1 << slot) != 0 {
                hide_searching_wii_remote(slot);
            }
        }
        crate::powerpc_runtime_begin_search();
        WPAD_ERR_NONE as i32
    } else {
        WPAD_ERR_NOT_READY as i32
    }
}
pub(crate) fn stop_search() -> i32 {
    if with_host(|host| host.stop_search()).is_none() {
        return WPAD_ERR_NOT_READY as i32;
    }
    crate::powerpc_runtime_end_search();
    WPAD_ERR_NONE as i32
}
/// Begins shutdown without waiting for IOS. Call scan_pads until completion.
pub(crate) fn shutdown() -> i32 {
    if !BT_HOST_READY.load(Ordering::Acquire) {
        return WPAD_ERR_NOT_READY as i32;
    }
    let result = with_bt_input_queue(|queue| {
        if !BT_HOST_READY.load(Ordering::Acquire) {
            return Err(WPAD_ERR_NOT_READY as i32);
        }
        let mut disconnects = [(0usize, 0u32); bt::HID_SLOTS];
        let mut disconnect_count = 0;
        for slot in 0..bt::HID_SLOTS {
            let state = unsafe {
                core::ptr::addr_of!(HID_INPUT)
                    .cast::<crate::BluetoothHidState>()
                    .add(slot)
                    .read()
            };
            if !state.connected || state.family == Some(bt::ControllerFamily::WiiRemote) {
                continue;
            }
            let Some(generation) = queue.active_generation(slot) else {
                return Err(WPAD_ERR_TRANSFER as i32);
            };
            disconnects[disconnect_count] = (slot, generation);
            disconnect_count += 1;
        }
        if queue.len() + disconnect_count > bt::BLUETOOTH_INPUT_QUEUE_CAPACITY {
            return Err(crate::WPAD_ERR_HID_QUEUE_FULL);
        }
        for &(slot, generation) in &disconnects[..disconnect_count] {
            queue
                .push_disconnected(slot, generation, 0)
                .map_err(hid_queue_error_code)?;
        }
        for slot in 0..bt::HID_SLOTS {
            unsafe {
                addr_of_mut!(HID_INPUT)
                    .cast::<crate::BluetoothHidState>()
                    .add(slot)
                    .write(crate::BluetoothHidState::EMPTY);
            }
        }
        let host = unsafe { &mut *addr_of_mut!(BT_HOST).cast::<bt::WiiHidHost>() };
        host.shutdown(now_ms());
        Ok(())
    });
    if let Err(error) = result {
        return error;
    }
    stop_idle_alarm();
    // BTE_Close is synchronous in libogc. Rust starts its asynchronous adapter
    // close above, then commits a changed and validated guest list before
    // publishing disabled WPAD state. Never overwrite an unreadable record.
    let save_result = with_volatile_guests(|guests| {
        if !GUEST_CONFIG_PERSISTABLE.load(Ordering::Relaxed)
            || !GUEST_CONFIG_DIRTY.load(Ordering::Relaxed)
        {
            return 0;
        }
        let set_result = conf::set_pad_guest_devices(Some(guests));
        if set_result < 0 {
            return set_result;
        }
        conf::save_changes()
    })
    .unwrap_or_else(|error| error);
    unsafe {
        sensorbar_enable(false);
    }
    clear_all_slots();
    crate::powerpc_runtime_reset();
    if save_result < 0 {
        WPAD_ERR_BADCONF as i32
    } else {
        WPAD_ERR_NONE as i32
    }
}
pub(crate) fn bluetooth_shutdown_complete() -> bool {
    with_host(|host| host.shutdown_complete()).unwrap_or(true)
}

pub(crate) fn disconnect(chan: i32) -> i32 {
    let Some(chan) = valid_chan(chan) else {
        return WPAD_ERR_BAD_CHANNEL as i32;
    };
    disconnect_slot(chan)
}

pub(crate) fn scan_pads() -> i32 {
    let Some(_consumer) = EventConsumer::acquire() else {
        return WPAD_ERR_NOT_READY as i32;
    };
    bluetooth_poll_mark("WPAD adapter service state check starting");
    let host_available = BT_HOST_READY.load(Ordering::Acquire);
    bluetooth_poll_mark("WPAD adapter service state check completed");
    if !host_available {
        return WPAD_ERR_NOT_READY as i32;
    }
    // Retry an alarm start if scheduler storage was temporarily unavailable.
    if WPAD_GLOBAL_STATUS.load(Ordering::Acquire) != WPAD_STATE_DISABLED {
        ensure_idle_alarm();
    }
    // Start service when the caller starts consuming events. Starting it during
    // init can fill the event queue while the application still prepares its UI.
    if let Err(error) = start_bluetooth_worker() {
        return error;
    }
    bluetooth_poll_mark("WPAD IPC completion poll starting");
    // `poll` reports whether it serviced an IPC status bit; it is not an
    // operation status, so continue scanning when there was no work to service.
    ipc_poll();
    bluetooth_poll_mark("WPAD IPC completion poll completed");
    let requested = DISCONNECT_REQUESTS.swap(0, Ordering::AcqRel);
    for slot in 0..MAX_POWERPC_SLOTS {
        if requested & (1 << slot) == 0 || !slot_is_wii_remote(slot) {
            continue;
        }
        // An idle timeout must not make a missed HCI reply block rendering.
        if with_host(|host| host.request_disconnect(slot)) == Some(Err(bt::Failure::QueueFull)) {
            DISCONNECT_REQUESTS.fetch_or(1 << slot, Ordering::Release);
        }
    }
    let mut registration_save_failed = false;
    use crate::event_drain::{DrainStop, drain_events};
    let event_error = match drain_events(
        || with_host(|host| host.peek_event()).flatten(),
        |event| process_hid_event(event, &mut registration_save_failed),
        || with_host(|host| host.next_event()).flatten().is_some(),
        crate::WPAD_ERR_HID_QUEUE_FULL,
    ) {
        Ok(error) => error,
        Err(DrainStop::Retry) => return crate::WPAD_ERR_HID_QUEUE_FULL,
        Err(DrainStop::LostHead) => {
            WPAD_GLOBAL_STATUS.store(WPAD_STATE_DISABLED, Ordering::Release);
            return WPAD_ERR_NOT_READY as i32;
        }
    };
    let status = bluetooth_diagnostics();
    if status.stage == bt::HostStage::Ready {
        WPAD_GLOBAL_STATUS.store(WPAD_STATE_ENABLED, Ordering::Release);
        if !status.searching {
            crate::powerpc_runtime_end_search();
        }
    } else if status.stage == bt::HostStage::Failed {
        crate::powerpc_runtime_end_search();
        WPAD_GLOBAL_STATUS.store(crate::WPAD_STATE_DISABLED, Ordering::Release);
    }
    let result = crate::read_pending(crate::WPAD_CHAN_ALL, None);
    if registration_save_failed {
        WPAD_ERR_BADCONF as i32
    } else {
        event_error.unwrap_or(result)
    }
}

// Limit transfers to the two RFLiCtrlBuffer copies. Higher address bits
// can select other functions, including rumble, instead of EEPROM bytes.
const EEPROM_START: u32 = 0x0fca;
const EEPROM_END: u32 = EEPROM_START + 2 * 0x2f0;
const EEPROM_READ_CHUNK: usize = 224;
const EEPROM_WRITE_CHUNK: usize = 8;

fn validate_eeprom_request(chan: i32, addr: u32, len: usize) -> Result<usize, i32> {
    if !(0..=3).contains(&chan) {
        return Err(WPAD_ERR_BAD_CHANNEL as i32);
    }
    if !(EEPROM_START..EEPROM_END).contains(&addr) || len == 0 || len > (EEPROM_END - addr) as usize
    {
        return Err(WPAD_ERR_BADVALUE as i32);
    }
    Ok(chan as usize)
}

// Keep a single owner from peek to retirement. Never hold a critical
// section while sleeping or waiting for a report.
static EVENT_CONSUMER_BUSY: AtomicBool = AtomicBool::new(false);

struct EventConsumer;

impl EventConsumer {
    fn acquire() -> Option<Self> {
        EVENT_CONSUMER_BUSY
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| Self)
    }
}

impl Drop for EventConsumer {
    fn drop(&mut self) {
        EVENT_CONSUMER_BUSY.store(false, Ordering::Release);
    }
}

// Handle only reports from this controller. Never scan all pads, save
// registrations, or pop another controller's input to reach our reply.
// The caller must run its regular WPAD scan before it retries a busy FIFO.
fn poll_eeprom(slot_idx: usize) -> Result<(), i32> {
    ipc_poll();
    let event = with_host(|host| {
        if !host.has_link(slot_idx) {
            return Err(WPAD_ERR_NO_CONTROLLER as i32);
        }
        match host.peek_event() {
            None => Ok(None),
            Some(bt::HidEvent::Report { slot, .. }) if slot == slot_idx => {
                host.next_event().map(Some).ok_or(WPAD_ERR_TRANSFER as i32)
            }
            Some(_) => Err(WPAD_ERR_NOT_READY as i32),
        }
    })
    .ok_or(WPAD_ERR_NOT_READY as i32)??;
    if let Some(bt::HidEvent::Report { data, .. }) = event {
        let guard = ServiceGuard(lwp::critical_enter());
        if !handle_wii_remote_report_guarded(slot_idx, &data, Some(&guard)) {
            return Err(WPAD_ERR_TRANSFER as i32);
        }
    }
    Ok(())
}

fn eeprom_ready(slot_idx: usize) -> Result<(), i32> {
    let status = probe_status(
        WPAD_GLOBAL_STATUS.load(Ordering::Acquire),
        WPAD_CONNECTED[slot_idx].load(Ordering::Acquire),
        with_slot(slot_idx, |slot| slot.initial_handshake.is_complete()).unwrap_or(false),
    );
    if status != WPAD_ERR_NONE as i32 {
        return Err(status);
    }
    if !with_slot(slot_idx, |slot| slot.is_wii_remote() && !slot.wii_u_pro).unwrap_or(false) {
        return Err(WPAD_ERR_NO_CONTROLLER as i32);
    }
    Ok(())
}

fn wait_eeprom(
    slot_idx: usize,
    timeout_ms: u64,
    mut check: impl FnMut() -> Result<bool, i32>,
) -> Result<(), i32> {
    let deadline = now_ms().saturating_add(timeout_ms);
    loop {
        {
            let _guard = ServiceGuard(lwp::critical_enter());
            eeprom_ready(slot_idx)?;
            if check()? {
                return Ok(());
            }
        }
        if now_ms() >= deadline {
            // A late reply still belongs to the outstanding command. Leave
            // it queued so it cannot complete the next caller's request.
            return Err(crate::WPAD_ERR_TIMEOUT as i32);
        }
        poll_eeprom(slot_idx)?;
        lwp::sleep_ticks((lwp::TICKS_PER_SECOND / 1000).max(1));
    }
}

fn start_eeprom(slot_idx: usize, submit: impl Fn() -> bool) -> Result<(), i32> {
    // The queue must be empty in the same critical section that submits
    // the command. A later General write cannot precede this write's ACK.
    wait_eeprom(slot_idx, 2000, || {
        let idle = with_slot(slot_idx, |slot| {
            slot.command_queue.active().is_none()
                && matches!(slot.pending_read, PendingReadKind::None)
                && !slot.expansion_handshake_active
        })
        .unwrap_or(false);
        if !idle {
            return Ok(false);
        }
        // Drain older replies before submission. A disconnect or unrelated
        // event must block a write before the first byte goes on the wire.
        match with_host(|host| (host.has_link(slot_idx), host.peek_event().is_some())) {
            Some((true, false)) => {}
            Some((true, true)) => return Ok(false),
            _ => return Err(WPAD_ERR_NO_CONTROLLER as i32),
        }
        if !submit() {
            return Err(WPAD_ERR_TRANSFER as i32);
        }
        Ok(true)
    })
}

fn transfer_eeprom(
    chan: i32,
    addr: u32,
    len: usize,
    run: impl FnOnce(usize) -> Result<(), i32>,
) -> i32 {
    let slot_idx = match validate_eeprom_request(chan, addr, len) {
        Ok(slot) => slot,
        Err(err) => return err,
    };
    let Some(_consumer) = EventConsumer::acquire() else {
        return WPAD_ERR_NOT_READY as i32;
    };
    // A completed initial handshake requires an active Bluetooth worker.
    // Do not start one just because a caller supplied an inactive slot.
    if !BT_HOST_READY.load(Ordering::Acquire) || !BT_WORKER_STARTED.load(Ordering::Acquire) {
        return WPAD_ERR_NOT_READY as i32;
    }
    run(slot_idx).err().unwrap_or(WPAD_ERR_NONE as i32)
}

pub(crate) fn read_eeprom(chan: i32, addr: u32, out: &mut [u8]) -> i32 {
    transfer_eeprom(chan, addr, out.len(), |slot_idx| {
        for (i, chunk) in out.chunks_mut(EEPROM_READ_CHUNK).enumerate() {
            let cur_addr = addr + (i * EEPROM_READ_CHUNK) as u32;
            start_eeprom(slot_idx, || {
                with_slot_mut(slot_idx, |slot| {
                    slot.pending_read = PendingReadKind::UserRead;
                    slot.read = ReadAssembly::new(cur_addr, chunk.len());
                    slot.user_read_result = None;
                });
                if send_wii_read(slot_idx, cur_addr, chunk.len() as u16) {
                    return true;
                }
                with_slot_mut(slot_idx, |slot| slot.pending_read = PendingReadKind::None);
                false
            })?;
            wait_eeprom(slot_idx, 3000, || {
                with_slot_mut(slot_idx, |slot| match slot.user_read_result.take() {
                    Some(Ok(n)) if n == chunk.len() => {
                        chunk.copy_from_slice(&slot.read.buffer()[..n]);
                        Ok(true)
                    }
                    Some(_) => Err(WPAD_ERR_TRANSFER as i32),
                    None => Ok(false),
                })
                .unwrap_or(Err(WPAD_ERR_NO_CONTROLLER as i32))
            })?;
        }
        Ok(())
    })
}

pub(crate) fn write_eeprom(chan: i32, addr: u32, data: &[u8]) -> i32 {
    transfer_eeprom(chan, addr, data.len(), |slot_idx| {
        for (i, chunk) in data.chunks(EEPROM_WRITE_CHUNK).enumerate() {
            let cur_addr = addr + (i * EEPROM_WRITE_CHUNK) as u32;
            start_eeprom(slot_idx, || {
                with_slot_mut(slot_idx, |slot| {
                    slot.user_write_pending = true;
                    slot.user_write_result = None;
                });
                if send_wii_write(slot_idx, cur_addr, chunk) {
                    return true;
                }
                with_slot_mut(slot_idx, |slot| slot.user_write_pending = false);
                false
            })?;
            wait_eeprom(slot_idx, 1000, || {
                match with_slot_mut(slot_idx, |slot| slot.user_write_result.take()) {
                    Some(Some(Ok(()))) => Ok(true),
                    Some(None) => Ok(false),
                    _ => Err(WPAD_ERR_TRANSFER as i32),
                }
            })?;
        }
        Ok(())
    })
}

#[cfg(all(test, target_arch = "powerpc"))]
mod tests {
    use super::{
        ControllerSlot, MAX_POWERPC_SLOTS, STREAM_DATA_BYTES, close_hid_channel,
        complete_initial_expansion_id, copy_stream_chunk, decode_stream_timer_token,
        encode_stream_timer_token, encode_wii_stream_data, encode_wii_write,
        mark_search_disconnect, motion_plus_preflight, probe_result, probe_status, reverse_bytes,
        reverse_key, should_accept_connected_event, should_send_ir_disable_commands,
        wii_remote_led_command,
    };
    use crate::{
        WPAD_CHAN_UNKNOWN, WPAD_ERR_NONE, WPAD_ERR_NOT_READY, WPAD_MAX_DEVICES,
        WPAD_STATE_DISABLED, WPAD_STATE_ENABLED,
    };
    use wiiuse_rs::{HandshakeAction, WII_U_PRO_EXPANSION_ID};

    #[test]
    fn backend_allocates_six_channel_slots() {
        assert_eq!(MAX_POWERPC_SLOTS, WPAD_MAX_DEVICES);
        assert_eq!(MAX_POWERPC_SLOTS, 6);
        assert_eq!(WPAD_CHAN_UNKNOWN as usize, MAX_POWERPC_SLOTS - 1);
    }

    #[test]
    fn guest_search_hides_wii_remote_until_disconnect_completion() {
        let mut slot = ControllerSlot {
            active: true,
            kind: super::ControllerKind::WiiRemote,
            ..ControllerSlot::new()
        };
        assert!(slot.is_wii_remote());
        assert!(should_accept_connected_event(&slot));
        assert!(mark_search_disconnect(&mut slot));
        assert!(slot.active);
        assert!(slot.search_disconnect_pending);
        assert!(slot.owns_wpad_channel());
        assert!(!slot.is_wii_remote());
        assert!(!should_accept_connected_event(&slot));
        let mut generic = ControllerSlot {
            active: true,
            kind: super::ControllerKind::Generic,
            ..ControllerSlot::new()
        };
        assert!(!mark_search_disconnect(&mut generic));
        assert!(!generic.owns_wpad_channel());
        assert!(!ControllerSlot::new().owns_wpad_channel());
    }

    #[test]
    fn syconfig_guest_addresses_and_keys_use_reverse_byte_order() {
        assert_eq!(reverse_bytes([1, 2, 3, 4, 5, 6]), [6, 5, 4, 3, 2, 1]);
        assert_eq!(
            reverse_key(core::array::from_fn(|index| index as u8)),
            [15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0]
        );
    }

    #[test]
    fn stream_timer_token_roundtrips_sixth_slot() {
        let generation = 0x0123_4567;
        let token = encode_stream_timer_token(WPAD_CHAN_UNKNOWN as usize, generation);
        assert_eq!(
            decode_stream_timer_token(token),
            (WPAD_CHAN_UNKNOWN as usize, generation)
        );
    }

    #[test]
    fn probe_waits_for_initialization_and_handshake() {
        assert_eq!(
            probe_status(WPAD_STATE_DISABLED, true, true),
            WPAD_ERR_NOT_READY as i32
        );
        assert_eq!(
            probe_status(WPAD_STATE_ENABLED, true, false),
            WPAD_ERR_NOT_READY as i32
        );
        assert_eq!(
            probe_status(WPAD_STATE_ENABLED, true, true),
            WPAD_ERR_NONE as i32
        );
    }

    #[test]
    fn probe_preserves_output_on_errors_and_writes_on_success() {
        let mut expansion = 0xfeed_beef;
        assert_eq!(
            probe_result(crate::WPAD_ERR_BAD_CHANNEL as i32, &mut expansion, 0),
            crate::WPAD_ERR_BAD_CHANNEL as i32
        );
        assert_eq!(expansion, 0xfeed_beef);

        assert_eq!(
            probe_result(crate::WPAD_ERR_NO_CONTROLLER as i32, &mut expansion, 0),
            crate::WPAD_ERR_NO_CONTROLLER as i32
        );
        assert_eq!(expansion, 0xfeed_beef);

        assert_eq!(probe_result(WPAD_ERR_NONE as i32, &mut expansion, 3), 0);
        assert_eq!(expansion, 3);
    }

    #[test]
    fn motion_plus_returns_not_ready_while_disabled() {
        assert_eq!(
            motion_plus_preflight(WPAD_STATE_DISABLED, false, false),
            Some(WPAD_ERR_NOT_READY as i32)
        );
    }

    #[test]
    fn motion_plus_is_success_for_allocated_inactive_slot() {
        assert_eq!(
            motion_plus_preflight(WPAD_STATE_ENABLED, false, false),
            Some(WPAD_ERR_NONE as i32)
        );
        assert_eq!(motion_plus_preflight(WPAD_STATE_ENABLED, true, true), None);
    }

    #[test]
    fn motion_plus_is_success_for_allocated_non_wii_remote_slot() {
        assert_eq!(
            motion_plus_preflight(WPAD_STATE_ENABLED, true, false),
            Some(WPAD_ERR_NONE as i32)
        );
    }

    #[test]
    fn wii_u_pro_id_skips_calibration_read_and_completes_handshake() {
        let mut slot = ControllerSlot::new();
        let initial_calibration = slot.accel_calib;

        assert_eq!(
            slot.initial_handshake.status_report(true),
            Ok(HandshakeAction::ReadExpansionId)
        );
        let followup = complete_initial_expansion_id(&mut slot, WII_U_PRO_EXPANSION_ID).unwrap();

        assert_eq!(followup, HandshakeAction::RefreshStatus);
        assert!(slot.wii_u_pro);
        assert!(slot.initial_handshake.is_complete());
        assert_eq!(slot.accel_calib.cal_zero.x, 0);
        assert_eq!(slot.accel_calib.cal_zero.y, 0);
        assert_eq!(slot.accel_calib.cal_zero.z, 0);
        assert_eq!(slot.accel_calib.cal_g.x, 0);
        assert_eq!(slot.accel_calib.cal_g.y, 0);
        assert_eq!(slot.accel_calib.cal_g.z, 0);
        assert_eq!(slot.accel_calib.st_alpha, initial_calibration.st_alpha);
    }

    #[test]
    fn standard_wiimote_id_keeps_calibration_read_in_handshake() {
        let mut slot = ControllerSlot::new();

        assert_eq!(
            slot.initial_handshake.status_report(true),
            Ok(HandshakeAction::ReadExpansionId)
        );
        let followup = complete_initial_expansion_id(&mut slot, 0x0000_0000).unwrap();

        assert_eq!(followup, HandshakeAction::ReadCalibration);
        assert!(!slot.wii_u_pro);
        assert!(!slot.initial_handshake.is_complete());
        assert_eq!(slot.accel_calib.cal_zero.x, 499);
        assert_eq!(slot.accel_calib.cal_g.x, 703);
    }

    #[test]
    fn ir_disable_skips_register_commands_when_ir_is_already_off() {
        assert!(!should_send_ir_disable_commands(false));
        assert!(should_send_ir_disable_commands(true));
    }

    #[test]
    fn controller_disconnect_waits_for_both_hid_channels_to_close() {
        let mut closed = 0;
        assert!(!close_hid_channel(
            &mut closed,
            ogc_bt_sync::HidChannel::Control
        ));
        assert_eq!(closed, 1);
        assert!(close_hid_channel(
            &mut closed,
            ogc_bt_sync::HidChannel::Interrupt
        ));
        assert_eq!(closed, 3);
    }

    #[test]
    fn write_command_encodes_sixteen_byte_length_as_zero() {
        let data = [0x5a; 16];
        let command = encode_wii_write(0x04a2_0001, &data).unwrap();

        assert_eq!(command[5], 0);
        assert_eq!(&command[6..22], &data);
    }

    #[test]
    fn connection_led_mask_matches_wpad_channel_assignment() {
        assert_eq!(
            [0, 1, 2, 3, 4, 5].map(wii_remote_led_command),
            [
                [0x11, 0x12],
                [0x11, 0x22],
                [0x11, 0x42],
                [0x11, 0x82],
                [0x11, 0x12],
                [0x11, 0x22],
            ]
        );
    }

    #[test]
    fn write_command_rejects_zero_and_oversized_payloads() {
        assert!(encode_wii_write(0, &[]).is_none());
        assert!(encode_wii_write(0, &[0; 17]).is_none());
    }

    #[test]
    fn stream_encoding_uses_full_wii_report_and_length_header() {
        let data = [0x5a; STREAM_DATA_BYTES];
        let command = encode_wii_stream_data(&data).unwrap();

        assert_eq!(command[0], 0x18);
        assert_eq!(command[1], (STREAM_DATA_BYTES as u8) << 3);
        assert_eq!(&command[2..], &data);
    }

    #[test]
    fn final_stream_chunk_is_zero_padded() {
        let data = [1, 2, 3, 4, 5];
        let chunk = copy_stream_chunk(&data, 0).unwrap();

        assert_eq!(&chunk[..data.len()], &data);
        assert!(chunk[data.len()..].iter().all(|byte| *byte == 0));
        assert!(copy_stream_chunk(&data, data.len()).is_none());
    }

    #[test]
    fn eeprom_request_validation_enforces_channel_and_address_bounds() {
        assert_eq!(
            super::validate_eeprom_request(-1, 0x0fca, 8),
            Err(crate::WPAD_ERR_BAD_CHANNEL as i32)
        );
        assert_eq!(
            super::validate_eeprom_request(4, 0x0fca, 8),
            Err(crate::WPAD_ERR_BAD_CHANNEL as i32)
        );
        assert_eq!(
            super::validate_eeprom_request(0, 0x0fca, 0),
            Err(crate::WPAD_ERR_BADVALUE as i32)
        );
        assert_eq!(
            super::validate_eeprom_request(0, super::EEPROM_END, 1),
            Err(crate::WPAD_ERR_BADVALUE as i32)
        );
        assert_eq!(
            super::validate_eeprom_request(0, super::EEPROM_END - 4, 8),
            Err(crate::WPAD_ERR_BADVALUE as i32)
        );
        assert_eq!(super::validate_eeprom_request(3, 0x0fca, 0x2f0 * 2), Ok(3));
        assert_eq!(
            super::validate_eeprom_request(0, super::EEPROM_END - 1, 1),
            Ok(0)
        );
        for addr in [super::EEPROM_START - 1, 0x0100_0fca, u32::MAX] {
            assert_eq!(
                super::validate_eeprom_request(0, addr, 1),
                Err(crate::WPAD_ERR_BADVALUE as i32)
            );
        }
        assert_eq!(
            super::validate_eeprom_request(0, super::EEPROM_START, usize::MAX),
            Err(crate::WPAD_ERR_BADVALUE as i32)
        );
    }

    #[test]
    fn event_consumer_is_exclusive_and_releases_on_drop() {
        let owner = super::EventConsumer::acquire().unwrap();
        assert!(super::EventConsumer::acquire().is_none());
        drop(owner);
        assert!(super::EventConsumer::acquire().is_some());
    }
}

#[cfg(feature = "dolphin-probe-hooks")]
pub(crate) fn dolphin_live_callback_probe() -> (bool, bool) {
    static STATUS: AtomicU32 = AtomicU32::new(0);
    static REASON: AtomicU32 = AtomicU32::new(0);
    static DEFAULT: AtomicU32 = AtomicU32::new(0);
    static LEGACY: AtomicU32 = AtomicU32::new(0);
    unsafe extern "C" fn status(chan: i32) {
        STATUS.fetch_add(1 + chan as u32, Ordering::Relaxed);
    }
    unsafe extern "C" fn modern(chan: i32, reason: u8) {
        // The callback must observe the cleared slot.
        if !slot_is_wii_remote(chan as usize) {
            REASON.fetch_add(1 + u32::from(reason), Ordering::Relaxed);
        }
    }
    unsafe extern "C" fn legacy(chan: i32) {
        LEGACY.fetch_add(1 + chan as u32, Ordering::Relaxed);
    }
    fn default_power() {
        DEFAULT.fetch_add(1, Ordering::Relaxed);
    }
    if BT_HOST_READY.load(Ordering::Acquire) {
        return (false, false);
    }
    let prepare = || {
        with_slot_mut(0, |slot| {
            *slot = ControllerSlot {
                active: true,
                wii_initialized: true,
                pending_read: PendingReadKind::UserRead,
                kind: ControllerKind::WiiRemote,
                ..ControllerSlot::new()
            };
        })
        .is_some()
    };
    DEFAULT.store(0, Ordering::Relaxed);
    STATUS.store(0, Ordering::Relaxed);
    REASON.store(0, Ordering::Relaxed);
    LEGACY.store(0, Ordering::Relaxed);
    let saved_global = WPAD_GLOBAL_STATUS.swap(WPAD_STATE_ENABLED, Ordering::AcqRel);
    let saved = unsafe {
        (
            crate::STATUS_CB,
            crate::DISCONNECT_CB,
            crate::BATTERY_CB,
            crate::POWER_CB,
            crate::DEFAULT_POWER_DISPATCH,
        )
    };
    crate::set_default_power_dispatch(Some(default_power));
    crate::set_status_callback(Some(status));
    let status_ok = prepare()
        && (|| {
            crate::pad_status(0); // No host: public submission must fail silently.
            if STATUS.load(Ordering::Relaxed) != 0 {
                return false;
            }
            let _ = with_slot_mut(0, |slot| slot.pending_read = PendingReadKind::UserRead);
            let queue = |tag| {
                with_slot_mut(0, |slot| {
                    slot.command_queue
                        .enqueue_tagged(&[WM_CMD_CTRL_STATUS, 0], tag)
                        .is_ok()
                })
                .unwrap_or(false)
            };
            let reply = || handle_wii_remote_report(0, &[0x20, 0, 0, 0, 0, 0, 100]);
            queue(CommandTag::General)
                && reply()
                && STATUS.load(Ordering::Relaxed) == 0
                && queue(CommandTag::PublicStatus)
                && !handle_wii_remote_report(0, &[0x20, 0])
                && STATUS.load(Ordering::Relaxed) == 0
                && reply()
                && reply()
                && STATUS.load(Ordering::Relaxed) == 1
        })();
    crate::set_status_callback(None);
    crate::set_disconnect_callback(Some(modern));
    crate::set_battery_dead_callback(Some(legacy));
    crate::set_power_button_callback(Some(legacy));
    let fire = |reason| {
        process_hid_event(bt::HidEvent::Disconnected { slot: 0, reason }, &mut false).is_ok()
    };
    let bat = crate::WPAD_DISCON_BATTERY_DIED;
    let power = crate::WPAD_DISCON_POWER_OFF;
    let modern_ok = prepare()
        && fire(bat)
        && fire(bat)
        && REASON.load(Ordering::Relaxed) == 1 + u32::from(bat)
        && LEGACY.load(Ordering::Relaxed) == 0;
    crate::set_disconnect_callback(None);
    let legacy_ok =
        prepare() && fire(bat) && prepare() && fire(power) && LEGACY.load(Ordering::Relaxed) == 2;
    crate::set_power_button_callback(None);
    let close = |channel| {
        process_hid_event(
            bt::HidEvent::ChannelDisconnected { slot: 0, channel },
            &mut false,
        )
        .is_ok()
    };
    let default_ok = prepare()
        && close(bt::HidChannel::Control)
        && close(bt::HidChannel::Interrupt)
        && DEFAULT.load(Ordering::Relaxed) == 0
        && fire(power)
        && fire(power)
        && DEFAULT.load(Ordering::Relaxed) == 1;
    clear_slot(0);
    crate::set_default_power_dispatch(saved.4);
    crate::set_status_callback(saved.0);
    crate::set_disconnect_callback(saved.1);
    crate::set_battery_dead_callback(saved.2);
    crate::set_power_button_callback(saved.3);
    WPAD_GLOBAL_STATUS.store(saved_global, Ordering::Release);
    (status_ok, modern_ok && legacy_ok && default_ok)
}

#[cfg(feature = "dolphin-probe-hooks")]
pub(crate) fn dolphin_native_raw_ir_history_probe(
    extended: &[u8],
    internal: &[u8],
    basic: &[u8],
) -> [bool; 4] {
    if BT_HOST_READY.load(Ordering::Acquire) || crate::WPAD_INITED.load(Ordering::Acquire) {
        return [false; 4];
    }
    let Some(_consumer) = EventConsumer::acquire() else {
        return [false; 4];
    };
    let reset_raw = || {
        let guard = ServiceGuard(lwp::critical_enter());
        start_native_ir_service(&guard);
    };
    let initialized = crate::WPAD_INITED.swap(true, Ordering::AcqRel);
    let status = WPAD_GLOBAL_STATUS.swap(WPAD_STATE_ENABLED, Ordering::AcqRel);
    const CHAN: usize = 0;
    let prepare = |kind| {
        clear_slot(CHAN);
        let ok = with_slot_mut(CHAN, |slot| {
            slot.active = true;
            slot.kind = kind;
            slot.wii_initialized = true;
            slot.accel_calib = Accel {
                cal_g: Vec3w {
                    x: 400,
                    y: 400,
                    z: 400,
                },
                ..Accel::default()
            };
            slot.initial_handshake.status_report(false).is_ok()
                && slot.initial_handshake.calibration_complete().is_ok()
        })
        .unwrap_or(false);
        set_connected(CHAN, ok);
        ok
    };
    let read = || {
        let mut event = crate::EMPTY_WPAD_DATA;
        (unsafe { crate::read_event(CHAN as i32, &mut event) } == WPAD_ERR_NONE as i32)
            .then_some(event)
    };
    let feed = |packet| {
        if handle_wii_remote_report(CHAN, packet) {
            read()
        } else {
            None
        }
    };

    reset_raw();
    let seeded = prepare(ControllerKind::WiiRemote)
        && feed(extended).is_some_and(|event| event.ir.dot[0].size == 5);

    // Repeated public init returns at the real existing initialized gate.
    // If that gate regresses it takes a setup path; don't request a first init.
    let repeated = seeded
        && crate::WPAD_INITED.load(Ordering::Acquire)
        && crate::init() == WPAD_ERR_NONE as i32
        && feed(basic)
            .is_some_and(|event| event.ir.dot[0].visible == 0 && event.ir.dot[0].size == 5);

    // A slot having a different controller kind is not a native report owner.
    let ownership = prepare(ControllerKind::Generic)
        && !handle_wii_remote_report(CHAN, internal)
        && prepare(ControllerKind::WiiRemote)
        && feed(basic).is_some_and(|event| event.ir.dot[0].size == 5);
    let native = ownership
        && feed(internal).is_some_and(|event| event.data_present & crate::WPAD_DATA_IR == 0)
        && feed(basic)
            .is_some_and(|event| event.ir.dot[0].visible == 0 && event.ir.dot[0].size == 0);

    let fresh = feed(extended).is_some_and(|event| event.ir.dot[0].size == 5) && {
        reset_raw();
        feed(basic).is_some_and(|event| event.ir.dot[0].visible == 0 && event.ir.dot[0].size == 0)
    };
    clear_slot(CHAN);
    reset_raw();
    crate::WPAD_INITED.store(initialized, Ordering::Release);
    WPAD_GLOBAL_STATUS.store(status, Ordering::Release);
    [native, repeated, ownership, fresh]
}

#[cfg(feature = "dolphin-probe-hooks")]
pub(crate) fn dolphin_orientation_smoothing_probe() -> bool {
    if BT_HOST_READY.load(Ordering::Acquire) {
        return false;
    }
    let initialized = crate::WPAD_INITED.swap(true, Ordering::AcqRel);
    let status = WPAD_GLOBAL_STATUS.swap(WPAD_STATE_ENABLED, Ordering::AcqRel);
    let prepare = |chan| {
        clear_slot(chan);
        let ok = with_slot_mut(chan, |slot| {
            slot.active = true;
            slot.kind = ControllerKind::WiiRemote;
            slot.wii_initialized = true;
            slot.accel_calib.cal_zero = Vec3w {
                x: 512,
                y: 512,
                z: 512,
            };
            slot.accel_calib.cal_g = Vec3w {
                x: 256,
                y: 256,
                z: 256,
            };
            slot.initial_handshake.status_report(false).is_ok()
                && slot.initial_handshake.calibration_complete().is_ok()
        })
        .unwrap_or(false);
        set_connected(chan, ok);
        ok
    };
    let add =
        |chan, xyz: [u8; 3]| handle_wii_remote_report(chan, &[0x31, 0, 0, xyz[0], xyz[1], xyz[2]]);
    let read = |chan: usize| {
        let mut event = crate::EMPTY_WPAD_DATA;
        (unsafe { crate::read_event(chan as i32, &mut event) } == WPAD_ERR_NONE as i32)
            .then_some(event.orient)
    };
    let at = |chan, roll: f32, pitch: f32| {
        read(chan).is_some_and(|o| {
            (o.roll - roll).abs() < 0.001
                && (o.pitch - pitch).abs() < 0.001
                && (o.a_roll.abs() - 45.0).abs() < 0.001
                && (o.a_pitch - 45.0).abs() < 0.001
        })
    };
    let positive = [160, 160, 160];
    let negative_roll = [96, 160, 160];
    let result = prepare(0)
        && prepare(1)
        && add(0, positive)
        && add(0, positive)
        && at(0, 13.5, 13.5)
        && add(1, positive)
        && at(1, 13.5, 13.5)
        && at(0, 22.95, 22.95)
        && add(0, positive)
        && unsafe { crate::read_event(0, core::ptr::null_mut()) } == 0
        && add(0, positive)
        && crate::flush(0) == 1
        && {
            let _ = handle_wii_remote_report(0, &[0x31, 0]);
            read(0).is_none()
        }
        && add(0, negative_roll)
        && at(0, -45.0, 29.565)
        && prepare(0)
        && add(0, positive)
        && at(0, 13.5, 13.5);
    clear_slot(0);
    clear_slot(1);
    crate::WPAD_INITED.store(initialized, Ordering::Release);
    WPAD_GLOBAL_STATUS.store(status, Ordering::Release);
    result
}

// Synthetic packets through the normal input queue: no live HID backend.
#[cfg(feature = "dolphin-probe-hooks")]
pub(crate) fn dolphin_nunchuk_orientation_probe() -> bool {
    if BT_HOST_READY.load(Ordering::Acquire) {
        return false;
    }
    let initialized = crate::WPAD_INITED.swap(true, Ordering::AcqRel);
    let status = WPAD_GLOBAL_STATUS.swap(WPAD_STATE_ENABLED, Ordering::AcqRel);
    let prepare = |chan| {
        clear_slot(chan);
        let ok = with_slot_mut(chan, |slot| {
            slot.active = true;
            slot.kind = ControllerKind::WiiRemote;
            slot.wii_initialized = true;
            slot.accel_calib.cal_zero = Vec3w {
                x: 512,
                y: 512,
                z: 512,
            };
            slot.accel_calib.cal_g = Vec3w {
                x: 256,
                y: 256,
                z: 256,
            };
            slot.initial_handshake.status_report(false).is_ok()
                && slot.initial_handshake.calibration_complete().is_ok()
        })
        .unwrap_or(false);
        set_connected(chan, ok);
        ok
    };
    let install = |chan: usize| {
        let mut calibration = [0u8; 224];
        calibration[..14].copy_from_slice(&[
            128, 128, 128, 0, 192, 192, 192, 0, 223, 27, 126, 222, 30, 131,
        ]);
        calibration[220..224].copy_from_slice(&0xa4200000u32.to_be_bytes());
        let mut expansion = crate::EMPTY_WPAD_DATA.exp;
        if !decode_expansion_calibration(&calibration, &mut expansion) {
            return false;
        }
        if with_slot_mut(chan, ControllerSlot::configure_nunchuk_packet_seed).is_none() {
            return false;
        }
        unsafe { WPAD_DATA_STATE[chan].exp = expansion };
        true
    };
    let add = |chan, x| handle_wii_remote_report(chan, &[0x34, 0, 0, 126, 131, x, 160, 160, 3]);
    let read = |chan: usize| {
        let mut event = crate::EMPTY_WPAD_DATA;
        let got = unsafe { crate::read_event(chan as i32, &mut event) };
        if got == 0
            && event.exp.type_ == crate::WPAD_EXP_NUNCHUK as i32
            && event.data_present & WPAD_DATA_EXPANSION != 0
        {
            Some(unsafe { event.exp.u.nunchuk })
        } else {
            None
        }
    };
    let close = |got: f32, expect: f32| (got - expect).abs() < 0.001;
    let at = |chan, roll, raw_roll, pitch| {
        read(chan).is_some_and(|n| {
            close(n.orient.roll, roll)
                && close(n.orient.pitch, pitch)
                && close(n.orient.a_roll, raw_roll)
                && close(n.orient.a_pitch, 45.0)
                && close(n.orient.yaw, 0.0)
                && close(n.accel_calib.st_roll, roll)
                && close(n.gforce.y, 0.5)
        })
    };
    let warm_base = || {
        let mut event = crate::EMPTY_WPAD_DATA;
        for _ in 0..2 {
            if !handle_wii_remote_report(1, &[0x31, 0, 0, 160, 160, 160])
                || unsafe { crate::read_event(1, &mut event) } != 0
            {
                return false;
            }
        }
        close(event.orient.roll, 22.95)
    };
    let result = prepare(0)
        && install(0)
        && add(0, 160)
        && add(0, 160)
        && at(0, 13.5, 45.0, 13.5)
        && at(0, 13.5, 45.0, 13.5)
        // Same expected result when packet arrival follows a read, despite
        // WPAD using a shared live/consumer snapshot.
        && add(0, 160)
        && at(0, 13.5, 45.0, 13.5)
        && prepare(1)
        && warm_base()
        && install(1)
        && add(1, 160)
        && at(1, 29.565, 45.0, 29.565)
        && add(0, 96)
        && unsafe { crate::read_event(0, core::ptr::null_mut()) } == 0
        && add(0, 96)
        && crate::flush(0) == 1
        && add(0, 0)
        && at(0, 13.5, 45.0, 13.5)
        && add(1, 96)
        && at(1, -45.0, -45.0, 29.565)
        && prepare(0)
        && install(0)
        && add(0, 0)
        && at(0, 0.0, 0.0, 13.5);
    clear_slot(0);
    clear_slot(1);
    crate::WPAD_INITED.store(initialized, Ordering::Release);
    WPAD_GLOBAL_STATUS.store(status, Ordering::Release);
    result
}

#[cfg(feature = "dolphin-probe-hooks")]
fn idle_probe_end() {
    stop_idle_alarm();
    with_idle_ages(|ages| *ages = [IdleAge::DISARMED; MAX_POWERPC_SLOTS]);
    DISCONNECT_REQUESTS.store(0, Ordering::Release);
}

#[cfg(feature = "dolphin-probe-hooks")]
fn idle_probe_begin(threshold: u32) {
    idle_probe_end();
    super::set_idle_timeout(threshold);
    // Two ready remote slots and all other slots non-ready.
    with_idle_ages(|ages| {
        ages[0].start();
        ages[1].start();
    });
    begin_idle_alarm();
}

// Synthetic connections only. No host request, HID worker, or device I/O.
#[cfg(feature = "dolphin-probe-hooks")]
pub(crate) fn dolphin_idle_policy_probe() -> [bool; 5] {
    let initial_timeout = super::WPAD_IDLE_TIMEOUT.load(Ordering::Acquire);
    let previous_status = WPAD_GLOBAL_STATUS.swap(WPAD_STATE_ENABLED, Ordering::AcqRel);

    fn wait(ms: u64) {
        let started = lwp::now_ticks();
        let ticks = ms * (lwp::TICKS_PER_SECOND / 1000);
        while lwp::now_ticks().wrapping_sub(started) < ticks {
            core::hint::spin_loop();
        }
    }

    let default = initial_timeout == 300;
    idle_probe_begin(0);
    wait(1150);
    let off = DISCONNECT_REQUESTS.swap(0, Ordering::AcqRel) == 0;
    super::set_idle_timeout(1);
    let zero_to_enabled_not_immediate = DISCONNECT_REQUESTS.swap(0, Ordering::AcqRel) == 0;
    wait(1200);
    let once = DISCONNECT_REQUESTS.swap(0, Ordering::AcqRel) == 0b11;
    mark_activity(0); // Activity after a pending disconnect must not requeue it.
    wait(1100);
    let no_second_request = DISCONNECT_REQUESTS.swap(0, Ordering::AcqRel) == 0;
    let reenable = zero_to_enabled_not_immediate && once && no_second_request;

    idle_probe_begin(5);
    wait(2110);
    let early = DISCONNECT_REQUESTS.swap(0, Ordering::AcqRel);
    super::set_idle_timeout(3);
    let not_immediate = DISCONNECT_REQUESTS.swap(0, Ordering::AcqRel) == 0;
    wait(1100);
    let age = early == 0 && not_immediate && DISCONNECT_REQUESTS.swap(0, Ordering::AcqRel) == 0b11;

    idle_probe_begin(2);
    wait(1080);
    mark_activity(0);
    wait(1060);
    let second_only = DISCONNECT_REQUESTS.swap(0, Ordering::AcqRel) == 0b10;
    wait(1060);
    let first_only = DISCONNECT_REQUESTS.swap(0, Ordering::AcqRel) == 0b01;
    idle_probe_end();
    super::set_idle_timeout(initial_timeout);
    WPAD_GLOBAL_STATUS.store(previous_status, Ordering::Release);
    [default, off, reenable, age, second_only && first_only]
}
