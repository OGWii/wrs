use ogc_game_image::{GameCubeHeader, HeaderError, ReadAt, ReadError, SplitImage, read_exact_at};

const PREFIX: [u8; 32] = [
    b'G', b'T', b'S', b'E', b'0', 0xfe, 1, 2, 1, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0xc2, 0x33, 0x9f, 0x3d,
];

#[test]
fn identifies_big_endian_gamecube_magic_at_every_split_point() {
    for split in 0..=PREFIX.len() {
        let (first, second) = PREFIX.split_at(split);
        let mut segments = [first, &[][..], second];
        let mut image = SplitImage::new(&mut segments).unwrap();
        let header = GameCubeHeader::read(&mut image).unwrap();
        assert_eq!(
            header,
            GameCubeHeader {
                id: *b"GTSE0\xfe",
                disc_number: 1,
                revision: 2,
                streaming_flag: 1,
                streaming_buffer_size: 7,
            },
            "split at {split}"
        );
    }
}

#[test]
fn wrong_magic_and_truncation_are_distinct() {
    let mut reversed = PREFIX;
    reversed[28..32].reverse();
    assert_eq!(
        GameCubeHeader::read(&mut reversed.as_slice()),
        Err(HeaderError::BadMagic)
    );
    let mut wii = PREFIX;
    wii[24..32].copy_from_slice(&[0x5d, 0x1c, 0x9e, 0xa3, 0, 0, 0, 0]);
    assert_eq!(
        GameCubeHeader::read(&mut wii.as_slice()),
        Err(HeaderError::BadMagic)
    );
    for end in 0..32 {
        assert_eq!(
            GameCubeHeader::read(&mut &PREFIX[..end]),
            Err(HeaderError::Read(ReadError::OutOfBounds))
        );
    }
}

#[test]
fn arbitrary_slices_cross_multiple_segments_and_keep_remaining_output_untouched() {
    let mut segments = [&b"a"[..], &b"bc"[..], &b"de"[..], &b"fg"[..]];
    let mut image = SplitImage::new(&mut segments).unwrap();
    let mut output = [0x99; 8];
    assert_eq!(image.read_at(2, &mut output), Ok(5));
    assert_eq!(&output, b"cdefg\x99\x99\x99");
    assert_eq!(image.read_at(7, &mut output), Ok(0));
    assert_eq!(image.read_at(u64::MAX, &mut output), Ok(0));
    assert_eq!(read_exact_at(&mut image, 7, &mut []), Ok(()));
    assert_eq!(
        read_exact_at(&mut image, 8, &mut []),
        Err(ReadError::OutOfBounds)
    );
    assert_eq!(
        read_exact_at(&mut image, 6, &mut output[..2]),
        Err(ReadError::OutOfBounds)
    );
    assert_eq!(&output, b"cdefg\x99\x99\x99");
    read_exact_at(&mut image, 0, &mut output[..7]).unwrap();
    assert_eq!(&output, b"abcdefg\x99");
}

#[test]
fn an_empty_split_image_is_a_valid_empty_source() {
    let mut segments: [&[u8]; 0] = [];
    let mut empty = SplitImage::new(&mut segments).unwrap();
    assert!(empty.is_empty());
    assert_eq!(read_exact_at(&mut empty, 0, &mut []), Ok(()));
    assert_eq!(
        read_exact_at(&mut empty, 0, &mut [0]),
        Err(ReadError::OutOfBounds)
    );
}

#[derive(Clone, Copy)]
enum Behavior {
    Progress(usize),
    Zero,
    Overreports,
    Fails,
}

struct Fragmented {
    len: u64,
    behavior: Behavior,
    calls: usize,
}

impl Fragmented {
    fn new(len: u64, behavior: Behavior) -> Self {
        Self {
            len,
            behavior,
            calls: 0,
        }
    }
}

impl ReadAt for Fragmented {
    type Error = &'static str;

    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, output: &mut [u8]) -> Result<usize, ReadError<Self::Error>> {
        self.calls += 1;
        match self.behavior {
            Behavior::Progress(bytes) => {
                let count = output.len().min(bytes);
                for (index, byte) in output[..count].iter_mut().enumerate() {
                    *byte = (offset + index as u64) as u8;
                }
                Ok(count)
            }
            Behavior::Zero => Ok(0),
            Behavior::Overreports => Ok(output.len() + 1),
            Behavior::Fails => Err(ReadError::Source("read failed")),
        }
    }
}

#[test]
fn completes_nonzero_short_reads_without_skipping_bytes() {
    let mut reader = Fragmented::new(64, Behavior::Progress(2));
    let mut output = [0; 5];
    assert_eq!(read_exact_at(&mut reader, 9, &mut output), Ok(()));
    assert_eq!(output, [9, 10, 11, 12, 13]);
    assert_eq!(reader.calls, 3);
}

#[test]
fn rejects_stalled_and_overreporting_reads_and_preserves_the_backend_error() {
    for (behavior, expected) in [
        (Behavior::Zero, ReadError::UnexpectedEof),
        (Behavior::Overreports, ReadError::InvalidReadCount),
        (Behavior::Fails, ReadError::Source("read failed")),
    ] {
        let mut reader = Fragmented::new(4, behavior);
        assert_eq!(read_exact_at(&mut reader, 0, &mut [0; 4]), Err(expected));
        assert_eq!(reader.calls, 1);
    }
}

#[test]
fn split_does_not_skip_a_failed_segment_or_mask_its_error() {
    let mut segments = [
        Fragmented::new(2, Behavior::Progress(1)),
        Fragmented::new(2, Behavior::Fails),
        Fragmented::new(2, Behavior::Progress(1)),
    ];
    let mut output = [0xff; 6];
    {
        let mut image = SplitImage::new(&mut segments).unwrap();
        assert_eq!(
            read_exact_at(&mut image, 0, &mut output),
            Err(ReadError::Source("read failed"))
        );
        assert_eq!(output, [0, 1, 0xff, 0xff, 0xff, 0xff]);
    }
    assert_eq!(segments[1].calls, 1);
    assert_eq!(segments[2].calls, 0);
}

#[test]
fn rejects_u64_overflow_before_doing_io() {
    let mut enormous = Fragmented::new(u64::MAX, Behavior::Fails);
    assert_eq!(
        read_exact_at(&mut enormous, u64::MAX, &mut [0]),
        Err(ReadError::Overflow)
    );
    assert_eq!(enormous.calls, 0);
    let mut segments = [enormous, Fragmented::new(1, Behavior::Fails)];
    assert!(matches!(
        SplitImage::new(&mut segments),
        Err(ReadError::Overflow)
    ));
    assert_eq!(segments[1].calls, 0);
}

#[test]
fn preserves_offsets_above_four_gib_when_crossing_a_boundary() {
    let boundary = (1u64 << 32) + 4;
    let mut segments = [
        Fragmented::new(boundary, Behavior::Progress(1)),
        Fragmented::new(3, Behavior::Progress(1)),
    ];
    let mut image = SplitImage::new(&mut segments).unwrap();
    assert_eq!(image.len(), (1u64 << 32) + 7);
    let mut output = [0; 4];
    read_exact_at(&mut image, boundary - 2, &mut output).unwrap();
    assert_eq!(output, [2, 3, 0, 1]);
}
