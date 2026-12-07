use crate::probe_support::ProbeLogger;
use core::ffi::{c_char, c_void};
use core::sync::atomic::{AtomicBool, Ordering};
use ogc_fat as fat;
use ogc_filesystem::DiscInterface;
use ogc_wiisd::WII_SD_INTERFACE;

const MOUNT: &core::ffi::CStr = c"sd";
const PROBE_FILE: &core::ffi::CStr = c"sd:/libogc-fat-api-probe.tmp";
const SECTOR_BYTES: usize = 512;
const METADATA_PAYLOAD: [u8; 2 * SECTOR_BYTES + 1] = [0x3d; 2 * SECTOR_BYTES + 1];
const GCSD_ERROR_NOCARD: i32 = -3;

#[repr(align(32))]
struct CardSector([u8; 512]);

fn probe_gcsd_invalid_drive(logger: &mut ProbeLogger) {
    use ogc_gcsd as gcsd;

    logger.section("GAMECUBE SD INVALID DRIVE API CHECKS");
    let init_io_default = gcsd::sdgecko_initIODefault;
    gcsd::sdgecko_initIODefault();

    let invalid_drives = [i32::MIN, -1, 3, i32::MAX];
    let rust_getters_reject_invalid_drives = invalid_drives.iter().copied().all(|drive| {
        gcsd::sdgecko_get_speed(drive).is_none()
            && gcsd::sdgecko_get_page_size(drive).is_none()
            && gcsd::sdgecko_get_addressing_type(drive).is_none()
    });
    logger.record(
        "Rust SD Gecko getters reject negative and out-of-range drives",
        rust_getters_reject_invalid_drives,
    );
    let rust_setters_reject_invalid_drives = invalid_drives.iter().copied().all(|drive| {
        !gcsd::sdgecko_set_speed(drive, 12_345_678)
            && gcsd::sdgecko_set_page_size(drive, 512).is_none()
    });
    logger.record(
        "Rust SD Gecko setters reject negative and out-of-range drives",
        rust_setters_reject_invalid_drives,
    );

    let lifecycle_rejects_invalid_drives = invalid_drives.iter().copied().all(|drive| {
        [
            gcsd::sdgecko_initIO(drive),
            gcsd::sdgecko_preIO(drive),
            gcsd::sdgecko_readCID(drive),
            gcsd::sdgecko_readCSD(drive),
            gcsd::sdgecko_readStatus(drive),
            gcsd::sdgecko_doUnmount(drive),
        ]
        .into_iter()
        .all(|result| result == GCSD_ERROR_NOCARD)
    });
    logger.record(
        "C SD Gecko lifecycle and metadata APIs reject negative and out-of-range drives",
        lifecycle_rejects_invalid_drives,
    );

    let mut sector = CardSector([0xa5; 512]);
    let sector_apis_reject_invalid_drives = invalid_drives.iter().copied().all(|drive| {
        // SAFETY: The sector buffer is aligned and large enough for one sector.
        let read = unsafe { gcsd::sdgecko_readSectors(drive, 0, 1, sector.0.as_mut_ptr().cast()) };
        // SAFETY: The sector buffer is aligned and large enough for one sector.
        let write = unsafe { gcsd::sdgecko_writeSectors(drive, 0, 1, sector.0.as_ptr().cast()) };
        read == GCSD_ERROR_NOCARD && write == GCSD_ERROR_NOCARD && sector.0 == [0xa5; 512]
    });
    logger.record(
        "C SD Gecko sector APIs reject invalid drives and preserve buffers",
        sector_apis_reject_invalid_drives,
    );

    let speed_before = gcsd::sdgecko_get_speed(0).unwrap_or(0);
    let speed_changed_to = speed_before ^ 1;
    let set_speed = gcsd::sdgecko_set_speed;
    let speed_set = set_speed(0, speed_changed_to);
    let speed_after_set = gcsd::sdgecko_get_speed(0);
    for drive in invalid_drives {
        gcsd::sdgecko_insertedCB(drive);
        gcsd::sdgecko_ejectedCB(drive);
        gcsd::sdgecko_setSpeed(drive, 12_345_678);
    }
    let speed_after_callbacks = gcsd::sdgecko_get_speed(0);
    logger.record(
        "Rust SD Gecko speed setter changes drive state",
        speed_set && speed_after_set == Some(speed_changed_to),
    );
    logger.record(
        "C SD Gecko invalid callbacks and speed setters preserve drive state",
        speed_after_set == speed_after_callbacks,
    );
    init_io_default();
    logger.record(
        "C SD Gecko default initialization restores the original speed",
        gcsd::sdgecko_get_speed(0) == Some(speed_before),
    );

    logger.record(
        "C SD Gecko getters and setters handle invalid drive bounds",
        invalid_drives.iter().copied().all(|drive| {
            gcsd::sdgecko_getSpeed(drive) == 0
                && gcsd::sdgecko_getPageSize(drive) == 0
                && gcsd::sdgecko_getAddressingType(drive) == gcsd::CARD_IO_SECTOR_ADDRESSING
                && gcsd::sdgecko_setPageSize(drive, 512) == GCSD_ERROR_NOCARD
        }),
    );

    gcsd::sdgecko_initBufferPool();
    // SAFETY: The allocator contract permits null as a no-op free request.
    unsafe { gcsd::sdgecko_freeBuffer(core::ptr::null_mut()) };
    let first = gcsd::sdgecko_allocBuffer();
    let second = gcsd::sdgecko_allocBuffer();
    let third = gcsd::sdgecko_allocBuffer();
    let exhausted = gcsd::sdgecko_allocBuffer();
    let buffers_are_distinct = !first.is_null()
        && !second.is_null()
        && !third.is_null()
        && first != second
        && first != third
        && second != third
        && exhausted.is_null();
    // SAFETY: Free only live buffers returned by the matching SD Gecko pool.
    unsafe {
        gcsd::sdgecko_freeBuffer(first);
        gcsd::sdgecko_freeBuffer(second);
        gcsd::sdgecko_freeBuffer(third);
    }
    let reusable = gcsd::sdgecko_allocBuffer();
    logger.record(
        "C SD Gecko buffer pool ignores null free and allocates, exhausts, frees, and reuses buffers",
        buffers_are_distinct && !reusable.is_null(),
    );
    // SAFETY: Free the live buffer returned by the matching SD Gecko pool.
    unsafe { gcsd::sdgecko_freeBuffer(reusable) };
}

