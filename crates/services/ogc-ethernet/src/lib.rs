#![no_std]

//! Frame access independent of USB and IP. Frames exclude the FCS.
pub trait EthernetDevice {
    type Error;
    fn mac(&self) -> [u8; 6];
    fn mtu(&self) -> usize;
    fn link_up(&self) -> bool;
    /// Process at most budget completions and report delayed errors.
    fn poll(&mut self, now_ms: u64, budget: usize) -> Result<(), Self::Error>;
    /// Copy a complete frame. Return None if the queue is empty.
    /// A short destination must return an error without consuming the frame.
    fn receive(&mut self, dst: &mut [u8]) -> Result<Option<usize>, Self::Error>;
    /// Copy a frame before returning true. Return false if the queue is full.
    /// Acceptance does not imply transmission.
    fn try_send(&mut self, frame: &[u8]) -> Result<bool, Self::Error>;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Loopback(Option<[u8; 60]>);
    impl EthernetDevice for Loopback {
        type Error = ();
        fn mac(&self) -> [u8; 6] {
            [2, 0, 0, 0, 0, 1]
        }
        fn mtu(&self) -> usize {
            1500
        }
        fn link_up(&self) -> bool {
            true
        }
        fn poll(&mut self, _: u64, _: usize) -> Result<(), ()> {
            Ok(())
        }
        fn receive(&mut self, dst: &mut [u8]) -> Result<Option<usize>, ()> {
            let Some(frame) = self.0 else { return Ok(None) };
            dst.get_mut(..frame.len())
                .ok_or(())?
                .copy_from_slice(&frame);
            self.0 = None;
            Ok(Some(frame.len()))
        }
        fn try_send(&mut self, frame: &[u8]) -> Result<bool, ()> {
            if self.0.is_some() {
                return Ok(false);
            }
            self.0 = Some(frame.try_into().map_err(|_| ())?);
            Ok(true)
        }
    }

    #[test]
    fn loopback_preserves_queued_frame_on_backpressure() {
        let mut dev = Loopback(None);
        let mut frame = [1; 60];
        assert_eq!(dev.try_send(&frame), Ok(true));
        frame.fill(2);
        assert_eq!(dev.try_send(&frame), Ok(false));
        assert_eq!(dev.receive(&mut frame[..59]), Err(()));
        assert_eq!(dev.receive(&mut frame), Ok(Some(60)));
        assert_eq!(frame, [1; 60]);
        assert_eq!(dev.receive(&mut frame), Ok(None));
    }
}
