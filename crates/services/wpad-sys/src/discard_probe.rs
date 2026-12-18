use super::*;

const CH: usize = 0;
const RAW: i32 = CH as i32;

// Read named initialized fields only. WpadData contains padding and a union;
// the fixture initializes the motion-plus member in every sample.
fn same(a: &WpadData, b: &WpadData) -> bool {
    macro_rules! fields {
        ($($($member:ident).+),* $(,)?) => { true $(&& a.$($member).+ == b.$($member).+)* };
    }
    let dots =
        a.ir.dot.iter().zip(&b.ir.dot).all(|(l, r)| {
            l.visible == r.visible && l.rx == r.rx && l.ry == r.ry && l.size == r.size
        });
    let sb = &a.ir.sensorbar;
    let rb = &b.ir.sensorbar;
    let fdots =
        |x: &[FDot; 2], y: &[FDot; 2]| x.iter().zip(y).all(|(l, r)| l.x == r.x && l.y == r.y);
    let bars = fdots(&sb.dots, &rb.dots)
        && fdots(&sb.acc_dots, &rb.acc_dots)
        && fdots(&sb.rot_dots, &rb.rot_dots);
    let (mp, rp) = unsafe { (a.exp.u.mp, b.exp.u.mp) };
    dots && bars
        && (mp.rx, mp.ry, mp.rz, mp.status, mp.ext) == (rp.rx, rp.ry, rp.rz, rp.status, rp.ext)
        && fields!(
            err,
            data_present,
            battery_level,
            btns_h,
            btns_l,
            btns_d,
            btns_u,
            ir.num_dots,
            ir.state,
            ir.raw_valid,
            ir.sensorbar.angle,
            ir.sensorbar.off_angle,
            ir.sensorbar.score,
            ir.ax,
            ir.ay,
            ir.distance,
            ir.z,
            ir.angle,
            ir.smooth_valid,
            ir.sx,
            ir.sy,
            ir.error_cnt,
            ir.glitch_cnt,
            ir.valid,
            ir.x,
            ir.y,
            ir.aspect,
            ir.pos,
            ir.vres,
            ir.offset,
            accel.x,
            accel.y,
            accel.z,
            orient.roll,
            orient.pitch,
            orient.yaw,
            orient.a_roll,
            orient.a_pitch,
            gforce.x,
            gforce.y,
            gforce.z,
            exp.type_,
        )
}

fn sample(mark: u8) -> WpadData {
    let mut s = EMPTY_WPAD_DATA;
    s.err = WPAD_ERR_NONE;
    s.data_present = WPAD_DATA_BUTTONS;
    s.battery_level = mark;
    s.btns_h = u32::from(mark);
    s.btns_l = u32::from(mark + 1);
    s.btns_d = u32::from(mark + 2);
    s.btns_u = u32::from(mark + 3);
    s.ir.vres = [320, 240];
    s.ir.offset = [3, 7];
    s.ir.x = f32::from(mark);
    s.accel.x = u16::from(mark);
    s.orient.roll = f32::from(mark);
    s.gforce.z = f32::from(mark);
    s.exp.u = ExpansionUnion {
        mp: MotionPlus {
            rx: i16::from(mark),
            ..MotionPlus::default()
        },
    };
    s
}

struct Restore {
    live: WpadData,
    ring: [WpadData; 2],
    ring_pos: [usize; 3],
    external: *mut WpadData,
    ext_pos: [u32; 4],
    stale: usize,
    dropped: u32,
}

impl Drop for Restore {
    fn drop(&mut self) {
        unsafe {
            WPAD_DATA_STATE[CH] = self.live;
            REPORT_RING[CH][0] = self.ring[0];
            REPORT_RING[CH][1] = self.ring[1];
            [
                REPORT_RING_HEAD[CH],
                REPORT_RING_TAIL[CH],
                REPORT_RING_COUNT[CH],
            ] = self.ring_pos;
            EVENT_BUFS[CH] = self.external;
            [
                EVENT_BUF_COUNTS[CH],
                EVENT_BUF_WRITE[CH],
                EVENT_BUF_HEAD[CH],
                EVENT_BUF_QUEUED[CH],
            ] = self.ext_pos;
            STALE_IR_PREFIX[CH] = self.stale;
        }
        WPAD_DROPPED[CH].store(self.dropped, Ordering::Release);
        WPAD_CONNECTED[CH].store(false, Ordering::Release);
        WPAD_INITED.store(false, Ordering::Release);
    }
}

unsafe fn exercise(external: *mut WpadData) -> (bool, bool) {
    let a = sample(0x42);
    let b = sample(0x81);
    unsafe {
        EVENT_BUFS[CH] = external;
        EVENT_BUF_COUNTS[CH] = if external.is_null() { 0 } else { 2 };
        EVENT_BUF_HEAD[CH] = 0;
        EVENT_BUF_WRITE[CH] = 0;
        EVENT_BUF_QUEUED[CH] = 0;
        REPORT_RING_HEAD[CH] = 0;
        REPORT_RING_TAIL[CH] = 0;
        REPORT_RING_COUNT[CH] = 0;
        STALE_IR_PREFIX[CH] = 0;
        enqueue_event(CH, a);
        enqueue_event(CH, b);
        WPAD_DATA_STATE[CH] = b;
    }
    let drop = unsafe { read_event(RAW, core::ptr::null_mut()) };
    let retained = drop == WPAD_ERR_NONE as i32 && same(unsafe { &*data(RAW) }, &b);

    #[repr(C)]
    struct Guarded {
        before: u32,
        sample: WpadData,
        after: u32,
    }
    let mut output = Guarded {
        before: 0x1122_3344,
        sample: EMPTY_WPAD_DATA,
        after: 0xaa55_2389,
    };
    let next = unsafe { read_event(RAW, &raw mut output.sample) };
    let empty = unsafe { read_event(RAW, core::ptr::null_mut()) };
    let once = next == WPAD_ERR_NONE as i32
        && empty == WPAD_ERR_QUEUE_EMPTY as i32
        && output.before == 0x1122_3344
        && output.after == 0xaa55_2389
        && same(&output.sample, &b)
        && same(unsafe { &*data(RAW) }, &b);
    (retained, once)
}