fn probe_gcsd_without_adapter(logger: &mut ProbeLogger) {
    use ogc_gcsd as gcsd;

    logger.section("GAMECUBE SD BACKEND WITHOUT AN ADAPTER");
    let init = gcsd::sdgecko_initIO(0);
    let pre_io = gcsd::sdgecko_preIO(0);
    let cid = gcsd::sdgecko_readCID(0);
    let csd = gcsd::sdgecko_readCSD(0);
    let status = gcsd::sdgecko_readStatus(0);
    logger.record(
        "SD Gecko init and metadata APIs report no card in slot A",
        [init, pre_io, cid, csd, status]
            .into_iter()
            .all(|result| result == GCSD_ERROR_NOCARD),
    );

    let interface = &gcsd::GAMECUBE_SD_A_INTERFACE;
    let startup = interface
        .startup
        .expect("slot A interface must provide startup");
    let is_inserted = interface
        .is_inserted
        .expect("slot A interface must provide insertion query");
    let read_sectors = interface
        .read_sectors
        .expect("slot A interface must provide sector reads");
    let write_sectors = interface
        .write_sectors
        .expect("slot A interface must provide sector writes");
    let clear_status = interface
        .clear_status
        .expect("slot A interface must provide status cleanup");
    let shutdown = interface
        .shutdown
        .expect("slot A interface must provide shutdown");
    let started = unsafe { startup() };
    let present = unsafe { is_inserted() };
    let mut sector = CardSector([0xa5; 512]);
    // SAFETY: The buffers are aligned and each transfer requests one sector.
    let read = unsafe { read_sectors(0, 1, sector.0.as_mut_ptr().cast()) };
    // SAFETY: The buffers are aligned and each transfer requests one sector.
    let write = unsafe { write_sectors(0, 1, sector.0.as_ptr().cast()) };
    let cleared = unsafe { clear_status() };
    let stopped = unsafe { shutdown() };
    logger.record(
        "slot A interface callbacks report no card and clean up",
        !started && !present && !read && !write && !cleared && stopped,
    );

    let do_unmount = gcsd::sdgecko_doUnmount(0);
    logger.record(
        "SD Gecko unmount succeeds when slot A has no card",
        do_unmount == 0,
    );

    let get_speed = gcsd::sdgecko_get_speed;
    let get_page_size = gcsd::sdgecko_get_page_size;
    let get_addressing_type = gcsd::sdgecko_get_addressing_type;
    let speed = get_speed(0);
    let page_size = get_page_size(0);
    let addressing = get_addressing_type(0);
    logger.record(
        "SD Gecko backend getters return slot A state",
        speed.is_some() && page_size.is_some() && addressing == Some(gcsd::CARD_IO_BYTE_ADDRESSING),
    );

    let original_page_size = page_size.unwrap_or(0);
    let set_page_size = gcsd::sdgecko_set_page_size;
    let changed_page_size = set_page_size(0, 512);
    let page_size_changed = get_page_size(0) == Some(512);
    let restored_page_size = set_page_size(0, original_page_size);
    logger.record(
        "SD Gecko page-size setter restores slot state after no-card errors",
        changed_page_size.is_some_and(|result| result < 0)
            && page_size_changed
            && restored_page_size.is_some_and(|result| result < 0)
            && get_page_size(0) == Some(original_page_size),
    );

    let changed_c_page_size = gcsd::sdgecko_setPageSize(0, 1024);
    let c_page_size_after = gcsd::sdgecko_getPageSize(0);
    let restored_c_page_size = set_page_size(0, original_page_size);
    logger.record(
        "C SD Gecko page-size setter reports no card and restores slot state",
        changed_c_page_size < 0
            && c_page_size_after == 1024
            && restored_c_page_size.is_some_and(|result| result < 0)
            && gcsd::sdgecko_getPageSize(0) == original_page_size,
    );

    let original_speed = speed.unwrap_or(0);
    let changed_c_speed = original_speed ^ 1;
    gcsd::sdgecko_setSpeed(0, changed_c_speed);
    let c_speed_after = gcsd::sdgecko_getSpeed(0);
    let restored_c_speed = gcsd::sdgecko_set_speed(0, original_speed);
    logger.record(
        "C SD Gecko speed setter updates and restores slot state",
        c_speed_after == changed_c_speed
            && restored_c_speed
            && gcsd::sdgecko_getSpeed(0) == original_speed,
    );

    logger.record(
        "C SD Gecko getters expose valid slot configuration",
        gcsd::sdgecko_getSpeed(0) == get_speed(0).unwrap_or(0)
            && gcsd::sdgecko_getPageSize(0) == get_page_size(0).unwrap_or(0)
            && gcsd::sdgecko_getAddressingType(0)
                == get_addressing_type(0).unwrap_or(gcsd::CARD_IO_SECTOR_ADDRESSING),
    );

    let read_sectors_result = gcsd::sdgecko_readSectors;
    let read_result = unsafe { read_sectors_result(0, 0, 1, sector.0.as_mut_ptr().cast()) };
    let write_sectors_result = gcsd::sdgecko_writeSectors;
    let write_result = unsafe { write_sectors_result(0, 0, 1, sector.0.as_ptr().cast()) };
    logger.record(
        "SD Gecko sector result APIs preserve no-card errors",
        read_result == GCSD_ERROR_NOCARD && write_result == GCSD_ERROR_NOCARD,
    );
}

