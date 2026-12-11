use super::{ReadError, read_session};

#[test]
fn usb_image_clips_last_range_and_preserves_unused_output() {
    let mut out = [0xcc; 5];
    let count = read_session(16, 10, &mut out, |pos, part| {
        assert_eq!(pos, 10);
        part.copy_from_slice(b"12345");
        Ok::<_, i32>(part.len())
    });
    assert_eq!(count, Ok(5));
    assert_eq!(&out, b"12345");
    let count = read_session(16, 14, &mut out, |pos, part| {
        assert_eq!(pos, 14);
        part.copy_from_slice(b"ab");
        Ok::<_, i32>(part.len())
    });
    assert_eq!(count, Ok(2));
    assert_eq!(&out, b"ab345");
}

#[test]
fn usb_image_never_turns_lost_media_into_eof() {
    for pos in [0, 16, u64::MAX] {
        for bytes in [0, 4] {
            let result = read_session(16, pos, &mut [0; 4][..bytes], |at, part| {
                assert_eq!(at, pos);
                if pos >= 16 {
                    assert!(part.is_empty());
                }
                Err(-19)
            });
            assert_eq!(result, Err(ReadError::Source(-19)));
        }
    }
}

#[test]
fn usb_image_rejects_invalid_progress_but_accepts_real_eof() {
    let count = |pos, n| read_session(16, pos, &mut [0; 2], |_, _| Ok::<_, i32>(n));
    assert_eq!(count(16, 0), Ok(0));
    assert_eq!(count(8, 1), Ok(1));
    assert_eq!(count(15, 2), Err(ReadError::InvalidReadCount));
    assert_eq!(count(12, 0), Err(ReadError::UnexpectedEof));
}
