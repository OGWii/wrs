//! Sector transfer accounting shared by FAT read and write operations.
//!
//! A failure before any transfer is returned. A failure after a completed
//! prefix returns that prefix's byte count and preserves the terminal error
//! for raw devoptab callbacks. Typed callers can use the completed byte count.
pub fn transfer<E>(
    length: usize,
    invalid: E,
    partial_error: &mut Option<E>,
    mut step: impl FnMut(usize) -> Result<usize, E>,
) -> Result<usize, E> {
    *partial_error = None;
    let mut completed = 0;
    while completed < length {
        let count = match step(completed) {
            Ok(count) => count,
            Err(error) => {
                return if completed == 0 {
                    Err(error)
                } else {
                    *partial_error = Some(error);
                    Ok(completed)
                };
            }
        };
        if count == 0 || count > length - completed {
            return Err(invalid);
        }
        completed += count;
    }
    Ok(completed)
}

/// File replacement callers cannot silently retry or accept a failed prefix.
pub(crate) fn require_no_partial_error<E>(
    completed: usize,
    partial_error: Option<E>,
) -> Result<usize, E> {
    partial_error.map_or(Ok(completed), Err)
}

const READ_DMA_BYTES: usize = 4096;

#[repr(align(32))]
struct ReadDma([u8; READ_DMA_BYTES]);

/// Synchronous batch scratch never aliases the caller, including failed DMA.
pub(crate) struct ReadBatch {
    dma: ReadDma,
    single_sector_only: bool,
}

impl ReadBatch {
    pub(crate) fn new(single_sector_only: bool) -> Self {
        Self {
            dma: ReadDma([0; READ_DMA_BYTES]),
            single_sector_only,
        }
    }

    pub(crate) fn read<E>(
        &mut self,
        output: &mut [u8],
        sector_offset: usize,
        sector_bytes: usize,
        sectors_left: usize,
        mut read: impl FnMut(usize, &mut [u8]) -> Result<(), E>,
        retry_single: impl FnOnce(&E) -> bool,
    ) -> Result<usize, E> {
        let mut count = 1;
        if sector_offset == 0 && !self.single_sector_only {
            count = (output.len() / sector_bytes)
                .min(sectors_left)
                .min(READ_DMA_BYTES / sector_bytes)
                .max(1);
        }
        if let Err(error) = read(count, &mut self.dma.0[..count * sector_bytes]) {
            if count == 1 || !retry_single(&error) {
                return Err(error);
            }
            // A failed batch reports no valid prefix. Recover it with single
            // reads and don't repeatedly attempt the same unsupported batch.
            self.single_sector_only = true;
            count = 1;
            read(count, &mut self.dma.0[..sector_bytes])?;
        }
        let copied = output.len().min(count * sector_bytes - sector_offset);
        output[..copied].copy_from_slice(&self.dma.0[sector_offset..sector_offset + copied]);
        Ok(copied)
    }
}

/// Clear dirty state only after metadata and transport operations complete.
pub fn flush<E>(
    dirty: &mut u32,
    online: impl FnOnce() -> Result<(), E>,
    metadata: impl FnOnce() -> Result<(), E>,
    transport: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    online()?;
    if *dirty != 0 {
        metadata()?;
    }
    transport()?;
    *dirty = 0;
    Ok(())
}

/// Always release ownership after a close attempt, preserving the flush error.
pub fn close<T, E>(
    state: &mut T,
    flush: impl FnOnce(&mut T) -> Result<(), E>,
    release: impl FnOnce(&mut T),
) -> Result<(), E> {
    let result = flush(state);
    release(state);
    result
}

