//! IOS accepts one data buffer per TCP operation. Stage only a bounded prefix
//! so that a short transfer, an error or a timeout never starts another call.
use crate::io::{self, IoSlice, IoSliceMut};

// Limit temporary stack use on Wii worker threads. Single slices and large
// first slices already permit a bulk transfer without any extra copy.
const CAPACITY: usize = 512;

fn checked(count: usize, limit: usize) -> io::Result<usize> {
    if count > limit {
        Err(io::ErrorKind::InvalidData.into())
    } else {
        Ok(count)
    }
}

pub(super) fn read(
    buffers: &mut [IoSliceMut<'_>],
    receive: impl FnOnce(&mut [u8]) -> io::Result<usize>,
) -> io::Result<usize> {
    let Some(start) = buffers.iter().position(|b| !b.is_empty()) else {
        return Ok(0);
    };
    let buffers = &mut buffers[start..];
    if buffers[0].len() >= CAPACITY || buffers[1..].iter().all(|b| b.is_empty()) {
        return checked(receive(&mut buffers[0])?, buffers[0].len());
    }
    let mut capacity = 0;
    for buffer in buffers.iter() {
        capacity += buffer.len().min(CAPACITY - capacity);
        if capacity == CAPACITY {
            break;
        }
    }
    let mut bytes = [0; CAPACITY];
    let count = checked(receive(&mut bytes[..capacity])?, capacity)?;
    let mut pending = &bytes[..count];
    for buffer in buffers {
        if pending.is_empty() {
            break;
        }
        let n = pending.len().min(buffer.len());
        buffer[..n].copy_from_slice(&pending[..n]);
        pending = &pending[n..];
    }
    Ok(count)
}

pub(super) fn write(
    buffers: &[IoSlice<'_>],
    send: impl FnOnce(&[u8]) -> io::Result<usize>,
) -> io::Result<usize> {
    let Some(start) = buffers.iter().position(|b| !b.is_empty()) else {
        return Ok(0);
    };
    let buffers = &buffers[start..];
    if buffers[0].len() >= CAPACITY || buffers[1..].iter().all(|b| b.is_empty()) {
        return checked(send(&buffers[0])?, buffers[0].len());
    }
    let mut bytes = [0; CAPACITY];
    let mut used = 0;
    for buffer in buffers {
        let n = buffer.len().min(CAPACITY - used);
        bytes[used..used + n].copy_from_slice(&buffer[..n]);
        used += n;
        if used == CAPACITY {
            break;
        }
    }
    checked(send(&bytes[..used])?, used)
}
