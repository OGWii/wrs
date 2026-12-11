//! Portable layout for the optional Reborn DEV menu.
use alloc::{string::String, vec::Vec};

pub type Rows = Vec<(&'static str, String)>;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum View {
    #[default]
    Actions,
    Info,
    Log,
    Detail(InfoPage),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InfoPage {
    System,
    Video,
    Storage,
    Usb,
    Network,
}

impl InfoPage {
    pub const ALL: [Self; 5] = [
        Self::System,
        Self::Video,
        Self::Storage,
        Self::Usb,
        Self::Network,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Video => "Video",
            Self::Storage => "Storage",
            Self::Usb => "USB",
            Self::Network => "Network",
        }
    }
}

pub const ACTIONS: [&str; 8] = [
    "Actions",
    "Info",
    "Restart app",
    "Pause",
    "Save",
    "Log",
    "Reset remotes",
    "Sync clock",
];

pub const PANEL_WIDTH: usize = 400;
pub const BUTTON_HEIGHT: usize = 30;

impl View {
    pub const fn count(self) -> usize {
        match self {
            Self::Actions => ACTIONS.len(),
            Self::Info => 2 + InfoPage::ALL.len(),
            Self::Log | Self::Detail(_) => 0,
        }
    }

    pub const fn height(self) -> usize {
        match self {
            Self::Actions => 190,
            Self::Info => 282,
            Self::Log | Self::Detail(_) => 246,
        }
    }

    pub fn button(self, index: usize) -> (usize, usize, usize) {
        if self == Self::Info && index >= 2 {
            (10 + (index - 2) * 77, 240, 72)
        } else {
            (10 + index % 2 * 195, 10 + index / 2 * 38, 185)
        }
    }

    pub fn label(self, index: usize) -> &'static str {
        match self {
            Self::Actions => ACTIONS.get(index).copied().unwrap_or(""),
            Self::Info => match index {
                0 => "Actions",
                1 => "Info",
                _ => InfoPage::ALL.get(index - 2).map_or("", |page| page.label()),
            },
            _ => "",
        }
    }
}