pub fn run(logger: &mut ProbeLogger) {
    logger.section("FAT SD API PROBE");
    probe_gcsd_invalid_drive(logger);
    probe_gcsd_without_adapter(logger);

    let presence_result = fat::device_is_inserted(fat::MountSource::Sd);
    if !matches!(presence_result, Ok(true)) {
        let no_media = matches!(
            presence_result,
            Ok(false) | Err(fat::FatError::DeviceUnavailable)
        );
        logger.record("FAT SD presence reports no inserted media", no_media);
        let mount_result = fat::mount_sd();
        logger.record(
            "FAT SD mount reports unavailable without media",
            matches!(mount_result, Err(fat::FatError::DeviceUnavailable)),
        );
        if !no_media {
            logger.note("FAT API checks skipped after an unexpected SD presence result");
        } else {
            logger.note("FAT file checks skipped because no Wii SD media is present");
        }
        return;
    }

    logger.record("FAT SD presence reports inserted media", true);
    let mount_result = fat::mount_sd();
    logger.record("FAT SD mount", mount_result.is_ok());
    if mount_result.is_err() {
        logger.note("FAT API checks skipped because the virtual SD volume did not mount");
        return;
    }
    logger.note_i32(
        "FAT SD lookup immediately after mount",
        ogc_sysbase::find_device(c"sd:"),
    );

    let inserted = fat::device_is_inserted(fat::MountSource::Sd);
    logger.record("FAT SD insertion query", inserted == Ok(true));

    let volume_statistics = fat::volume_statistics(c"sd:/");
    let volume_statistics_valid = volume_statistics.as_ref().is_ok_and(|statistics| {
        statistics.is_some_and(|statistics| {
            statistics.total_bytes > 0 && statistics.available_bytes <= statistics.total_bytes
        })
    });
    logger.record(
        "FAT volume statistics report valid total and available bytes",
        volume_statistics_valid,
    );

    let generation = fat::media_generation(MOUNT);
    logger.record(
        "FAT mounted media generation is available",
        generation.is_some(),
    );

    let rust_label = fat::volume_label(MOUNT);
    let mut c_label = [0x5a as c_char; 12];
    // SAFETY: The mount name is a static C string and the output has 12 writable bytes.
    unsafe { fat::fatGetVolumeLabel(MOUNT.as_ptr(), c_label.as_mut_ptr()) };
    let label_matches = rust_label.as_ref().is_ok_and(|label| {
        label
            .iter()
            .enumerate()
            .all(|(index, byte)| c_label.get(index).is_some_and(|value| *value == *byte))
            && c_label.get(label.len()) == Some(&0)
    });
    logger.record("C and Rust FAT volume labels match", label_matches);

    // SAFETY: Null pointers are explicit error inputs for these C exports.
    let null_get_attr = unsafe { fat::FAT_getAttr(core::ptr::null()) };
    // SAFETY: Null pointers are explicit error inputs for these C exports.
    let null_set_attr = unsafe { fat::FAT_setAttr(core::ptr::null(), fat::ATTR_HIDDEN) };
    logger.record(
        "C FAT attribute exports reject null paths",
        null_get_attr == -1 && null_set_attr == -1,
    );

    let mut file = match fat::FatFile::create_new(PROBE_FILE) {
        Ok(file) => file,
        Err(_) => {
            logger.record("FAT temporary file create and cleanup", false);
            let _ = fat::unmount(MOUNT);
            return;
        }
    };
    let written = file.write(b"abcdef");
    file.seek(2);
    let seek_ok = file.position() == 2;
    let truncate_result = file.truncate(4);
    file.seek(0);
    let mut bytes = [0; 6];
    let read = file.read(&mut bytes);
    logger.record("FAT seek updates the file cursor", seek_ok && read == Ok(4));
    logger.record(
        "FAT truncate persists the requested length",
        written == Ok(6) && truncate_result.is_ok() && file.len() == 4 && &bytes[..4] == b"abcd",
    );

    let original_attr = unsafe { fat::FAT_getAttr(PROBE_FILE.as_ptr()) };
    let set_hidden = if original_attr >= 0 {
        // SAFETY: The static path is valid and the temporary file is mounted.
        unsafe { fat::FAT_setAttr(PROBE_FILE.as_ptr(), original_attr as u8 | fat::ATTR_HIDDEN) }
    } else {
        -1
    };
    // SAFETY: The static path is valid and the temporary file remains present.
    let hidden_attr = unsafe { fat::FAT_getAttr(PROBE_FILE.as_ptr()) };
    let restore_attr = if original_attr >= 0 {
        // SAFETY: Restore the exact attribute byte read from this temporary file.
        unsafe { fat::FAT_setAttr(PROBE_FILE.as_ptr(), original_attr as u8) }
    } else {
        -1
    };
    logger.record(
        "C FAT attribute exports set read back and restore the hidden bit",
        original_attr >= 0
            && set_hidden == 0
            && hidden_attr == (original_attr | i32::from(fat::ATTR_HIDDEN))
            && restore_attr == 0
            // SAFETY: The temporary path is valid and the file has not been removed.
            && unsafe { fat::FAT_getAttr(PROBE_FILE.as_ptr()) } == original_attr,
    );

    let closed = file.close().is_ok();
    let reopened = match fat::FatFile::open(PROBE_FILE) {
        Ok(mut reopened) => {
            let mut persisted = [0xa5; 4];
            let length = reopened.len();
            let read = reopened.read(&mut persisted);
            let write = reopened.write(b"x");
            let close = reopened.close();
            length == 4
                && read == Ok(4)
                && persisted == *b"abcd"
                && write == Err(fat::FatError::BadDescriptor)
                && close.is_ok()
        }
        Err(_) => false,
    };
    logger.record(
        "FAT read-only reopen preserves bytes and rejects writes",
        reopened,
    );
    let persistence_unmount = fat::unmount(MOUNT).is_ok();
    let persistence_remount = persistence_unmount && fat::mount_sd().is_ok();
    let persisted_after_remount = if persistence_remount {
        match fat::FatFile::open(PROBE_FILE) {
            Ok(mut file) => {
                let mut bytes = [0xa5; 4];
                let length = file.len();
                let read = file.read(&mut bytes);
                let close = file.close();
                length == 4 && read == Ok(4) && bytes == *b"abcd" && close.is_ok()
            }
            Err(_) => false,
        }
    } else {
        false
    };
    logger.record(
        "FAT truncated file persists across unmount and remount",
        closed && persistence_unmount && persistence_remount && persisted_after_remount,
    );
    if !persistence_remount {
        if fat::is_mounted(MOUNT) {
            let removed = fat::remove_file(PROBE_FILE).is_ok();
            let unmounted = fat::unmount(MOUNT).is_ok();
            logger.record("FAT remount failure cleanup", removed && unmounted);
        } else {
            logger.record("FAT remount failure cleanup", false);
        }
        return;
    }
    let generation = fat::media_generation(MOUNT);
    let removed = fat::remove_file(PROBE_FILE).is_ok();
    logger.record(
        "FAT temporary file closes and is removed",
        closed && removed,
    );
    let (created, created_cleanup) = if removed {
        match fat::FatFile::create(PROBE_FILE) {
            Ok(mut created) => {
                let written = created.write(b"new");
                let closed = created.close();
                let cleanup = fat::remove_file(PROBE_FILE);
                (written == Ok(3) && closed.is_ok(), cleanup.is_ok())
            }
            Err(_) => (false, false),
        }
    } else {
        (false, false)
    };
    logger.record(
        "FAT create writes a new file and cleanup removes it",
        created
            && created_cleanup
            && matches!(fat::FatFile::open(PROBE_FILE), Err(fat::FatError::NotFound)),
    );

    let init = fat::fatInit(2, false);
    logger.note_i32("C fatInit result", init as i32);
    let sd_device_index = ogc_sysbase::find_device(c"sd:");
    let sd_file_device_index = ogc_sysbase::find_device(c"sd:/libogc-fat-api-probe.tmp");
    logger.note_i32("devoptab FindDevice sd path", sd_device_index);
    logger.note_i32("devoptab FindDevice sd file path", sd_file_device_index);
    logger.note_i32(
        "FAT SD mounted after fatInit",
        fat::is_mounted(MOUNT) as i32,
    );
    let init_default = fat::fatInitDefault();
    logger.note_i32("C fatInitDefault result", init_default as i32);
    logger.note_i32(
        "FAT SD mounted after fatInitDefault",
        fat::is_mounted(MOUNT) as i32,
    );
    logger.record(
        "FAT init exports retain the mounted SD volume",
        init && init_default
            && fat::is_mounted(MOUNT)
            && sd_device_index >= 0
            && sd_file_device_index == sd_device_index,
    );

    let interface = core::ptr::from_ref(&WII_SD_INTERFACE);
    // SAFETY: The virtual SD interface is static and the volume is already online.
    let simple_mount = unsafe { fat::fatMountSimple(c"fatapi1".as_ptr(), interface) };
    // SAFETY: The static mount name identifies the alias mounted above.
    unsafe { fat::fatUnmount(c"fatapi1".as_ptr()) };
    logger.record(
        "C FAT simple mount registers and unregisters an alias",
        simple_mount && !fat::is_mounted(c"fatapi1"),
    );

    // SAFETY: The virtual SD interface is static and the volume is already online.
    let configured_mount = unsafe { fat::fatMount(c"fatapi2".as_ptr(), interface, 0, 2, 8) };
    // SAFETY: The static mount name identifies the alias mounted above.
    unsafe { fat::fatUnmount(c"fatapi2".as_ptr()) };
    // SAFETY: Null is a documented no-op input for fatUnmount.
    unsafe { fat::fatUnmount(core::ptr::null()) };
    logger.record(
        "C FAT configured mount registers and unregisters an alias",
        configured_mount && !fat::is_mounted(c"fatapi2"),
    );

    let same_path = fat::repair_interrupted_directory_rename(c"sd:/same", c"sd:/SAME");
    let missing_path = fat::repair_interrupted_directory_rename(c"sd:/missing-a", c"sd:/missing-b");
    logger.record(
        "FAT directory repair rejects duplicate and missing paths without changes",
        same_path == Ok(false) && missing_path == Err(fat::FatError::NotFound),
    );
    logger.record(
        "FAT media generation stays stable during mounted access",
        generation.is_some() && fat::media_generation(MOUNT) == generation,
    );

    let card_a = fat::mount_card_a();
    let card_b = fat::mount_card_b();
    logger.record(
        "FAT GameCube SD A reports unavailable without an EXI adapter",
        card_a == Err(fat::FatError::DeviceUnavailable) && !fat::is_mounted(c"carda"),
    );
    logger.record(
        "FAT GameCube SD B reports unavailable without an EXI adapter",
        card_b == Err(fat::FatError::DeviceUnavailable) && !fat::is_mounted(c"cardb"),
    );

    let unmounted = fat::unmount(MOUNT).is_ok();
    logger.record("FAT SD cleanup unmounts the volume", unmounted);
    let mounted = fat::mount(
        fat::MountSource::Sd,
        fat::MountOptions {
            mount_name: MOUNT,
            read_only: true,
        },
    );
    let registered = fat::is_mounted(MOUNT);
    let (create_rejected, unexpected_file_closed) = if mounted.is_ok() {
        match fat::FatFile::create_new(PROBE_FILE) {
            Err(fat::FatError::ReadOnly) => (true, true),
            Err(_) => (false, true),
            Ok(file) => (false, file.close().is_ok()),
        }
    } else {
        (false, false)
    };
    let absent = matches!(fat::FatFile::open(PROBE_FILE), Err(fat::FatError::NotFound));
    logger.record(
        "FAT read-only mount rejects file creation and preserves absence",
        create_rejected && absent && unexpected_file_closed,
    );
    let unmount = if mounted.is_ok() {
        fat::unmount(MOUNT).is_ok()
    } else {
        false
    };
    logger.record(
        "FAT configured read-only mount registers and cleans up",
        unmounted && mounted.is_ok() && registered && unmount && !fat::is_mounted(MOUNT),
    );
    if !absent && unmount {
        let cleanup_mount = fat::mount_sd().is_ok();
        let removed = cleanup_mount && fat::remove_file(PROBE_FILE).is_ok();
        let cleanup_unmount = cleanup_mount && fat::unmount(MOUNT).is_ok();
        logger.record("FAT unexpected file cleanup", removed && cleanup_unmount);
    }
    probe_blockfs_fat_route(logger);
    probe_partial_io(logger);
    let (passed, failed) = logger.check_counts();
    ogc_system::report(format_args!(
        "FAT_SD_PROBE complete passed={passed} failed={failed}\n"
    ));
}

