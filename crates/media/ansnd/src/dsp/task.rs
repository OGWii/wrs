// Altered Rust port of libansnd. Copyright (c) 2025-2026 James Sawyer.
// See LICENSE.md and README.md for the original notice and credits.
//! ANSND DSP task descriptor and CPU-to-DSP mailbox protocol.

use super::{Error, Output};

const INIT_VECTOR: u16 = 0x10;
const RESUME_VECTOR: u16 = 0x15;

#[repr(align(32))]
struct Program([u8; 1184]);

static PROGRAM: Program = Program(*include_bytes!(concat!(env!("OUT_DIR"), "/dspmixer.bin")));

/// Original ANSND DSP instructions including the upstream DMA padding.
pub fn mixer_program() -> &'static [u8] {
    &PROGRAM.0
}

const RESTART: u32 = 0xface4444;
const NEXT: u32 = 0xface1111;
const PREPARE: u32 = 0xface2222;
const END: u32 = 0xfacedead;
const LOCATIONS: u32 = 0xface3333;
const DRAM_BYTES: u32 = 8192;
const BANK_BYTES: u32 = 240 * 4;

/// Physical addresses in main memory. GameCube sample ARAM is separate.
pub struct Layout {
    code: u32,
    code_bytes: u32,
    work: u32,
    banks: [u32; 2],
}

impl Layout {
    /// Bind the task to the SDK mixer. Flush mixer_program and the initialized
    /// work and output regions before attaching the descriptor to the scheduler.
    #[cfg(target_arch = "powerpc")]
    pub fn bundled(output: Output, work: u32, banks: [u32; 2]) -> Result<Self, Error> {
        let bytes = mixer_program();
        let code = ogc_core::mem_virtual_to_physical(bytes.as_ptr() as usize);
        Self::new(output, code, bytes.len() as u32, work, banks)
    }

    /// All four allocations must remain resident until the scheduler reports DONE.
    pub fn new(
        output: Output,
        code: u32,
        code_bytes: u32,
        work: u32,
        banks: [u32; 2],
    ) -> Result<Self, Error> {
        if code_bytes == 0 || code_bytes > 8192 || !code_bytes.is_multiple_of(32) {
            return Err(Error::InvalidBuffer);
        }
        let regions = [
            (code, code_bytes),
            (work, DRAM_BYTES),
            (banks[0], BANK_BYTES),
            (banks[1], BANK_BYTES),
        ];
        for (i, &(base, len)) in regions.iter().enumerate() {
            if base == 0 || !base.is_multiple_of(32) {
                return Err(Error::InvalidBuffer);
            }
            let end = base.checked_add(len).ok_or(Error::InvalidBuffer)?;
            if end > 0x0180_0000
                && !(matches!(output, Output::Wii32 | Output::Wii48)
                    && base >= 0x1000_0000
                    && end <= 0x1400_0000)
            {
                return Err(Error::InvalidBuffer);
            }
            if regions[..i]
                .iter()
                .any(|&(other, size)| base < other + size && other < end)
            {
                return Err(Error::InvalidBuffer);
            }
        }
        Ok(Self {
            code,
            code_bytes,
            work,
            banks,
        })
    }

    pub fn program(&self) -> (u32, u32) {
        (self.code, self.code_bytes)
    }

    /// Construct a detached SDK descriptor. The task owner supplies the
    /// callbacks and keeps the descriptor pinned while attached.
    #[cfg(target_arch = "powerpc")]
    pub fn descriptor(
        &self,
        init: ogc_dsp::DspTaskCallback,
        resume: ogc_dsp::DspTaskCallback,
        request: ogc_dsp::DspTaskCallback,
    ) -> Result<ogc_dsp::DspTask, Error> {
        if init.is_none() || resume.is_none() || request.is_none() {
            return Err(Error::InvalidBuffer);
        }
        Ok(ogc_dsp::DspTask {
            iram_maddr: self.code as *mut _,
            iram_len: self.code_bytes,
            dram_maddr: self.work as *mut _,
            dram_len: DRAM_BYTES,
            init_vec: INIT_VECTOR,
            resume_vec: RESUME_VECTOR,
            init_cb: init,
            res_cb: resume,
            req_cb: request,
            ..Default::default()
        })
    }

