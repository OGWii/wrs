// Only the immediate status command is covered by this lease; metadata DMA
// belongs to the existing separate backend and must not inherit this lock.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Lease {
    Acquired,
    Contended,
    Recovery,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum StatusError {
    Busy,
    Transport,
}

pub(super) trait StatusBus {
    fn acquire(&mut self) -> Lease;
    fn select(&mut self) -> bool;
    fn send_status_command(&mut self) -> bool;
    fn receive_status(&mut self) -> Option<u8>;
    fn deselect(&mut self) -> bool;
    fn release(&mut self) -> bool;
}

pub(super) fn read_status(mut bus: impl StatusBus) -> Result<u8, StatusError> {
    match bus.acquire() {
        Lease::Acquired => {}
        Lease::Contended => return Err(StatusError::Busy),
        Lease::Recovery => return Err(StatusError::Transport),
    }
    let mut status = None;
    if bus.select() {
        // In contrast to C's synchronous EXI_Imm/EXI_Sync, a bounded
        // failure may leave hardware active. Do not start another command.
        if bus.send_status_command() {
            status = bus.receive_status();
        }
        if !bus.deselect() {
            status = None;
        }
    }
    if !bus.release() {
        status = None;
    }
    status.ok_or(StatusError::Transport)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum Operation {
        Acquire,
        Select,
        Send,
        Receive,
        Deselect,
        Release,
    }
    use Operation::*;

    struct Script<'a> {
        lease: Lease,
        fail: Option<Operation>,
        trace: &'a mut Vec<Operation>,
    }

    impl Script<'_> {
        fn record(&mut self, op: Operation) -> bool {
            self.trace.push(op);
            self.fail != Some(op)
        }
    }

    impl StatusBus for Script<'_> {
        fn acquire(&mut self) -> Lease {
            self.record(Acquire);
            self.lease
        }

        fn select(&mut self) -> bool {
            self.record(Select)
        }

        fn send_status_command(&mut self) -> bool {
            self.record(Send)
        }

        fn receive_status(&mut self) -> Option<u8> {
            self.record(Receive).then_some(0)
        }

        fn deselect(&mut self) -> bool {
            self.record(Deselect)
        }

        fn release(&mut self) -> bool {
            self.record(Release)
        }
    }

    #[test]
    fn failed_acquisition_does_not_cleanup_someone_elses_bus() {
        for (lease, result) in [
            (Lease::Contended, Err(StatusError::Busy)),
            (Lease::Recovery, Err(StatusError::Transport)),
        ] {
            let mut trace = Vec::new();
            assert_eq!(
                read_status(Script {
                    lease,
                    fail: None,
                    trace: &mut trace
                }),
                result
            );
            assert_eq!(trace, [Acquire]);
        }
    }

    #[test]
    fn every_selected_failure_releases_once_and_never_fabricates_status() {
        for (failure, trace_expected) in [
            (Select, &[Acquire, Select, Release][..]),
            (Send, &[Acquire, Select, Send, Deselect, Release][..]),
            (
                Receive,
                &[Acquire, Select, Send, Receive, Deselect, Release][..],
            ),
            (
                Deselect,
                &[Acquire, Select, Send, Receive, Deselect, Release][..],
            ),
            (
                Release,
                &[Acquire, Select, Send, Receive, Deselect, Release][..],
            ),
        ] {
            let mut trace = Vec::new();
            assert_eq!(
                read_status(Script {
                    lease: Lease::Acquired,
                    fail: Some(failure),
                    trace: &mut trace
                }),
                Err(StatusError::Transport)
            );
            assert_eq!(trace, trace_expected, "{failure:?}");
        }
    }

    #[test]
    fn a_real_zero_byte_is_not_a_transport_failure() {
        let mut trace = Vec::new();
        assert_eq!(
            read_status(Script {
                lease: Lease::Acquired,
                fail: None,
                trace: &mut trace
            }),
            Ok(0)
        );
        assert_eq!(trace, [Acquire, Select, Send, Receive, Deselect, Release]);
    }
}
