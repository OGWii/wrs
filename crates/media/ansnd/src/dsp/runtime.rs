// Altered Rust port of libansnd. Copyright (c) 2025-2026 James Sawyer.
// See LICENSE.md and README.md for the original notice and credits.
//! Exclusive, interrupt-driven PowerPC service for ANSND.
use crate::dsp::{
    ParameterBlock,
    task::{self, Action, Layout, Mixer, Transfer, mixer_program},
};
use crate::{Error, Output};
use core::{cell::UnsafeCell, mem::MaybeUninit};
use ogc_audio as audio;
use ogc_cache::{dc_flush_range, dc_invalidate_range};
use ogc_core::mem_virtual_to_physical;
use ogc_dsp as dsp;
use ogc_lwp_sys::{TICKS_PER_SECOND, now_ticks};
use ogc_sys::InterruptGuard;

pub type VoicesCallback = fn(&mut [ParameterBlock; 48]);
pub type AudioCallback = fn(&mut [u8; 960]);

/// Apply a rate change to already released voice blocks. On error both
/// the caller's controls and the blocks must remain unchanged.
pub type RateChangeCallback = fn(Output, &mut [ParameterBlock; 48]) -> Result<(), Error>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RateChangePhase {
    WaitForBank,
    Quiescent,
    Publishing,
}

#[derive(Clone, Copy)]
struct RateChange {
    output: Output,
    apply: RateChangeCallback,
    phase: RateChangePhase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Busy,
    UnsupportedRate,
    Layout,
    Rejected,
    MailTimeout,
    NotReady,
    Stalled,
    RateChangeRejected,
}

#[repr(align(32))]
struct Aligned<T>(T);

struct Storage {
    task: UnsafeCell<MaybeUninit<dsp::DspTask>>,
    work: UnsafeCell<Aligned<[u8; 8192]>>,
    banks: [UnsafeCell<Aligned<[u8; 960]>>; 2],
    silence: Aligned<[u8; 960]>,
    registered_audio: UnsafeCell<Option<AudioCallback>>,
    state: UnsafeCell<Option<State>>,
}

// SAFETY: The scheduler retains only permanent addresses. CPU state is
// serialized on the single core by InterruptGuard. DSP/AI ownership changes
// only at task and DMA boundaries. The caller guarantees callback isolation.
unsafe impl Sync for Storage {}
static HW: Storage = Storage {
    task: UnsafeCell::new(MaybeUninit::uninit()),
    work: UnsafeCell::new(Aligned([0; 8192])),
    banks: [const { UnsafeCell::new(Aligned([0; 960])) }; 2],
    silence: Aligned([0; 960]),
    registered_audio: UnsafeCell::new(None),
    state: UnsafeCell::new(None),
};

fn task() -> *mut dsp::DspTask {
    HW.task.get().cast()
}
fn physical<T>(p: *const T) -> u32 {
    mem_virtual_to_physical(p as usize)
}
fn silence() {
    audio::init_dma(physical(&HW.silence), 960);
}

#[derive(Clone, Copy)]
struct CycleStart {
    total: u64,
    dsp: u64,
}

#[derive(Clone, Copy)]
struct CycleTiming {
    dsp_ticks: u64,
    total_ticks: u64,
}

impl CycleTiming {
    fn finished(start: CycleStart, dsp_done: u64, total_done: u64) -> Self {
        Self {
            dsp_ticks: dsp_done.wrapping_sub(start.dsp),
            total_ticks: total_done.wrapping_sub(start.total),
        }
    }
}

fn usage_fraction(ticks: u64, cycle_us: u32, gamecube: bool) -> f32 {
    // Timebase clocks: 162 MHz / 4 on GameCube and 243 MHz / 4 on Wii.
    // Match the reference's truncation to whole microseconds before division.
    let (numerator, denominator) = if gamecube { (2, 81) } else { (4, 243) };
    let micros = ticks / denominator * numerator + ticks % denominator * numerator / denominator;
    micros as f32 / cycle_us as f32
}

fn active_blocks(blocks: &[ParameterBlock; 48]) -> u32 {
    // The C request handler counts RUNNING even for paused or delayed voices.
    const FLAGS_WORD: usize = 0x26;
    const RUNNING: u16 = 0x0080;
    blocks
        .iter()
        .filter(|block| {
            let bytes = block.bytes();
            let flags = u16::from_be_bytes([bytes[FLAGS_WORD * 2], bytes[FLAGS_WORD * 2 + 1]]);
            flags & RUNNING != 0
        })
        .count() as u32
}

