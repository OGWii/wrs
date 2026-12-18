//! Standalone mailbox ordering fixture: production scheduler, RAM-only results.
#![cfg_attr(target_arch = "powerpc", no_std)]
#![cfg_attr(target_arch = "powerpc", no_main)]

#[cfg(not(target_arch = "powerpc"))]
fn main() {}

#[cfg(target_arch = "powerpc")]
mod wii {
    use core::{
        ffi::c_void,
        ptr,
        sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    };
    use tuxedo_sys::{self as k, mailbox::KMailbox};

    const WORD: usize = 0x1122_3344;
    const STACK_BYTES: usize = 16 * 1024;

    #[repr(align(32))]
    struct Stack([u8; STACK_BYTES]);

    static mut RECEIVER: k::KThread = k::KThread::empty();
    static mut SENDER: k::KThread = k::KThread::empty();
    static mut RECEIVE_STACK: Stack = Stack([0; STACK_BYTES]);
    static mut SEND_STACK: Stack = Stack([0; STACK_BYTES]);

    struct Case<'a> {
        mailbox: KMailbox<'a>,
        entered: AtomicBool,
        observed: AtomicUsize,
        at_send_return: AtomicUsize,
    }

    unsafe extern "C" fn receive(context: *mut c_void) -> isize {
        // SAFETY: Both threads join before the case leaves scope.
        let case = unsafe { &*context.cast::<Case<'_>>() };
        case.entered.store(true, SeqCst);
        match case.mailbox.recv() {
            Ok(word) => {
                case.observed.store(word, SeqCst);
                42
            }
            Err(_) => -12,
        }
    }

    unsafe extern "C" fn send(context: *mut c_void) -> isize {
        // SAFETY: Both threads join before the case leaves scope.
        let case = unsafe { &*context.cast::<Case<'_>>() };
        let entered = case.entered.load(SeqCst);
        let accepted = case.mailbox.try_send(WORD);
        case.at_send_return
            .store(case.observed.load(SeqCst), SeqCst);
        match (entered, accepted) {
            (true, true) => 41,
            (_, false) => -11,
            (false, true) => -13,
        }
    }

    fn handoff() -> [u32; 6] {
        let mut slots = [0; 2];
        let case = Case {
            mailbox: KMailbox::new(&mut slots).expect("two mailbox slots"),
            entered: AtomicBool::new(false),
            observed: AtomicUsize::new(0),
            at_send_return: AtomicUsize::new(0),
        };
        let context = ptr::from_ref(&case).cast_mut().cast();
        let (receiver, sender) = (ptr::addr_of_mut!(RECEIVER), ptr::addr_of_mut!(SENDER));
        // SAFETY: The static thread objects and aligned stacks have one owner.
        // The lower-ranked sender starts after the receiver has had a chance
        // to block, and both are joined before the borrowed case is dropped.
        let (sent, received) = unsafe {
            let recv_top = ptr::addr_of_mut!(RECEIVE_STACK.0)
                .cast::<u8>()
                .add(STACK_BYTES);
            let send_top = ptr::addr_of_mut!(SEND_STACK.0)
                .cast::<u8>()
                .add(STACK_BYTES);
            k::k_thread_prepare(receiver, Some(receive), context, recv_top.cast(), 20);
            k::k_thread_prepare(sender, Some(send), context, send_top.cast(), 40);
            k::k_thread_resume(receiver);
            k::k_thread_resume(sender);
            (k::k_thread_join(sender), k::k_thread_join(receiver))
        };
        let entered = case.entered.load(SeqCst);
        let sample = case.at_send_return.load(SeqCst);
        let word = case.observed.load(SeqCst);
        let empty = case.mailbox.try_recv().is_none();
        [
            entered as u32,
            sample as u32,
            word as u32,
            sent as u32,
            received as u32,
            empty as u32,
        ]
    }

    fn ring() -> [u32; 5] {
        let mut slots = [0; 2];
        let m = KMailbox::new(&mut slots).expect("two mailbox slots");
        let empty = m.try_recv().is_none();
        let filled = m.try_send(7) && m.try_send(8);
        let full_rejected = !m.try_send(99);
        let fifo_wrap = m.try_recv() == Some(7)
            && m.try_send(9)
            && m.try_recv() == Some(8)
            && m.try_recv() == Some(9);
        let drained = m.try_recv().is_none();
        [
            empty as u32,
            filled as u32,
            full_rejected as u32,
            fifo_wrap as u32,
            drained as u32,
        ]
    }

    // Debugger ABI, big-endian. Panic uses the same completion breakpoint
    // with a different marker; the host checks every field before passing.
    #[used]
    #[unsafe(no_mangle)]
    static mut MAILBOX_RESULT: [u32; 12] = [0; 12];
    const COMPLETED: u32 = 0x4d42_4f58; // MBOX
    const PANICKED: u32 = 0x5041_4e49; // PANI

    #[unsafe(no_mangle)]
    extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
        ogc_lwp_driver::initialize();
        ogc_lwp_driver::set_timeslice(0);
        // SAFETY: The runtime entry has installed the external IRQ vector;
        // scheduler initialization above installed the decrementer vector and
        // its dispatch callbacks before the first thread can be made ready.
        unsafe { ogc_sys::enable_runtime_interrupts() };
        let [entered, sample, word, sender, receiver, joined_empty] = handoff();
        let [empty, filled, full_rejected, fifo_wrap, drained] = ring();
        finish([
            COMPLETED,
            entered,
            sample,
            word,
            sender,
            receiver,
            joined_empty,
            empty,
            filled,
            full_rejected,
            fifo_wrap,
            drained,
        ])
    }

    fn finish(words: [u32; 12]) -> ! {
        // SAFETY: Only the entry thread publishes results, or a panic
        // terminates the fixture. The host only reads after the terminal stop.
        unsafe { ptr::write_volatile(&raw mut MAILBOX_RESULT, words) };
        mailbox_complete()
    }

    #[inline(never)]
    #[unsafe(no_mangle)]
    extern "C" fn mailbox_complete() -> ! {
        loop {
            core::hint::spin_loop()
        }
    }

    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
        let mut failure = [0; 12];
        failure[0] = PANICKED;
        finish(failure)
    }
}
