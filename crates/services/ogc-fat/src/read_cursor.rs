//! Per-open read cursor. The FAT chain remains the source of truth.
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
}
