// Exercise the actual PowerPC watch policy without IOS calls.
#[path = "../../ogc-usb-sys/src/v5_watch.rs"]
mod v5_watch;

#[test]
fn no_failure_stage_has_zero_discriminant() {
    assert_eq!(v5_watch::UsbV5FailureStage::None as u8, 0);
}
