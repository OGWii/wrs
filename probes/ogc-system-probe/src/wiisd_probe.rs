use crate::probe_support::ProbeLogger;
use ogc_wiisd::WII_SD_INTERFACE;

#[repr(align(32))]
struct Sector([u8; 512]);

#[repr(align(32))]
#[cfg(feature = "dolphin-automation")]
struct MultiSector([u8; 9 * 512 + 1]);

pub fn run(logger: &mut ProbeLogger) {
    logger.section("WII SD DISC INTERFACE");
    logger.note(
        "Write callback test uses an unaligned zero-sector request; it sends no data command.",
    );

    let Some(startup) = WII_SD_INTERFACE.startup else {
        logger.record("Wii SD startup callback exists", false);
        return;
    };
    let Some(is_inserted) = WII_SD_INTERFACE.is_inserted else {
        logger.record("Wii SD inserted callback exists", false);
        return;
    };
    let Some(read_sectors) = WII_SD_INTERFACE.read_sectors else {
        logger.record("Wii SD read callback exists", false);
        return;
    };
    let Some(write_sectors) = WII_SD_INTERFACE.write_sectors else {
        logger.record("Wii SD write callback exists", false);
        return;
    };
    let Some(shutdown) = WII_SD_INTERFACE.shutdown else {
        logger.record("Wii SD shutdown callback exists", false);
        return;
    };

    // SAFETY: These callbacks operate on the registered Wii SD interface.
    let started = unsafe { startup() };
    // SAFETY: Startup completed or reported that the SD interface is unavailable.
    let inserted = unsafe { is_inserted() };
    logger.note_i32("Wii SD startup result", started as i32);
    logger.note_i32("Wii SD inserted result", inserted as i32);
    logger.record(
        "Wii SD startup and inserted state agree",
        started == inserted,
    );

    let mut sector = Sector([0xa5; 512]);
    let before_read = sector.0;
    // SAFETY: The buffer is aligned and holds one sector. If no card is ready,
    // production returns before it accesses the buffer.
    let read = unsafe { read_sectors(0, 1, sector.0.as_mut_ptr().cast()) };
    let data_changed = sector.0 != before_read;
    logger.note_i32("Wii SD sector zero read result", read as i32);
    logger.record(
        "Wii SD read result matches card presence and updates its output",
        if inserted {
            read && data_changed
        } else {
            !read && !data_changed
        },
    );

    #[cfg(feature = "dolphin-automation")]
    {
        if inserted && read {
            logger
                .note("Dolphin-only write check uses sector zero and restores its original bytes.");
            let original = Sector(sector.0);
            let mut pattern = Sector([0; 512]);
            for (index, byte) in pattern.0.iter_mut().enumerate() {
                *byte = (index as u8).wrapping_mul(37).wrapping_add(0x5b);
            }

            // SAFETY: This Dolphin-only check uses the private virtual SD card.
            // It saves sector zero first and restores it after the round trip.
            let wrote_pattern =
                inserted && read && unsafe { write_sectors(0, 1, pattern.0.as_ptr().cast()) };
            logger.record("Wii SD one-sector write completes", wrote_pattern);

            let mut observed_pattern = Sector([0; 512]);
            // SAFETY: The destination is one aligned sector and the write ran on
            // Dolphin's private virtual SD card.
            let pattern_read = wrote_pattern
                && unsafe { read_sectors(0, 1, observed_pattern.0.as_mut_ptr().cast()) };
            logger.record(
                "Wii SD read returns the written sector bytes",
                pattern_read && observed_pattern.0 == pattern.0,
            );

            // SAFETY: Restore the saved sector even when the pattern write or
            // read-back check failed. This DOL uses a disposable Dolphin profile.
            let restored_write =
                inserted && read && unsafe { write_sectors(0, 1, original.0.as_ptr().cast()) };
            let mut restored_sector = Sector([0; 512]);
            // SAFETY: The destination is one aligned sector on the private card.
            let restored_read = restored_write
                && unsafe { read_sectors(0, 1, restored_sector.0.as_mut_ptr().cast()) };
            logger.record(
                "Wii SD original sector bytes are restored",
                restored_read && restored_sector.0 == original.0,
            );

            const MULTI_SECTOR_COUNT: u32 = 9;
            const MULTI_SECTOR_START: u32 = 1;
            logger.note(
            "Dolphin-only nine-sector check crosses the eight-sector transfer buffer and restores its data.",
        );
            let mut original_sectors = MultiSector([0; 9 * 512 + 1]);
            // SAFETY: The offset buffer holds all nine sectors. It is unaligned on
            // purpose, so production uses its bounded bounce buffer.
            let saved_sectors = inserted
                && unsafe {
                    read_sectors(
                        MULTI_SECTOR_START,
                        MULTI_SECTOR_COUNT,
                        original_sectors.0.as_mut_ptr().add(1).cast(),
                    )
                };
            let mut pattern_sectors = MultiSector([0; 9 * 512 + 1]);
            for (index, byte) in pattern_sectors.0[1..].iter_mut().enumerate() {
                *byte = (index as u8).wrapping_mul(29).wrapping_add(0x73);
            }
            // SAFETY: The offset input holds nine sectors and is unaligned. The
            // save completed before the write.
            let wrote_multi_sector = saved_sectors
                && unsafe {
                    write_sectors(
                        MULTI_SECTOR_START,
                        MULTI_SECTOR_COUNT,
                        pattern_sectors.0.as_ptr().add(1).cast(),
                    )
                };
            logger.record(
                "Wii SD nine-sector write crosses the transfer buffer boundary",
                wrote_multi_sector,
            );

            let mut observed_sectors = MultiSector([0; 9 * 512 + 1]);
            // SAFETY: The offset destination holds nine sectors and is unaligned.
            let read_multi_sector = wrote_multi_sector
                && unsafe {
                    read_sectors(
                        MULTI_SECTOR_START,
                        MULTI_SECTOR_COUNT,
                        observed_sectors.0.as_mut_ptr().add(1).cast(),
                    )
                };
            logger.record(
                "Wii SD nine-sector read returns the written bytes",
                read_multi_sector && observed_sectors.0[1..] == pattern_sectors.0[1..],
            );

            // SAFETY: Restore the saved bytes after any attempted write, including
            // a write that reports an error after completing its first block.
            let restore_multi_sector = saved_sectors
                && unsafe {
                    write_sectors(
                        MULTI_SECTOR_START,
                        MULTI_SECTOR_COUNT,
                        original_sectors.0.as_ptr().add(1).cast(),
                    )
                };
            let mut restored_sectors = MultiSector([0; 9 * 512 + 1]);
            // SAFETY: The offset destination holds nine sectors and is unaligned.
            let verify_multi_sector_restore = restore_multi_sector
                && unsafe {
                    read_sectors(
                        MULTI_SECTOR_START,
                        MULTI_SECTOR_COUNT,
                        restored_sectors.0.as_mut_ptr().add(1).cast(),
                    )
                };
            logger.record(
                "Wii SD nine-sector original bytes are restored",
                verify_multi_sector_restore && restored_sectors.0[1..] == original_sectors.0[1..],
            );
        } else if !inserted {
            let rejected_write_input = Sector([0x6d; 512]);
            // SAFETY: This aligned input is valid, and the test confirms that
            // the API rejects the request because no SD card is present.
            let write_without_card =
                unsafe { write_sectors(0, 1, rejected_write_input.0.as_ptr().cast()) };
            logger.record(
                "Wii SD one-sector write rejects an absent card",
                !write_without_card,
            );
            logger.note("Wii SD write and persistence checks skipped: no card is present");
        } else {
            logger.note("Wii SD write checks skipped: the initial sector read failed");
        }
    }

    let before_write = sector.0;
    // SAFETY: The aligned array remains live. The offset makes the pointer
    // unaligned, so a zero-sector request exits before any SDIO write command.
    let write = unsafe { write_sectors(0, 0, sector.0.as_ptr().add(1).cast()) };
    logger.note_i32("Wii SD zero-sector write result", write as i32);
    logger.record(
        "Wii SD zero-sector write does not change the buffer",
        write == inserted && sector.0 == before_write,
    );

    #[cfg(feature = "dolphin-automation")]
    probe_sd_block_device(logger, started);

    // SAFETY: The registered interface owns its open state and shutdown closes it.
    let stopped = unsafe { shutdown() };
    // SAFETY: The shutdown callback has returned.
    let inserted_after_shutdown = unsafe { is_inserted() };
    logger.record(
        "Wii SD does not report stale capacity after shutdown",
        ogc_wiisd::sector_count().is_none(),
    );
    // SAFETY: The second shutdown checks that a closed interface rejects shutdown.
    let stopped_again = unsafe { shutdown() };
    logger.record(
        "Wii SD shutdown releases the interface and is one-shot",
        stopped == started && !inserted_after_shutdown && !stopped_again,
    );

    // SAFETY: Startup after a successful shutdown tests reinitialization.
    let restarted = unsafe { startup() };
    // SAFETY: Query the restarted interface state.
    let inserted_after_restart = unsafe { is_inserted() };
    // SAFETY: Close a successful restart before the probe exits.
    let stopped_after_restart = unsafe { shutdown() };
    logger.record(
        "Wii SD restart restores and then releases interface state",
        restarted == started
            && inserted_after_restart == inserted
            && stopped_after_restart == restarted,
    );
}

