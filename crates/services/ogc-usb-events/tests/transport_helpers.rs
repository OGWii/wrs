//! Exercise the same portable helpers used by the PowerPC services.
#[path = "../../../core/ogc-ipc/src/async_completion.rs"]
mod async_completion;
#[path = "../../../core/ogc-ipc/src/dma_buffer.rs"]
mod dma_buffer;
#[path = "../../ogc-usb/src/mouse_shutdown.rs"]
mod mouse_shutdown;
#[path = "../../../core/ogc-cache/src/range.rs"]
mod range;
#[path = "../../../core/ogc-ipc/src/raw_contract.rs"]
mod raw_contract;
#[path = "../../ogc-usb-sys/src/v5_layout.rs"]
mod v5_layout;

use dma_buffer::AlignedBuffer;
use ogc_usb_events::{CallbackBatch, EventState};
use std::sync::Mutex;

#[test]
fn dma_storage_owns_all_lines_and_keeps_padding_private() {
    for len in 0..=1024 {
        let mut b = AlignedBuffer::try_new(len).unwrap();
        assert_eq!(b.as_ptr() as usize % 32, 0);
        assert_eq!(b.as_padded_slice().len(), len.div_ceil(32) * 32);
        assert!(b.as_padded_slice().iter().all(|&v| v == 0));
        b.as_padded_mut_slice()[len..].fill(0x33);
        b.as_mut_slice().fill(0xa5);
        assert!(b.as_padded_slice()[len..].iter().all(|&v| v == 0x33));
        assert_eq!(b.into_vec(), vec![0xa5; len]);
    }
}

#[test]
fn direct_usb_requires_whole_lines_in_mem2() {
    for base in [0x8000_0000usize, 0x9000_0000, 0x93ff_ffc0, 0x9400_0000] {
        for offset in 0..32 {
            for len in 0..=96 {
                let addr = base + offset;
                let direct = offset == 0
                    && len % 32 == 0
                    && addr >= 0x9000_0000
                    && addr + len <= 0x9400_0000;
                assert_eq!(v5_layout::needs_bounce(addr, len), len != 0 && !direct);
            }
        }
    }
    assert!(v5_layout::needs_bounce(0x9000_0000, usize::MAX - 31));
}

unsafe extern "C" fn try_disconnect(_: i32, data: *mut std::ffi::c_void) -> i32 {
    // SAFETY: the caller keeps the local mutex live across synchronous dispatch.
    let lock = unsafe { &*data.cast::<Mutex<()>>() };
    i32::from(lock.try_lock().is_ok())
}

#[test]
fn pending_disconnect_requires_close_outside_mouse_lock() {
    let lock = Mutex::new(());
    for held in [true, false] {
        let mut state = EventState::new();
        let mut batch = CallbackBatch::new();
        state.start(1);
        state.apply_snapshot(1, &[7], &mut batch).unwrap();
        state
            .register_removal(
                7,
                Some(try_disconnect),
                std::ptr::from_ref(&lock).cast_mut().cast(),
            )
            .unwrap();
        let _guard = held.then(|| lock.lock().unwrap());
        state.close_device(7, &mut batch);
        assert_eq!(batch.len(), 1);
        for pending in batch.iter() {
            // SAFETY: only try_disconnect was registered and lock is live.
            let acquired = unsafe { (pending.callback)(0, pending.userdata) };
            assert_eq!(acquired, i32::from(!held));
        }
        state.close_device(7, &mut batch);
        assert!(batch.is_empty());
    }
}
