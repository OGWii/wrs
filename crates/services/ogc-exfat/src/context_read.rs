use crate::Error;

#[repr(align(32))]
pub(crate) struct Aligned(pub(crate) [u8; 4096]);

pub(crate) fn read_bounded(
    lba: u64,
    out: &mut [u8],
    sectors: u64,
    sector_size: usize,
    scratch: &mut Aligned,
    mut read: impl FnMut(u32, u16, &mut [u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    if !matches!(sector_size, 512 | 1024 | 2048 | 4096)
        || out.is_empty()
        || out.len() > 4096
        || !out.len().is_multiple_of(sector_size)
    {
        return Err(Error::Io);
    }
    let count = out.len() / sector_size;
    if lba
        .checked_add(count as u64)
        .is_none_or(|end| end > sectors)
    {
        return Err(Error::Io);
    }
    let first = u32::try_from(lba).map_err(|_| Error::Io)?;
    let count = u16::try_from(count).map_err(|_| Error::Io)?;
    read(first, count, &mut scratch.0[..out.len()])?;
    out.copy_from_slice(&scratch.0[..out.len()]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_out_of_range_before_reading() {
        let mut calls = 0;
        let result = read_bounded(
            9,
            &mut [0; 1024],
            10,
            512,
            &mut Aligned([0; 4096]),
            |_, _, _| {
                calls += 1;
                Ok(())
            },
        );
        assert_eq!(result, Err(Error::Io));
        assert_eq!(calls, 0);
    }

    #[test]
    fn geometry_and_failed_reads_preserve_output() {
        for sector_size in [512, 4096] {
            let mut output = alloc::vec![0xa5; sector_size];
            let mut seen = None;
            assert_eq!(
                read_bounded(
                    3,
                    &mut output,
                    4,
                    sector_size,
                    &mut Aligned([0; 4096]),
                    |first, count, buffer| {
                        seen = Some((first, count, buffer.len(), buffer.as_ptr() as usize % 32));
                        buffer.fill(0x7f);
                        Err(Error::Io)
                    }
                ),
                Err(Error::Io)
            );
            assert_eq!(seen, Some((3, 1, sector_size, 0)));
            assert!(output.iter().all(|byte| *byte == 0xa5));
        }
    }
    #[test]
    fn reads_copy_the_selected_sector() {
        let mut output = [0u8; 512];
        read_bounded(
            9,
            &mut output,
            10,
            512,
            &mut Aligned([0; 4096]),
            |first, count, buffer| {
                assert_eq!((first, count), (9, 1));
                buffer.fill(0x42);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(output, [0x42; 512]);
    }
}
