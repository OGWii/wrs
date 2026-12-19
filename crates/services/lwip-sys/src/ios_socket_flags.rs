//! Convert the public lwIP message flags to the Wii IOS message ABI.

pub(crate) fn to_ios(flags: u32) -> u32 {
    // lwIP MSG_DONTWAIT is 0x40; IOS SO_MSG_NONBLOCK is 0x04.
    (flags & !0x40) | if flags & 0x40 != 0 { 0x04 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::to_ios;

    #[test]
    fn converts_nonblocking_and_preserves_other_flags() {
        assert_eq!(to_ios(0), 0);
        assert_eq!(to_ios(0x40), 4);
        assert_eq!(to_ios(0x43), 7);
        assert_eq!(to_ios(0x03), 3);
        assert_eq!(to_ios(0x80), 0x80);
    }
}

/// IOS uses a private TCP_NODELAY option number, unlike the public BSD ABI.
pub fn option_to_ios(level: u32, name: u32) -> u32 {
    if level == 6 && name == 1 {
        0x2001
    } else {
        name
    }
}
#[cfg(test)]
mod option_tests {
    #[test]
    fn tcp_option_number_changes_only_at_tcp_level() {
        assert_eq!(super::option_to_ios(6, 1), 0x2001);
        assert_eq!(super::option_to_ios(0xffff, 1), 1);
        assert_eq!(super::option_to_ios(0xffff, 0x1002), 0x1002);
        assert_eq!(super::option_to_ios(0, 4), 4);
    }
}

pub(super) const IOS_O_NONBLOCK: u32 = 0x04;

pub(super) fn set_nonblocking(
    enabled: bool,
    get_flags: impl FnOnce() -> i32,
    set_flags: impl FnOnce(u32) -> i32,
) -> i32 {
    let current = get_flags();
    if current < 0 {
        return current;
    }
    let next = (current as u32 & !IOS_O_NONBLOCK) | if enabled { IOS_O_NONBLOCK } else { 0 };
    set_flags(next)
}

// Do not hand out a blocking socket when its caller asked for nonblocking.
pub(super) fn configure_new_nonblocking_socket(
    socket: i32,
    configure: impl FnOnce(i32) -> i32,
    close: impl FnOnce(i32) -> i32,
) -> i32 {
    let result = configure(socket);
    if result < 0 {
        let cleanup = close(socket);
        return if cleanup < 0 { cleanup } else { result };
    }
    socket
}

#[cfg(test)]
mod nonblocking_tests {
    use super::*;

    #[test]
    fn creation_returns_the_socket_only_after_nonblocking_setup_succeeds() {
        assert_eq!(
            configure_new_nonblocking_socket(7, |_| 0, |_| panic!("closed good socket")),
            7
        );
        assert_eq!(
            configure_new_nonblocking_socket(
                7,
                |_| -6,
                |fd| {
                    assert_eq!(fd, 7);
                    0
                }
            ),
            -6
        );
        assert_eq!(configure_new_nonblocking_socket(7, |_| -6, |_| -11), -11);
    }

    #[test]
    fn enabling_nonblocking_preserves_flags_returned_by_ios() {
        let result = set_nonblocking(
            true,
            || 0x101,
            |flags| {
                assert_eq!(flags, 0x105);
                0
            },
        );
        assert_eq!(result, 0);
    }

    #[test]
    fn disabling_nonblocking_preserves_other_flags_and_returns_set_error() {
        let result = set_nonblocking(
            false,
            || 0x105,
            |flags| {
                assert_eq!(flags, 0x101);
                -11
            },
        );
        assert_eq!(result, -11);
    }

    #[test]
    fn failed_flag_read_never_writes_flags() {
        assert_eq!(set_nonblocking(true, || -6, |_| panic!("wrote flags")), -6);
    }
}