const FAULT_MOUNT: &core::ffi::CStr = c"fatfault";
const FAULT_FILE: &core::ffi::CStr = c"fatfault:/libogc-fat-fault-probe.tmp";
const FAULT_PATTERN: [u8; SECTOR_BYTES] = [0x79; SECTOR_BYTES];
const REJECTED_WRITE: [u8; SECTOR_BYTES] = [0xb3; SECTOR_BYTES];
static FAIL_READ: AtomicBool = AtomicBool::new(false);
static FAIL_WRITE: AtomicBool = AtomicBool::new(false);
static BATCH_FAULT_SEEN: AtomicBool = AtomicBool::new(false);

// The FSInfo failure fixture is deliberately restricted to the writable,
// synthetic Dolphin SD probe; ordinary real-device probes do not arm it.
#[cfg(feature = "dolphin-automation")]
use core::sync::atomic::AtomicU32;
#[cfg(feature = "dolphin-automation")]
static FSINFO_LBA: AtomicU32 = AtomicU32::new(u32::MAX);
#[cfg(feature = "dolphin-automation")]
static FSINFO_WRITES: AtomicU32 = AtomicU32::new(0);
#[cfg(feature = "dolphin-automation")]
static FAIL_FSINFO_WRITE: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "dolphin-automation")]
fn fixture_fsinfo_lba() -> Option<u32> {
    let mut sector = CardSector([0; SECTOR_BYTES]);
    let read = WII_SD_INTERFACE.read_sectors?;
    // The disposable fixture uses a sector-zero FAT32 filesystem.
    if !unsafe { read(0, 1, sector.0.as_mut_ptr().cast()) } || &sector.0[82..90] != b"FAT32   " {
        return None;
    }
    let reserved = u16::from_le_bytes([sector.0[14], sector.0[15]]);
    let offset = u16::from_le_bytes([sector.0[48], sector.0[49]]);
    (offset != 0 && offset < reserved).then_some(u32::from(offset))
}

