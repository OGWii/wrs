//! Application-owned integration point for the HOME overlay.
//!
//! The host must provide its own RGBA frame copy, text drawing, presentation,
//! and system actions. No implicit GX/XFB state changes or global hooks occur.
use crate::OverlayInput;
use crate::home_overlay::{OperationResult, OverlayError, Request};
use crate::home_overlay_app::{
    AppHomeOverlay, Capabilities, DrawError, FrameAction, OverlayText, Slot,
};

/// Offset of a slide into view, in units of 1/256 of its travel.
pub fn slide_remaining(elapsed: u64, ticks_per_second: u64) -> i16 {
    let t = (elapsed.saturating_mul(60 * 26) / ticks_per_second).min(256) as i32;
    (256 - t * t * (3 * 256 - 2 * t) / (256 * 256)) as i16
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClosePhase {
    Drawer,
    Strip,
}

impl ClosePhase {
    /// Back closes just the drawer. HOME and exit actions also close the strip.
    pub fn next(self, close_home: bool) -> Option<Self> {
        match self {
            Self::Drawer if close_home => Some(Self::Strip),
            _ => None,
        }
    }
}

/// Restore the saved display after the overlay loop, including on failure.
pub fn finish_overlay<T>(
    result: Result<T, alloc::string::String>,
    restore: impl FnOnce() -> Result<(), alloc::string::String>,
) -> Result<T, alloc::string::String> {
    match (result, restore()) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(error), Err(restore_error)) => Err(alloc::format!("{error} {restore_error}")),
    }
}

/// A host must freeze/copy the displayed frame before allowing any overlay
/// painting. A failed presentation must not mark an operation successful.
pub trait OverlayHost {
    type Error;
    fn with_frame<R>(
        &mut self,
        draw: impl FnOnce(&mut [u8], usize, usize, usize, &mut dyn OverlayText) -> R,
    ) -> Result<R, Self::Error>;
    fn present(&mut self) -> Result<(), Self::Error>;
    fn execute(&mut self, request: Request) -> Result<(), Self::Error>;
}

/// Host for a synchronous application-side HOME loop, matching HBC Reborn's
/// `hbc_agent_home()` call pattern. All polling and waits remain app-owned.
pub trait OverlayLoopHost: OverlayHost {
    fn poll_overlay_input(&mut self) -> Result<OverlayInput, Self::Error>;
    fn wait_overlay_frame(&mut self) -> Result<(), Self::Error>;
}

#[derive(Debug, PartialEq)]
pub enum HostFrameError<E> {
    Control(OverlayError),
    Buffer(DrawError),
    Host(E),
    Action { request: Request, error: E },
}

/// This owns only UI policy. Application code retains GX, framebuffer,
/// controller, filesystem and shutdown ownership. Do not invoke from IRQ code.
#[derive(Default)]
pub struct HomeOverlaySession {
    ui: AppHomeOverlay,
}

impl HomeOverlaySession {
    pub fn is_open(&self) -> bool {
        self.ui.is_open()
    }

    /// Application-supplied capabilities only; missing callbacks stay disabled.
    pub fn set_capabilities(&mut self, capabilities: Capabilities) {
        self.ui.set_capabilities(capabilities);
    }

    pub fn set_slot(&mut self, index: usize, slot: Option<Slot>) -> bool {
        self.ui.set_slot(index, slot)
    }

    pub fn open_programmatically(&mut self) -> Result<(), OverlayError> {
        self.ui.open_programmatically()
    }

    /// Run the overlay synchronously in the calling application's thread.
    /// A successful return means the menu closed normally; host failures are
    /// returned and never converted into success. A failed run leaves the
    /// session closed for a later retry. Display restoration is host-owned.
    pub fn run<H: OverlayLoopHost>(
        &mut self,
        host: &mut H,
    ) -> Result<(), HostFrameError<H::Error>> {
        self.open_programmatically()
            .map_err(HostFrameError::Control)?;
        let result = (|| {
            while self.is_open() {
                let input = host.poll_overlay_input().map_err(HostFrameError::Host)?;
                self.frame(host, &input)?;
                if self.is_open() {
                    host.wait_overlay_frame().map_err(HostFrameError::Host)?;
                }
            }
            Ok(())
        })();
        if result.is_err() {
            self.ui.discard_session();
        }
        result
    }