// Both possible registrations are backed until the parent fixture restores
// state. The known red path must never leave an expired pointer.
fn exercise_unregister(external: &mut [WpadData; 2]) -> [bool; 4] {
    let n = core::ptr::null_mut();
    let initial = sample(0x23);
    let next = sample(0x53);
    let canary = sample(0x74);
    *external = [initial, canary];
    let backing = external.as_mut_ptr();
    let registered = unsafe { set_event_bufs(RAW, backing, 2) } == WPAD_ERR_NONE as i32;
    enqueue_event(CH, next);
    let unread = same(&unsafe { backing.read() }, &next);
    let rejected_null_nonzero = unsafe { set_event_bufs(RAW, n, 1) } == WPAD_ERR_BADVALUE as i32;
    let mut other = initial;
    let rejected_backed_zero =
        unsafe { set_event_bufs(RAW, &raw mut other, 0) } == WPAD_ERR_BADVALUE as i32;
    let guards = rejected_null_nonzero
        && rejected_backed_zero
        && same(&other, &initial)
        && unsafe {
            EVENT_BUFS[CH] == backing && EVENT_BUF_COUNTS[CH] == 2 && EVENT_BUF_QUEUED[CH] == 1
        };
    let unregistered = unsafe { set_event_bufs(RAW, n, 0) } == WPAD_ERR_NONE as i32;
    let retired = unregistered
        && unsafe { EVENT_BUFS[CH].is_null() && EVENT_BUF_COUNTS[CH] == 0 }
        && unsafe { read_event(RAW, n) } == WPAD_ERR_QUEUE_EMPTY as i32;
    enqueue_event(CH, initial);
    let mut out = EMPTY_WPAD_DATA;
    let routed = unsafe { read_event(RAW, &raw mut out) } == WPAD_ERR_NONE as i32
        && same(&out, &initial)
        && unsafe { read_event(RAW, n) } == WPAD_ERR_QUEUE_EMPTY as i32
        && same(&unsafe { backing.read() }, &next)
        && same(&unsafe { backing.add(1).read() }, &canary);
    [registered && unread, guards, retired, routed]
}

/// Actual public queue registration and dequeue calls over a bounded inert FIFO.
/// Does not call WPAD init, a transport, or any paired-device operation.
///
/// # Safety
/// Run only in the dedicated fresh probe guest before any WPAD initialization.
#[doc(hidden)]
pub unsafe fn dolphin_wpad_null_discard_probe() -> u32 {
    let _irq = ogc_sys::InterruptGuard::new();
    if WPAD_INITED.load(Ordering::Acquire)
        || WPAD_SEARCHING.load(Ordering::Acquire)
        || WPAD_GLOBAL_STATUS.load(Ordering::Acquire) != WPAD_STATE_DISABLED
        || WPAD_CONNECTED.iter().any(|c| c.load(Ordering::Acquire))
        || !powerpc_backend::discard_probe_slot_unused(CH)
    {
        return 0;
    }
    let mut external = [EMPTY_WPAD_DATA; 2];
    let _restore = unsafe {
        Restore {
            live: WPAD_DATA_STATE[CH],
            ring: [REPORT_RING[CH][0], REPORT_RING[CH][1]],
            ring_pos: [
                REPORT_RING_HEAD[CH],
                REPORT_RING_TAIL[CH],
                REPORT_RING_COUNT[CH],
            ],
            external: EVENT_BUFS[CH],
            ext_pos: [
                EVENT_BUF_COUNTS[CH],
                EVENT_BUF_WRITE[CH],
                EVENT_BUF_HEAD[CH],
                EVENT_BUF_QUEUED[CH],
            ],
            stale: STALE_IR_PREFIX[CH],
            dropped: WPAD_DROPPED[CH].load(Ordering::Acquire),
        }
    };

    let n = core::ptr::null_mut();
    let cold = unsafe { read_event(RAW, n) } == WPAD_ERR_NOT_READY as i32;
    let cold_unregister = unsafe { set_event_bufs(RAW, n, 0) } == WPAD_ERR_NONE as i32;
    // Logical fixture enable only; no init, backend poll, or physical connection.
    WPAD_INITED.store(true, Ordering::Release);
    let disconnected = unsafe { read_event(RAW, n) } == WPAD_ERR_NO_CONTROLLER as i32;
    WPAD_CONNECTED[CH].store(true, Ordering::Release);
    let internal = unsafe { exercise(n) };
    let outside = unsafe { exercise(external.as_mut_ptr()) };
    let external_slots = same(&external[0], &sample(0x42)) && same(&external[1], &sample(0x81));
    let unregister = exercise_unregister(&mut external);
    [
        cold,
        disconnected,
        internal.0,
        internal.1,
        outside.0,
        outside.1 && external_slots,
        cold_unregister,
        unregister[0],
        unregister[1],
        unregister[2],
        unregister[3],
    ]
    .into_iter()
    .enumerate()
    .fold(0, |mask, (i, pass)| mask | (u32::from(pass) << i))
}
