//! Bound one WPAD scan and distinguish downstream backpressure from bad input.

const FRAME_BUDGET: usize = 64;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum DrainStop {
    Retry,
    LostHead,
}

pub(crate) fn drain_events<T>(
    mut peek: impl FnMut() -> Option<T>,
    mut process: impl FnMut(T) -> Result<(), i32>,
    mut retire: impl FnMut() -> bool,
    retry_code: i32,
) -> Result<Option<i32>, DrainStop> {
    let mut first_error = None;
    for _ in 0..FRAME_BUDGET {
        let Some(event) = peek() else { break };
        let result = process(event);
        if result == Err(retry_code) {
            return Err(DrainStop::Retry);
        }
        if !retire() {
            return Err(DrainStop::LostHead);
        }
        if let Err(error) = result {
            first_error.get_or_insert(error);
        }
    }
    Ok(first_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn malformed_is_consumed_while_full_head_can_retry() {
        let events = [0, 1, 2, 3];
        let cursor = Cell::new(0);
        let output = Cell::new(0);
        let full = Cell::new(true);
        let drain = || {
            drain_events(
                || events.get(cursor.get()).copied(),
                |event| match event {
                    0 => Err(-5),
                    2 if full.get() => Err(-1000),
                    _ => {
                        output.set(output.get() * 10 + event);
                        Ok(())
                    }
                },
                || {
                    cursor.set(cursor.get() + 1);
                    true
                },
                -1000,
            )
        };
        assert_eq!(drain(), Err(DrainStop::Retry));
        assert_eq!(output.get(), 1);
        assert_eq!(&events[cursor.get()..], &[2, 3]);
        full.set(false);
        assert_eq!(drain(), Ok(None));
        assert_eq!(output.get(), 123);
    }

    #[test]
    fn queued_reports_do_not_starve_the_render_thread() {
        let retired = Cell::new(0);
        assert_eq!(
            drain_events(
                || Some(()),
                |_| Ok(()),
                || {
                    retired.set(retired.get() + 1);
                    true
                },
                -1000
            ),
            Ok(None)
        );
        assert_eq!(retired.get(), FRAME_BUDGET);
    }
}
