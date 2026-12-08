use ogc_nincfg::{
    ENCODED_LEN, Error, HYBRID_EXI, NinConfig, NinPath, PATH_CAPACITY, PathError, PathField,
    Version,
};

const NINTENDONT: &[u8; ENCODED_LEN] = include_bytes!("fixtures/nintendont-v11.bin");
const GX: &[u8; ENCODED_LEN] = include_bytes!("fixtures/usbloader-gx-v10.bin");

#[test]
fn nintendont_v11_c_fixture_round_trips_from_unaligned_bytes() {
    #[repr(align(4))]
    struct Aligned([u8; ENCODED_LEN + 1]);
    let mut bytes = Aligned([0; ENCODED_LEN + 1]);
    bytes.0[1..].copy_from_slice(NINTENDONT);
    assert_eq!(bytes.0[1..].as_ptr().addr() % 4, 1);
    let cfg = NinConfig::decode(&bytes.0[1..]).unwrap();
    assert_eq!(cfg.version, Version::V11);
    assert_eq!(cfg.config, 0x4010_0488);
    assert_eq!(cfg.video_mode, 0x8001_0020);
    assert_eq!(cfg.language, u32::MAX);
    assert_eq!(cfg.game_path.as_bytes(), b"/games/Fixture/game.iso");
    assert_eq!(
        cfg.cheat_path.as_c_str().to_bytes_with_nul(),
        b"/codes/TEST01.gct\0"
    );
    assert_eq!(cfg.max_pads, 4);
    assert_eq!(cfg.game_id, *b"TEST");
    assert_eq!(cfg.mem_card_blocks, 2);
    assert_eq!(cfg.video_scale, -2);
    assert_eq!(cfg.video_offset, 7);
    assert_eq!(cfg.network_profile, 3);
    assert_eq!(cfg.wii_u_gamepad_slot, 4);
    assert_eq!(cfg.encode().unwrap(), *NINTENDONT);
}

#[test]
fn encoding_from_fields_matches_the_usb_loader_gx_v10_c_record() {
    let mut cfg = NinConfig::default();
    cfg.version = Version::V10;
    cfg.config = 0x0008_0488;
    cfg.video_mode = 0x0002_0000;
    cfg.game_path = NinPath::new(b"/games/Fixture/game.iso").unwrap();
    cfg.max_pads = 3;
    cfg.game_id = *b"GXEX";
    cfg.mem_card_blocks = 1;
    cfg.video_scale = 80;
    cfg.video_offset = -12;
    cfg.wii_u_gamepad_slot = 2;
    assert_eq!(cfg.encode().unwrap(), *GX);
    assert_eq!(NinConfig::decode(GX).unwrap(), cfg);
}

#[test]
fn bounded_paths_preserve_tail_and_padding_but_only_expose_c_string() {
    let mut bytes = *NINTENDONT;
    // Inside GamePath, past its first NUL.
    bytes[200] = 0xff;
    bytes[530..532].copy_from_slice(&[0x12, 0x34]);
    let cfg = NinConfig::decode(&bytes).unwrap();
    assert_eq!(cfg.game_path.as_bytes(), b"/games/Fixture/game.iso");
    assert_eq!(cfg.encode().unwrap(), bytes);

    assert_eq!(NinPath::new(b"a\0b"), Err(PathError::InteriorNul));
    assert_eq!(
        NinPath::new(&[0x61; PATH_CAPACITY]),
        Err(PathError::TooLong {
            actual: PATH_CAPACITY
        })
    );
    let longest: [u8; PATH_CAPACITY - 1] = [0xff; PATH_CAPACITY - 1];
    assert_eq!(NinPath::new(&longest).unwrap().as_bytes(), &longest);
    assert!(NinPath::EMPTY.as_bytes().is_empty());
}

#[test]
fn rejects_bad_length_magic_version_and_missing_path_terminator() {
    for len in 0..ENCODED_LEN {
        assert_eq!(
            NinConfig::decode(&NINTENDONT[..len]),
            Err(Error::Length { actual: len })
        );
    }
    assert_eq!(
        NinConfig::decode(&[0; ENCODED_LEN + 1]),
        Err(Error::Length {
            actual: ENCODED_LEN + 1
        })
    );
    let mut bytes = *NINTENDONT;
    bytes[..4].reverse();
    assert_eq!(
        NinConfig::decode(&bytes),
        Err(Error::InvalidMagic(0xf60c_0701))
    );
    for version in [0_u32, 1, 2, 9, 12, u32::MAX] {
        bytes = *NINTENDONT;
        bytes[4..8].copy_from_slice(&version.to_be_bytes());
        assert_eq!(
            NinConfig::decode(&bytes),
            Err(Error::UnsupportedVersion(version))
        );
    }
    for (start, field) in [(20, PathField::Game), (275, PathField::Cheat)] {
        bytes = *NINTENDONT;
        bytes[start..start + PATH_CAPACITY].fill(0xff);
        assert_eq!(
            NinConfig::decode(&bytes),
            Err(Error::UnterminatedPath(field))
        );
    }
}

#[test]
fn rejects_invalid_player_bounds_on_encode_and_decode() {
    let mut cfg = NinConfig::default();
    cfg.max_pads = u32::MAX;
    assert_eq!(cfg.encode(), Err(Error::InvalidMaxPads(u32::MAX)));
    cfg.max_pads = 0;
    cfg.wii_u_gamepad_slot = 5;
    assert_eq!(cfg.encode(), Err(Error::InvalidGamepadSlot(5)));
    let mut bytes = *NINTENDONT;
    bytes[532..536].copy_from_slice(&5_u32.to_be_bytes());
    assert_eq!(NinConfig::decode(&bytes), Err(Error::InvalidMaxPads(5)));
    bytes = *NINTENDONT;
    bytes[544..548].copy_from_slice(&5_u32.to_be_bytes());
    assert_eq!(NinConfig::decode(&bytes), Err(Error::InvalidGamepadSlot(5)));
    assert_eq!(
        NinConfig::decode(&NinConfig::default().encode().unwrap())
            .unwrap()
            .version,
        Version::V11
    );
}

#[test]
fn v10_disk_migration_matches_nintendont_flag_and_slot_rules() {
    let mut bytes = *GX;
    bytes[8..12].copy_from_slice(&(0x8008_0488 | HYBRID_EXI).to_be_bytes());
    bytes[544..548].copy_from_slice(&0xdead_beef_u32.to_be_bytes());
    let mut cfg = NinConfig::decode(&bytes).unwrap();
    assert_eq!(cfg.encode().unwrap(), bytes);
    cfg.migrate_v10_to_v11();
    assert_eq!(cfg.version, Version::V11);
    assert_eq!(cfg.config, 0x8008_0488);
    assert_eq!(cfg.wii_u_gamepad_slot, 0);
    let once = cfg.clone();
    cfg.migrate_v10_to_v11();
    assert_eq!(cfg, once);
    assert_eq!(NinConfig::decode(&cfg.encode().unwrap()).unwrap(), once);

    let mut cfg = NinConfig::decode(GX).unwrap();
    cfg.migrate_v10_to_v11();
    assert_eq!(cfg.wii_u_gamepad_slot, 2);
    assert_eq!(cfg.video_offset, -12);
}