struct PendingPublication {
    active: u32,
    cycle_start: Option<CycleStart>,
    dsp_done: u64,
}

struct State {
    output: Output,
    active_voices: Option<u32>,
    cycle_start: Option<CycleStart>,
    timing: Option<CycleTiming>,
    stalled: bool,
    rate_change: Option<RateChange>,
    layout: Layout,
    mixer: Mixer,
    voices: VoicesCallback,
    audio: Option<AudioCallback>,
    pending: Option<Transfer>,
    publication: Option<PendingPublication>,
    initialized: bool,
    dma_started: bool,
    stopping: bool,
    cancel_sent: bool,
}

impl State {
    fn finish_rate_change(&mut self) {
        let Some(change) = self.rate_change.take() else {
            return;
        };
        debug_assert!(change.phase == RateChangePhase::Publishing && self.pending.is_none());
        self.output = change.output;
        self.timing = None;
        self.cycle_start = None;
        self.stalled = false;
        silence();
        audio::start_dma();
    }

    fn advance_rate_change(&mut self) -> bool {
        if !self
            .rate_change
            .is_some_and(|c| c.phase == RateChangePhase::Publishing)
        {
            return false;
        }
        if let Some(transfer) = self.pending.as_mut()
            && !transfer.poll()
        {
            return false;
        }
        self.pending = None;
        self.finish_rate_change();
        true
    }

    fn advance_startup(&mut self) -> bool {
        if self.stopping || self.dma_started {
            return false;
        }
        task::finish_startup_mail(&mut self.initialized, &mut self.pending, Transfer::poll)
    }

    fn publish_acknowledged_block(&mut self) {
        let Some(publication) = self.publication.take() else {
            return;
        };
        self.active_voices = Some(publication.active);
        if let (Some(callback), Some(index)) = (self.audio, self.mixer.completed_bank()) {
            let bank = HW.banks[index].get();
            // SAFETY: The original DSP request completed this bank. AI
            // cannot consume it until this guarded publication returns.
            unsafe {
                dc_invalidate_range(bank.cast(), 960);
                callback(&mut (*bank).0);
                dc_flush_range(bank.cast(), 960);
            }
        }
        if !self.stalled
            && self.mixer.completed_bank().is_some()
            && let Some(start) = publication.cycle_start
        {
            self.timing = Some(CycleTiming::finished(
                start,
                publication.dsp_done,
                now_ticks(),
            ));
        }
    }

    fn advance_mailbox(&mut self) -> bool {
        if self.pending.is_none() {
            return true;
        }
        if !self.initialized {
            return self.advance_startup();
        }
        if self
            .rate_change
            .is_some_and(|c| c.phase == RateChangePhase::Publishing)
        {
            return self.advance_rate_change();
        }
        if !task::finish_pending_mail(&mut self.pending, Transfer::poll) {
            return false;
        }
        self.publish_acknowledged_block();
        true
    }

    fn note_underrun(&mut self) {
        self.stalled = true;
        self.timing = None;
        self.cycle_start = None;
        if let Some(publication) = self.publication.as_mut() {
            publication.cycle_start = None;
        }
    }

    fn send(&mut self, mut transfer: Transfer) {
        let start = now_ticks();
        while !transfer.poll() {
            if now_ticks().wrapping_sub(start) >= TICKS_PER_SECOND / 100 {
                self.pending = Some(transfer);
                return;
            }
            core::hint::spin_loop();
        }
    }

    fn action(&mut self, action: Action) {
        match action {
            Action::Idle => (),
            Action::Mail(t) => self.send(t),
            Action::Assert => {
                // SAFETY: DMA is registered only while the task is attached.
                unsafe {
                    dsp::assert_task(task());
                }
            }
        }
    }
}

fn dispatch(f: impl FnOnce(&mut State)) -> bool {
    let _guard = InterruptGuard::new();
    // SAFETY: Only called by the registered callbacks with interrupts masked.
    if let Some(s) = unsafe { &mut *HW.state.get() }
        && !s.stopping
        && s.advance_mailbox()
    {
        f(s);
        return true;
    }
    false
}

