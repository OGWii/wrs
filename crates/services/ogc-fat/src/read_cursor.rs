//! Per-open sequential FAT cursor. The FAT chain remains the source of truth.
#[repr(C)]
#[derive(Default)]
pub(crate) struct ReadCursor {
    index: u32,
    cluster: u32,
}

impl ReadCursor {
    /// Walk forward from the last resolved cluster, or restart on a backward
    /// seek. The caller checks the full index against the volume's cluster
    /// limit before passing even a shortened distance into its walker.
    pub(crate) fn resolve<E>(
        &mut self,
        first_cluster: u32,
        index: u32,
        walk: impl FnOnce(u32, u32) -> Result<u32, E>,
    ) -> Result<u32, E> {
        let (start, skip) = if self.cluster != 0 && self.index <= index {
            (self.cluster, index - self.index)
        } else {
            (first_cluster, index)
        };
        let cluster = walk(start, skip)?;
        *self = Self { index, cluster };
        Ok(cluster)
    }

    /// Allocate the start separately so a later allocation error cannot
    /// lose the directory entry's ownership of the first cluster.
    pub(crate) fn resolve_writable<E>(
        &mut self,
        first: &mut u32,
        index: u32,
        mut walk: impl FnMut(&mut u32, u32) -> Result<u32, E>,
    ) -> Result<u32, E> {
        if *first == 0 {
            walk(first, 0)?;
        }
        self.resolve(*first, index, |mut anchor, distance| {
            walk(&mut anchor, distance)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmented_sequential_reads_walk_one_link_at_a_time_and_seek_back() {
        let mut cursor = ReadCursor::default();
        let mut arguments = alloc::vec::Vec::new();
        let walk = |cluster, skip| {
            arguments.push((cluster, skip));
            let chain = [2, 11, 5, 20];
            let start = chain.iter().position(|&value| value == cluster).unwrap();
            Ok::<_, ()>(chain[start + skip as usize])
        };
        let mut walk = walk;
        for (index, expected) in [(0, 2), (0, 2), (1, 11), (2, 5), (1, 11), (3, 20)] {
            assert_eq!(cursor.resolve(2, index, &mut walk), Ok(expected));
        }
        assert_eq!(
            arguments,
            [(2, 0), (2, 0), (2, 1), (11, 1), (2, 1), (11, 2)]
        );
    }

    #[test]
    fn failed_walk_does_not_replace_the_last_valid_cluster() {
        let mut cursor = ReadCursor::default();
        assert_eq!(cursor.resolve(2, 5, |_, _| Ok::<_, ()>(14)), Ok(14));
        assert_eq!(cursor.resolve(2, 6, |_, _| Err::<u32, _>(-7)), Err(-7));
        assert_eq!(
            cursor.resolve(2, 6, |start, skip| {
                assert_eq!((start, skip), (14, 1));
                Ok::<_, ()>(6)
            }),
            Ok(6)
        );
    }
    #[test]
    fn sequential_writes_keep_the_root_and_continue_from_the_previous_cluster() {
        let mut cursor = ReadCursor::default();
        let mut first = 0;
        let mut calls = alloc::vec::Vec::new();
        let mut walk = |start: &mut u32, distance: u32| {
            calls.push((*start, distance));
            if *start == 0 {
                *start = 2;
            }
            let chain = [2, 11, 5, 20];
            let from = chain.iter().position(|value| value == start).unwrap();
            Ok::<_, ()>(chain[from + distance as usize])
        };
        for (index, expected) in [(0, 2), (0, 2), (1, 11), (2, 5), (1, 11), (3, 20)] {
            assert_eq!(
                cursor.resolve_writable(&mut first, index, &mut walk),
                Ok(expected)
            );
            assert_eq!(first, 2);
        }
        assert_eq!(
            calls,
            [(0, 0), (2, 0), (2, 0), (2, 1), (11, 1), (2, 1), (11, 2)]
        );
    }

    #[test]
    fn failure_after_allocating_the_root_preserves_the_start_for_cleanup() {
        let mut cursor = ReadCursor::default();
        let mut first = 0;
        let attempt = cursor.resolve_writable(&mut first, 3, |start, distance| {
            if *start == 0 {
                *start = 17;
                Ok(17)
            } else {
                assert_eq!((*start, distance), (17, 3));
                Err("media removed")
            }
        });
        assert_eq!(attempt, Err("media removed"));
        assert_eq!(first, 17);
        assert_eq!(
            cursor.resolve_writable(&mut first, 0, |start, distance| {
                assert_eq!((*start, distance), (17, 0));
                Ok::<_, ()>(17)
            }),
            Ok(17)
        );
    }
}
