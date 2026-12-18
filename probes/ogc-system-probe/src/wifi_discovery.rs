//! Standalone driver diagnostic. No agent connection or network credentials.
use crate::{
    alloc_support,
    probe_support::{self, ProbeLogger},
    wifi_report::{Report, text},
};
use alloc::{ffi::CString, format, string::String};
use ogc_fat::{self as fat, FatError, FatFile};
use ogc_wd as wd;

fn save(dir: &str, name: &str, bytes: &[u8]) -> Result<(), FatError> {
    let path = CString::new(format!("{dir}/{name}")).map_err(|_| FatError::PathError)?;
    let mut f = FatFile::create_new(&path)?;
    if f.write_checked(bytes)? != bytes.len() {
        return Err(FatError::Io);
    }
    f.close()
}

fn new_run() -> Result<String, FatError> {
    for dir in [
        c"sd:/weetoolz",
        c"sd:/weetoolz/diagnostics",
        c"sd:/weetoolz/diagnostics/wifi",
    ] {
        match fat::create_directory(dir) {
            Ok(()) | Err(FatError::AlreadyExists) => (),
            Err(e) => return Err(e),
        }
    }
    for n in 1..=9999 {
        let dir = format!("sd:/weetoolz/diagnostics/wifi/run-{n:04}");
        let path = CString::new(dir.as_str()).map_err(|_| FatError::PathError)?;
        match fat::create_directory(&path) {
            Ok(()) => return Ok(dir),
            Err(FatError::AlreadyExists) => continue,
            Err(e) => return Err(e),
        }
    }
    Err(FatError::NoSpace)
}

fn step(log: &mut ProbeLogger, progress: &mut Option<FatFile>, msg: &str) {
    log.report_step(msg);
    log.note(msg);
    if let Some(f) = progress {
        let line = format!("{msg}\n");
        if f.write_checked(line.as_bytes()) != Ok(line.len()) || f.flush().is_err() {
            log.record("SD checkpoint", false);
            *progress = None;
        }
    }
}

fn measure(log: &mut ProbeLogger, progress: &mut Option<FatFile>, r: &mut Report) {
    step(log, progress, "Read WD information");
    r.before = alloc_support::used_bytes();
    let info = match wd::get_info_result() {
        Ok(i) => i,
        Err(e) => {
            r.after = alloc_support::used_bytes();
            r.stage = "Info";
            r.code = e.raw();
            return;
        }
    };
    if info.initialized > 1 || info.channel > 14 {
        r.stage = "InvalidInfo";
    } else {
        scan(log, progress, r);
    }
    r.after = alloc_support::used_bytes();
    r.info = Some((
        text(&info.version),
        text(&info.country_code),
        info.enable_channels_mask,
        info.ntrallowed_channels_mask,
        info.channel,
        info.initialized,
    ));
}

fn scan(log: &mut ProbeLogger, progress: &mut Option<FatFile>, r: &mut Report) {
    step(log, progress, "Check WD scan and cleanup");
    let mut buf = [0xa5; 4096];
    match wd::scan_once_detailed_result(&mut wd::default_scan_parameters(), &mut buf) {
        Ok(()) => {
            r.stage = if crate::wd_probe::scan_count_is_valid(&buf) {
                "Complete"
            } else {
                "InvalidScanCount"
            };
        }
        Err(e) => {
            r.stage = match e.stage {
                wd::ScanStage::Platform => "Platform",
                wd::ScanStage::NetworkDriverLock => "Lock",
                wd::ScanStage::DriverOpen => "Open",
                wd::ScanStage::Scan => "Scan",
                wd::ScanStage::DriverClose => "Close",
                wd::ScanStage::NetworkDriverUnlock => "Unlock",
            };
            r.code = e.code;
        }
    }
}

pub fn run() -> i32 {
    let mut log = crate::init_named_probe_logger("wifi-probe");
    log.section("WIFI-01 | Wii wireless diagnostics");
    log.enable_activity_indicator();
    let mut r = Report {
        ios: ogc_ios::get_version(),
        revision: ogc_ios::get_revision(),
        ..Report::default()
    };
    log.note(&format!("IOS {} v{}", r.ios, r.revision));
    log.report_step("Mount SD");
    let mount = fat::mount_sd();
    let dir = match mount {
        Ok(()) | Err(FatError::AlreadyMounted) => new_run(),
        Err(e) => Err(e),
    };
    let mut progress = match &dir {
        Ok(d) => {
            log.note(d);
            CString::new(format!("{d}/progress.log"))
                .ok()
                .and_then(|path| FatFile::create_new(&path).ok())
        }
        Err(e) => {
            log.note(&format!("SD unavailable: {e:?}"));
            None
        }
    };
    log.record("SD checkpoints available", progress.is_some());
    measure(&mut log, &mut progress, &mut r);
    step(&mut log, &mut progress, r.stage);
    if let Some(f) = progress {
        log.record("Close progress log", f.close().is_ok());
    }
    let mut summary = format!(
        "WIFI-01  IOS {} v{}\nWD stage {}  code {}\n",
        r.ios, r.revision, r.stage, r.code
    );
    if let Some((version, country, channels, ds, ch, init)) = &r.info {
        summary.push_str(&format!("WD version {version}\nCountry {country}  Channel {ch}  Init {init}\nChannel masks {channels:04X}  DS {ds:04X}\n"));
    }
    summary.push_str(&format!(
        "Probe arena bytes {} -> {}\nChip unknown. WPA3 not tested.\n",
        r.before, r.after
    ));
    for line in summary.lines() {
        log.note(line);
    }
    log.record("WD info and scan lifecycle", r.stage == "Complete");
    if let Ok(d) = dir {
        log.record(
            "Save report.json",
            save(&d, "report.json", r.json().as_bytes()).is_ok(),
        );
        log.record(
            "Save summary.txt",
            save(&d, "summary.txt", summary.as_bytes()).is_ok(),
        );
        log.note(&d);
    }
    if mount.is_ok() {
        log.record("Unmount SD", fat::unmount(c"sd").is_ok());
    }
    log.note("Photograph results. Exit in about 30 seconds.");
    log.summary();
    for _ in 0..1800 {
        probe_support::wait_vsync();
    }
    0
}
