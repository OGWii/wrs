//! Synchronous stock ES import for ordinary Wii channels.
//!
//! The caller must own the initialized ES service exclusively, authorize and
//! revalidate the package and target, check reusable shared contents and
//! available space, and independently read back ticket, title and content.
//! This API does not establish trust or override IOS policy. Never infer
//! rollback from cancellation. No destructor issues implicit IOS writes.

extern crate alloc;
#[cfg(target_arch = "powerpc")]
use crate::sys::{ES_EINVAL, ES_ENOMEM};
use alloc::vec::Vec;
#[cfg(target_arch = "powerpc")]
use core::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_arch = "powerpc")]
pub(crate) static RESERVED: AtomicBool = AtomicBool::new(false);

// Test build: rustc --edition=2024 --test src/import.rs. These are the
// published libogc error numbers, not a host IOS implementation.
#[cfg(all(test, not(target_arch = "powerpc")))]
use tests::{ES_EINVAL, ES_ENOMEM};

const CHUNK: usize = 0x4000;
const ALIGNMENT: usize = 32;

struct Aligned {
    storage: Vec<u8>,
    start: usize,
    len: usize,
}

impl Aligned {
    fn new(len: usize) -> Result<Self, i32> {
        let capacity = len.checked_add(ALIGNMENT - 1).ok_or(ES_EINVAL)?;
        let mut storage = Vec::<u8>::new();
        storage.try_reserve_exact(capacity).map_err(|_| ES_ENOMEM)?;
        storage.resize(capacity, 0);
        let start = storage.as_ptr().align_offset(ALIGNMENT);
        if start >= ALIGNMENT {
            return Err(ES_EINVAL);
        }
        Ok(Self {
            storage,
            start,
            len,
        })
    }

