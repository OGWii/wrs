// The pinned Wii libogc uses 32 KiB as its maximum IOS send block.
// Keep this staging bound, but never split one UDP datagram across requests.
pub(super) const MAX_DATAGRAM_SEND: usize = 32 * 1024;
const EMSGSIZE: i32 = 122; // Wii newlib errno, not the host's errno.
const EIO: i32 = 5;

pub(super) fn send_datagram(data: &[u8], submit: impl FnOnce(&[u8]) -> i32) -> i32 {
    // Preserve the existing low-level libogc behavior for empty sends.
    if data.is_empty() {
        return 0;
    }
    if data.len() > MAX_DATAGRAM_SEND {
        return -EMSGSIZE;
    }
    let result = submit(data);
    if result < 0 || result as usize == data.len() {
        result
    } else {
        // A short send cannot complete the same datagram on a second IOS call.
        -EIO
    }
}

pub(super) fn send_stream(
    data: &[u8],
    staging: &mut [u8],
    mut submit: impl FnMut(&[u8]) -> i32,
) -> i32 {
    let mut sent = 0;
    while sent < data.len() {
        let len = (data.len() - sent).min(staging.len());
        let block = &mut staging[..len];
        block.copy_from_slice(&data[sent..sent + len]);
        let result = submit(block);
        if result <= 0 || result as usize > len {
            return if sent == 0 {
                result.min(0)
            } else {
                sent as i32
            };
        }
        sent += result as usize;
    }
    sent as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_four_kib_plus_one_as_one_datagram() {
        let data = [0x71; 4097];
        let mut calls = 0;
        assert_eq!(
            send_datagram(&data, |sent| {
                calls += 1;
                assert_eq!(sent, data);
                sent.len() as i32
            }),
            4097
        );
        assert_eq!(calls, 1);
    }

    #[test]
    fn supports_wii_datagram_limit_and_rejects_the_next_byte() {
        let data = [0; MAX_DATAGRAM_SEND + 1];
        assert_eq!(
            send_datagram(&data[..MAX_DATAGRAM_SEND], |bytes| bytes.len() as i32),
            MAX_DATAGRAM_SEND as i32
        );
        assert_eq!(
            send_datagram(&data, |_| panic!("oversized datagram reached IOS")),
            -EMSGSIZE
        );
    }

    #[test]
    fn preserves_error_and_never_retries_short_datagrams() {
        assert_eq!(send_datagram(&[1, 2], |_| -11), -11);
        assert_eq!(send_datagram(&[1, 2], |_| 1), -EIO);
        assert_eq!(send_datagram(&[1, 2], |_| 0), -EIO);
        assert_eq!(send_datagram(&[1, 2], |_| 3), -EIO);
        assert_eq!(
            send_datagram(&[], |_| panic!("existing empty send is a no-op")),
            0
        );
    }

    #[test]
    fn stream_keeps_its_chunks_and_partial_progress() {
        let mut scratch = [0; 4];
        let mut calls = 0;
        assert_eq!(
            send_stream(&[1, 2, 3, 4, 5, 6, 7], &mut scratch, |bytes| {
                calls += 1;
                match calls {
                    1 => {
                        assert_eq!(bytes, &[1, 2, 3, 4]);
                        3
                    }
                    2 => {
                        assert_eq!(bytes, &[4, 5, 6, 7]);
                        -11
                    }
                    _ => panic!("extra submit"),
                }
            }),
            3
        );
        assert_eq!(calls, 2);
    }
}
