//! Synthetic in-memory checks. No console database, controller or graphics file is needed.

use crate::probe_support::ProbeLogger;
use ogc_mii::{
    MII_REMOTE_BLOCK, Mii, MiiDb, MiiError, MiiRemote, decode_rfl_texture, mii_crc16, mii_id_make,
    mii_res_attach,
};

pub fn run(logger: &mut ProbeLogger) {
    logger.section("MII PROBE");
    let mut mii = Mii::default_female();
    mii.id = mii_id_make(0, &[2, 0, 0, 0, 0, 1]);
    mii.set_name("AΩ");
    mii.favorite = 1;
    logger.record("Mii accepts synthetic record", mii.check().is_ok());
    let raw = mii.to_raw();
    logger.record(
        "Mii packs UTF-16BE name and creation ID",
        raw[2..8] == [0, 65, 3, 169, 0, 0] && raw[0x18..0x20] == mii.id,
    );
    logger.record(
        "Mii raw import preserves fields",
        Mii::from_bytes(&raw) == Ok(mii) && Mii::from_raw(&raw).name_string() == "AΩ",
    );
    let mut stored = mii.to_store();
    logger.record(
        "Mii store import verifies CRC",
        mii_crc16(&stored) == 0 && Mii::from_bytes(&stored) == Ok(mii),
    );
    stored[2] ^= 1;
    logger.record(
        "Mii store rejects corrupt payload",
        Mii::from_bytes(&stored) == Err(MiiError::Crc),
    );
    logger.record(
        "Mii rejects truncated record",
        Mii::from_bytes(&raw[..raw.len() - 1]) == Err(MiiError::Arg),
    );
    check_database(logger, &mii);
    check_remote_image(logger, &mii);
    check_resources(logger);
}

fn check_database(logger: &mut ProbeLogger, mii: &Mii) {
    // Keep one database image on the heap and move it into the reader.
    let mut db = MiiDb::new_empty_for_test();
    logger.record(
        "Mii hidden database inserts first record",
        db.hidden_put(mii) == Ok(0) && db.hidden_find(&mii.id) == Ok(0),
    );
    logger.record(
        "Mii plaza insertion unlinks hidden copy",
        db.add(mii) == Ok(0) && db.hidden_count() == 0 && db.count() == 1,
    );
    logger.record(
        "Mii plaza rejects duplicate ID",
        db.add(mii) == Err(MiiError::Exists) && db.free_slot() == Ok(1),
    );
    let mut invalid = *mii;
    invalid.hair_type = 72;
    logger.record(
        "Mii invalid edit preserves plaza record",
        db.put(0, &invalid) == Err(MiiError::Invalid) && db.get(0) == Ok(*mii),
    );
    logger.record(
        "Mii database reopens and clears plaza slot",
        MiiDb::attach(db.into_bytes()).is_ok_and(|mut reopened| {
            reopened.get(0) == Ok(*mii)
                && reopened.remove(0).is_ok()
                && reopened.get(0) == Err(MiiError::Empty)
                && reopened.free_slot() == Ok(0)
        }),
    );
}

fn check_remote_image(logger: &mut ProbeLogger, mii: &Mii) {
    let mut remote = MiiRemote::default();
    let mut copy = *mii;
    copy.favorite = 0;
    logger.record(
        "Mii remote clears favorite in slot copy",
        remote.put(0, mii).is_ok() && remote.get(0) == Ok(copy) && mii.favorite == 1,
    );
    let mut image = [0; 2 * MII_REMOTE_BLOCK];
    let block = remote.build();
    image[..MII_REMOTE_BLOCK].copy_from_slice(&block);
    image[MII_REMOTE_BLOCK..].copy_from_slice(&block);
    // Keep both RNCD signatures intact and change the CRC of each copy in turn.
    image[MII_REMOTE_BLOCK - 1] ^= 1;
    logger.record(
        "Mii remote recovers from second block",
        MiiRemote::parse(&image).is_ok_and(|r| r.copy == 1 && r.get(0) == Ok(copy)),
    );
    image[2 * MII_REMOTE_BLOCK - 1] ^= 1;
    logger.record(
        "Mii remote rejects two damaged blocks",
        MiiRemote::parse(&image) == Err(MiiError::Format),
    );
}

fn check_resources(logger: &mut ProbeLogger) {
    logger.record(
        "Mii rejects short resource header",
        matches!(mii_res_attach(&[0; 4]), Err(MiiError::Format)),
    );
    // I4 uses one 8 by 8 tile, even for two visible pixels.
    let mut tex = [0; 64];
    tex[3] = 2;
    tex[5] = 1;
    tex[31] = 32;
    tex[32] = 0x1e;
    logger.record(
        "Mii expands packed I4 intensities in order",
        decode_rfl_texture(&tex)
            .is_ok_and(|t| t.w == 2 && t.h == 1 && t.rgba == [17, 17, 17, 17, 238, 238, 238, 238]),
    );
    logger.record(
        "Mii rejects truncated I4 tile",
        matches!(decode_rfl_texture(&tex[..63]), Err(MiiError::Format)),
    );
}
