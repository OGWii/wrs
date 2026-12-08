/// Portable controller button bitset.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Buttons {
    bits: u32,
}

impl Buttons {
    pub const A: Self = Self { bits: 1 << 0 };
    pub const B: Self = Self { bits: 1 << 1 };
    pub const X: Self = Self { bits: 1 << 2 };
    pub const Y: Self = Self { bits: 1 << 3 };
    pub const UP: Self = Self { bits: 1 << 4 };
    pub const DOWN: Self = Self { bits: 1 << 5 };
    pub const LEFT: Self = Self { bits: 1 << 6 };
    pub const RIGHT: Self = Self { bits: 1 << 7 };
    pub const START: Self = Self { bits: 1 << 8 };
    pub const SELECT: Self = Self { bits: 1 << 9 };
    pub const HOME: Self = Self { bits: 1 << 10 };
    pub const L: Self = Self { bits: 1 << 11 };
    pub const R: Self = Self { bits: 1 << 12 };
    pub const ZL: Self = Self { bits: 1 << 13 };
    pub const ZR: Self = Self { bits: 1 << 14 };
    pub const L_STICK: Self = Self { bits: 1 << 15 };
    pub const R_STICK: Self = Self { bits: 1 << 16 };
    pub const SL: Self = Self { bits: 1 << 17 };
    pub const SR: Self = Self { bits: 1 << 18 };
    pub const CAPTURE: Self = Self { bits: 1 << 19 };
    pub const Z: Self = Self { bits: 1 << 20 };

    pub const fn empty() -> Self {
        Self { bits: 0 }
    }

    pub const fn from_bits(bits: u32) -> Self {
        Self { bits }
    }

    pub const fn bits(self) -> u32 {
        self.bits
    }

    pub const fn contains(self, button: Self) -> bool {
        self.bits & button.bits != 0
    }

    pub const fn is_empty(self) -> bool {
        self.bits == 0
    }

    pub fn insert(&mut self, button: Self) {
        self.bits |= button.bits;
    }

    pub fn remove(&mut self, button: Self) {
        self.bits &= !button.bits;
    }
}

impl core::ops::BitOr for Buttons {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self {
            bits: self.bits | rhs.bits,
        }
    }
}

impl core::ops::BitOrAssign for Buttons {
    fn bitor_assign(&mut self, rhs: Self) {
        self.bits |= rhs.bits;
    }
}

impl core::ops::BitAnd for Buttons {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        Self {
            bits: self.bits & rhs.bits,
        }
    }
}

/// Normalized analog axes and trigger values.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Axes {
    pub left_x: i16,
    pub left_y: i16,
    pub right_x: i16,
    pub right_y: i16,
    pub left_trigger: u8,
    pub right_trigger: u8,
}

impl Axes {
    /// Clamp stick values to the common symmetric normalized range.
    pub fn clamp_normalized(self) -> Self {
        Self {
            left_x: self.left_x.clamp(-32767, 32767),
            left_y: self.left_y.clamp(-32767, 32767),
            right_x: self.right_x.clamp(-32767, 32767),
            right_y: self.right_y.clamp(-32767, 32767),
            ..self
        }
    }
}

/// Controller family detected by a bus probe or report parser.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ControllerKind {
    Unknown,
    GameCube,
    WiiRemote,
    WiiClassic,
    WiiUPro,
    JoyConLeft,
    JoyConRight,
    JoyConPair,
    SwitchPro,
    XboxOne,
    GenericBluetoothHid,
    GenericUsbHid,
}

/// Physical or logical source for a controller state.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ControllerSource {
    Unknown,
    GameCube(u8),
    WiiBluetooth(u8),
    UsbHid(u8),
    /// One port on a Nintendo Wii U GameCube USB adapter.
    UsbGameCube {
        adapter_slot: u8,
        port: u8,
    },
    BluetoothHid(u8),
    BluetoothHidPair(u8, u8),
}

/// Physical link as reported by the console-side transport.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum ControllerConnection {
    #[default]
    Unknown,
    Wired,
    Wireless,
}

impl ControllerConnection {
    /// HID sources identify the host link; GameCube ports need device status.
    pub const fn for_device(source: ControllerSource, kind: ControllerKind) -> Self {
        if matches!(
            kind,
            ControllerKind::JoyConLeft | ControllerKind::JoyConRight | ControllerKind::JoyConPair
        ) {
            return Self::Wireless;
        }
        match source {
            ControllerSource::WiiBluetooth(_)
            | ControllerSource::BluetoothHid(_)
            | ControllerSource::BluetoothHidPair(_, _) => Self::Wireless,
            ControllerSource::UsbHid(_) => Self::Wired,
            _ => Self::Unknown,
        }
    }
}
