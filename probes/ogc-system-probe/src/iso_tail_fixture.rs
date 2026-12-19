use core::sync::atomic::{AtomicBool, Ordering};
use iso9660::DiscInterface;

const SECTOR_SIZE: usize = 2048;
const VOLUME_SECTORS: u32 = 64;
const BE_TABLE: u32 = 60;
const PRESENT_SECTORS: [u32; 9] = [16, 17, 21, 22, 23, 24, 25, 59, 60];
static BYTES: &[u8; PRESENT_SECTORS.len() * SECTOR_SIZE] =
    include_bytes!("../test-data/iso-nested-tail-sectors.bin");
static BE_READ: AtomicBool = AtomicBool::new(false);
static OUT_OF_VOLUME: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn read(sector: u32, count: u32, buffer: *mut core::ffi::c_void) -> bool {
    let Some(end) = sector.checked_add(count) else {
        OUT_OF_VOLUME.store(true, Ordering::Relaxed);
        return false;
    };
    if end > VOLUME_SECTORS {
        OUT_OF_VOLUME.store(true, Ordering::Relaxed);
        return false;
    }
    if count == 0 || buffer.is_null() {
        return false;
    }
    // SAFETY: The callback ABI supplies writable space for count sectors.
    // The range was validated, so byte multiplication is bounded by 128 KiB.
    let out = unsafe {
        core::slice::from_raw_parts_mut(buffer.cast::<u8>(), count as usize * SECTOR_SIZE)
    };
    for (lba, dst) in out.as_chunks_mut::<SECTOR_SIZE>().0.iter_mut().enumerate() {
        let lba = sector + lba as u32;
        if let Some(i) = PRESENT_SECTORS.iter().position(|&n| n == lba) {
            let start = i * SECTOR_SIZE;
            dst.copy_from_slice(&BYTES[start..start + SECTOR_SIZE]);
        } else {
            dst.fill(0);
        }
        if lba == BE_TABLE {
            BE_READ.store(true, Ordering::Relaxed);
        }
    }
    true
}

unsafe extern "C" fn ready() -> bool {
    true
}

static DISC: DiscInterface = DiscInterface {
    io_type: 0,
    features: 0,
    startup: Some(ready),
    is_inserted: Some(ready),
    read_sectors: Some(read),
    write_sectors: None,
    clear_status: None,
    shutdown: None,
};

pub(crate) struct TailResult {
    pub(crate) mounted: bool,
    pub(crate) labelled: bool,
    pub(crate) cleared: bool,
    pub(crate) read_be: bool,
    pub(crate) out_of_volume: bool,
}

impl TailResult {
    pub(crate) fn passed(&self) -> bool {
        self.mounted && self.labelled && self.cleared && self.read_be && !self.out_of_volume
    }
}

// Both callers run this fixture synchronously and once per probe process.
pub(crate) fn run() -> TailResult {
    let name = c"isotail";
    BE_READ.store(false, Ordering::Relaxed);
    OUT_OF_VOLUME.store(false, Ordering::Relaxed);
    let mounted = iso9660::mount(name, &DISC);
    let labelled = mounted && !iso9660::volume_label(name).is_null();
    let cleared = mounted && iso9660::unmount(name) && iso9660::volume_label(name).is_null();
    TailResult {
        mounted,
        labelled,
        cleared,
        read_be: BE_READ.load(Ordering::Relaxed),
        out_of_volume: OUT_OF_VOLUME.load(Ordering::Relaxed),
    }
}