    /// Handle a controller frame and paint the overlay. Actions are completed
    /// only after the host confirms the operation. Failures leave the menu open.
    pub fn frame<H: OverlayHost>(
        &mut self,
        host: &mut H,
        input: &OverlayInput,
    ) -> Result<(), HostFrameError<H::Error>> {
        let action = self
            .ui
            .tick_input_frame(input)
            .map_err(HostFrameError::Control)?;

        // Execute against the application's unmodified frame. In particular,
        // Screenshot must not capture the HOME overlay itself.
        if let FrameAction::Perform(request) = action {
            match host.execute(request) {
                Ok(()) => {
                    self.ui
                        .complete(request, OperationResult::Succeeded)
                        .map_err(HostFrameError::Control)?;
                }
                Err(error) => {
                    self.ui
                        .complete(request, OperationResult::Failed)
                        .map_err(HostFrameError::Control)?;
                    return Err(HostFrameError::Action { request, error });
                }
            }
        }

        if self.ui.is_open() {
            let draw_result = host
                .with_frame(|pixels, width, height, stride, text| {
                    self.ui.draw(pixels, width, height, stride)?;
                    self.ui.draw_labels(width, height, text);
                    Ok::<(), DrawError>(())
                })
                .map_err(HostFrameError::Host)?;
            draw_result.map_err(HostFrameError::Buffer)?;
            host.present().map_err(HostFrameError::Host)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home_overlay_app::Key;

    #[test]
    fn home_close_finishes_the_drawer_before_the_strip() {
        let ticks = 60 * 26;
        assert_eq!(slide_remaining(0, ticks), 256);
        assert_eq!(slide_remaining(128, ticks), 128);
        assert_eq!(slide_remaining(256, ticks), 0);
        assert_eq!(ClosePhase::Drawer.next(false), None);
        assert_eq!(ClosePhase::Drawer.next(true), Some(ClosePhase::Strip));
        assert_eq!(ClosePhase::Strip.next(true), None);
    }

    #[test]
    fn restores_display_after_overlay_failure_and_reports_both_errors() {
        let mut restored = false;
        let result: Result<(), _> = finish_overlay(Err("input failed".into()), || {
            restored = true;
            Err("restore failed".into())
        });
        assert!(restored);
        assert_eq!(result.unwrap_err(), "input failed restore failed");
    }

    #[test]
    fn state_is_closed_by_default() {
        assert!(!HomeOverlaySession::default().is_open());
        assert!(!AppHomeOverlay::default().is_open());
    }
    #[derive(Default)]
    struct FakeText;
    impl OverlayText for FakeText {
        fn draw_text(&mut self, _label: &str, _x: usize, _y: usize, _selected: bool) {}
    }

    struct FakeHost {
        events: alloc::vec::Vec<&'static str>,
        fail_action: bool,
        fail_poll_once: bool,
        pixels: alloc::vec::Vec<u8>,
        text: FakeText,
    }
    impl FakeHost {
        fn new() -> Self {
            Self {
                events: alloc::vec::Vec::new(),
                fail_action: false,
                fail_poll_once: false,
                pixels: alloc::vec![0; 320*240*4],
                text: FakeText,
            }
        }
    }
    impl OverlayHost for FakeHost {
        type Error = &'static str;
        fn with_frame<R>(
            &mut self,
            draw: impl FnOnce(&mut [u8], usize, usize, usize, &mut dyn OverlayText) -> R,
        ) -> Result<R, Self::Error> {
            self.events.push("draw");
            Ok(draw(&mut self.pixels, 320, 240, 320 * 4, &mut self.text))
        }
        fn present(&mut self) -> Result<(), Self::Error> {
            self.events.push("present");
            Ok(())
        }
        fn execute(&mut self, _request: Request) -> Result<(), Self::Error> {
            self.events.push("execute");
            if self.fail_action {
                Err("action failed")
            } else {
                Ok(())
            }
        }
    }

    impl OverlayLoopHost for FakeHost {
        fn poll_overlay_input(&mut self) -> Result<OverlayInput, Self::Error> {
            self.events.push("poll");
            if core::mem::take(&mut self.fail_poll_once) {
                return Err("input unavailable");
            }
            Ok(frame_with(&[Key::Back], &[]))
        }
        fn wait_overlay_frame(&mut self) -> Result<(), Self::Error> {
            self.events.push("wait");
            Ok(())
        }
    }

    fn frame_with(pressed: &[Key], held: &[Key]) -> OverlayInput {
        OverlayInput::from_edges(
            pressed.iter().copied().map(Some),
            held.contains(&Key::Home),
            None,
        )
    }

    #[test]
    fn resume_slot_closes_locally_without_dispatching_a_host_action() {
        for (index, direction) in [(0, Key::Left), (1, Key::Right)] {
            let mut session = HomeOverlaySession::default();
            let mut host = FakeHost::new();
            assert!(session.set_slot(
                index,
                Some(Slot {
                    label: "Resume",
                    request: Request::Close,
                }),
            ));
            session.open_programmatically().unwrap();
            session
                .frame(&mut host, &frame_with(&[direction], &[]))
                .unwrap();
            host.events.clear();
            assert_eq!(
                session.frame(&mut host, &frame_with(&[Key::Confirm], &[])),
                Ok(())
            );
            assert!(!session.is_open());
            assert!(host.events.is_empty());
            session.open_programmatically().unwrap();
        }
    }

    #[test]
    fn screenshot_executes_before_overlay_is_drawn() {
        let mut session = HomeOverlaySession::default();
        let mut host = FakeHost::new();
        session
            .frame(&mut host, &frame_with(&[Key::Home], &[Key::Home]))
            .unwrap();
        session.frame(&mut host, &frame_with(&[], &[])).unwrap();
        session
            .frame(&mut host, &frame_with(&[Key::Right], &[]))
            .unwrap();
        host.events.clear();
        session
            .frame(&mut host, &frame_with(&[Key::Confirm], &[]))
            .unwrap();
        assert_eq!(host.events, ["execute", "draw", "present"]);
    }

    #[test]
    fn action_failure_is_returned_and_menu_stays_open() {
        let mut session = HomeOverlaySession::default();
        let mut host = FakeHost::new();
        session
            .frame(&mut host, &frame_with(&[Key::Home], &[Key::Home]))
            .unwrap();
        session.frame(&mut host, &frame_with(&[], &[])).unwrap();
        session
            .frame(&mut host, &frame_with(&[Key::Right], &[]))
            .unwrap();
        host.fail_action = true;
        let error = session
            .frame(&mut host, &frame_with(&[Key::Confirm], &[]))
            .unwrap_err();
        assert_eq!(
            error,
            HostFrameError::Action {
                request: Request::Screenshot,
                error: "action failed"
            }
        );
        assert!(session.is_open());
    }

    #[test]
    fn synchronous_loop_can_retry_after_host_error() {
        let mut session = HomeOverlaySession::default();
        let mut host = FakeHost::new();
        host.fail_poll_once = true;
        assert_eq!(
            session.run(&mut host),
            Err(HostFrameError::Host("input unavailable"))
        );
        assert!(!session.is_open());
        assert_eq!(session.run(&mut host), Ok(()));
        assert!(!session.is_open());
    }

    #[test]
    fn synchronous_loop_can_open_without_fake_home_input() {
        let mut session = HomeOverlaySession::default();
        let mut host = FakeHost::new();
        session.run(&mut host).unwrap();
        assert!(!session.is_open());
        assert!(host.events.contains(&"poll"));
    }
}
