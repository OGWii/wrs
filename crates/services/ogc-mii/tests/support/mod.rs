use std::{env, path::PathBuf};
pub fn c_sdk_dir() -> Option<PathBuf> {
    if let Some(p) = env::var_os("MII_C_SDK_DIR") {
        let pb = PathBuf::from(p);
        if pb.join("miidraw.c").exists() {
            return Some(pb);
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "../../../../../../C-sources/hbc-reborn/sdk/mii",
        "../../../../../C-sources/hbc-reborn/sdk/mii",
        "../../../../C-sources/hbc-reborn/sdk/mii",
    ] {
        let candidate = manifest.join(rel);
        if candidate.join("miidraw.c").exists() {
            return Some(candidate);
        }
    }
    None
}
