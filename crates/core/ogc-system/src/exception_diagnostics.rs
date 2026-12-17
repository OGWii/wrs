//! Format a captured exception context without reading live registers or memory.
//!
//! This module does not install exception vectors, replace debugger hooks, or
//! reset the console. The caller owns capture, the output sink, and recovery.
//! In an exception context, use only a sink that is safe there; ordinary video
//! and console APIs are not assumed safe.

use core::fmt;

/// Saved PowerPC exception values. Address values are displayed, not followed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExceptionSnapshot {
    pub vector: u32,
    pub pc: u32,
    pub lr: u32,
    pub msr: u32,
    pub sp: u32,
    pub cr: u32,
    pub ctr: u32,
    pub xer: u32,
}

impl ExceptionSnapshot {
    /// Human-readable reason associated with the native vector ID.
    pub const fn cause(self) -> &'static str {
        match self.vector {
            1 => "System reset",
            2 => "Machine check",
            3 => "Data storage",
            4 => "Instruction storage",
            6 => "Alignment",
            7 => "Program",
            12 => "System call",
            13 => "Trace",
            19 => "Instruction breakpoint",
            _ => "Unknown PowerPC exception",
        }
    }
}

impl fmt::Display for ExceptionSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{} (vector 0x{:02X})", self.cause(), self.vector)?;
        writeln!(f, "PC {:08X}  LR {:08X}", self.pc, self.lr)?;
        writeln!(f, "MSR {:08X}  SP {:08X}", self.msr, self.sp)?;
        writeln!(
            f,
            "CR {:08X}  CTR {:08X}  XER {:08X}",
            self.cr, self.ctr, self.xer
        )?;
        f.write_str("Use the loader's recovery controls or restart the console.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::fmt::Write;

    struct Fixed {
        bytes: [u8; 256],
        len: usize,
    }

    impl Write for Fixed {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            let end = self.len.checked_add(text.len()).ok_or(fmt::Error)?;
            self.bytes
                .get_mut(self.len..end)
                .ok_or(fmt::Error)?
                .copy_from_slice(text.as_bytes());
            self.len = end;
            Ok(())
        }
    }

    #[test]
    fn saved_values_are_displayed_in_priority_order() {
        let frame = ExceptionSnapshot {
            vector: 3,
            pc: 0x1234,
            lr: 0xaabb_ccdd,
            msr: 0x20,
            sp: u32::MAX,
            cr: 1,
            ctr: 2,
            xer: 3,
        };
        let mut buffer = Fixed {
            bytes: [0; 256],
            len: 0,
        };
        assert!(write!(&mut buffer, "{frame}").is_ok());
        assert_eq!(
            &buffer.bytes[..buffer.len],
            b"Data storage (vector 0x03)\nPC 00001234  LR AABBCCDD\nMSR 00000020  SP FFFFFFFF\nCR 00000001  CTR 00000002  XER 00000003\nUse the loader's recovery controls or restart the console."
        );
        assert_eq!(
            ExceptionSnapshot {
                vector: u32::MAX,
                ..frame
            }
            .cause(),
            "Unknown PowerPC exception"
        );
    }
}