    /// Start from the scheduler's initialized callback.
    pub fn initialize(&self) -> Transfer {
        Transfer {
            words: [LOCATIONS, self.work, self.banks[0], self.banks[1], RESTART],
            sent: 0,
            len: 5,
        }
    }
}

/// A transfer completes only after the DSP consumes its final word.
#[must_use]
pub struct Transfer {
    words: [u32; 5],
    sent: usize,
    len: usize,
}

impl Transfer {
    fn command(word: u32) -> Self {
        Self {
            words: [word, 0, 0, 0, 0],
            sent: 0,
            len: 1,
        }
    }

    fn step(&mut self, busy: bool, send: impl FnOnce(u32)) -> bool {
        if busy {
            return false;
        }
        if self.sent == self.len {
            return true;
        }
        send(self.words[self.sent]);
        self.sent += 1;
        false
    }

    /// Poll from the exclusive task owner. Retain the transfer on timeout.
    #[cfg(target_arch = "powerpc")]
    pub fn poll(&mut self) -> bool {
        self.step(ogc_dsp::check_mail_to() != 0, ogc_dsp::send_mail_to)
    }
}

/// Retire the current transfer only when the final word was acknowledged.
#[cfg(any(target_arch = "powerpc", test))]
pub(crate) fn finish_pending_mail(
    pending: &mut Option<Transfer>,
    poll: impl FnOnce(&mut Transfer) -> bool,
) -> bool {
    let Some(transfer) = pending.as_mut() else {
        return false;
    };
    if !poll(transfer) {
        return false;
    }
    *pending = None;
    true
}

/// Advance a retained cold-start transfer without restarting its cursor.
/// The caller excludes callbacks and never uses this for a running cycle.
#[cfg(any(target_arch = "powerpc", test))]
pub(crate) fn finish_startup_mail(
    initialized: &mut bool,
    pending: &mut Option<Transfer>,
    poll: impl FnOnce(&mut Transfer) -> bool,
) -> bool {
    if *initialized {
        return false;
    }
    if !finish_pending_mail(pending, poll) {
        return false;
    }
    *initialized = true;
    true
}

/// Work for the scheduler or the mailbox. Assert wakes a yielded task.
#[must_use]
pub enum Action {
    Assert,
    Mail(Transfer),
    Idle,
}

#[derive(Clone, Copy)]
enum Request {
    Prime,
    Mix,
}

pub struct Mixer {
    awaiting: Option<Request>,
    ready: bool,
    yielding: bool,
    asserted: bool,
    bank: usize,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            awaiting: Some(Request::Prime),
            ready: false,
            yielding: false,
            asserted: false,
            bank: 0,
        }
    }
}

impl Mixer {
    #[cfg(any(target_arch = "powerpc", test))]
    pub(crate) fn completed_bank(&self) -> Option<usize> {
        self.ready.then_some(self.bank)
    }

    /// Accept only the request from the outstanding prime or mix. The
    /// prime sets voice parameters but does not fill or rotate a bank.
    #[must_use]
    pub fn request(&mut self) -> Option<Transfer> {
        let request = self.awaiting.take()?;
        self.ready = matches!(request, Request::Mix);
        self.yielding = true;
        self.asserted = false;
        Some(Transfer::command(PREPARE))
    }

    fn start_mix(&mut self) -> Action {
        debug_assert!(self.awaiting.is_none());
        self.awaiting = Some(Request::Mix);
        Action::Mail(Transfer::command(NEXT))
    }

