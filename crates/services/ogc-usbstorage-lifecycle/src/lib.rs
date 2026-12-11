#![no_std]

//! USB mass-storage close sequencing.

pub mod cache;
pub mod drives;
pub mod geometry;
pub mod session;
pub mod transport;

pub trait CloseOperations {
    fn max_lun(&self) -> u8;
    fn lun_is_mounted(&self, lun: u8) -> bool;
    fn flush_lun(&mut self, lun: u8) -> i32;
    /// An async flush can return before its callback releases the transport.
    /// Synchronous transports have no pending completions.
    fn pending_transfer_error(&self) -> Option<i32> {
        None
    }
    fn close_transport(&mut self) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosePolicy {
    FlushMounted,
    /// The owner has forbidden block writes and raw commands throughout the claim.
    ReadOnly,
}

pub fn close<O: CloseOperations>(operations: &mut O) -> i32 {
    close_with_policy(operations, ClosePolicy::FlushMounted)
}

pub fn close_with_policy<O: CloseOperations>(operations: &mut O, policy: ClosePolicy) -> i32 {
    if policy == ClosePolicy::ReadOnly {
        return operations.close_transport();
    }
    let mut first_error = 0;
    for lun in 0..operations.max_lun() {
        if !operations.lun_is_mounted(lun) {
            continue;
        }
        let result = operations.flush_lun(lun);
        // The caller must retain the handle for a callback even if an
        // earlier LUN failed for another reason. Do not touch another LUN.
        if let Some(error) = operations.pending_transfer_error() {
            return error;
        }
        if result < 0 && first_error == 0 {
            first_error = result;
        }
    }

    let result = operations.close_transport();
    if result < 0 && first_error == 0 {
        first_error = result;
    }
    first_error
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::vec::Vec;

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum Call {
        Flush(u8),
        Close,
    }

    struct TestOperations {
        mounted: [bool; 4],
        flush_results: [i32; 4],
        close_result: i32,
        pending: Option<(u8, i32)>,
        calls: Vec<Call>,
    }

    impl CloseOperations for TestOperations {
        fn max_lun(&self) -> u8 {
            self.mounted.len() as u8
        }

        fn lun_is_mounted(&self, lun: u8) -> bool {
            self.mounted[lun as usize]
        }

        fn flush_lun(&mut self, lun: u8) -> i32 {
            self.calls.push(Call::Flush(lun));
            self.flush_results[lun as usize]
        }

        fn pending_transfer_error(&self) -> Option<i32> {
            let (lun, error) = self.pending?;
            (self.calls.last() == Some(&Call::Flush(lun))).then_some(error)
        }

        fn close_transport(&mut self) -> i32 {
            self.calls.push(Call::Close);
            self.close_result
        }
    }

    fn operations() -> TestOperations {
        TestOperations {
            mounted: [true, false, true, false],
            flush_results: [0; 4],
            close_result: 0,
            pending: None,
            calls: Vec::new(),
        }
    }

    #[test]
    fn managed_cache_requires_flush_after_an_attempted_write_until_it_succeeds() {
        let cache = crate::cache::WriteCache::new();
        assert_eq!(
            cache.flush_if_needed(0, || panic!("clean LUN sent a flush")),
            0
        );
        cache.note_write(0);
        cache.note_write(33);
        assert_eq!(
            cache.flush_if_needed(1, || panic!("unrelated LUN flushed")),
            0
        );
        assert_eq!(cache.flush_if_needed(0, || -10008), -10008);
        assert_eq!(cache.flush_if_needed(0, || -101), -101);
        assert_eq!(cache.flush_if_needed(0, || 0), 0);
        assert_eq!(cache.flush_if_needed(0, || panic!("already synced")), 0);
        assert_eq!(cache.flush_if_needed(33, || -102), -102);
        cache.reset_after_close();
        assert_eq!(
            cache.flush_if_needed(33, || panic!("next claim inherited dirty state")),
            0
        );
    }

    #[test]
    fn opaque_raw_command_requires_flush_for_any_mounted_lun() {
        let cache = crate::cache::WriteCache::new();
        cache.note_opaque_command();
        assert_eq!(cache.flush_if_needed(254, || -103), -103);
        assert_eq!(cache.flush_if_needed(2, || 0), 0);
        assert_eq!(cache.flush_if_needed(2, || panic!("already synced")), 0);
        assert_eq!(cache.flush_if_needed(254, || 0), 0);
    }

    #[test]
    fn read_only_owner_closes_transport_without_issuing_cache_flush() {
        let mut operations = operations();
        operations.flush_results[0] = -101;
        operations.close_result = -303;
        assert_eq!(
            close_with_policy(&mut operations, ClosePolicy::ReadOnly),
            -303
        );
        assert_eq!(operations.calls, [Call::Close]);
        operations.calls.clear();
        operations.close_result = 0;
        assert_eq!(close_with_policy(&mut operations, ClosePolicy::ReadOnly), 0);
        assert_eq!(operations.calls, [Call::Close]);
    }

    #[test]
    fn flushes_each_mounted_lun_then_closes() {
        let mut operations = operations();

        assert_eq!(close(&mut operations), 0);
        assert_eq!(
            operations.calls,
            [Call::Flush(0), Call::Flush(2), Call::Close]
        );
    }

    #[test]
    fn flush_failure_does_not_prevent_transport_close() {
        let mut operations = operations();
        operations.flush_results[0] = -101;
        operations.flush_results[2] = -202;

        assert_eq!(close(&mut operations), -101);
        assert_eq!(
            operations.calls,
            [Call::Flush(0), Call::Flush(2), Call::Close]
        );
    }

    #[test]
    fn pending_flush_defers_close_and_preserves_the_retry_error() {
        let mut operations = operations();
        operations.mounted[3] = true;
        operations.flush_results[0] = -101;
        operations.flush_results[2] = -202;
        operations.pending = Some((2, -10008));
        assert_eq!(close(&mut operations), -10008);
        assert_eq!(operations.calls, [Call::Flush(0), Call::Flush(2)]);

        operations.pending = None;
        operations.flush_results.fill(0);
        operations.calls.clear();
        assert_eq!(close(&mut operations), 0);
        assert_eq!(
            operations.calls,
            [Call::Flush(0), Call::Flush(2), Call::Flush(3), Call::Close]
        );
    }

    #[test]
    fn each_flush_boundary_failure_still_closes_transport() {
        for (lun, error) in [(0, -10), (2, -20)] {
            let mut operations = operations();
            operations.flush_results[lun] = error;

            assert_eq!(close(&mut operations), error);
            assert_eq!(operations.calls.last(), Some(&Call::Close));
        }
    }

    #[test]
    fn transport_close_failure_is_returned_after_flushes() {
        let mut operations = operations();
        operations.close_result = -303;

        assert_eq!(close(&mut operations), -303);
        assert_eq!(
            operations.calls,
            [Call::Flush(0), Call::Flush(2), Call::Close]
        );
    }

    #[test]
    fn first_flush_failure_is_preserved_when_later_close_also_fails() {
        let mut operations = operations();
        operations.flush_results[0] = -101;
        operations.close_result = -303;

        assert_eq!(close(&mut operations), -101);
        assert_eq!(
            operations.calls,
            [Call::Flush(0), Call::Flush(2), Call::Close]
        );
    }

    #[test]
    fn handle_without_mounted_luns_still_closes_transport() {
        let mut operations = operations();
        operations.mounted = [false; 4];

        assert_eq!(close(&mut operations), 0);
        assert_eq!(operations.calls, [Call::Close]);
    }

    #[test]
    fn close_operations_report_luns_and_run_requested_actions() {
        let mut operations = operations();

        assert_eq!(operations.max_lun(), 4);
        assert!(operations.lun_is_mounted(0));
        assert!(!operations.lun_is_mounted(1));
        assert_eq!(operations.flush_lun(0), 0);
        assert_eq!(operations.close_transport(), 0);
        assert_eq!(operations.calls, [Call::Flush(0), Call::Close]);
    }
}

pub mod bulk;
pub mod deinitialize;
