//! Exercise the actual Wii scatter/gather adapter at its scalar socket boundary.
use io::{Error, ErrorKind, IoSlice, IoSliceMut};
pub use std::io;
#[path = "../../rust-std/overlay/std/src/sys/net/connection/wii_vectored.rs"]
mod vectored;

#[test]
fn short_read_stops_mid_slice_and_does_not_change_the_suffix() {
    let mut a = [0xcc; 2];
    let mut b = [0xdd; 3];
    let mut c = [0xee; 1];
    let mut bufs = [
        IoSliceMut::new(&mut []),
        IoSliceMut::new(&mut a),
        IoSliceMut::new(&mut []),
        IoSliceMut::new(&mut b),
        IoSliceMut::new(&mut c),
    ];
    let n = vectored::read(&mut bufs, |output| {
        assert_eq!(output.len(), 6);
        output[..3].copy_from_slice(b"xyz");
        Ok(3)
    })
    .unwrap();
    assert_eq!(n, 3);
    assert_eq!(a, *b"xy");
    assert_eq!(b, [b'z', 0xdd, 0xdd]);
    assert_eq!(c, [0xee]);
}

#[test]
fn eof_errors_and_oversize_counts_do_not_publish_data() {
    for scenario in [Ok(0), Err(ErrorKind::WouldBlock), Ok(9)] {
        let mut a = [0xcc; 3];
        let mut b = [0xdd; 5];
        let n = vectored::read(
            &mut [IoSliceMut::new(&mut a), IoSliceMut::new(&mut b)],
            |out| {
                out.fill(0xaa);
                scenario.map_err(Error::from)
            },
        );
        let expected = if scenario == Ok(9) {
            Err(ErrorKind::InvalidData)
        } else {
            scenario
        };
        assert_eq!(n.map_err(|e| e.kind()), expected);
        assert_eq!(a, [0xcc; 3]);
        assert_eq!(b, [0xdd; 5]);
    }
}

#[test]
fn gather_preserves_short_write_count_and_propagates_errors() {
    let bufs = [
        IoSlice::new(&[]),
        IoSlice::new(b"abc"),
        IoSlice::new(&[]),
        IoSlice::new(b"def"),
    ];
    let n = vectored::write(&bufs, |input| {
        assert_eq!(input, b"abcdef");
        Ok(4)
    })
    .unwrap();
    assert_eq!(n, 4);
    assert_eq!(
        vectored::write(&bufs, |_| Err(Error::from_raw_os_error(123)))
            .unwrap_err()
            .raw_os_error(),
        Some(123)
    );
    assert_eq!(
        vectored::write(&bufs, |_| Ok(7)).unwrap_err().kind(),
        ErrorKind::InvalidData
    );
}

#[test]
fn no_data_does_not_issue_an_ios_request() {
    for mut empty in [vec![], vec![IoSliceMut::new(&mut [])]] {
        assert_eq!(
            vectored::read(&mut empty, |_| panic!("empty read")).unwrap(),
            0
        );
    }
    for empty in [vec![], vec![IoSlice::new(&[])]] {
        assert_eq!(
            vectored::write(&empty, |_| panic!("empty write")).unwrap(),
            0
        );
    }
}

#[test]
fn bounded_staging_does_not_consume_the_next_byte() {
    let mut a = [0; 1];
    let mut b = [0; 512];
    let n = vectored::read(
        &mut [IoSliceMut::new(&mut a), IoSliceMut::new(&mut b)],
        |output| {
            assert_eq!(output.len(), 512);
            output.fill(77);
            Ok(output.len())
        },
    )
    .unwrap();
    assert_eq!(n, 512);
    assert_eq!(a, [77]);
    assert_eq!(b[..511], [77; 511]);
    assert_eq!(b[511], 0);
    let n = vectored::write(&[IoSlice::new(&a), IoSlice::new(&b)], |input| {
        assert_eq!(input, &[77; 512]);
        Ok(input.len())
    })
    .unwrap();
    assert_eq!(n, 512);
}

#[test]
fn single_and_large_first_slices_use_the_scalar_fast_path() {
    let mut storage = [0; 1024];
    let ptr = storage.as_ptr();
    for len in [7, 1024] {
        let mut tail = [0; 1];
        let mut bufs = vec![IoSliceMut::new(&mut storage[..len])];
        if len > 512 {
            bufs.push(IoSliceMut::new(&mut tail));
        }
        assert_eq!(
            vectored::read(&mut bufs, |b| {
                assert_eq!(b.as_ptr(), ptr);
                Ok(b.len())
            })
            .unwrap(),
            len
        );
        let mut bufs = vec![IoSlice::new(&storage[..len])];
        if len > 512 {
            bufs.push(IoSlice::new(&tail));
        }
        assert_eq!(
            vectored::write(&bufs, |b| {
                assert_eq!(b.as_ptr(), ptr);
                Ok(b.len())
            })
            .unwrap(),
            len
        );
    }
}
