//! Speaker operation identifiers. Hardware output stays in the app.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sound {
    Tune(TestFormat),
    Wav,
}

impl Sound {
    pub fn from_hbck(key: u8) -> Option<Self> {
        match key {
            b'1' => Some(Self::Tune(TestFormat::Adpcm)),
            b'2' => Some(Self::Tune(TestFormat::Pcm)),
            b'w' => Some(Self::Wav),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TestFormat {
    Adpcm,
    Pcm,
}

impl TestFormat {
    pub const fn sample_rate(self) -> u32 {
        match self {
            Self::Adpcm => 6_000,
            Self::Pcm => 3_000,
        }
    }
}