#[cfg(feature = "dolphin-automation")]
fn probe_fsinfo_after_teardown(logger: &mut ProbeLogger, lba: u32, after_shutdown: bool) {
    let mut sector = CardSector([0; SECTOR_BYTES]);
    let persisted = WII_SD_INTERFACE.read_sectors.is_some_and(|read| {
        // Borrowed SD transport remains initialized after the FAT shutdown.
        unsafe { read(lba, 1, sector.0.as_mut_ptr().cast()) }
    }) && &sector.0[..4] == b"RRaA"
        && &sector.0[0x1e4..0x1e8] == b"rrAa"
        && sector.0[0x1e8..0x1ec] == [0xff; 4]
        && sector.0[0x1fc..0x200] == [0, 0, 0x55, 0xaa];
    logger.record(
        "FAT32 dirty shutdown persists unknown FSInfo count",
        after_shutdown && persisted,
    );
    let no_rewrite = after_shutdown
        && mount_fault_sd()
        && fat::shutdown_all().is_ok()
        && FSINFO_WRITES.load(Ordering::Relaxed) == 2;
    logger.record(
        "FAT32 clean remount and shutdown do not rewrite FSInfo",
        no_rewrite,
    );
}

// Use the full payload to select the second data sector. FAT and directory
// sector traffic must continue during the injected failure.
unsafe extern "C" fn fault_read(lba: u32, count: u32, out: *mut c_void) -> bool {
    let Some(read) = WII_SD_INTERFACE.read_sectors else {
        return false;
    };
    // SAFETY: The mounted interface supplies the driver buffer and sector count.
    if !unsafe { read(lba, count, out) } {
        return false;
    }
    if !FAIL_READ.load(Ordering::Relaxed) || count == 0 {
        return true;
    }
    // SAFETY: The synchronous driver initialized the requested sectors.
    let sectors =
        unsafe { core::slice::from_raw_parts(out.cast::<[u8; SECTOR_BYTES]>(), count as usize) };
    if !sectors.contains(&FAULT_PATTERN) {
        return true;
    }
    if count == 1 {
        FAIL_READ.store(false, Ordering::Relaxed);
    } else {
        // Preserve the fault for the exact-sector retry after a failed batch.
        BATCH_FAULT_SEEN.store(true, Ordering::Relaxed);
    }
    false
}

unsafe extern "C" fn fault_write(lba: u32, count: u32, data: *const c_void) -> bool {
    #[cfg(feature = "dolphin-automation")]
    if count == 1 && lba == FSINFO_LBA.load(Ordering::Relaxed) {
        FSINFO_WRITES.fetch_add(1, Ordering::Relaxed);
        if FAIL_FSINFO_WRITE.swap(false, Ordering::Relaxed) {
            return false;
        }
    }
    if count == 1 && FAIL_WRITE.load(Ordering::Relaxed)
        // SAFETY: The caller supplies one initialized 512-byte SD sector.
        && unsafe { data.cast::<[u8; SECTOR_BYTES]>().read() } == REJECTED_WRITE
        && FAIL_WRITE.swap(false, Ordering::Relaxed)
    {
        return false;
    }
    let Some(write) = WII_SD_INTERFACE.write_sectors else {
        return false;
    };
    // SAFETY: Forward the caller's initialized buffer and its sector count.
    unsafe { write(lba, count, data) }
}

