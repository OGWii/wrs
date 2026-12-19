use core::sync::atomic::{AtomicI32, Ordering};

pub(super) const VOICE_VOLUPDATE: i32 = 1 << 10;

pub(super) fn set_stereo_volume(
    flags: &AtomicI32,
    left: &AtomicI32,
    right: &AtomicI32,
    volume_l: i32,
    volume_r: i32,
) {
    // Match libogc's single publication window. The mixer interrupt must not
    // see a partial pair or retire a voice between reading and writing flags.
    let _guard = ogc_sys::InterruptGuard::new();
    flags.store(
        flags.load(Ordering::Acquire) | VOICE_VOLUPDATE,
        Ordering::Release,
    );
    left.store(volume_l & 255, Ordering::Release);
    right.store(volume_r & 255, Ordering::Release);
}