    fn wake_yielding(&mut self) -> Action {
        if self.yielding && !self.asserted {
            self.asserted = true;
            Action::Assert
        } else {
            Action::Idle
        }
    }

    pub fn resume(&mut self) -> Action {
        if !self.yielding {
            return Action::Idle;
        }
        self.yielding = false;
        self.asserted = false;
        if self.ready {
            Action::Idle
        } else {
            self.start_mix()
        }
    }

    /// None selects silence. A missed AI deadline does not send RESTART
    /// behind an outstanding NEXT: that can produce an extra request IRQ
    /// with no completed bank. Wait for the original mix, or request one
    /// resume if the task is yielding without a completed bank.
    pub fn dma(&mut self) -> (Option<usize>, Action) {
        if !self.ready {
            return (None, self.wake_yielding());
        }
        self.ready = false;
        let index = self.bank;
        self.bank ^= 1;
        let action = if self.yielding {
            self.wake_yielding()
        } else {
            self.start_mix()
        };
        (Some(index), action)
    }

    /// Consume the released mix without queuing it to AI. The DSP has
    /// already rotated its bank, so the CPU must also rotate.
    #[cfg(target_arch = "powerpc")]
    pub(crate) fn discard_completed(&mut self) -> bool {
        if !self.ready {
            return false;
        }
        self.ready = false;
        self.bank ^= 1;
        true
    }

    #[cfg(target_arch = "powerpc")]
    pub(crate) fn hold_resume(&mut self) {
        self.yielding = false;
        self.asserted = false;
    }

    #[cfg(target_arch = "powerpc")]
    pub(crate) fn is_yielding(&self) -> bool {
        self.yielding
    }

    #[cfg(target_arch = "powerpc")]
    pub(crate) fn prepare_rate_change(&mut self) -> Transfer {
        debug_assert!(!self.ready && !self.yielding && self.awaiting.is_none());
        self.yielding = true;
        self.asserted = false;
        Transfer::command(PREPARE)
    }