static FAULT_SD: DiscInterface = DiscInterface {
    read_sectors: Some(fault_read),
    write_sectors: Some(fault_write),
    ..WII_SD_INTERFACE
};

fn mount_fault_sd() -> bool {
    // SAFETY: The name and interface have static lifetimes.
    unsafe { fat::fatMountSimple(FAULT_MOUNT.as_ptr(), &FAULT_SD) }
}

fn probe_partial_io(logger: &mut ProbeLogger) {
    logger.section("FAT PARTIAL I/O");
    // Custom FAT mounts borrow the transport. Start the SD driver after the
    // previous managed mount shut it down, and stop it after the alias closes.
    let (Some(startup), Some(shutdown)) = (FAULT_SD.startup, FAULT_SD.shutdown) else {
        logger.record("FAT fault probe has SD lifecycle callbacks", false);
        return;
    };
    // SAFETY: The managed SD volume has been unmounted and owns no open files.
    let started = !fat::is_mounted(MOUNT) && unsafe { startup() };
    logger.record("FAT fault probe starts the SD driver", started);
    if started {
        probe_partial_io_on_sd(logger);
        // SAFETY: Shut down only after the borrowed alias has been unmounted.
        let stopped = !fat::is_mounted(FAULT_MOUNT) && unsafe { shutdown() };
        logger.record("FAT fault probe shuts down the SD driver", stopped);
    }
}

fn probe_partial_io_on_sd(logger: &mut ProbeLogger) {
    let mounted = mount_fault_sd();
    logger.record("FAT mounts the SD interface with one-shot faults", mounted);
    if !mounted {
        return;
    }

    let mut seed = [0x24; 2 * SECTOR_BYTES];
    seed[SECTOR_BYTES..].copy_from_slice(&FAULT_PATTERN);
    let file = fat::FatFile::create_new(FAULT_FILE);
    let owned = file.is_ok();
    logger.record(
        "FAT shutdown_all refuses an open file without unregistering it",
        owned && fat::shutdown_all() == Err(fat::FatError::Busy) && fat::is_mounted(FAULT_MOUNT),
    );
    let seeded = file.is_ok_and(|mut file| {
        let write = file.write(&seed);
        let close = file.close();
        write == Ok(seed.len()) && close.is_ok()
    });
    logger.record("FAT prepares two distinct data sectors", seeded);
    let checked = seeded && check_partial_callbacks(logger, &seed).is_some();
    logger.record(
        "FAT registered partial I/O callbacks open and close",
        checked,
    );

    // Reload from the medium to check that the prefix and retry both persist.
    let unmounted = fat::unmount(FAULT_MOUNT).is_ok();
    let remounted = unmounted && mount_fault_sd();
    let persisted = remounted
        && checked
        && fat::FatFile::open(FAULT_FILE).is_ok_and(|mut file| {
            let mut data = [0; 2 * SECTOR_BYTES];
            let read = file.read(&mut data);
            let close = file.close();
            read == Ok(data.len())
                && close.is_ok()
                && data[..SECTOR_BYTES] == [0x46; SECTOR_BYTES]
                && data[SECTOR_BYTES..] == [0x58; SECTOR_BYTES]
        });
    logger.record(
        "FAT partial write and retry persist across remount",
        persisted,
    );
    let removed = owned && (remounted || !unmounted) && fat::remove_file(FAULT_FILE).is_ok();
    #[cfg(feature = "dolphin-automation")]
    let fsinfo = fixture_fsinfo_lba();
    #[cfg(feature = "dolphin-automation")]
    if let Some(lba) = fsinfo {
        FSINFO_WRITES.store(0, Ordering::Relaxed);
        FSINFO_LBA.store(lba, Ordering::Relaxed);
        FAIL_FSINFO_WRITE.store(true, Ordering::Relaxed);
        let failure = removed
            && fat::shutdown_all() == Err(fat::FatError::Io)
            && !FAIL_FSINFO_WRITE.load(Ordering::Relaxed)
            && FSINFO_WRITES.load(Ordering::Relaxed) == 1
            && fat::is_mounted(FAULT_MOUNT);
        logger.record(
            "FAT32 FSInfo write failure retains the mounted volume for retry",
            failure,
        );
        FAIL_FSINFO_WRITE.store(false, Ordering::Relaxed);
    }
    let clean = fat::is_mounted(FAULT_MOUNT) && fat::shutdown_all().is_ok();
    #[cfg(feature = "dolphin-automation")]
    if let Some(lba) = fsinfo {
        probe_fsinfo_after_teardown(logger, lba, clean);
        FSINFO_LBA.store(u32::MAX, Ordering::Relaxed);
    }
    let borrowed_preserved = clean
        && !fat::is_mounted(FAULT_MOUNT)
        && FAULT_SD.is_inserted.is_some_and(|inserted| {
            // SAFETY: The outer probe owns and stops the borrowed SD transport.
            unsafe { inserted() }
        });
    logger.record(
        "FAT shutdown_all does not stop a borrowed transport",
        borrowed_preserved,
    );
    let batch_fault_seen = BATCH_FAULT_SEEN.load(Ordering::Relaxed);
    ogc_system::report(format_args!(
        "FAT_SD_PROBE batched_fault={batch_fault_seen} borrowed_preserved={borrowed_preserved}\n"
    ));
    logger.record(
        "FAT fault fixture is removed and the mount is closed",
        removed && clean,
    );
}

