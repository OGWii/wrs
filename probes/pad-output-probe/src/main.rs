#![no_std]
#![no_main]
use core::mem::MaybeUninit;
use ogc_input_sys as pad;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    ogc_system::init();
    // Fresh PAD state, never runs PAD_Init or opens a controller.
    let initial = pad::pad_debug_state();
    let mut output = MaybeUninit::<[pad::PadStatus; 4]>::uninit();
    // SAFETY: Four complete aligned output records are backed; the caller reads
    // only after raw PAD_Read initializes the named fields of every record.
    let mask = unsafe { pad::pad_read(output.as_mut_ptr().cast()) };
    let statuses = unsafe { output.assume_init() };
    let expected = pad::PadStatus {
        err: pad::PAD_ERR_NO_CONTROLLER as i8,
        ..pad::PadStatus::default()
    };
    let cold = initial.enable_bits == 0
        && initial.pending_bits == 0
        && mask == 0
        && statuses == [expected; 4];

    #[repr(align(2))]
    struct Backing([u8; 48]);
    let mut initialized = Backing([0x5a; 48]);
    // SAFETY: All bytes are initialized and aligned, and backing spans four 12-byte records.
    let zero_mask = unsafe { pad::pad_read(initialized.0.as_mut_ptr().cast()) };
    let mut expected = [0u8; 12];
    expected[core::mem::offset_of!(pad::PadStatus, err)] = pad::PAD_ERR_NO_CONTROLLER as i8 as u8;
    let cold_bytes = zero_mask == 0
        && initialized
            .0
            .as_chunks::<12>()
            .0
            .iter()
            .all(|slot| slot == &expected);

    let projected = pad::pad_diagnostic_output_projection();
    let fields_and_padding = projected & 1 != 0;
    let origin_zeroes_output = projected & 2 != 0;
    ogc_system::report(format_args!(
        "PAD_OUTPUT_RESULT cold={cold} cold_bytes={cold_bytes} fields_and_padding={fields_and_padding} origin_zeroes_output={origin_zeroes_output}\n"
    ));
    i32::from(!(cold && cold_bytes && fields_and_padding && origin_zeroes_output))
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("PAD_OUTPUT_PANIC {info}\n"));
    loop {
        core::hint::spin_loop()
    }
}
