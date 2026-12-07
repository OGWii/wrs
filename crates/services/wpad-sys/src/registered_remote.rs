use ogc_conf::{ConfPadDevice, ConfPads};

type SavedWiiRemotes = [ogc_bt_sync::BluetoothAddress;
    ogc_conf::CONF_PAD_MAX_REGISTERED + ogc_conf::CONF_PAD_MAX_ACTIVE];

/// Convert recognized active and registered entries from SYSCONF order to HCI order.
pub(crate) fn saved_wii_remotes(pads: &ConfPads) -> SavedWiiRemotes {
    use ogc_bt_sync::{BluetoothAddress, ControllerFamily};

    let empty = BluetoothAddress::new([0; 6]);
    let mut addresses = [empty; ogc_conf::CONF_PAD_MAX_REGISTERED + ogc_conf::CONF_PAD_MAX_ACTIVE];
    let count = usize::from(pads.num_registered);
    let Some(registered) = pads.registered.get(..count) else {
        return addresses;
    };
    let mut used = 0;
    for entry in pads.active.iter().chain(registered) {
        let mut bytes = entry.bdaddr;
        if bytes == [0; 6]
            || ControllerFamily::from_name(&entry.name) != ControllerFamily::WiiRemote
        {
            continue;
        }
        bytes.reverse();
        let address = BluetoothAddress::new(bytes);
        if !addresses[..used].contains(&address) {
            addresses[used] = address;
            used += 1;
        }
    }
    addresses
}

/// Preserve the Wii channel indices rather than compacting the active list.
pub(crate) fn saved_wii_slots(
    pads: &ConfPads,
) -> (
    [ogc_bt_sync::BluetoothAddress; 4],
    ogc_bt_sync::BluetoothAddress,
) {
    use ogc_bt_sync::{BluetoothAddress, ControllerFamily};

    fn address(entry: &ConfPadDevice) -> BluetoothAddress {
        let mut bytes = entry.bdaddr;
        bytes.reverse();
        BluetoothAddress::new(bytes)
    }
    fn is_board(entry: &ConfPadDevice) -> bool {
        entry.bdaddr != [0; 6]
            && entry.name.split(|&byte| byte == 0).next() == Some(b"Nintendo RVL-WBC-01")
    }

    let empty = BluetoothAddress::new([0; 6]);
    let Some(registered) = pads.registered.get(..usize::from(pads.num_registered)) else {
        return ([empty; 4], empty);
    };
    let active = pads.active.map(|entry| {
        if ControllerFamily::from_name(&entry.name) == ControllerFamily::WiiRemote {
            address(&entry)
        } else {
            empty
        }
    });
    let board = core::iter::once(&pads.balance_board)
        .chain(registered)
        .find(|entry| is_board(entry))
        .map_or(empty, address);
    (active, board)
}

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
    let mut saved_pairings = ConfPads::default();
    let mut remote_name = [0; 64];
    remote_name[..19].copy_from_slice(b"Nintendo RVL-CNT-01");
    saved_pairings.active[0] = ConfPadDevice {
        bdaddr: [1, 2, 3, 4, 5, 6],
        name: remote_name,
    };
    saved_pairings.registered[0] = saved_pairings.active[0];
    saved_pairings.registered[1] = ConfPadDevice {
        bdaddr: [2, 3, 4, 5, 6, 7],
        name: remote_name,
    };
    saved_pairings.registered[2].bdaddr = [7; 6]; // unrecognized name
    saved_pairings.registered[3].name = remote_name; // stale beyond count
    saved_pairings.num_registered = 3;
    let addresses = saved_wii_remotes(&saved_pairings);
    let hints = addresses[0].bytes == [6, 5, 4, 3, 2, 1]
        && addresses[1].bytes == [7, 6, 5, 4, 3, 2]
        && addresses[2..].iter().all(|address| address.bytes == [0; 6]);
    saved_pairings.active[3] = saved_pairings.registered[1];
    saved_pairings.balance_board.bdaddr = [9, 8, 7, 6, 5, 4];
    saved_pairings.balance_board.name[..19].copy_from_slice(b"Nintendo RVL-WBC-01");
    let (active, board) = saved_wii_slots(&saved_pairings);
    let slot_hints = active.map(|address| address.bytes)
        == [[6, 5, 4, 3, 2, 1], [0; 6], [0; 6], [7, 6, 5, 4, 3, 2]]
        && board.bytes == [4, 5, 6, 7, 8, 9];
    saved_pairings.num_registered = u8::MAX;
    let bad_count_rejected = saved_wii_remotes(&saved_pairings)
        .iter()
        .all(|address| address.bytes == [0; 6]);
    [
        bounded && hints && slot_hints,
        unchanged,
        rejected && bad_count_rejected,
    ]
}