    /// After cancellation, a yielded task terminates through the scheduler.
    pub fn cancel(self) -> Action {
        if self.yielding {
            Action::Idle
        } else {
            Action::Mail(Transfer::command(END))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_dma_alignment_and_entry_points() {
        let code = mixer_program();
        assert_eq!(code.as_ptr().align_offset(32), 0);
        assert_eq!(code.len(), 1184);
        assert_eq!(&code[1160..], &[0; 24]);
        for (vector, command) in [(INIT_VECTOR, 0), (RESUME_VECTOR, 1)] {
            let start = usize::from(vector) * 2;
            assert_eq!(
                &code[start..start + 6],
                &[0x0e, command, 0x02, 0xbf, 0x02, 0x0a]
            );
        }
    }

    fn expect(mut transfer: Transfer, expected: &[u32]) {
        for &word in expected {
            assert!(!transfer.step(true, |_| panic!("busy mailbox")));
            let mut seen = None;
            assert!(!transfer.step(false, |w| seen = Some(w)));
            assert_eq!(seen, Some(word));
        }
        assert!(!transfer.step(true, |_| panic!("awaiting acknowledgement")));
        assert!(transfer.step(false, |_| panic!("duplicate word")));
    }
    fn mail(action: Action, word: u32) {
        let Action::Mail(transfer) = action else {
            panic!("missing mail")
        };
        expect(transfer, &[word]);
    }

    #[test]
    fn initialization_orders_banks_and_waits_for_every_ack() {
        let layout = Layout::new(
            Output::Wii48,
            0x4000,
            1024,
            0x8000,
            [0x10000000, 0x100003c0],
        )
        .unwrap();
        assert_eq!(layout.program(), (0x4000, 1024));
        expect(
            layout.initialize(),
            &[0xface3333, 0x8000, 0x10000000, 0x100003c0, 0xface4444],
        );
    }

    #[test]
    fn interrupted_boot_mail_resumes_without_replaying_sent_words() {
        let mut initial = Transfer {
            words: [LOCATIONS, 0x8000, 0x10000, 0x20000, RESTART],
            sent: 0,
            len: 5,
        };
        for word in [LOCATIONS, 0x8000] {
            assert!(!initial.step(false, |actual| assert_eq!(actual, word)));
        }
        let mut pending = Some(initial);
        let mut ready = false;
        assert!(!finish_startup_mail(&mut ready, &mut pending, |t| t
            .step(true, |_| panic!("busy"))));
        assert!(!ready);
        for word in [0x10000, 0x20000, RESTART] {
            assert!(!finish_startup_mail(&mut ready, &mut pending, |t| {
                t.step(false, |actual| assert_eq!(actual, word))
            }));
        }
        assert!(!finish_startup_mail(&mut ready, &mut pending, |t| t
            .step(true, |_| panic!("last ack pending"))));
        assert!(finish_startup_mail(&mut ready, &mut pending, |t| t
            .step(false, |_| panic!("mail repeated"))));
        assert!(ready && pending.is_none());
        assert!(!finish_startup_mail(&mut ready, &mut pending, |_| panic!(
            "already initialized"
        )));
    }

    #[test]
    fn reject_aliases_bad_alignment_and_invalid_banks() {
        for bank in [
            0, 0x4000, 0x8000, 0xa001, 0xb000, 0x017fffe0, 0x10000000, 0xffffffe0,
        ] {
            assert!(Layout::new(Output::GameCube48, 0x4000, 1024, 0x8000, [bank, 0xb000]).is_err());
        }
        assert!(Layout::new(Output::GameCube48, 0x4000, 1024, 0x8000, [0xa000, 0xb000]).is_ok());
    }

    #[test]
    fn cold_parameter_request_does_not_publish_or_rotate_a_bank() {
        let mut mixer = Mixer::default();
        expect(mixer.request().unwrap(), &[PREPARE]);
        assert_eq!(mixer.completed_bank(), None);
        assert!(matches!(mixer.dma(), (None, Action::Assert)));
        mail(mixer.resume(), NEXT);
        expect(mixer.request().unwrap(), &[PREPARE]);
        assert_eq!(mixer.completed_bank(), Some(0));
        assert!(matches!(mixer.dma(), (Some(0), Action::Assert)));
    }

    #[test]
    fn delayed_mix_survives_missed_dma_deadlines_without_a_second_command() {
        let mut mixer = Mixer::default();
        assert!(matches!(mixer.dma(), (None, Action::Idle)));
        expect(mixer.request().unwrap(), &[PREPARE]);
        assert!(matches!(mixer.dma(), (None, Action::Assert)));
        assert!(matches!(mixer.dma(), (None, Action::Idle)));
        mail(mixer.resume(), NEXT);
        assert!(matches!(mixer.resume(), Action::Idle));
        for _ in 0..4 {
            assert!(matches!(mixer.dma(), (None, Action::Idle)));
        }
        expect(mixer.request().unwrap(), &[PREPARE]);
        assert!(mixer.request().is_none());
        assert_eq!(mixer.completed_bank(), Some(0));
        assert!(matches!(mixer.dma(), (Some(0), Action::Assert)));
        assert!(matches!(mixer.dma(), (None, Action::Idle)));
        mail(mixer.resume(), NEXT);
        expect(mixer.request().unwrap(), &[PREPARE]);
        assert!(matches!(mixer.resume(), Action::Idle));
        let (bank, action) = mixer.dma();
        assert_eq!(bank, Some(1));
        mail(action, NEXT);
        mail(mixer.cancel(), END);
    }

    #[test]
    fn yielded_cancellation_does_not_send_end() {
        let mut mixer = Mixer::default();
        expect(mixer.request().unwrap(), &[0xface2222]);
        assert!(matches!(mixer.cancel(), Action::Idle));
    }
}
