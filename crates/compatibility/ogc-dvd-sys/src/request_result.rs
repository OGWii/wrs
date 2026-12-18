pub(crate) const DVD_DISKIDSIZE: usize = 0x20;

#[derive(Copy, Clone, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum RequestKind {
    None,
    Mount,
    Control,
    SetOffset,
    SpinUp,
    Inquiry,
    DiskId,
    Read,
    Seek,
    StopStream,
}

/// Projects the worker's observed result into its legacy callback value.
/// This does not publish in-flight state, retire ownership, or touch caller storage.
pub(crate) fn callback_result(
    kind: RequestKind,
    rc: i32,
    mapped_result: i32,
    transferred: u32,
) -> i32 {
    if rc != 0 {
        return mapped_result;
    }
    match kind {
        RequestKind::Mount | RequestKind::DiskId => DVD_DISKIDSIZE as i32,
        RequestKind::Inquiry | RequestKind::Read => transferred as i32,
        _ => mapped_result,
    }
}