unsafe extern "C" fn initialized(_: *mut dsp::DspTask) {
    dispatch(|s| {
        if !s.initialized {
            s.send(s.layout.initialize());
            s.initialized = s.pending.is_none();
        }
    });
}
unsafe extern "C" fn resumed(_: *mut dsp::DspTask) {
    dispatch(|s| {
        if s.rate_change
            .is_some_and(|c| c.phase != RateChangePhase::WaitForBank)
        {
            s.mixer.hold_resume();
        } else {
            let action = s.mixer.resume();
            s.action(action);
        }
    });
}
unsafe extern "C" fn requested(_: *mut dsp::DspTask) {
    dispatch(|s| {
        let Some(transfer) = s.mixer.request() else {
            return;
        };
        let dsp_done = now_ticks();
        let start = s.cycle_start.take();
        s.stalled = false;
        let blocks = HW.work.get().cast::<[ParameterBlock; 48]>();
        // SAFETY: The DSP has released all 48 aligned blocks. No callback
        // retains references. Flush completed writes before PREPARE.
        let active = unsafe {
            dc_invalidate_range(blocks.cast(), 6144);
            (s.voices)(&mut *blocks);
            let active = active_blocks(&*blocks);
            dc_flush_range(blocks.cast(), 6144);
            active
        };
        s.publication = Some(PendingPublication {
            active,
            cycle_start: start,
            dsp_done,
        });
        s.send(transfer);
        if s.pending.is_none() {
            s.publish_acknowledged_block();
        }
    });
}
unsafe extern "C" fn dma() {
    let mut selected = None;
    let mut stopped_for_rate = false;
    let handled = dispatch(|s| {
        if let Some(change) = s.rate_change.as_mut() {
            if change.phase != RateChangePhase::WaitForBank {
                stopped_for_rate = true;
                return;
            }
            // The previous AI buffer has completed, and this ready bank
            // means the DSP finished its last mix. Do not start new work.
            if s.mixer.discard_completed() {
                audio::stop_dma();
                s.active_voices = None;
                s.cycle_start = None;
                s.timing = None;
                change.phase = RateChangePhase::Quiescent;
                stopped_for_rate = true;
                return;
            }
        }
        let (index, action) = s.mixer.dma();
        let total = now_ticks();
        s.action(action);
        if index.is_none() {
            s.note_underrun();
        } else if s.pending.is_none() {
            selected = index;
            s.cycle_start = Some(CycleStart {
                total,
                dsp: now_ticks(),
            });
        }
    });
    if !handled {
        let _guard = InterruptGuard::new();
        // SAFETY: The IRQ guard excludes other state access.
        if let Some(s) = unsafe { &mut *HW.state.get() } {
            if s.stopping
                || s.rate_change
                    .is_some_and(|c| c.phase != RateChangePhase::WaitForBank)
            {
                return;
            }
            s.note_underrun();
        }
    }
    if stopped_for_rate {
        return;
    }
    match selected {
        Some(i) => audio::init_dma(physical(HW.banks[i].get()), 960),
        None => silence(),
    }
}

fn rate_for(output: Output) -> Result<u8, Fault> {
    let rate = match output {
        Output::Wii32 if !cfg!(gamecube) => audio::AI_SAMPLERATE_32KHZ,
        Output::Wii48 if !cfg!(gamecube) => audio::AI_SAMPLERATE_48KHZ,
        Output::GameCube32 if cfg!(gamecube) => audio::AI_SAMPLERATE_32KHZ,
        Output::GameCube48 if cfg!(gamecube) => audio::AI_SAMPLERATE_48KHZ,
        Output::GameCube96 if cfg!(gamecube) && ogc_core::powerpc::hollywood_revision() == 0 => {
            audio::AI_SAMPLERATE_96KHZ
        }

        _ => return Err(Fault::UnsupportedRate),
    };
    Ok(rate as u8)
}

