//! Shared startup, presence and failure cleanup used by FAT mounts.
use core::sync::atomic::{AtomicBool, Ordering};

/// Excludes lifecycle transitions while a medium callback owns its transport.
pub(crate) struct MediaGate(AtomicBool);
pub(crate) struct MediaGuard<'a>(&'a MediaGate);

impl MediaGate {
    pub(crate) const fn new() -> Self {
        Self(AtomicBool::new(false))
    }
    pub(crate) fn try_enter(&self) -> Option<MediaGuard<'_>> {
        self.0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| MediaGuard(self))
    }
}

impl Drop for MediaGuard<'_> {
    fn drop(&mut self) {
        self.0.0.store(false, Ordering::Release);
    }
}

pub(crate) fn check_device_presence<E>(
    mounted: bool,
    startup: impl FnOnce() -> bool,
    is_inserted: impl FnOnce() -> bool,
    shutdown: impl FnOnce() -> Result<(), E>,
) -> Result<bool, E> {
    if !mounted && !startup() {
        return Ok(false);
    }
    let inserted = is_inserted();
    if !mounted && !inserted {
        shutdown()?;
    }
    Ok(inserted)
}

/// A retry must not remove a replacement device with the same name.
/// Keep the registration pending until its own table entry was removed.
pub(crate) fn unregister_owned<T>(
    registered: &mut bool,
    expected: &T,
    lookup: impl FnOnce() -> Option<*const T>,
    remove: impl FnOnce() -> i32,
) -> bool {
    if *registered && lookup() == Some(core::ptr::from_ref(expected)) && remove() >= 0 {
        *registered = false;
    }
    !*registered
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    #[test]
    fn failed_unregister_only_retries_the_original_table_entry() {
        let mut registered = true;
        let device = 1;
        let replacement = 2;
        let lookup = || Some(core::ptr::from_ref(&device));
        assert!(!unregister_owned(&mut registered, &device, lookup, || -1));
        for other in [None, Some(core::ptr::from_ref(&replacement))] {
            assert!(!unregister_owned(
                &mut registered,
                &device,
                || other,
                || panic!("not ours")
            ));
            assert!(registered);
        }
        assert!(unregister_owned(&mut registered, &device, lookup, || 0));
        assert!(!registered);
        assert!(unregister_owned(
            &mut registered,
            &device,
            || panic!("lookup"),
            || panic!("repeat")
        ));
    }

    #[test]
    fn held_media_callback_excludes_shutdown_and_remount() {
        use self::std::{sync::mpsc, thread};
        let gate = MediaGate::new();
        let (started, start_wait) = mpsc::channel();
        let (release, release_wait) = mpsc::channel();
        thread::scope(|scope| {
            let gate = &gate;
            scope.spawn(move || {
                let _callback = gate.try_enter().unwrap();
                started.send(()).unwrap();
                release_wait.recv().unwrap();
            });
            start_wait.recv().unwrap();
            assert!(gate.try_enter().is_none());
            release.send(()).unwrap();
        });
        let shutdown = gate.try_enter().unwrap();
        assert!(gate.try_enter().is_none());
        drop(shutdown);
        assert!(gate.try_enter().is_some());
    }
    #[test]
    fn absent_media_releases_a_started_device() {
        let mut stopped = false;
        assert_eq!(
            check_device_presence(
                false,
                || true,
                || false,
                || {
                    stopped = true;
                    Ok::<_, i32>(())
                }
            ),
            Ok(false)
        );
        assert!(stopped);
    }
    #[test]
    fn cleanup_failure_reaches_the_mount_caller() {
        assert_eq!(
            check_device_presence(false, || true, || false, || Err(-7)),
            Err(-7)
        );
    }
    #[test]
    fn mounted_devices_are_not_restarted_or_closed() {
        assert_eq!(
            check_device_presence(true, || panic!("restart"), || false, || panic!("close")),
            Ok::<_, i32>(false)
        );
    }
    #[test]
    fn startup_failure_does_not_probe_or_close_an_unstarted_device() {
        assert_eq!(
            check_device_presence(false, || false, || panic!("probe"), || panic!("close")),
            Ok::<_, i32>(false)
        );
    }
}
