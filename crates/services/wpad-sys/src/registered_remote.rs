use ogc_conf::{ConfPadDevice, ConfPads};

/// Insert a newly registered remote without disturbing active slots or other settings.
pub(crate) fn insert(pads: &mut ConfPads, bdaddr: [u8; 6], name: [u8; 64]) -> Result<bool, i32> {
    let count = usize::from(pads.num_registered);
    let registered = &mut pads.registered;
    if bdaddr == [0; 6] || count > registered.len() {
        return Err(crate::WPAD_ERR_BADCONF as i32);
    }
    if registered[..count]
        .iter()
        .any(|entry| entry.bdaddr == bdaddr)
    {
        return Ok(false);
    }
    let capacity = registered.len();
    registered.copy_within(..capacity - 1, 1);
    registered[0] = ConfPadDevice { bdaddr, name };
    pads.num_registered = (count + 1).min(capacity) as u8;
    Ok(true)
}

/// Pure record checks using synthetic addresses; this never opens SYSCONF.
#[cfg(feature = "dolphin-probe-hooks")]
pub fn dolphin_probe_registration_records() -> [bool; 3] {
    let mut pads = ConfPads::default();
    pads.active[0].bdaddr = [99; 6];
    let name = [b'W'; 64];
    for i in 1..=11 {
        if insert(&mut pads, [i; 6], name) != Ok(true) {
            return [false; 3];
        }
    }
    let bounded = pads.num_registered == 10
        && pads.registered[0].bdaddr == [11; 6]
        && pads.registered[0].name == name
        && pads.registered[9].bdaddr == [2; 6]
        && pads.active[0].bdaddr == [99; 6];
    let saved = pads;
    let unchanged = insert(&mut pads, [11; 6], [0; 64]) == Ok(false) && pads == saved;
    pads.num_registered = 11;
    let invalid = pads;
    let rejected = insert(&mut pads, [12; 6], name).is_err() && pads == invalid;
    [bounded, unchanged, rejected]
}