/// Arrange a rate change at a completed AI buffer and released DSP bank.
/// Return false if already at that rate, true if queued. Poll
/// `service_output_change` from the owner thread. If the mixer cannot
/// reach the boundary, the request does not change the hardware rate.
///
/// # Safety
/// The owner must exclusively control both AI and the DSP scheduler.
/// `apply` must preserve valid mapped buffers and must not call runtime
/// entry points. It must leave its controls and blocks unchanged on error.
pub unsafe fn request_output_change(
    output: Output,
    apply: RateChangeCallback,
) -> Result<bool, Fault> {
    let rate = rate_for(output)?;
    let _guard = InterruptGuard::new();
    // SAFETY: The owner thread is exclusive and interrupts are masked.
    let state = unsafe { &mut *HW.state.get() }
        .as_mut()
        .filter(|s| s.initialized && s.dma_started && !s.stopping)
        .ok_or(Fault::NotReady)?;
    if state.rate_change.is_some() {
        return Err(Fault::Busy);
    }
    if state.pending.is_some() {
        return Err(Fault::MailTimeout);
    }
    if rate_for(state.output)? == rate {
        return Ok(false);
    }
    state.rate_change = Some(RateChange {
        output,
        apply,
        phase: RateChangePhase::WaitForBank,
    });
    Ok(true)
}

/// Poll a queued output change. True means no change remains pending.
/// Wait with interrupts enabled between calls. A rejected update leaves
/// playback quiescent; the owner may retire it without reusing live buffers.
///
/// # Safety
/// Use the same exclusive owner as `request_output_change`. The callback
/// runs on this thread with interrupts masked and may not reenter ANSND.
pub unsafe fn service_output_change() -> Result<bool, Fault> {
    let _guard = InterruptGuard::new();
    // SAFETY: The owner thread is exclusive and interrupts are masked.
    let state = unsafe { &mut *HW.state.get() }
        .as_mut()
        .filter(|s| !s.stopping)
        .ok_or(Fault::NotReady)?;
    let Some(change) = state.rate_change else {
        return Ok(true);
    };
    match change.phase {
        RateChangePhase::WaitForBank => return Ok(false),
        RateChangePhase::Publishing => return Ok(state.advance_rate_change()),
        RateChangePhase::Quiescent if state.mixer.is_yielding() => return Ok(false),
        RateChangePhase::Quiescent => {}
    }

    let from = rate_for(state.output)?;
    let to = rate_for(change.output)?;
    audio::set_dsp_sample_rate(to);
    if audio::get_dsp_sample_rate() != u32::from(to) {
        audio::set_dsp_sample_rate(from);
        return Err(Fault::RateChangeRejected);
    }
    let blocks = HW.work.get().cast::<[ParameterBlock; 48]>();
    // SAFETY: A complete DSP request released the blocks and no following
    // mix has started. Both channels of AI are stopped at the boundary.
    let active = unsafe {
        dc_invalidate_range(blocks.cast(), 6144);
        if (change.apply)(change.output, &mut *blocks).is_err() {
            audio::set_dsp_sample_rate(from);
            return Err(Fault::RateChangeRejected);
        }
        let active = active_blocks(&*blocks);
        dc_flush_range(blocks.cast(), 6144);
        active
    };
    state.active_voices = Some(active);
    state.rate_change = Some(RateChange {
        phase: RateChangePhase::Publishing,
        ..change
    });
    let transfer = state.mixer.prepare_rate_change();
    state.send(transfer);
    Ok(state.advance_rate_change())
}

/// Attach a cold task. Call start_dma after the initialization callback.
///
/// # Safety
/// The caller owns AI and the DSP scheduler slot exclusively until retire
/// succeeds. Call from normal thread context. Callbacks must be IRQ-safe,
/// nonblocking and non-reentrant. They must publish only valid DSP images
/// backed by flushed, mapped allocations retained through DSP release.
pub unsafe fn attach(
    output: Output,
    voices: VoicesCallback,
    callback: Option<AudioCallback>,
) -> Result<(), Fault> {
    let rate = rate_for(output)?;
    let layout = Layout::bundled(
        output,
        physical(HW.work.get()),
        HW.banks.each_ref().map(|b| physical(b.get())),
    )
    .map_err(|_| Fault::Layout)?;
    let descriptor = layout
        .descriptor(Some(initialized), Some(resumed), Some(requested))
        .map_err(|_| Fault::Layout)?;
    {
        let _guard = InterruptGuard::new();
        // SAFETY: Reserve the single slot before exposing the callbacks.
        let slot = unsafe { &mut *HW.state.get() };
        if slot.is_some() {
            return Err(Fault::Busy);
        }
        *slot = Some(State {
            output,
            active_voices: None,
            cycle_start: None,
            timing: None,
            stalled: false,
            rate_change: None,
            layout,
            mixer: Mixer::default(),
            voices,
            audio: callback,
            pending: None,
            publication: None,
            initialized: false,
            dma_started: false,
            stopping: false,
            cancel_sent: false,
        });
    }
    dsp::init();
    audio::init(None);
    audio::stop_dma();
    audio::set_dsp_sample_rate(rate);
    // SAFETY: Exclusive cold storage. All cache regions are line-aligned
    // and cover exactly the allocation. Publish the descriptor last.
    unsafe {
        HW.work.get().write_bytes(0, 1);
        dc_flush_range(HW.work.get().cast(), 8192);
        for bank in &HW.banks {
            bank.get().write_bytes(0, 1);
            dc_flush_range(bank.get().cast(), 960);
        }
        dc_flush_range(HW.silence.0.as_ptr().cast(), 960);
        let code = mixer_program();
        dc_flush_range(code.as_ptr().cast(), code.len() as u32);
        task().write(descriptor);
        if dsp::add_task(task()).is_null() {
            let _guard = InterruptGuard::new();
            *HW.state.get() = None;
            return Err(Fault::Rejected);
        }
    }
    Ok(())
}

