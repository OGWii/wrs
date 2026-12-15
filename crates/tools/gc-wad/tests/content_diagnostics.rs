use gc_wad::{ContentIntegrity, ContentRecord, inspect_plaintext_content};

#[test]
fn lengths_and_sha1_are_checked_independently_of_signature_evidence() {
    // Independent standard SHA-1 vector for "abc"; no signing or keys.
    let record = ContentRecord {
        id: 7,
        index: 1,
        kind: 1,
        size: 3,
        sha1: [
            0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e, 0x25, 0x71, 0x78, 0x50,
            0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d,
        ],
    };
    for (bytes, expected) in [
        (b"abc".as_slice(), ContentIntegrity::MatchesMetadata),
        (b"ab".as_slice(), ContentIntegrity::Incomplete),
        (b"abc\0".as_slice(), ContentIntegrity::ExtraBytes),
        (b"abd".as_slice(), ContentIntegrity::DigestMismatch),
    ] {
        assert_eq!(inspect_plaintext_content(&record, bytes), expected);
    }
}