#[cfg(feature = "dolphin-automation")]
fn probe_sd_block_device(logger: &mut ProbeLogger, started: bool) {
    use ogc_runtime::{BlockDevice, WiiError};
    use ogc_wiisd::SdBlockDevice;

    let Some(expected) = option_env!("LIBOGC_DOLPHIN_SD_EXPECTED_SECTORS") else {
        logger.note("SD BlockDevice check requires a disposable image and expected geometry");
        return;
    };
    let Ok(expected) = expected.parse::<u64>() else {
        logger.record("SD BlockDevice fixture geometry is valid", false);
        return;
    };
    logger.section("SD BLOCK DEVICE");
    if !started {
        logger.record("SD BlockDevice opens initialized card", false);
        return;
    }
    // Some Dolphin builds provide no decodable CSD. Keep that case visible
    // and use only the independently checked private image size for fallback.
    // SAFETY: This probe owns the already initialized disposable SD interface.
    let native = unsafe { SdBlockDevice::from_initialized() };
    match ogc_wiisd::sector_count() {
        Some(sectors) => logger.record(
            "Wii SD native CSD matches fixture size",
            sectors == expected && native.is_ok_and(|device| device.block_count() == expected),
        ),
        None => {
            logger.record(
                "Wii SD native constructor reports unavailable CSD",
                matches!(native, Err(WiiError::UnsupportedByHardware)),
            );
            logger.note("Wii SD native CSD unavailable; testing explicit fixture capacity");
        }
    }

    let pattern = Sector(core::array::from_fn(|index| {
        (index as u8).wrapping_mul(19).wrapping_add(0x37)
    }));
    let (saved, written, original) = {
        // SAFETY: This probe owns the private Dolphin SD interface until it closes.
        let Ok(mut device) = (unsafe { SdBlockDevice::from_initialized_with_capacity(expected) })
        else {
            logger.record("SD BlockDevice opens initialized card", false);
            return;
        };
        logger.record(
            "SD BlockDevice reports fixture geometry",
            device.block_size() == 512 && device.block_count() == expected && expected > 16,
        );
        let mut original = Sector([0; 512]);
        let saved = device.read_blocks(16, &mut original.0).is_ok();
        logger.record("SD BlockDevice reads original sector", saved);
        let written = saved && device.write_blocks(16, &pattern.0).is_ok();
        logger.record("SD BlockDevice writes known bytes", written);
        logger.record(
            "SD BlockDevice flushes synchronous writes",
            written && device.flush().is_ok(),
        );
        let mut invalid = Sector([0xa5; 512]);
        let before = invalid.0;
        logger.record(
            "SD BlockDevice rejects out-of-range access",
            device.read_blocks(expected, &mut invalid.0) == Err(WiiError::InvalidArgument)
                && invalid.0 == before
                && device.write_blocks(expected, &pattern.0) == Err(WiiError::InvalidArgument),
        );
        (saved, written, original)
    };
    // SAFETY: The block view has been dropped and this probe owns the interface.
    let reopened = match (WII_SD_INTERFACE.shutdown, WII_SD_INTERFACE.startup) {
        (Some(stop), Some(start)) => unsafe { stop() && start() },
        _ => false,
    };
    logger.record("SD BlockDevice shuts down and reopens interface", reopened);
    if !reopened {
        return;
    }
    // SAFETY: The restarted private SD interface is still owned by this probe.
    let Ok(mut device) = (unsafe { SdBlockDevice::from_initialized_with_capacity(expected) })
    else {
        logger.record("SD BlockDevice reopens initialized card", false);
        return;
    };
    let mut observed = Sector([0; 512]);
    logger.record(
        "SD BlockDevice retains exact bytes after reopen",
        written && device.read_blocks(16, &mut observed.0).is_ok() && observed.0 == pattern.0,
    );
    if saved {
        let restored = device.write_blocks(16, &original.0).is_ok() && device.flush().is_ok();
        let mut verify = Sector([0; 512]);
        logger.record(
            "SD BlockDevice restores original sector",
            restored && device.read_blocks(16, &mut verify.0).is_ok() && verify.0 == original.0,
        );
    }
}