/// Register a post-mix callback before or during an attachment. The
/// registration survives retirement; an explicit `attach` callback does
/// not change it. Return the previous effective callback.
///
/// # Safety
/// Call from the owner thread, never from a callback. Any provided callback
/// must be IRQ-safe until replaced, including across future attachments.
pub unsafe fn register_audio_callback(next: Option<AudioCallback>) -> Option<AudioCallback> {
    let _guard = InterruptGuard::new();
    // SAFETY: This owner-thread operation and the runtime IRQs use one
    // guard. Do not modify a retiring attachment.
    unsafe {
        let previous = core::mem::replace(&mut *HW.registered_audio.get(), next);
        if let Some(state) = (&mut *HW.state.get()).as_mut()
            && !state.stopping
        {
            core::mem::replace(&mut state.audio, next)
        } else {
            previous
        }
    }
}

/// Attach a cold task using the registered post-mix callback.
///
/// # Safety
/// Follow `attach`'s exclusive ownership and callback requirements. Attach
/// and registration must use the same normal thread.
pub unsafe fn attach_registered(output: Output, voices: VoicesCallback) -> Result<(), Fault> {
    let callback = {
        let _guard = InterruptGuard::new();
        // SAFETY: The callback registration is guarded; the exclusive
        // owner cannot change it between this call and attachment.
        unsafe { *HW.registered_audio.get() }
    };
    unsafe { attach(output, voices, callback) }
}

/// Attach at the reference default of 48 kHz. Start DMA separately after
/// the initialization callback, as with `attach`.
///
/// # Safety
/// Follow `attach_registered`'s ownership and callback requirements.
pub unsafe fn attach_default(voices: VoicesCallback) -> Result<(), Fault> {
    let output = if cfg!(gamecube) {
        Output::GameCube48
    } else {
        Output::Wii48
    };
    unsafe { attach_registered(output, voices) }
}

/// # Safety
/// Only the exclusive owner may call this once after successful attachment.
pub unsafe fn start_dma() -> Result<(), Fault> {
    let _guard = InterruptGuard::new();
    // SAFETY: The guard excludes all scheduler callbacks.
    let s = unsafe { &mut *HW.state.get() }
        .as_mut()
        .ok_or(Fault::NotReady)?;
    if s.pending.is_some() {
        if s.initialized || s.stopping {
            return Err(Fault::MailTimeout);
        }
        if !s.advance_startup() {
            return Err(Fault::NotReady);
        }
    }
    if !s.initialized || s.stopping {
        return Err(Fault::NotReady);
    }
    if s.dma_started {
        return Err(Fault::Busy);
    }
    s.dma_started = true;
    audio::register_dma_callback(Some(dma));
    silence();
    audio::start_dma();
    Ok(())
}

/// Make one nonblocking attempt to complete the original pending command.
/// Return false if the DSP still owns it. Does not reset the DSP, replay
/// accepted words, or release any live address.
///
/// # Safety
/// Call from the exclusive owner's normal thread. This may finish a
/// post-mix callback with interrupts masked; do not call from a callback.
pub unsafe fn service_mailbox() -> Result<bool, Fault> {
    let _guard = InterruptGuard::new();
    // SAFETY: The owner thread is exclusive and interrupts are masked.
    let state = unsafe { &mut *HW.state.get() }
        .as_mut()
        .filter(|s| !s.stopping)
        .ok_or(Fault::NotReady)?;
    Ok(state.advance_mailbox())
}

