//! IOS socket errno translation with no transport dependency.

pub(super) const ENOTSOCK: i32 = 108;

pub(super) const IOS_ERRNO: &[i32] = &[
    0, 7,   // 1 E2BIG
    13,  // 2 EACCES
    112, // 3 EADDRINUSE
    125, // 4 EADDRNOTAVAIL
    106, // 5 EAFNOSUPPORT
    11,  // 6 EAGAIN
    120, // 7 EALREADY
    81,  // 8 EBADFD
    77,  // 9 EBADMSG
    16,  // 10 EBUSY
    140, // 11 ECANCELED
    10,  // 12 ECHILD
    113, // 13 ECONNABORTED
    111, // 14 ECONNREFUSED
    104, // 15 ECONNRESET
    45,  // 16 EDEADLK
    121, // 17 EDESTADDRREQ
    33,  // 18 EDOM
    132, // 19 EDQUOT
    17,  // 20 EEXIST
    14,  // 21 EFAULT
    27,  // 22 EFBIG
    118, // 23 EHOSTUNREACH
    36,  // 24 EIDRM
    138, // 25 EILSEQ
    119, // 26 EINPROGRESS
    4,   // 27 EINTR
    22,  // 28 EINVAL
    5,   // 29 EIO
    127, // 30 EISCONN
    21,  // 31 EISDIR
    92,  // 32 ELOOP
    24,  // 33 EMFILE
    31,  // 34 EMLINK
    122, // 35 EMSGSIZE
    74,  // 36 EMULTIHOP
    91,  // 37 ENAMETOOLONG
    115, // 38 ENETDOWN
    126, // 39 ENETRESET
    114, // 40 ENETUNREACH
    23,  // 41 ENFILE
    105, // 42 ENOBUFS
    61,  // 43 ENODATA
    19,  // 44 ENODEV
    2,   // 45 ENOENT
    8,   // 46 ENOEXEC
    46,  // 47 ENOLCK
    67,  // 48 ENOLINK
    12,  // 49 ENOMEM
    35,  // 50 ENOMSG
    109, // 51 ENOPROTOOPT
    28,  // 52 ENOSPC
    63,  // 53 ENOSR
    60,  // 54 ENOSTR
    88,  // 55 ENOSYS
    128, // 56 ENOTCONN
    20,  // 57 ENOTDIR
    90,  // 58 ENOTEMPTY
    // The raw admission layer also uses this translated error.
    ENOTSOCK, // 59 ENOTSOCK
    // Remaining mapped IOS errors.
    134, // 60 ENOTSUP
    25,  // 61 ENOTTY
    6,   // 62 ENXIO
    95,  // 63 EOPNOTSUPP
    139, // 64 EOVERFLOW
    1,   // 65 EPERM
    32,  // 66 EPIPE
    71,  // 67 EPROTO
    123, // 68 EPROTONOSUPPORT
    107, // 69 EPROTOTYPE
    34,  // 70 ERANGE
    30,  // 71 EROFS
    29,  // 72 ESPIPE
    3,   // 73 ESRCH
    133, // 74 ESTALE
    62,  // 75 ETIME
    116, // 76 ETIMEDOUT
];

pub(crate) fn convert_ios_error(value: i32) -> i32 {
    if value >= 0 {
        return value;
    }
    match value
        .checked_neg()
        .and_then(|n| IOS_ERRNO.get(n as usize))
        .copied()
    {
        Some(errno) if errno != 0 => -errno,
        _ => value.wrapping_sub(10_000),
    }
}
