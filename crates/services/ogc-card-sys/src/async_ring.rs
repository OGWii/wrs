// CARD has one async worker. Only that worker can return a popped request.
pub(super) const SUBMISSION_LIMIT: usize = 16;
pub(super) const STORAGE_CAPACITY: usize = SUBMISSION_LIMIT + 1;

pub(super) struct AsyncRing<T> {
    entries: [T; STORAGE_CAPACITY],
    head: usize,
    len: usize,
}

impl<T: Copy> AsyncRing<T> {
    pub(super) const fn new(empty: T) -> Self {
        Self {
            entries: [empty; STORAGE_CAPACITY],
            head: 0,
            len: 0,
        }
    }

    pub(super) fn can_admit(&self) -> bool {
        self.len < SUBMISSION_LIMIT
    }

    pub(super) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(super) fn push_admitted(&mut self, request: T) {
        debug_assert!(self.can_admit());
        self.push(request);
    }

    // Returning the one request currently owned by the worker is not a
    // public submission. It retains the reservation already accepted.
    pub(super) fn return_retry(&mut self, request: T) {
        debug_assert!(self.len < STORAGE_CAPACITY);
        self.push(request);
    }

    fn push(&mut self, request: T) {
        self.entries[(self.head + self.len) % STORAGE_CAPACITY] = request;
        self.len += 1;
    }

    pub(super) fn pop(&mut self, empty: T) -> Option<T> {
        if self.is_empty() {
            return None;
        }
        let request = core::mem::replace(&mut self.entries[self.head], empty);
        self.head = (self.head + 1) % STORAGE_CAPACITY;
        self.len -= 1;
        Some(request)
    }

    // Partition in place. Rotation at most once through the current queue
    // preserves FIFO order and visits every original request exactly once.
    pub(super) fn remove_if(&mut self, empty: T, mut remove: impl FnMut(T) -> bool) {
        for _ in 0..self.len {
            let Some(request) = self.pop(empty) else {
                break;
            };
            if !remove(request) {
                self.push(request);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: usize = usize::MAX;

    #[test]
    fn public_refill_cannot_displace_accepted_popped_retry() {
        let mut queue = AsyncRing::new(EMPTY);
        for request in 0..SUBMISSION_LIMIT {
            assert!(queue.can_admit());
            queue.push_admitted(request);
        }
        assert_eq!(SUBMISSION_LIMIT, 16);
        assert!(!queue.can_admit());
        let retry = queue.pop(EMPTY).unwrap();
        assert!(queue.can_admit());
        queue.push_admitted(SUBMISSION_LIMIT);
        assert!(!queue.can_admit());
        queue.return_retry(retry);
        assert!(!queue.can_admit());
        for expected in 1..=SUBMISSION_LIMIT {
            assert_eq!(queue.pop(EMPTY), Some(expected));
        }
        assert_eq!(queue.pop(EMPTY), Some(retry));
        assert_eq!(queue.pop(EMPTY), None);
    }

    #[test]
    fn detach_partition_then_stop_drains_each_owner_once() {
        let mut queue = AsyncRing::new(EMPTY);
        for request in 0..SUBMISSION_LIMIT {
            queue.push_admitted(request);
        }
        let retry = queue.pop(EMPTY).unwrap();
        queue.push_admitted(SUBMISSION_LIMIT);
        queue.return_retry(retry);
        let mut retirements = [0; STORAGE_CAPACITY];
        queue.remove_if(EMPTY, |request| {
            if request % 2 == 0 && request != retry {
                retirements[request] += 1;
                return true;
            }
            false
        });
        for request in (1..SUBMISSION_LIMIT).step_by(2).chain([retry]) {
            assert_eq!(queue.pop(EMPTY), Some(request));
            retirements[request] += 1;
        }
        assert_eq!(queue.pop(EMPTY), None);
        assert_eq!(retirements, [1; STORAGE_CAPACITY]);
    }
}