/// Count running voices at the last DSP parameter publication.
///
/// The pinned reference counts paused or delayed voices if their RUNNING flag
/// is still set. This is a publication snapshot, not the audible voice count.
///
/// # Safety
/// Call from the exclusive owner's normal thread, never from an ANSND callback.
pub unsafe fn active_voice_count() -> Result<u32, Fault> {
    let _guard = InterruptGuard::new();
    // SAFETY: The guard excludes the callbacks and the owner is not reentrant.
    let state = unsafe { &*HW.state.get() }
        .as_ref()
        .filter(|s| s.initialized && !s.stopping)
        .ok_or(Fault::NotReady)?;
    if state.pending.is_some() {
        return Err(Fault::MailTimeout);
    }
    state.active_voices.ok_or(Fault::NotReady)
}

/// Return DSP and total processing usage for the same completed 240-frame cycle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProcessingUsage {
    /// Fraction from scheduling the DSP to its request interrupt.
    pub dsp: f32,
    /// Fraction from scheduling the cycle through the post-mix callback.
    pub total: f32,
}

/// Return the most recent measured normal cycle. Values above 1 indicate that
/// the sample exceeded its budget. Before a complete cycle, return NotReady;
/// after an underrun, return Stalled until the request path recovers.
///
/// # Safety
/// Call from the exclusive owner's normal thread, never from an ANSND callback.
pub unsafe fn processing_usage() -> Result<ProcessingUsage, Fault> {
    let (sample, cycle_us) = {
        let _guard = InterruptGuard::new();
        // SAFETY: The guard excludes the callbacks and the owner is not reentrant.
        let state = unsafe { &*HW.state.get() }
            .as_ref()
            .filter(|s| s.initialized && !s.stopping)
            .ok_or(Fault::NotReady)?;
        if state.pending.is_some() {
            return Err(Fault::MailTimeout);
        }
        if state.stalled {
            return Err(Fault::Stalled);
        }
        (
            state.timing.ok_or(Fault::NotReady)?,
            state.output.cycle_us(),
        )
    };
    Ok(ProcessingUsage {
        dsp: usage_fraction(sample.dsp_ticks, cycle_us, cfg!(gamecube)),
        total: usage_fraction(sample.total_ticks, cycle_us, cfg!(gamecube)),
    })
}

/// Replace the post-mix callback between interrupts.
/// # Safety
/// The exclusive owner must provide an IRQ-safe callback as for attach.
/// Do not call from either callback.
pub unsafe fn replace_audio_callback(
    next: Option<AudioCallback>,
) -> Result<Option<AudioCallback>, Fault> {
    let _guard = InterruptGuard::new();
    // SAFETY: The owner cannot reenter this operation from an interrupt.
    let s = unsafe { &mut *HW.state.get() }
        .as_mut()
        .ok_or(Fault::NotReady)?;
    if s.stopping {
        return Err(Fault::NotReady);
    }
    Ok(core::mem::replace(&mut s.audio, next))
}

/// Stop AI and poll for scheduler retirement. Keep all mappings on error.
/// # Safety
/// Only the exclusive owner may call this after successful attachment.
/// Poll from normal thread context with interrupts enabled between calls.
pub unsafe fn retire() -> Result<(), Fault> {
    let _guard = InterruptGuard::new();
    // SAFETY: The descriptor remains pinned until the scheduler writes DONE.
    unsafe {
        let slot = &mut *HW.state.get();
        let Some(s) = slot.as_mut() else {
            return Ok(());
        };
        audio::stop_dma();
        audio::register_dma_callback(None);
        s.rate_change = None;
        let status = (*task()).state.read();
        if status == dsp::DSPTASK_DONE {
            *slot = None;
            return Ok(());
        }
        if status == dsp::DSPTASK_INIT {
            return Err(Fault::NotReady);
        }
        s.stopping = true;
        s.publication = None;
        if let Some(t) = s.pending.take() {
            s.send(t);
            if s.pending.is_some() {
                return Err(Fault::MailTimeout);
            }
        }
        if !s.cancel_sent {
            s.cancel_sent = true;
            dsp::cancel_task(task());
            let action = core::mem::take(&mut s.mixer).cancel();
            s.action(action);
        }
        Err(Fault::NotReady)
    }
}
