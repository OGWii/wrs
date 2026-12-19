//! Run the production ownership transitions with controlled backend results.

#[path = "../src/usb/mount_state.rs"]
mod usb;
#[path = "../src/usb_route.rs"]
mod usb_route;

use core::cell::Cell;
use usb::{CloseError, Format, Mounted, close_owned};

#[test]
fn recognized_exfat_keeps_the_volume_inline_and_does_not_mount_fat() {
    let mut mounted = Mounted::new();
    assert_eq!(
        mounted.open(Ok::<_, &str>(Some([7u8; 1024])), c"usb", || {
            panic!("must not mount FAT")
        }),
        Ok(Format::Exfat)
    );
    assert_eq!(mounted.format(), Some(Format::Exfat));
    assert_eq!(mounted.exfat_mut().map(|volume| volume[0]), Some(7));
    let mut session = Some(17);
    let retired = Cell::new(false);
    assert_eq!(
        mounted.close(
            &mut session,
            |_, _| -> Result<(), &str> { panic!("must not unregister FAT") },
            |claim| {
                assert_eq!(*claim, 17);
                retired.set(true);
                Ok::<(), &str>(())
            }
        ),
        Ok(())
    );
    assert!(retired.get());
    assert_eq!(mounted.format(), None);
    assert!(mounted.exfat_mut().is_none());
    assert_eq!(session, None);
}

#[test]
fn failed_fat_unregister_preserves_mount_and_successful_unregister_is_not_retried() {
    let mut mounted = Mounted::<()>::new();
    assert_eq!(
        mounted.open(Ok::<_, &str>(None), c"usb2", || Ok(())),
        Ok(Format::Fat)
    );
    assert!(mounted.exfat_mut().is_none());
    let mut session = Some(12);
    assert_eq!(
        mounted.close(
            &mut session,
            |claim, name| {
                assert_eq!((*claim, name), (12, c"usb2"));
                Err("busy")
            },
            |_| -> Result<(), &str> { panic!("must keep the session") }
        ),
        Err(CloseError::Fat("busy"))
    );
    assert_eq!(mounted.format(), Some(Format::Fat));
    assert_eq!(session, Some(12));

    let unregistered = Cell::new(false);
    assert_eq!(
        mounted.close(
            &mut session,
            |claim, name| {
                assert_eq!((*claim, name), (12, c"usb2"));
                unregistered.set(true);
                Ok::<(), &str>(())
            },
            |claim| {
                assert_eq!(*claim, 12);
                assert!(unregistered.get());
                Err("retirement failed")
            }
        ),
        Err(CloseError::Session("retirement failed"))
    );
    assert_eq!(mounted.format(), None);
    assert_eq!(session, Some(12));

    assert_eq!(
        mounted.close(
            &mut session,
            |_, _| -> Result<(), &str> { panic!("must not unregister twice") },
            |claim| {
                assert_eq!(*claim, 12);
                Ok::<(), &str>(())
            }
        ),
        Ok(())
    );
    assert_eq!(session, None);
}

#[test]
fn failed_recognition_or_fat_registration_does_not_publish_a_mount() {
    let mut mounted = Mounted::<()>::new();
    assert_eq!(
        mounted.open(Err("corrupt"), c"usb", || panic!("must not mount FAT")),
        Err("corrupt")
    );
    assert_eq!(mounted.format(), None);
    assert_eq!(
        mounted.open(Ok(None), c"usb", || Err("not registered")),
        Err("not registered")
    );
    assert_eq!(mounted.format(), None);
}

#[test]
fn failed_cleanup_keeps_the_exact_pending_claim_for_retry() {
    let mut pending = Some(5);
    assert_eq!(
        close_owned(&mut pending, |claim| {
            assert_eq!(*claim, 5);
            Err("retry")
        }),
        Err("retry")
    );
    assert_eq!(pending, Some(5));
    assert_eq!(
        close_owned(&mut pending, |claim| {
            assert_eq!(*claim, 5);
            Ok::<(), &str>(())
        }),
        Ok(())
    );
    assert_eq!(pending, None);
}
