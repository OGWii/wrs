//! Lower the shared PowerPC select wrapper to poll and apply target output policy.
use super::{
    EINVAL, FD_SETSIZE, FdSet, POLLERR, POLLHUP, POLLIN, POLLOUT, POLLPRI, PollFd, TimeVal,
};

/// The calling select entry point supplies the same pointer safety contract.
pub(super) unsafe fn select_with(
    maxfdp1: i32,
    readset: *mut FdSet,
    writeset: *mut FdSet,
    exceptset: *mut FdSet,
    timeout: *mut TimeVal,
    poll: impl FnOnce(&mut [PollFd], i32) -> i32,
) -> i32 {
    if maxfdp1 > FD_SETSIZE as i32 {
        return -EINVAL;
    }
    unsafe {
        let mut sds = [PollFd {
            fd: -1,
            events: 0,
            revents: 0,
        }; FD_SETSIZE];
        let mut count = 0usize;

        {
            for fd in 0..maxfdp1.max(0) as usize {
                let mut events = 0i16;
                if !readset.is_null() && ((*readset).fd_bits[fd / 8] & (1 << (fd & 7))) != 0 {
                    events |= POLLIN;
                }
                if !writeset.is_null() && ((*writeset).fd_bits[fd / 8] & (1 << (fd & 7))) != 0 {
                    events |= POLLOUT;
                }
                if !exceptset.is_null() && ((*exceptset).fd_bits[fd / 8] & (1 << (fd & 7))) != 0 {
                    events |= POLLPRI;
                }
                if events != 0 {
                    sds[count] = PollFd {
                        fd: fd as i32,
                        events,
                        revents: 0,
                    };
                    count += 1;
                }
            }
        }

        let timeout_ms = if timeout.is_null() {
            -1
        } else {
            (*timeout).tv_sec.saturating_mul(1000) + (*timeout).tv_usec / 1000
        };
        let ret = poll(&mut sds[..count], timeout_ms);
        // Keep the existing GameCube projection: zero-readiness clears sets,
        // and a positive result rebuilds them. Wii C preserves sets on zero and
        // changes only unready members within maxfdp1 on a positive result.
        let rebuild_sets = cfg!(gamecube);
        if ret < 0 || (!rebuild_sets && ret == 0) {
            return ret;
        }
        let sets = [
            (readset, POLLIN, POLLIN),
            (writeset, POLLOUT, POLLOUT),
            (exceptset, POLLPRI, POLLERR | POLLPRI | POLLHUP),
        ];
        if rebuild_sets {
            for (set, _, _) in sets {
                if !set.is_null() {
                    (*set).fd_bits.fill(0);
                }
            }
            if ret == 0 {
                return 0;
            }
        }

        let mut ready = 0;
        for entry in &sds[..count] {
            let fd = entry.fd as usize;
            for (set, interest, result) in sets {
                if set.is_null() || entry.events & interest == 0 {
                    continue;
                }
                let bit = 1 << (fd & 7);
                if entry.revents & result != 0 {
                    if rebuild_sets {
                        (*set).fd_bits[fd / 8] |= bit;
                    }
                    ready += 1;
                } else if !rebuild_sets {
                    (*set).fd_bits[fd / 8] &= !bit;
                }
            }
        }
        ready
    }
}