/// Keep a new start cluster pending in metadata even if a later operation fails.
pub fn allocation<T, E>(
    start: &mut u32,
    dirty: &mut u32,
    operation: impl FnOnce(&mut u32) -> Result<T, E>,
) -> Result<T, E> {
    let previous = *start;
    let result = operation(start);
    if *start != previous {
        *dirty = 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{allocation, close, flush, transfer};
    #[test]
    fn checked_write_preserves_first_transport_error_after_a_prefix() {
        let mut terminal = None;
        let written = transfer(8, -1, &mut terminal, |at| {
            if at == 0 { Ok(4) } else { Err(-103) }
        })
        .unwrap();
        assert_eq!(written, 4);
        assert_eq!(
            super::require_no_partial_error(written, terminal),
            Err(-103)
        );
        assert_eq!(super::require_no_partial_error(8, None::<i32>), Ok(8));
    }

    #[test]
    fn batched_read_counts_clusters_and_partial_edges() {
        extern crate alloc;
        let mut calls = alloc::vec::Vec::new();
        let mut dma = super::ReadBatch::new(false);
        let mut out = [0; 17 * 512];
        let mut cursor = 1;
        assert_eq!(
            transfer(out.len(), -1, &mut None, |done| {
                let logical = cursor / 512;
                let (lba, left) = if logical < 10 {
                    (30 + logical, 10 - logical)
                } else {
                    (77 + logical - 10, 20 - logical)
                };
                let n = dma.read(
                    &mut out[done..],
                    cursor % 512,
                    512,
                    left,
                    |count, dst| {
                        assert_eq!(dst.as_ptr() as usize % 32, 0);
                        calls.push((lba, count));
                        for (i, block) in dst.chunks_exact_mut(512).enumerate() {
                            block.fill((lba + i) as u8);
                        }
                        Ok(())
                    },
                    |_: &i32| false,
                )?;
                cursor += n;
                Ok(n)
            }),
            Ok(out.len())
        );
        assert_eq!(calls, [(30, 1), (31, 8), (39, 1), (77, 7), (84, 1)]);
        for (i, &byte) in out.iter().enumerate() {
            let sector = (i + 1) / 512;
            assert_eq!(
                byte,
                if sector < 10 {
                    (30 + sector) as u8
                } else {
                    (77 + sector - 10) as u8
                }
            );
        }
    }

    #[test]
    fn single_sector_mode_never_accepts_data_from_a_silent_bad_batch() {
        let mut out = [0u8; 8 * 512];
        let mut batch = super::ReadBatch::new(true);
        let mut lba = 1u8;
        let count = transfer(out.len(), -1, &mut None, |done| {
            let n = batch.read(
                &mut out[done..],
                0,
                512,
                8 - done / 512,
                |count, dst| {
                    // An affected device can return success for a bad batch.
                    dst.fill(if count == 1 { lba } else { 0xff });
                    Ok::<(), i32>(())
                },
                |_| false,
            )?;
            lba += 1;
            Ok(n)
        });
        assert_eq!(count, Ok(out.len()));
        for (index, sector) in out.chunks_exact(512).enumerate() {
            assert!(sector.iter().all(|&b| b == (index + 1) as u8));
        }
    }

    #[test]
    fn failed_batch_falls_back_without_exposing_failed_dma() {
        extern crate alloc;
        let mut calls = alloc::vec::Vec::new();
        let mut dma = super::ReadBatch::new(false);
        let mut out = [0xcc; 4096];
        let mut error = None;
        assert_eq!(
            transfer(out.len(), -1, &mut error, |done| {
                dma.read(
                    &mut out[done..],
                    0,
                    512,
                    8 - done / 512,
                    |count, dst| {
                        calls.push(count);
                        dst.fill(0xa5);
                        if count > 1 || done >= 1024 {
                            Err(-1)
                        } else {
                            Ok(())
                        }
                    },
                    |e| *e == -1,
                )
            }),
            Ok(1024)
        );
        assert_eq!(error, Some(-1));
        assert_eq!(calls, [8, 1, 1, 1]);
        assert!(out[..1024].iter().all(|&byte| byte == 0xa5));
        assert!(out[1024..].iter().all(|&byte| byte == 0xcc));
        let mut dma = super::ReadBatch::new(false);
        let mut attempts = 0;
        assert_eq!(
            dma.read(
                &mut out[1024..],
                0,
                512,
                6,
                |_, dst| {
                    attempts += 1;
                    dst.fill(0xb6);
                    Err(-2)
                },
                |e| *e == -1
            ),
            Err(-2)
        );
        assert_eq!(attempts, 1);
        assert!(out[1024..].iter().all(|&byte| byte == 0xcc));
    }

    #[test]
    fn read_failure_returns_only_completed_bytes_and_cursor() {
        // Explicit controlled medium. The production FAT loop uses this same engine.
        let persisted = [10, 20, 30, 40, 50, 60];
        let mut output = [0xcc; 6];
        let mut cursor = 0;
        let mut partial = None;
        let result = transfer(6, "invalid", &mut partial, |done| {
            if done == 4 {
                return Err("media removed");
            }
            output[done..done + 2].copy_from_slice(&persisted[cursor..cursor + 2]);
            cursor += 2;
            Ok(2)
        });
        assert_eq!(result, Ok(4));
        assert_eq!(partial, Some("media removed"));
        assert_eq!(cursor, 4);
        assert_eq!(output, [10, 20, 30, 40, 0xcc, 0xcc]);
        assert_eq!(
            transfer(2, "invalid", &mut None, |_| Err("media removed")),
            Err("media removed")
        );
    }
    #[test]
    fn write_failure_preserves_completed_bytes_after_medium_reload() {
        let input = [1, 2, 3, 4, 5, 6];
        let mut persisted = [0; 6];
        let mut cursor = 0;
        let mut partial = None;
        let result = transfer(6, "invalid", &mut partial, |done| {
            if done == 4 {
                return Err("write failed");
            }
            persisted[cursor..cursor + 2].copy_from_slice(&input[done..done + 2]);
            cursor += 2;
            Ok(2)
        });
        assert_eq!(result, Ok(4));
        assert_eq!(partial, Some("write failed"));
        assert_eq!(cursor, 4);
        let reopened_medium = persisted;
        assert_eq!(reopened_medium, [1, 2, 3, 4, 0, 0]);
    }
    #[test]
    fn first_failure_does_not_become_success() {
        assert_eq!(
            transfer(4, "invalid", &mut None, |_| Err("transport error")),
            Err("transport error")
        );
    }
    #[test]
    fn rejects_zero_and_excessive_transfer_counts() {
        assert_eq!(transfer(4, "invalid", &mut None, |_| Ok(0)), Err("invalid"));
        assert_eq!(transfer(4, "invalid", &mut None, |_| Ok(5)), Err("invalid"));
    }
    #[test]
    fn empty_io_does_not_use_the_transport() {
        assert_eq!(
            transfer(0, "invalid", &mut None, |_| panic!("unexpected transfer")),
            Ok(0)
        );
    }

    #[test]
    fn successful_and_first_failed_transfers_clear_prior_partial_error() {
        let mut partial = Some("stale");
        assert_eq!(transfer(4, "invalid", &mut partial, |_| Ok(4)), Ok(4));
        assert_eq!(partial, None);
        partial = Some("stale");
        assert_eq!(
            transfer(4, "invalid", &mut partial, |_| Err("first")),
            Err("first")
        );
        assert_eq!(partial, None);
    }

    #[test]
    fn clean_file_still_reports_transport_flush_failure() {
        let mut dirty = 0;
        let result = flush(
            &mut dirty,
            || Ok(()),
            || panic!("clean metadata"),
            || Err("flush failed"),
        );
        assert_eq!(result, Err("flush failed"));
        assert_eq!(dirty, 0);
    }

    #[test]
    fn metadata_failure_preserves_dirty_state_and_stops_transport() {
        let mut dirty = 1;
        let result = flush(
            &mut dirty,
            || Ok(()),
            || Err("metadata failed"),
            || panic!("unexpected transport"),
        );
        assert_eq!(result, Err("metadata failed"));
        assert_eq!(dirty, 1);
    }

    #[test]
    fn transport_failure_preserves_dirty_state_for_retry() {
        let mut dirty = 1;
        let mut persisted = [0u8; 4];
        let result = flush(
            &mut dirty,
            || Ok(()),
            || {
                persisted.copy_from_slice(&[7, 8, 9, 10]);
                Ok(())
            },
            || Err("flush failed"),
        );
        assert_eq!(result, Err("flush failed"));
        assert_eq!(dirty, 1);
        assert_eq!(persisted, [7, 8, 9, 10]);
        assert_eq!(
            flush(&mut dirty, || Ok(()), || Ok::<_, &str>(()), || Ok(())),
            Ok(())
        );
        assert_eq!(dirty, 0);
    }

    #[test]
    fn new_allocation_is_not_lost_after_a_later_failure() {
        let mut start = 0;
        let mut dirty = 0;
        let result = allocation(&mut start, &mut dirty, |start| {
            *start = 7;
            Err::<(), _>("later cluster operation failed")
        });
        assert_eq!(result, Err("later cluster operation failed"));
        assert_eq!(start, 7);
        assert_eq!(dirty, 1);
        let mut stored_start = [0; 4];
        assert_eq!(
            flush(
                &mut dirty,
                || Ok(()),
                || {
                    stored_start = start.to_le_bytes();
                    Ok::<_, &str>(())
                },
                || Ok(())
            ),
            Ok(())
        );
        assert_eq!(stored_start, [7, 0, 0, 0]);
    }

    #[test]
    fn failed_allocation_without_a_state_change_preserves_metadata() {
        let mut start = 0;
        let mut dirty = 0;
        assert_eq!(
            allocation(&mut start, &mut dirty, |_| Err::<(), _>("no space")),
            Err("no space")
        );
        assert_eq!(start, 0);
        assert_eq!(dirty, 0);
    }

    #[test]
    fn readonly_flush_preserves_metadata_and_clean_state() {
        // Explicit controlled metadata sector. Clean/read-only files must not
        // set the archive bit or rewrite their stored size/start cluster.
        let mut dirty = 0;
        let stored = [1, 2, 3, 4];
        let mut committed = None;
        assert_eq!(
            flush(
                &mut dirty,
                || Ok::<_, &str>(()),
                || panic!("read-only metadata write"),
                || {
                    committed = Some(stored);
                    Ok(())
                },
            ),
            Ok(())
        );
        assert_eq!(committed, Some([1, 2, 3, 4]));
        assert_eq!(stored, [1, 2, 3, 4]);
        assert_eq!(dirty, 0);
    }

    #[test]
    fn offline_flush_preserves_clean_and_dirty_state_without_writes() {
        for initial in [0, 1] {
            let mut dirty = initial;
            assert_eq!(
                flush(
                    &mut dirty,
                    || Err("device offline"),
                    || panic!("offline metadata write"),
                    || panic!("offline USB flush"),
                ),
                Err("device offline")
            );
            assert_eq!(dirty, initial);
        }
    }

    #[test]
    fn clean_usb_disconnection_does_not_dirty_metadata() {
        let mut dirty = 0;
        assert_eq!(
            flush(
                &mut dirty,
                || Ok(()),
                || panic!("clean metadata write"),
                || Err("USB disconnected"),
            ),
            Err("USB disconnected")
        );
        assert_eq!(dirty, 0);
    }

    #[test]
    fn successful_metadata_flush_survives_reload_and_skips_repeat_writes() {
        let mut dirty = 1;
        let mut sector = [0; 4];
        let mut committed = None;
        assert_eq!(
            flush(
                &mut dirty,
                || Ok::<_, &str>(()),
                || {
                    sector = [7, 8, 9, 10];
                    Ok(())
                },
                || Ok(()),
            ),
            Ok(())
        );
        assert_eq!(dirty, 0);
        assert_eq!(
            flush(
                &mut dirty,
                || Ok::<_, &str>(()),
                || panic!("repeat metadata write"),
                || {
                    committed = Some(sector);
                    Ok(())
                },
            ),
            Ok(())
        );
        let reopened = committed.unwrap();
        assert_eq!(reopened, [7, 8, 9, 10]);
        assert_eq!(dirty, 0);
    }

    #[test]
    fn close_releases_ownership_after_success_and_flush_failures() {
        struct State {
            dirty: u32,
            active: bool,
            released: u32,
        }
        for failure in [None, Some("offline"), Some("metadata"), Some("USB")] {
            let mut state = State {
                dirty: 1,
                active: true,
                released: 0,
            };
            let mut stored = [0; 4];
            let result = close(
                &mut state,
                |state| {
                    flush(
                        &mut state.dirty,
                        || {
                            if failure == Some("offline") {
                                Err("offline")
                            } else {
                                Ok(())
                            }
                        },
                        || {
                            if failure == Some("metadata") {
                                Err("metadata")
                            } else {
                                stored = [7, 8, 9, 10];
                                Ok(())
                            }
                        },
                        || {
                            if failure == Some("USB") {
                                Err("USB")
                            } else {
                                Ok(())
                            }
                        },
                    )
                },
                |state| {
                    state.active = false;
                    state.released += 1;
                },
            );
            assert_eq!(result, failure.map_or(Ok(()), Err));
            assert!(!state.active);
            assert_eq!(state.released, 1);
            assert_eq!(state.dirty, u32::from(failure.is_some()));
            let reopened = stored;
            assert_eq!(
                reopened,
                if matches!(failure, Some("offline" | "metadata")) {
                    [0; 4]
                } else {
                    [7, 8, 9, 10]
                }
            );
        }
    }

    #[test]
    fn readonly_close_flushes_transport_and_releases_after_disconnection() {
        for disconnected in [false, true] {
            let mut dirty = 0;
            let mut released = false;
            let result = close(
                &mut dirty,
                |dirty| {
                    flush(
                        dirty,
                        || Ok(()),
                        || panic!("read-only close metadata write"),
                        || {
                            if disconnected {
                                Err("USB disconnected")
                            } else {
                                Ok(())
                            }
                        },
                    )
                },
                |_| released = true,
            );
            assert_eq!(
                result,
                if disconnected {
                    Err("USB disconnected")
                } else {
                    Ok(())
                }
            );
            assert!(released);
            assert_eq!(dirty, 0);
        }
    }
}
