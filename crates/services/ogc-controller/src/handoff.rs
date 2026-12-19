//! Optional launch hint. Never transfer link keys, handles or input state.
const PREFIX: &[u8] = b"--ogc-joycon-pair-v1=";
const LENGTH: usize = PREFIX.len() + 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JoyConHandoff(pub(crate) [[u8; 6]; 2]);

impl JoyConHandoff {
    pub fn new(left: [u8; 6], right: [u8; 6]) -> Option<Self> {
        (left != right && ![left, right].iter().any(|a| *a == [0; 6] || *a == [255; 6]))
            .then_some(Self([left, right]))
    }

    /// Append to a double-NUL terminated launcher block only for an opted-in image.
    /// On failure the caller keeps the original block and length.
    pub fn append(self, image: &[u8], args: &mut [u8], used: usize) -> Option<usize> {
        let end = used.checked_add(LENGTH + 1)?;
        let original = args.get(..used)?;
        if end > args.len()
            // The SDK startup ABI rejects the entire block above 64 entries.
            || original.split(|&b| b == 0).filter(|a| !a.is_empty()).count() >= 64
            || !original.ends_with(&[0, 0])
            || original.split(|&b| b == 0).any(|a| a.starts_with(PREFIX))
            || !image.windows(RECEIVER.len()).any(|w| w == RECEIVER)
        {
            return None;
        }
        let out = &mut args[used - 1..end];
        out[..PREFIX.len()].copy_from_slice(PREFIX);
        let hex = b"0123456789abcdef";
        for (byte, dest) in self
            .0
            .iter()
            .flatten()
            .zip(out[PREFIX.len()..].as_chunks_mut::<2>().0)
        {
            dest.copy_from_slice(&[hex[(byte >> 4) as usize], hex[(byte & 15) as usize]]);
        }
        out[LENGTH..].fill(0);
        Some(end)
    }

    pub fn receive(args: &[u8]) -> Option<Self> {
        if !args.ends_with(&[0, 0]) {
            return None;
        }
        let mut matches = args
            .split(|&b| b == 0)
            .filter_map(|a| a.strip_prefix(PREFIX));
        let encoded = matches.next()?;
        if encoded.len() != 24 || matches.next().is_some() {
            return None;
        }
        let mut pair = [[0; 6]; 2];
        for (byte, src) in pair.iter_mut().flatten().zip(encoded.as_chunks::<2>().0) {
            let digit = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
            *byte = digit(src[0])? << 4 | digit(src[1])?;
        }
        Self::new(pair[0], pair[1])
    }
}

const RECEIVER: &[u8] = b"OGC:joycon-handoff:receiver:v1\0";

#[cfg(target_arch = "powerpc")]
pub(crate) fn startup_pair() -> Option<JoyConHandoff> {
    // Keep the capability marker in the linked receiver, including LTO builds.
    core::hint::black_box(RECEIVER);
    // SAFETY: the SDK runtime shelters the command line before entering main.
    let argv = unsafe { ogc_system::sys::current_system_argv().as_ref()? };
    if argv.argv_magic != 0x5f61_7267
        || argv.argc <= 0
        || argv.argv.is_null()
        || argv.command_line.is_null()
        || !(1..=1024).contains(&argv.length)
    {
        return None;
    }
    // SAFETY: only borrow the runtime's initialized command bytes for decoding.
    JoyConHandoff::receive(unsafe {
        core::slice::from_raw_parts(argv.command_line.cast::<u8>(), argv.length as usize)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_round_trip_preserves_metadata_and_side_order() {
        let pair = JoyConHandoff::new([0xab; 6], [0x01; 6]).unwrap();
        let mut bytes = [0; 128];
        bytes[..8].copy_from_slice(b"app\0-x\0\0");
        let end = pair.append(RECEIVER, &mut bytes, 8).unwrap();
        assert_eq!(
            &bytes[..end],
            b"app\0-x\0--ogc-joycon-pair-v1=abababababab010101010101\0\0"
        );
        assert_eq!(JoyConHandoff::receive(&bytes[..end]), Some(pair));
        assert_eq!(pair.append(RECEIVER, &mut bytes, end), None);
        assert_eq!(JoyConHandoff::receive(&bytes[..end - 1]), None);
        bytes[end - 3] = b'!';
        assert_eq!(JoyConHandoff::receive(&bytes[..end]), None);
    }

    #[test]
    fn no_changes_for_legacy_or_full_block_and_no_ambiguous_pair() {
        let pair = JoyConHandoff::new([1; 6], [2; 6]).unwrap();
        let mut bytes = [0; 64];
        assert_eq!(pair.append(b"legacy", &mut bytes, 4), None);
        assert_eq!(pair.append(RECEIVER, &mut bytes, 64), None);
        assert_eq!(bytes, [0; 64]);
        let mut many = [0; 256];
        for i in 0..64 {
            many[2 * i] = b'x';
        }
        assert_eq!(pair.append(RECEIVER, &mut many, 129), None);
        assert!(JoyConHandoff::new([0; 6], [1; 6]).is_none());
        assert!(JoyConHandoff::new([2; 6], [2; 6]).is_none());
        assert!(JoyConHandoff::new([255; 6], [2; 6]).is_none());
    }
}