    fn copy(bytes: &[u8]) -> Result<Self, i32> {
        let mut buffer = Self::new(bytes.len())?;
        buffer.write(bytes)?;
        Ok(buffer)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<&[u8], i32> {
        if bytes.len() > self.len {
            return Err(ES_EINVAL);
        }
        let target = &mut self.storage[self.start..self.start + bytes.len()];
        target.copy_from_slice(bytes);
        Ok(target)
    }

    fn bytes(&self) -> &[u8] {
        &self.storage[self.start..self.start + self.len]
    }
}

enum Request<'a> {
    Ticket(&'a [u8], &'a [u8], &'a [u8]),
    Title(&'a [u8], &'a [u8], &'a [u8]),
    Start(u64, u32),
    Data(i32, &'a [u8]),
    End(u32),
    Commit,
    Cancel,
}

#[cfg(target_arch = "powerpc")]
fn stock(request: Request<'_>) -> i32 {
    use crate::sys;
    // SAFETY: private request construction passes only aligned, owned,
    // length-checked slices; u32 lengths are exact on this 32-bit target.
    // The blocking call completes before these buffers can be reused.
    match request {
        Request::Ticket(blob, cert, crl) | Request::Title(blob, cert, crl) => {
            let submit = if matches!(request, Request::Ticket(..)) {
                sys::add_ticket
            } else {
                sys::add_title_start
            };
            let revocations = if crl.is_empty() {
                core::ptr::null()
            } else {
                crl.as_ptr().cast()
            };
            unsafe {
                submit(
                    blob.as_ptr().cast(),
                    blob.len() as u32,
                    cert.as_ptr().cast(),
                    cert.len() as u32,
                    revocations,
                    crl.len() as u32,
                )
            }
        }
        Request::Start(title, id) => sys::add_content_start(title, id),
        Request::Data(fd, bytes) => unsafe {
            sys::add_content_data(fd, bytes.as_ptr(), bytes.len() as u32)
        },
        Request::End(fd) => sys::add_content_finish(fd),
        Request::Commit => sys::add_title_finish(),
        Request::Cancel => sys::add_title_cancel(),
    }
}

#[derive(Clone, Copy)]
struct Content {
    id: u32,
    shared: bool,
    padded: u64,
}

fn field<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N], i32> {
    bytes
        .get(offset..)
        .and_then(|tail| tail.first_chunk())
        .copied()
        .ok_or(ES_EINVAL)
}

// Validate framing, never interpret a nonzero field as a trust decision.
fn payload(blob: &[u8]) -> Result<&[u8], i32> {
    let (sig_len, start) = match u32::from_be_bytes(field(blob, 0)?) {
        0x10000 => (512, 0x240),
        0x10001 => (256, 0x140),
        0x10002 => (60, 0x80),
        _ => return Err(ES_EINVAL),
    };
    if blob.len() <= start || blob[4..4 + sig_len].iter().all(|&b| b == 0) {
        return Err(ES_EINVAL);
    }
    Ok(&blob[start..])
}

fn validate_chain(mut certs: &[u8]) -> Result<(), i32> {
    if certs.is_empty() {
        return Err(ES_EINVAL);
    }
    while !certs.is_empty() {
        let body = payload(certs)?;
        let size = match u32::from_be_bytes(field(body, 0x40)?) {
            0 => 0x2c0,
            1 => 0x1c0,
            2 => 0x100,
            _ => return Err(ES_EINVAL),
        };
        certs = body.get(size..).ok_or(ES_EINVAL)?;
    }
    Ok(())
}

pub(crate) fn ordinary_channel(title: u64) -> bool {
    title >> 32 == 0x10001
        && !matches!(
            title as u32,
            0 | 0x4841_5858 | 0x4a4f_4449 | 0x4c55_4c5a | 0x4f48_4243 | 0xaf1b_f516
        )
}

fn roster(title: u64, ticket: &[u8], tmd: &[u8]) -> Result<Vec<Content>, i32> {
    let tik = payload(ticket)?;
    let body = payload(tmd)?;
    if !ordinary_channel(title)
        || ticket.len() != 0x2a4
        || tik.len() != 0x164
        || u64::from_be_bytes(field(tik, 0x9c)?) != title
        || u64::from_be_bytes(field(body, 0x4c)?) != title
    {
        return Err(ES_EINVAL);
    }
    let count = usize::from(u16::from_be_bytes(field(body, 0x9e)?));
    if !(1..=512).contains(&count) || body.len() != 0xa4 + count * 36 {
        return Err(ES_EINVAL);
    }
    let mut contents = Vec::<Content>::new();
    contents.try_reserve_exact(count).map_err(|_| ES_ENOMEM)?;
    for record in body[0xa4..].as_chunks::<36>().0 {
        let id = u32::from_be_bytes(field(record, 0)?);
        let kind = u16::from_be_bytes(field(record, 6)?);
        let size = u64::from_be_bytes(field(record, 8)?);
        if size == 0 || !matches!(kind, 1 | 0x4001 | 0x8001) || contents.iter().any(|c| c.id == id)
        {
            return Err(ES_EINVAL);
        }
        contents.push(Content {
            id,
            shared: kind == 0x8001,
            padded: size.checked_next_multiple_of(64).ok_or(ES_EINVAL)?,
        });
    }
    Ok(contents)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Prepared,
    Ticket,
    Title,
    Streaming { fd: i32, remaining: u64 },
    FailedStream,
    CancelOnly,
    Uncertain,
    Closed,
}

/// One non-cloneable, single-use channel import. Only complete an import after
/// all its required content has been streamed. After an IOS error, retain that
/// error and explicitly cancel an already started title. Cancellation cannot
/// undo a separately installed ticket. Do not retry without fresh observation.
#[must_use]
pub struct ChannelImport {
    title: u64,
    ticket: Aligned,
    tmd: Aligned,
    certificates: Aligned,
    crl: Aligned,
    scratch: Aligned,
    contents: Vec<Content>,
    next: usize,
    state: State,
    dispatch: fn(Request<'_>) -> i32,
}

impl ChannelImport {
    /// Preallocate all buffers and check framing before any call to IOS.
    /// Use an empty CRL slice when none is supplied. The process-wide lease
    /// serializes these imports and removals, not raw ES users.
    #[cfg(target_arch = "powerpc")]
    pub fn prepare(
        title: u64,
        ticket: &[u8],
        tmd: &[u8],
        certificates: &[u8],
        crl: &[u8],
    ) -> Result<Self, i32> {
        RESERVED
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| ES_EINVAL)?;
        let result = Self::new(title, ticket, tmd, certificates, crl, stock);
        if result.is_err() {
            RESERVED.store(false, Ordering::Release);
        }
        result
    }

    fn new(
        title: u64,
        ticket: &[u8],
        tmd: &[u8],
        certificates: &[u8],
        crl: &[u8],
        dispatch: fn(Request<'_>) -> i32,
    ) -> Result<Self, i32> {
        let contents = roster(title, ticket, tmd)?;
        validate_chain(certificates)?;
        if !crl.is_empty() {
            payload(crl)?;
        }
        Ok(Self {
            title,
            ticket: Aligned::copy(ticket)?,
            tmd: Aligned::copy(tmd)?,
            certificates: Aligned::copy(certificates)?,
            crl: Aligned::copy(crl)?,
            scratch: Aligned::new(CHUNK)?,
            contents,
            next: 0,
            state: State::Prepared,
            dispatch,
        })
    }

    fn advance(&mut self, status: i32, success: State, failure: State) -> Result<(), i32> {
        if status == 0 {
            self.state = success;
            Ok(())
        } else {
            self.state = failure;
            Err(status)
        }
    }

    /// Submit the original signed ticket. No automatic retry.
    pub fn add_ticket(&mut self) -> Result<(), i32> {
        if self.state != State::Prepared {
            return Err(ES_EINVAL);
        }
        let rc = (self.dispatch)(Request::Ticket(
            self.ticket.bytes(),
            self.certificates.bytes(),
            self.crl.bytes(),
        ));
        self.advance(rc, State::Ticket, State::Uncertain)
    }

    /// Start the matching signed title. Do not cancel another caller's import.
    pub fn start_title(&mut self) -> Result<(), i32> {
        if self.state != State::Ticket {
            return Err(ES_EINVAL);
        }
        let rc = (self.dispatch)(Request::Title(
            self.tmd.bytes(),
            self.certificates.bytes(),
            self.crl.bytes(),
        ));
        self.advance(rc, State::Title, State::Uncertain)
    }

    /// Begin the next content. Only independently verified shared records
    /// may be skipped by the caller. IOS owns the returned content handle.
    pub fn start_content(&mut self, id: u32) -> Result<(), i32> {
        if self.state != State::Title {
            return Err(ES_EINVAL);
        }
        let rest = &self.contents[self.next..];
        let pos = rest.iter().position(|c| c.id == id).ok_or(ES_EINVAL)?;
        if rest[..pos].iter().any(|c| !c.shared) {
            return Err(ES_EINVAL);
        }
        let fd = (self.dispatch)(Request::Start(self.title, id));
        if fd < 0 {
            self.state = State::CancelOnly;
            return Err(fd);
        }
        self.state = State::Streaming {
            fd,
            remaining: rest[pos].padded,
        };
        self.next += pos + 1;
        Ok(())
    }

    /// Submit one encrypted, padded chunk, at most 16 KiB.
    pub fn submit_chunk(&mut self, data: &[u8]) -> Result<(), i32> {
        let State::Streaming { fd, remaining } = self.state else {
            return Err(ES_EINVAL);
        };
        if data.is_empty()
            || !data.len().is_multiple_of(64)
            || data.len() > CHUNK
            || data.len() as u64 > remaining
        {
            return Err(ES_EINVAL);
        }
        let bytes = self.scratch.write(data)?;
        let rc = (self.dispatch)(Request::Data(fd, bytes));
        self.advance(
            rc,
            State::Streaming {
                fd,
                remaining: remaining - data.len() as u64,
            },
            State::FailedStream,
        )
    }

    /// Consume the handle once, only after the full padded payload.
    pub fn finish_content(&mut self) -> Result<(), i32> {
        let State::Streaming { fd, remaining: 0 } = self.state else {
            return Err(ES_EINVAL);
        };
        let rc = (self.dispatch)(Request::End(fd as u32));
        self.advance(rc, State::Title, State::CancelOnly)
    }

    /// Invalidate the local handle only. ES has no independent discard
    /// operation. The caller must still call cancel_title and check its result.
    pub fn discard_content(&mut self) -> Result<(), i32> {
        if !matches!(self.state, State::Streaming { .. } | State::FailedStream) {
            return Err(ES_EINVAL);
        }
        self.state = State::CancelOnly;
        Ok(())
    }

    /// Commit the import. Even success requires independent readback.
    pub fn finish_title(&mut self) -> Result<(), i32> {
        if self.state != State::Title || self.contents[self.next..].iter().any(|c| !c.shared) {
            return Err(ES_EINVAL);
        }
        let rc = (self.dispatch)(Request::Commit);
        self.advance(rc, State::Closed, State::CancelOnly)
    }

    /// Cancel only an import that this session started. Do not infer rollback.
    pub fn cancel_title(&mut self) -> Result<(), i32> {
        if !matches!(
            self.state,
            State::Title | State::Streaming { .. } | State::FailedStream | State::CancelOnly
        ) {
            return Err(ES_EINVAL);
        }
        let rc = (self.dispatch)(Request::Cancel);
        self.advance(rc, State::Closed, State::Uncertain)
    }
}

#[cfg(target_arch = "powerpc")]
impl Drop for ChannelImport {
    fn drop(&mut self) {
        // Fail closed on abandoned or uncertain imports. Never submit a
        // hidden cancel, repeat an IOS call, or silently authorize retry.
        if matches!(self.state, State::Prepared | State::Closed) {
            RESERVED.store(false, Ordering::Release);
        }
    }
}

#[cfg(all(test, not(target_arch = "powerpc")))]
mod tests {
    pub(super) const ES_EINVAL: i32 = -0x1004;
    pub(super) const ES_ENOMEM: i32 = -0x100c;
    use super::*;
    use std::cell::RefCell;

    const TITLE: u64 = 0x0001_0001_5445_5354;
    std::thread_local! {
        static CALLS: RefCell<Vec<u8>> = const {RefCell::new(Vec::new())};
        static FAIL: RefCell<Option<u8>> = const {RefCell::new(None)};
    }

    fn aligned(bytes: &[u8]) {
        assert_eq!(bytes.as_ptr().align_offset(32), 0);
    }

    fn dispatch(request: Request<'_>) -> i32 {
        let op = match request {
            Request::Ticket(ticket, cert, crl) => {
                assert_eq!(ticket.len(), 0x2a4);
                assert_eq!(cert.len(), 0x300);
                assert!(crl.is_empty());
                aligned(ticket);
                aligned(cert);
                1
            }
            Request::Title(tmd, cert, crl) => {
                assert_eq!(tmd.len(), 0x208);
                assert_eq!(cert.len(), 0x300);
                assert!(crl.is_empty());
                aligned(tmd);
                aligned(cert);
                2
            }
            Request::Start(TITLE, 27) => 3,
            Request::Data(37, data) => {
                aligned(data);
                assert_eq!(data, &[0xa5; 64]);
                4
            }
            Request::End(37) => 5,
            Request::Commit => 6,
            Request::Cancel => 7,
            _ => panic!("unrecognized title, content or handle"),
        };
        CALLS.with_borrow_mut(|log| log.push(op));
        if FAIL.with_borrow(|fail| *fail == Some(op)) {
            -1028
        } else if op == 3 {
            37
        } else {
            0
        }
    }

    // Structural vectors only. No real keys or IOS authority.
    fn blobs() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let mut ticket = vec![0u8; 0x2a4];
        let mut tmd = vec![0u8; 0x208];
        let mut cert = vec![0u8; 0x300];
        for bytes in [&mut ticket, &mut tmd, &mut cert] {
            bytes[..5].copy_from_slice(&[0, 1, 0, 1, 1]);
        }
        ticket[0x1dc..0x1e4].copy_from_slice(&TITLE.to_be_bytes());
        tmd[0x18c..0x194].copy_from_slice(&TITLE.to_be_bytes());
        tmd[0x1df] = 1;
        tmd[0x1e7] = 27;
        tmd[0x1eb] = 1;
        tmd[0x1f3] = 65;
        cert[0x183] = 1;
        (ticket, tmd, cert)
    }

    fn prepare() -> ChannelImport {
        let (ticket, tmd, cert) = blobs();
        CALLS.with_borrow_mut(Vec::clear);
        FAIL.set(None);
        ChannelImport::new(TITLE, &ticket, &tmd, &cert, &[], dispatch).unwrap()
    }

    #[test]
    fn exact_padded_payload_and_handle() {
        let mut tx = prepare();
        tx.add_ticket().unwrap();
        tx.start_title().unwrap();
        tx.start_content(27).unwrap();
        let bytes = [0xa5; 65];
        tx.submit_chunk(&bytes[1..]).unwrap();
        tx.submit_chunk(&bytes[1..]).unwrap();
        tx.finish_content().unwrap();
        tx.finish_title().unwrap();
        assert!(tx.finish_title().is_err());
        assert!(tx.cancel_title().is_err());
        CALLS.with_borrow(|log| assert_eq!(log, &[1, 2, 3, 4, 4, 5, 6]));
    }

    #[test]
    fn failed_stream_can_only_be_discarded_and_cancelled() {
        let mut tx = prepare();
        tx.add_ticket().unwrap();
        tx.start_title().unwrap();
        tx.start_content(27).unwrap();
        FAIL.set(Some(4));
        assert_eq!(tx.submit_chunk(&[0xa5; 64]), Err(-1028));
        assert!(tx.submit_chunk(&[0xa5; 64]).is_err());
        assert!(tx.finish_content().is_err());
        tx.discard_content().unwrap();
        assert!(tx.finish_title().is_err());
        FAIL.set(Some(7));
        assert_eq!(tx.cancel_title(), Err(-1028));
        assert!(tx.cancel_title().is_err());
        CALLS.with_borrow(|log| assert_eq!(log, &[1, 2, 3, 4, 7]));
    }

    #[test]
    fn reject_before_submission_and_never_finalize_incomplete_content() {
        let (ticket, mut tmd, cert) = blobs();
        let check = |t: &[u8], m: &[u8], c: &[u8]| {
            ChannelImport::new(TITLE, t, m, c, &[], dispatch).is_err()
        };
        assert!(check(&ticket[..32], &tmd, &cert));
        assert!(check(&ticket, &tmd, &cert[..cert.len() - 1]));
        assert!(check(&ticket, &tmd[..tmd.len() - 1], &cert));
        tmd[0x193] ^= 1;
        assert!(check(&ticket, &tmd, &cert));
        let mut tx = prepare();
        assert!(tx.start_title().is_err());
        tx.add_ticket().unwrap();
        tx.start_title().unwrap();
        assert!(tx.finish_title().is_err());
        assert!(tx.start_content(17).is_err());
        tx.start_content(27).unwrap();
        assert!(tx.submit_chunk(&[0; 192]).is_err());
        assert!(tx.finish_content().is_err());
        tx.cancel_title().unwrap();
        CALLS.with_borrow(|log| assert_eq!(log, &[1, 2, 3, 7]));
    }

    #[test]
    fn status_at_each_boundary_and_no_cancel_without_ownership() {
        for fail in [1, 2, 3, 5, 6] {
            let mut tx = prepare();
            FAIL.set(Some(fail));
            let actual = (|| {
                tx.add_ticket()?;
                tx.start_title()?;
                tx.start_content(27)?;
                tx.submit_chunk(&[0xa5; 64])?;
                tx.submit_chunk(&[0xa5; 64])?;
                tx.finish_content()?;
                tx.finish_title()
            })();
            assert_eq!(actual, Err(-1028));
            assert!(tx.add_ticket().is_err());
            assert!(tx.finish_title().is_err());
            assert_eq!(tx.cancel_title().is_ok(), fail > 2);
            let mut expected = vec![1, 2, 3, 4, 4, 5, 6];
            expected.truncate(expected.iter().position(|&id| id == fail).unwrap() + 1);
            if fail > 2 {
                expected.push(7);
            }
            CALLS.with_borrow(|log| assert_eq!(log, &expected));
        }
    }

    #[test]
    fn zero_signatures_bad_records_and_protected_identities_do_not_reach_ios() {
        let (mut ticket, mut tmd, mut cert) = blobs();
        CALLS.with_borrow_mut(Vec::clear);
        let rejected = |id, t: &[u8], m: &[u8], c: &[u8]| {
            ChannelImport::new(id, t, m, c, &[], dispatch).is_err()
        };
        for blob in 0..3 {
            [&mut ticket, &mut tmd, &mut cert][blob][4] = 0;
            assert!(rejected(TITLE, &ticket, &tmd, &cert));
            [&mut ticket, &mut tmd, &mut cert][blob][4] = 1;
        }
        for id in [0x0000_0001_0000_003au64, 0x0001_0001_4f48_4243] {
            ticket[0x1dc..0x1e4].copy_from_slice(&id.to_be_bytes());
            tmd[0x18c..0x194].copy_from_slice(&id.to_be_bytes());
            assert!(rejected(id, &ticket, &tmd, &cert));
        }
        let (ticket, mut tmd, cert) = blobs();
        tmd[0x1ec..0x1f4].fill(0xff);
        assert!(rejected(TITLE, &ticket, &tmd, &cert));
        tmd[0x1ec..0x1f4].fill(0);
        assert!(rejected(TITLE, &ticket, &tmd, &cert));
        CALLS.with_borrow(|log| assert!(log.is_empty()));
    }
}