fn check_partial_callbacks(logger: &mut ProbeLogger, seed: &[u8; 2 * SECTOR_BYTES]) -> Option<()> {
    use ogc_sysbase::{
        EIO, O_RDWR, SEEK_CUR, SEEK_SET, current_reent, device_op_tab, errno, set_reent_errno,
    };

    // SAFETY: The table remains live until the caller unmounts the volume.
    let ops = unsafe { device_op_tab(FAULT_FILE)?.as_ref()? };
    let (open, read, write, seek, close) = (
        ops.open_r?,
        ops.read_r?,
        ops.write_r?,
        ops.seek_r?,
        ops.close_r?,
    );
    let mut storage = [0u64; 16];
    if ops.struct_size > core::mem::size_of_val(&storage) {
        return None;
    }
    let handle = storage.as_mut_ptr().cast();
    let reent = current_reent();
    let mut bytes = [0xa5; 2 * SECTOR_BYTES + 1];
    // SAFETY: The callbacks use aligned handle storage sized above, the
    // current thread's reentrancy state, and buffers valid for each count.
    unsafe {
        if open(reent, handle, FAULT_FILE.as_ptr(), O_RDWR, 0) < 0 {
            return None;
        }
        set_reent_errno(reent, 0);
        FAIL_READ.store(true, Ordering::Relaxed);
        let got = read(reent, handle, bytes.as_mut_ptr().cast(), bytes.len());
        let error = errno();
        let injected = !FAIL_READ.swap(false, Ordering::Relaxed);
        let position = seek(reent, handle, 0, SEEK_CUR);
        logger.note_i32("FAT fault read errno", error);
        logger.record(
            "FAT partial read returns the prefix and EIO before EOF",
            injected
                && got == SECTOR_BYTES as isize
                && error == EIO
                && position == SECTOR_BYTES as i64
                && bytes[..SECTOR_BYTES] == seed[..SECTOR_BYTES]
                && bytes[SECTOR_BYTES..] == [0xa5; SECTOR_BYTES + 1],
        );
        set_reent_errno(reent, 0);
        let got = read(reent, handle, bytes.as_mut_ptr().cast(), SECTOR_BYTES);
        logger.record(
            "FAT read retry resumes at the failed sector",
            got == SECTOR_BYTES as isize && errno() == 0 && bytes[..SECTOR_BYTES] == FAULT_PATTERN,
        );

        let at_start = seek(reent, handle, 0, SEEK_SET) == 0;
        let mut data = [0x46; 2 * SECTOR_BYTES];
        data[SECTOR_BYTES..].copy_from_slice(&REJECTED_WRITE);
        set_reent_errno(reent, 0);
        FAIL_WRITE.store(true, Ordering::Relaxed);
        let got = write(reent, handle, data.as_ptr().cast(), data.len());
        let error = errno();
        let injected = !FAIL_WRITE.swap(false, Ordering::Relaxed);
        let position = seek(reent, handle, 0, SEEK_CUR);
        logger.note_i32("FAT fault write errno", error);
        logger.record(
            "FAT partial write returns the prefix and EIO",
            at_start
                && injected
                && got == SECTOR_BYTES as isize
                && error == EIO
                && position == SECTOR_BYTES as i64,
        );
        let got = read(reent, handle, bytes.as_mut_ptr().cast(), SECTOR_BYTES);
        let old_sector = got == SECTOR_BYTES as isize && bytes[..SECTOR_BYTES] == FAULT_PATTERN;
        let repositioned = seek(reent, handle, position, SEEK_SET) == SECTOR_BYTES as i64;
        logger.record(
            "FAT failed sector retains its original bytes before retry",
            old_sector && repositioned,
        );
        set_reent_errno(reent, 0);
        let replacement = [0x58u8; SECTOR_BYTES];
        let got = write(
            reent,
            handle,
            replacement.as_ptr().cast(),
            replacement.len(),
        );
        logger.record(
            "FAT write retry resumes at the failed sector",
            got == SECTOR_BYTES as isize
                && errno() == 0
                && seek(reent, handle, 0, SEEK_CUR) == (2 * SECTOR_BYTES) as i64,
        );
        (close(reent, handle) == 0).then_some(())
    }
}

fn probe_blockfs_fat_route(logger: &mut ProbeLogger) {
    use ogc_blockfs::{Format, exfat_is_mounted, mount_sd, unmount_sd};

    logger.section("BLOCKFS FAT ROUTING");
    let initially_unmounted = !fat::is_mounted(MOUNT) && !exfat_is_mounted();
    let mounted = initially_unmounted && mount_sd() == Ok(Format::Fat);
    logger.record(
        "BlockFS selects the FAT backend from unmounted FAT media",
        mounted && fat::is_mounted(MOUNT) && !exfat_is_mounted(),
    );
    if !mounted {
        return;
    }
    let generation = fat::media_generation(MOUNT);
    logger.record(
        "BlockFS repeat FAT mount keeps the registered media generation",
        generation.is_some()
            && mount_sd() == Ok(Format::Fat)
            && fat::media_generation(MOUNT) == generation,
    );
    let created = match fat::FatFile::create_new(PROBE_FILE) {
        Ok(mut file) => {
            let write = file.write(&METADATA_PAYLOAD);
            let closed = file.close();
            write == Ok(METADATA_PAYLOAD.len()) && closed.is_ok()
        }
        Err(_) => false,
    };
    let readback = created
        && fat::FatFile::open(PROBE_FILE).is_ok_and(|mut file| {
            let mut bytes = [0; METADATA_PAYLOAD.len()];
            let read = file.read(&mut bytes);
            let closed = file.close();
            read == Ok(bytes.len()) && bytes == METADATA_PAYLOAD && closed.is_ok()
        });
    if created {
        probe_devoptab_root(logger);
        let times = fat::set_times(PROBE_FILE, Some(946684800), Some(946730096));
        let writable = check_devoptab_metadata(0o222);
        logger.record(
            "FAT registered stat paths agree on three logical sectors and writable mode",
            writable.0,
        );
        logger.record(
            "FAT registered stat paths report stored access and modification dates",
            times.is_ok() && writable.1,
        );
        let set = fat::set_readonly(PROBE_FILE, true).is_ok();
        let readonly = check_devoptab_metadata(0);
        let restore = fat::set_readonly(PROBE_FILE, false).is_ok();
        logger.record(
            "FAT read-only file stat preserves size, blocks and dates and clears write bits",
            set && readonly.0 && readonly.1 && restore,
        );
    }
    let removed = created && fat::remove_file(PROBE_FILE).is_ok();
    logger.record(
        "BlockFS FAT mount supports file I/O through the selected backend",
        readback && removed,
    );
    logger.record(
        "BlockFS unmount releases the FAT mount and registry entry",
        unmount_sd().is_ok() && !fat::is_mounted(MOUNT) && !exfat_is_mounted(),
    );
}

