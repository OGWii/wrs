//! Stage IOS poll descriptors and publish them only on success.
use alloc::vec::Vec;

#[repr(C)]
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq)]
pub struct PollSd {
    pub socket: i32,
    pub events: u32,
    pub revents: u32,
}

pub(crate) fn poll_descriptors(
    descriptors: &mut [PollSd],
    submit: impl FnOnce(&mut [PollSd]) -> i32,
) -> i32 {
    // The development reporter polls a single socket before the app heap
    // exists. Keep that case on the stack and preserve the multi-poll path.
    let mut single = [PollSd::default(); 1];
    let mut heap = Vec::new();
    let pending = if descriptors.len() == 1 {
        single.copy_from_slice(descriptors);
        &mut single[..]
    } else {
        heap.extend_from_slice(descriptors);
        heap.as_mut_slice()
    };
    let result = submit(pending);
    if result >= 0 {
        descriptors.copy_from_slice(pending);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poll_failure_does_not_publish_mutated_descriptors() {
        let original = PollSd {
            socket: 4,
            events: 8,
            revents: 0,
        };
        let mut descriptors = [original];
        let result = poll_descriptors(&mut descriptors, |pending| {
            assert_eq!(pending, &[original]);
            pending[0].revents = 8;
            -6
        });
        assert_eq!(result, -6);
        assert_eq!(descriptors, [original]);
    }

    #[test]
    fn poll_success_copies_back_one_and_multiple_descriptors_in_order() {
        for count in [1, 3] {
            let mut descriptors = [
                PollSd {
                    socket: 4,
                    events: 8,
                    revents: 0,
                },
                PollSd {
                    socket: 2,
                    events: 2,
                    revents: 0,
                },
                PollSd {
                    socket: 5,
                    events: 4,
                    revents: 0,
                },
            ];
            let original = descriptors;
            let result = poll_descriptors(&mut descriptors[..count], |pending| {
                assert_eq!(pending, &original[..count]);
                for item in pending {
                    item.revents = item.events;
                }
                count as i32
            });
            assert_eq!(result, count as i32);
            for (index, item) in descriptors.into_iter().enumerate() {
                assert_eq!(
                    (item.socket, item.events),
                    (original[index].socket, original[index].events)
                );
                assert_eq!(item.revents, if index < count { item.events } else { 0 });
            }
        }
    }
}
