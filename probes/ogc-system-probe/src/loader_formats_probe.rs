//! Synthetic byte-level checks on Broadway; no game image or storage hardware required.

use ogc_game_image::{GameCubeHeader, SplitImage, read_exact_at};
use ogc_nincfg::NinConfig;

use crate::probe_support::ProbeLogger;

const NINTENDONT: &[u8] =
    include_bytes!("../../../crates/services/ogc-nincfg/tests/fixtures/nintendont-v11.bin");
const USB_LOADER_GX: &[u8] =
    include_bytes!("../../../crates/services/ogc-nincfg/tests/fixtures/usbloader-gx-v10.bin");

pub fn run(logger: &mut ProbeLogger) {
    logger.section("LOADER FORMATS (SYNTHETIC)");
    for (label, fixture) in [
        ("Nintendont v11 C fixture round-trips", NINTENDONT),
        ("USB Loader GX v10 C fixture round-trips", USB_LOADER_GX),
    ] {
        logger.record(
            label,
            NinConfig::decode(fixture)
                .and_then(|config| config.encode())
                .is_ok_and(|bytes| bytes.as_slice() == fixture),
        );
    }
    logger.record(
        "Truncated NIN_CFG is rejected",
        NinConfig::decode(&NINTENDONT[..NINTENDONT.len() - 1]).is_err(),
    );

    let mut bytes = [0_u8; 32];
    bytes[..6].copy_from_slice(b"GSDK01");
    bytes[28..32].copy_from_slice(&[0xc2, 0x33, 0x9f, 0x3d]);
    // Cut inside the magic word rather than on a naturally aligned boundary.
    let (left, right) = bytes.split_at(29);
    let mut parts = [left, right];
    let Ok(mut image) = SplitImage::new(&mut parts) else {
        logger.record("Split image opens", false);
        return;
    };
    logger.record(
        "Split GameCube header retains ID and native byte order",
        GameCubeHeader::read(&mut image).is_ok_and(|header| header.id == *b"GSDK01"),
    );
    let mut output = [0xa5; 2];
    logger.record(
        "Read beyond split image fails before modifying the buffer",
        read_exact_at(&mut image, 31, &mut output).is_err() && output == [0xa5; 2],
    );
}