/// Exercise registered C callbacks as well as the typed directory API.
fn probe_devoptab_root(logger: &mut ProbeLogger) {
    use core::ptr::null_mut;
    use ogc_sysbase::{DirIter, Stat, device_op_tab, find_device};

    for path in [c"sd:", c"sd:/", c"sd:///"] {
        let typed = fat::FatDirectory::open(path).is_ok_and(|mut dir| {
            (0..128).any(|_| match dir.next_entry() {
                Ok(Some(entry)) => entry.name == b"libogc-fat-api-probe.tmp",
                _ => false,
            })
        });
        let raw = (|| {
            let device = device_op_tab(path)?;
            // The table is registered and remains live until unmount below.
            let ops = unsafe { device.as_ref()? };
            let open = ops.diropen_r?;
            let next = ops.dirnext_r?;
            let close = ops.dirclose_r?;
            let mut storage = [0u64; 16];
            if ops.dir_state_size > core::mem::size_of_val(&storage) {
                return Some(false);
            }
            let mut iter = DirIter {
                device: find_device(path),
                dir_struct: storage.as_mut_ptr().cast(),
            };
            let mut filename = [0u8; 1024];
            let mut stat = Stat::default();
            // The storage is aligned and has at least dir_state_size bytes.
            // The name buffer exceeds the FAT name limit; Stat is writable.
            unsafe {
                if open(null_mut(), &mut iter, path.as_ptr()) != &mut iter {
                    return Some(false);
                }
                let mut found = false;
                for _ in 0..128 {
                    if next(
                        null_mut(),
                        &mut iter,
                        filename.as_mut_ptr().cast(),
                        core::ptr::from_mut(&mut stat).cast(),
                    ) != 0
                    {
                        break;
                    }
                    if filename.starts_with(b"libogc-fat-api-probe.tmp\0") {
                        found = stat.st_size == METADATA_PAYLOAD.len() as i64;
                        break;
                    }
                }
                Some(close(null_mut(), &mut iter) == 0 && found)
            }
        })() == Some(true);
        logger.record(path.to_str().unwrap_or("FAT root"), typed && raw);
    }
}

/// Compare registered metadata paths for the same owned file.
fn check_devoptab_metadata(write_bits: u32) -> (bool, bool) {
    use core::ptr::{from_mut, null_mut};
    use ogc_sysbase::{DirIter, O_RDONLY, Stat, device_op_tab, find_device};
    let checked = (|| {
        let ops = unsafe { device_op_tab(PROBE_FILE)?.as_ref()? };
        let (open, close, fstat, stat) = (ops.open_r?, ops.close_r?, ops.fstat_r?, ops.stat_r?);
        let mut file_storage = [0u64; 16];
        if ops.struct_size > core::mem::size_of_val(&file_storage) {
            return None;
        }
        let mut path_stat = Stat::default();
        let mut file_stat = Stat::default();
        let handle = file_storage.as_mut_ptr().cast();
        // The callbacks have live, aligned storage of sufficient size.
        let (path_ok, file_ok) = unsafe {
            let path_ok = stat(
                null_mut(),
                PROBE_FILE.as_ptr(),
                from_mut(&mut path_stat).cast(),
            ) == 0;
            if open(null_mut(), handle, PROBE_FILE.as_ptr(), O_RDONLY, 0) < 0 {
                return None;
            }
            let ok = fstat(null_mut(), handle, from_mut(&mut file_stat).cast()) == 0;
            (path_ok, close(null_mut(), handle) == 0 && ok)
        };
        let mut storage = [0u64; 16];
        if ops.dir_state_size > core::mem::size_of_val(&storage) {
            return None;
        }
        let mut iter = DirIter {
            device: find_device(c"sd:/"),
            dir_struct: storage.as_mut_ptr().cast(),
        };
        let mut name = [0u8; 1024];
        let mut dir_stat = Stat::default();
        let dir_ok = unsafe {
            let (open, next, close) = (ops.diropen_r?, ops.dirnext_r?, ops.dirclose_r?);
            if open(null_mut(), &mut iter, c"sd:/".as_ptr()) != &mut iter {
                return None;
            }
            let mut found = false;
            for _ in 0..128 {
                if next(
                    null_mut(),
                    &mut iter,
                    name.as_mut_ptr().cast(),
                    from_mut(&mut dir_stat).cast(),
                ) != 0
                {
                    break;
                }
                if name.starts_with(b"libogc-fat-api-probe.tmp\0") {
                    found = true;
                    break;
                }
            }
            close(null_mut(), &mut iter) == 0 && found
        };
        let fields = |s: &Stat| (s.st_size, s.st_blocks, s.st_blksize, s.st_mode);
        let time_fields = |s: &Stat| (s.st_atim.tv_sec, s.st_mtim.tv_sec);
        Some((
            path_ok
                && file_ok
                && dir_ok
                && fields(&path_stat) == fields(&file_stat)
                && fields(&path_stat) == fields(&dir_stat)
                && path_stat.st_size == METADATA_PAYLOAD.len() as i64
                && path_stat.st_blocks == 3
                && path_stat.st_blksize == SECTOR_BYTES as i32
                && path_stat.st_mode & 0o222 == write_bits,
            path_ok
                && file_ok
                && dir_ok
                && time_fields(&path_stat) == (946684800, 946730096)
                && time_fields(&path_stat) == time_fields(&file_stat)
                && time_fields(&path_stat) == time_fields(&dir_stat),
        ))
    })();
    checked.unwrap_or_default()
}
