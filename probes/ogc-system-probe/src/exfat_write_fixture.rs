//! Run only with a disposable Dolphin image verified by the host harness.
use crate::probe_support::ProbeLogger;
use ogc_blockfs::{self as fs, Error, Format};

const CAPACITY: u64 = 64 * 1024 * 1024 / 512;
const GUARD: &[u8] = b"WeeToolz disposable exFAT write fixture v1\n";
const GUARD_PATH: &str = "/hbc-write-fixture.guard";
const NEW_PATH: &str = "/hbc-write-check.bin";
const PAYLOAD: [u8; 6200] = [0x5a; 6200];

fn equals(path: &str, expected: &[u8]) -> Result<bool, Error> {
    let mut file = fs::open(path)?;
    if file.len()? != expected.len() as u64 {
        return Ok(false);
    }
    let mut buf = [0; 512];
    for expected in expected.chunks(buf.len()) {
        if file.read(&mut buf[..expected.len()])? != expected.len()
            || &buf[..expected.len()] != expected
        {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn run(logger: &mut ProbeLogger) {
    use ogc_exfat::Error as ExfatError;
    let before = (|| {
        fs::mount_sd_exfat_read_only()?;
        Ok::<_, Error>(
            equals(GUARD_PATH, GUARD)?
                && matches!(fs::stat(NEW_PATH), Err(Error::Exfat(ExfatError::NotFound)))
                && matches!(
                    fs::write_new_file(NEW_PATH, b"refused"),
                    Err(Error::ReadOnly)
                ),
        )
    })();
    let closed_before = fs::unmount_sd();
    let safe_to_run = before == Ok(true) && closed_before.is_ok();
    logger.record(
        "explicit disposable fixture and default read-only refusal",
        safe_to_run,
    );
    if !safe_to_run {
        return;
    }

    // SAFETY: the private host runner constrains this fixture to exactly 64 MiB,
    // checks the marker, and supplies a cloned image, not a real card or raw device.
    let mounted = unsafe { fs::mount_sd_exfat_writable_fixture(CAPACITY) };
    logger.record("strict writable exFAT mount", mounted == Ok(Format::Exfat));
    if mounted != Ok(Format::Exfat) {
        return;
    }
    let collision = matches!(
        fs::write_new_file(GUARD_PATH, b"must not replace"),
        Err(Error::Exfat(ExfatError::AlreadyExists))
    );
    logger.record("exclusive create refuses an existing name", collision);
    let written = collision && fs::write_new_file(NEW_PATH, &PAYLOAD).is_ok();
    logger.record("write and flush a new file across clusters", written);
    let closed = fs::unmount_sd().is_ok();
    logger.record("close writable mount", closed);
    if !written || !closed {
        return;
    }

    let remounted = fs::mount_sd_exfat_read_only() == Ok(Format::Exfat);
    let intact = remounted
        && equals(NEW_PATH, &PAYLOAD) == Ok(true)
        && equals(GUARD_PATH, GUARD) == Ok(true);
    logger.record(
        "fresh read-only mount preserves file bytes and the guard",
        intact,
    );
    let released = remounted && fs::unmount_sd().is_ok();
    logger.record("close read-only verification mount", released);
    if intact && released {
        ogc_system::report(format_args!(
            "EXFAT_WRITE_FIXTURE_PASS written_bytes=6200\n"
        ));
    }
}
