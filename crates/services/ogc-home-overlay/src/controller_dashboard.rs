//! Shared controller menu state. Applications own device operations and presentation.

use ogc_bt_sync::{
    BluetoothControllerName, ConnectionFailure, ConnectionFailureDetail, ConnectionStage, Failure,
    HciOpcode, switch::SwitchSetupError,
};
use ogc_controller::{
    Buttons, ControllerConnection, ControllerId, ControllerKind, ControllerRoster,
    ControllerSnapshot, ControllerSource, ControllerState, RosterAction, RosterPlayer,
};

use crate::Key;

pub const CONTROLLER_SLOTS_FULL: &str = "All player slots full. Free a slot to add a controller.";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HomeRosterFocus {
    Find(u8),
    Test(u8),
    More(u8),
    #[default]
    Scan,
    ChangeOrder,
    WirelessSettings,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HomeRosterAction {
    Pass,
    Activate(HomeRosterFocus),
    Close,
}

impl HomeRosterFocus {
    const CARDS: [[Self; 6]; 2] = [
        [
            Self::Find(0),
            Self::Test(0),
            Self::More(0),
            Self::Find(1),
            Self::Test(1),
            Self::More(1),
        ],
        [
            Self::Find(2),
            Self::Test(2),
            Self::More(2),
            Self::Find(3),
            Self::Test(3),
            Self::More(3),
        ],
    ];

    pub fn buttons() -> impl Iterator<Item = Self> {
        Self::CARDS.into_iter().flatten().chain([
            Self::Scan,
            Self::ChangeOrder,
            Self::WirelessSettings,
        ])
    }

    pub fn update(
        &mut self,
        pressed: impl IntoIterator<Item = Key, IntoIter: Clone>,
        confirm: Option<Self>,
    ) -> HomeRosterAction {
        let mut pressed = pressed.into_iter();
        if pressed.clone().any(|key| key == Key::Home) {
            return HomeRosterAction::Close;
        }
        if pressed.clone().any(|key| key == Key::Back) {
            return HomeRosterAction::Pass;
        }
        if let Some(target) = confirm {
            *self = target;
            return HomeRosterAction::Activate(target);
        }
        let direction =
            pressed.find(|&key| matches!(key, Key::Up | Key::Down | Key::Left | Key::Right));
        *self = match (*self, direction) {
            (Self::Scan, Some(Key::Up)) => Self::Find(2),
            (Self::Scan, Some(Key::Right)) => Self::ChangeOrder,
            (Self::ChangeOrder, Some(Key::Left)) => Self::Scan,
            (Self::ChangeOrder, Some(Key::Right)) => Self::WirelessSettings,
            (Self::ChangeOrder, Some(Key::Up)) => Self::More(2),
            (Self::WirelessSettings, Some(Key::Left)) => Self::ChangeOrder,
            (Self::WirelessSettings, Some(Key::Up)) => Self::Find(3),
            (Self::Scan | Self::ChangeOrder | Self::WirelessSettings, _) => *self,
            (target, direction) => {
                let Some(index) = Self::CARDS
                    .into_iter()
                    .flatten()
                    .position(|button| button == target)
                else {
                    *self = Self::default();
                    return HomeRosterAction::Pass;
                };
                let columns = Self::CARDS[0].len();
                let (row, col) = (index / columns, index % columns);
                match direction {
                    Some(Key::Up) => Self::CARDS[row.saturating_sub(1)][col],
                    Some(Key::Down) if row == 0 => Self::CARDS[1][col],
                    Some(Key::Down) if col < 2 => Self::Scan,
                    Some(Key::Down) if col < 4 => Self::ChangeOrder,
                    Some(Key::Down) => Self::WirelessSettings,
                    Some(Key::Left) => Self::CARDS[row][col.saturating_sub(1)],
                    Some(Key::Right) => Self::CARDS[row][(col + 1).min(columns - 1)],
                    _ => *self,
                }
            }
        };
        HomeRosterAction::Pass
    }
}

/// HOME's player light represents a roster slot, not battery availability.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HomePlayer {
    #[default]
    Empty,
    Connected {
        battery: Option<u8>,
    },
}

/// Select a Wii Remote by its physical channel, not its roster position.
pub fn wii_remote_channel(player: RosterPlayer) -> Option<u8> {
    match (player.id.source, player.kind) {
        (
            ControllerSource::WiiBluetooth(channel @ 0..=3),
            ControllerKind::WiiRemote | ControllerKind::WiiClassic,
        ) => Some(channel),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WiiRemoteExtension {
    None,
    Nunchuk,
    Classic,
    Guitar,
    BalanceBoard,
    Unknown,
}

impl WiiRemoteExtension {
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Nunchuk => "Nunchuk",
            Self::Classic => "Classic Controller",
            Self::Guitar => "Guitar",
            Self::BalanceBoard => "Balance Board",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WiiRemoteDetails {
    pub battery_percent: u8,
    pub extension: WiiRemoteExtension,
}

impl WiiRemoteDetails {
    pub fn new(raw_battery: u8, extension: WiiRemoteExtension) -> Self {
        Self {
            battery_percent: (u16::from(raw_battery) * 100 / 208).min(100) as u8,
            extension,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WiiRemoteDetailsTarget {
    pub slot: u8,
    player: RosterPlayer,
}

impl WiiRemoteDetailsTarget {
    pub fn new(slot: u8, player: RosterPlayer) -> Option<Self> {
        wii_remote_channel(player)?;
        Some(Self { slot, player })
    }

    pub fn player(&self) -> RosterPlayer {
        self.player
    }

    /// Don't show telemetry from a new controller occupying the same channel.
    pub fn channel(&self, snapshot: &ControllerSnapshot) -> Option<u8> {
        let channel = wii_remote_channel(self.player)?;
        snapshot.connected_state(self.player.id).map(|_| channel)
    }
}

/// Actions on the per-remote details panel; the same order drives focus and hit tests.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RemoteDetailsAction {
    #[default]
    Back,
    Rumble,
    VolumeDown,
    VolumeUp,
    Test,
    Calibrate,
    Disconnect,
}

impl RemoteDetailsAction {
    pub const ORDER: [Self; 7] = [
        Self::Back,
        Self::Rumble,
        Self::VolumeDown,
        Self::VolumeUp,
        Self::Test,
        Self::Calibrate,
        Self::Disconnect,
    ];

    pub fn move_focus(self, input: Key) -> Self {
        let step = match input {
            Key::Left | Key::Up => Self::ORDER.len() - 1,
            Key::Right | Key::Down => 1,
            _ => return self,
        };
        let current = Self::ORDER
            .iter()
            .position(|item| *item == self)
            .unwrap_or(0);
        Self::ORDER[(current + step) % Self::ORDER.len()]
    }

    pub fn enabled(self, connected: bool, controls: RemoteSession) -> bool {
        self == Self::Back
            || (connected
                && match self {
                    Self::VolumeDown => controls.volume > 0,
                    Self::VolumeUp => controls.volume < 10,
                    _ => true,
                })
    }
}

/// Session controls are tied to the connection identity, never just the channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RemoteSession {
    pub rumble: bool,
    pub volume: u8,
}

impl Default for RemoteSession {
    fn default() -> Self {
        Self {
            rumble: true,
            volume: 10,
        }
    }
}

impl RemoteSession {
    pub fn adjust_volume(&mut self, up: bool) {
        self.volume = if up {
            (self.volume + 1).min(10)
        } else {
            self.volume.saturating_sub(1)
        };
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CalibrationStatus {
    Waiting(u8),
    Measuring(u8),
    Ready([u16; 3]),
    NoSamples,
}

/// Observe a level pose without writing factory calibration. Match Reborn's
/// five-second set-down delay and sixty valid samples, but bound stale reads.
pub struct RemoteCalibration {
    start_ms: u64,
    count: u8,
    sum: [u32; 3],
}

impl RemoteCalibration {
    pub fn new(now_ms: u64) -> Self {
        Self {
            start_ms: now_ms,
            count: 0,
            sum: [0; 3],
        }
    }

    pub fn sample(&mut self, now_ms: u64, accel: Option<[u16; 3]>) {
        if matches!(self.status(now_ms), CalibrationStatus::Measuring(_))
            && let Some(accel) = accel
        {
            self.count += 1;
            for (sum, value) in self.sum.iter_mut().zip(accel) {
                *sum += u32::from(value);
            }
        }
    }

    pub fn status(&self, now_ms: u64) -> CalibrationStatus {
        let elapsed = now_ms.saturating_sub(self.start_ms);
        if self.count == 60 {
            CalibrationStatus::Ready(self.sum.map(|value| (value / 60) as u16))
        } else if elapsed < 5000 {
            CalibrationStatus::Waiting((5000 - elapsed).div_ceil(1000) as u8)
        } else if elapsed < 12_000 {
            CalibrationStatus::Measuring((u16::from(self.count) * 100 / 60) as u8)
        } else {
            CalibrationStatus::NoSamples
        }
    }
}

/// The audio test follows the assigned controller's channel, not its player number.
pub fn speaker_test_channel(player: ogc_controller::RosterPlayer) -> Option<u8> {
    wii_remote_channel(player)
}

/// A live test is bound to the exact assigned controller, not a reused port.
#[derive(Clone, Copy, Debug)]
pub struct LiveControllerTest {
    pub player: RosterPlayer,
    pub slot: u8,
    back_since_ms: Option<u64>,
    speaker_since_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveTestAction {
    Stay,
    Back,
    Speaker,
}

impl LiveControllerTest {
    pub const HOLD_MS: u64 = 650;

    pub fn new(player: RosterPlayer, slot: u8) -> Self {
        Self {
            player,
            slot,
            back_since_ms: None,
            speaker_since_ms: None,
        }
    }

    pub fn sample(&self, snapshot: &ControllerSnapshot) -> Option<ControllerState> {
        snapshot.connected_state(self.player.id).copied()
    }

    pub fn update(&mut self, now_ms: u64, back_held: bool, speaker_held: bool) -> LiveTestAction {
        let ready = |since: &mut Option<u64>, held| {
            if held {
                now_ms.saturating_sub(*since.get_or_insert(now_ms)) >= Self::HOLD_MS
            } else {
                *since = None;
                false
            }
        };
        if ready(&mut self.back_since_ms, back_held) {
            LiveTestAction::Back
        } else if ready(&mut self.speaker_since_ms, speaker_held) {
            self.speaker_since_ms = None;
            LiveTestAction::Speaker
        } else {
            LiveTestAction::Stay
        }
    }
}

pub fn has_locator(player: ogc_controller::RosterPlayer, link: ControllerConnection) -> bool {
    match player.id.source {
        ControllerSource::GameCube(_) | ControllerSource::UsbGameCube { .. } => {
            link == ControllerConnection::Wired
        }
        ControllerSource::WiiBluetooth(_) => speaker_test_channel(player).is_some(),
        ControllerSource::BluetoothHid(_) | ControllerSource::BluetoothHidPair(..) => matches!(
            player.kind,
            ControllerKind::SwitchPro
                | ControllerKind::JoyConLeft
                | ControllerKind::JoyConRight
                | ControllerKind::JoyConPair
        ),
        _ => false,
    }
}

/// An input decision for the modal order editor. HOME takes precedence over
/// Back, and Back takes precedence over keyboard or pointer confirmation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PlayerOrderAction {
    #[default]
    Stay,
    Apply,
    Cancel,
    CloseHome,
}

impl PlayerOrderAction {
    pub fn from_keys(keys: impl IntoIterator<Item = Key>, pointer_apply: bool) -> Self {
        let mut result = if pointer_apply {
            Self::Apply
        } else {
            Self::Stay
        };
        for key in keys {
            match key {
                Key::Home => return Self::CloseHome,
                Key::Back => result = Self::Cancel,
                Key::Confirm if result == Self::Stay => result = Self::Apply,
                _ => {}
            }
        }
        result
    }
}

#[derive(Default)]
struct SlotMetadata {
    connections: [ControllerConnection; 4],
    colors: [ogc_controller::ControllerColors; 4],
}

impl SlotMetadata {
    fn sample(snapshot: &ControllerSnapshot, slots: &[Option<RosterPlayer>; 4]) -> Self {
        Self {
            connections: slots.map(|player| {
                player.map_or(ControllerConnection::Unknown, |p| {
                    snapshot.connection(p.id.source)
                })
            }),
            colors: slots.map(|player| player.map_or([None; 2], |p| snapshot.colors(p.id.source))),
        }
    }
}

struct PlayerOrder {
    roster: ControllerRoster,
    metadata: SlotMetadata,
}

pub struct ControllerDashboard {
    roster: ControllerRoster,
    pending_order: Option<PlayerOrder>,
    metadata: SlotMetadata,
    open: bool,
    discovery: Discovery,
    connecting_notice: Option<(BluetoothControllerName, alloc::string::String)>,
    last_named_stage: Option<(BluetoothControllerName, ConnectionStage)>,
    joycon_session_bonds: u8,
    joycon_provisional_keys: u8,
    #[cfg(feature = "native-radio-diagnostics")]
    pub radio_trace: BluetoothScan,
    remote_sessions: [Option<(ControllerId, RemoteSession)>; 4],
    remote_rumble_default: bool,
}

#[derive(Default)]
enum Discovery {
    #[default]
    Idle,
    Pending {
        initial: BluetoothScan,
        phase: ScanPhase,
    },
    Connected,
    Empty,
    NotConnected,
    Diagnostic(alloc::string::String),
    Failed,
}

#[derive(Clone, Copy)]
enum ScanPhase {
    Scanning,
    Connecting,
}

#[derive(Clone, Copy, Default)]
pub struct BluetoothScan {
    pub searching: bool,
    pub connecting: bool,
    pub connecting_name: Option<BluetoothControllerName>,
    pub connecting_stage: Option<ConnectionStage>,
    pub inquiry_failed: bool,
    pub adapter_failed: bool,
    pub adapter_error: Option<Failure>,
    pub last_connection_failure: Option<ConnectionFailure>,
    pub hci_status: Option<u8>,
    pub failed_opcode: Option<HciOpcode>,
    pub command_failures: u32,
    pub connection_attempts: u32,
    pub ready_connections: u32,
    pub joycon_session_bonds: u8,
    pub joycon_provisional_keys: u8,
    #[cfg(feature = "native-radio-diagnostics")]
    pub input_channel_failure: Option<ogc_bt_sync::InputChannelTrace>,
    #[cfg(feature = "native-radio-diagnostics")]
    pub link_key_matches: u32,
    #[cfg(feature = "native-radio-diagnostics")]
    pub link_key_misses: u32,
    #[cfg(feature = "native-radio-diagnostics")]
    pub last_authentication_status: Option<u8>,
}

impl Default for ControllerDashboard {
    fn default() -> Self {
        Self {
            roster: ControllerRoster::with_automatic_bluetooth(),
            pending_order: None,
            metadata: SlotMetadata::default(),
            open: false,
            discovery: Discovery::Idle,
            connecting_notice: None,
            last_named_stage: None,
            remote_sessions: [None; 4],
            remote_rumble_default: true,
            joycon_session_bonds: 0,
            joycon_provisional_keys: 0,
            #[cfg(feature = "native-radio-diagnostics")]
            radio_trace: BluetoothScan::default(),
        }
    }
}

impl ControllerDashboard {
    /// Return the assigned player number for a native WPAD channel, if assigned.
    pub fn wii_player(&self, channel: u8) -> Option<u8> {
        self.slots()
            .iter()
            .position(|slot| slot.and_then(wii_remote_channel) == Some(channel))
            .map(|index| index as u8)
    }

    pub fn remote_session(&self, id: ControllerId) -> RemoteSession {
        let ControllerSource::WiiBluetooth(channel) = id.source else {
            return RemoteSession::default();
        };
        self.remote_sessions
            .get(usize::from(channel))
            .copied()
            .flatten()
            .filter(|(owner, _)| *owner == id)
            .map_or_else(
                || RemoteSession {
                    rumble: self.remote_rumble_default,
                    ..RemoteSession::default()
                },
                |(_, session)| session,
            )
    }

    pub fn remote_rumble_default(&self) -> bool {
        self.remote_rumble_default
    }

    pub fn set_all_remote_rumble(&mut self, enabled: bool) {
        self.remote_rumble_default = enabled;
        for (_, session) in self.remote_sessions.iter_mut().flatten() {
            session.rumble = enabled;
        }
    }

    pub fn set_remote_session(&mut self, id: ControllerId, session: RemoteSession) {
        if let ControllerSource::WiiBluetooth(channel) = id.source
            && let Some(entry) = self.remote_sessions.get_mut(usize::from(channel))
        {
            *entry = Some((id, session));
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open_panel(&mut self) {
        self.open = true;
    }

    pub fn close_panel(&mut self) {
        self.open = false;
        self.pending_order = None;
    }

    pub fn start_player_order(&mut self) {
        let roster = self.roster.begin_bluetooth_order();
        // The first editor frame already shows fixed wired slots and their metadata.
        let mut metadata = SlotMetadata::default();
        for (i, slot) in roster.slots().iter().enumerate() {
            if slot.is_some() {
                metadata.connections[i] = self.metadata.connections[i];
                metadata.colors[i] = self.metadata.colors[i];
            }
        }
        self.pending_order = Some(PlayerOrder { roster, metadata });
    }

    pub fn is_ordering(&self) -> bool {
        self.pending_order.is_some()
    }

    /// Apply against the same snapshot that was used to collect the last chord.
    pub fn finish_player_order(&mut self, apply: bool, snapshot: &ControllerSnapshot) {
        self.commit_order(apply, snapshot);
    }

    pub(crate) fn commit_order(&mut self, apply: bool, snapshot: &ControllerSnapshot) -> bool {
        let Some(order) = self.pending_order.take() else {
            return false;
        };
        if !apply {
            return false;
        }
        let committed = self.roster.try_apply_bluetooth_order(order.roster);
        self.metadata = SlotMetadata::sample(snapshot, self.roster.slots());
        committed
    }

    /// Direct editor only. Keep fixed assignments live even while waiting
    /// for release, but never admit a grip chord during that wait.
    pub(crate) fn update_direct_order(&mut self, snapshot: &ControllerSnapshot, waiting: bool) {
        self.sample_roster(snapshot, false, false, false, waiting);
    }

    pub fn display_slots(&self) -> &[Option<RosterPlayer>; 4] {
        self.pending_order
            .as_ref()
            .map_or(&self.roster, |p| &p.roster)
            .slots()
    }

    pub fn display_connections(&self) -> &[ControllerConnection; 4] {
        &self
            .pending_order
            .as_ref()
            .map_or(&self.metadata, |p| &p.metadata)
            .connections
    }

    pub fn display_colors(&self, index: usize) -> ogc_controller::ControllerColors {
        self.pending_order
            .as_ref()
            .map_or(&self.metadata, |p| &p.metadata)
            .colors[index]
    }

    pub fn slots(&self) -> &[Option<ogc_controller::RosterPlayer>; 4] {
        self.roster.slots()
    }

    pub fn home_players(
        &self,
        mut read_wii_battery: impl FnMut(u8) -> Option<u8>,
    ) -> [HomePlayer; 4] {
        self.slots().map(|player| match player {
            Some(player) => HomePlayer::Connected {
                battery: wii_remote_channel(player).and_then(&mut read_wii_battery),
            },
            None => HomePlayer::Empty,
        })
    }

    pub fn connections(&self) -> &[ControllerConnection; 4] {
        &self.metadata.connections
    }

    pub fn colors(&self, index: usize) -> ogc_controller::ControllerColors {
        self.metadata.colors[index]
    }

    pub fn is_full(&self) -> bool {
        self.slots().iter().all(Option::is_some)
    }

    pub fn status(&self) -> Option<&str> {
        if self.is_full() {
            return Some(CONTROLLER_SLOTS_FULL);
        }
        match self.discovery {
            Discovery::Idle => None,
            Discovery::Pending {
                phase: ScanPhase::Scanning,
                ..
            } => Some("Scanning. Put the controller in pairing mode."),
            Discovery::Pending {
                phase: ScanPhase::Connecting,
                ..
            } => Some(
                self.connecting_notice
                    .as_ref()
                    .map_or("Finishing Bluetooth connection...", |(_, label)| {
                        label.as_str()
                    }),
            ),
            Discovery::Connected => Some("Bluetooth controller connected."),
            Discovery::Empty => Some("Scan ended. No new controller connected."),
            Discovery::NotConnected => Some("Bluetooth connection did not complete."),
            Discovery::Failed => Some("Scan failed. Try again."),
            Discovery::Diagnostic(ref text) => Some(text),
        }
    }

    pub fn request_discovery(
        &mut self,
        start: impl FnOnce() -> (bool, BluetoothScan),
    ) -> Result<(), &'static str> {
        if self.is_full() {
            return Err(CONTROLLER_SLOTS_FULL);
        }
        let (accepted, initial) = start();
        self.discovery_requested(accepted, initial);
        if accepted {
            Ok(())
        } else {
            Err("Could not start Bluetooth scan.")
        }
    }

    fn discovery_requested(&mut self, accepted: bool, initial: BluetoothScan) {
        if accepted && initial.searching && matches!(self.discovery, Discovery::Pending { .. }) {
            return;
        }
        self.connecting_notice = None;
        self.last_named_stage = None;
        self.discovery = if accepted {
            Discovery::Pending {
                initial,
                phase: ScanPhase::Scanning,
            }
        } else {
            Discovery::Failed
        };
    }

    pub fn joycon_session_bonds(&self) -> u8 {
        self.joycon_session_bonds
    }

    pub fn joycon_provisional_keys(&self) -> u8 {
        self.joycon_provisional_keys
    }

    pub fn observe_discovery(&mut self, observed: BluetoothScan) {
        self.joycon_session_bonds = observed.joycon_session_bonds;
        self.joycon_provisional_keys = observed.joycon_provisional_keys;
        #[cfg(feature = "native-radio-diagnostics")]
        {
            self.radio_trace = observed;
        }
        let Discovery::Pending { mut initial, .. } = self.discovery else {
            return;
        };
        if let (Some(name), Some(stage)) = (observed.connecting_name, observed.connecting_stage) {
            self.last_named_stage = Some((name, stage));
        }
        let new_failure = observed.last_connection_failure.filter(|failure| {
            initial.last_connection_failure.map(|old| old.sequence) != Some(failure.sequence)
        });
        let inquiry_failed =
            observed.inquiry_failed && observed.command_failures != initial.command_failures;
        self.discovery = if observed.adapter_failed || inquiry_failed {
            if let Some(failure) = new_failure {
                Discovery::Diagnostic(connection_failure_label(failure))
            } else if inquiry_failed && let Some(status) = observed.hci_status {
                Discovery::Diagnostic(alloc::format!(
                    "Bluetooth scan failed (HCI 0x{status:02X})."
                ))
            } else if observed.adapter_failed {
                match (observed.adapter_error, observed.failed_opcode) {
                    (Some(Failure::Transport(code)), _) => Discovery::Diagnostic(alloc::format!(
                        "Bluetooth adapter failed (IOS {code})."
                    )),
                    (Some(Failure::Timeout), Some(opcode)) => {
                        Discovery::Diagnostic(alloc::format!(
                            "Bluetooth adapter timed out (opcode 0x{:04X}).",
                            opcode.raw()
                        ))
                    }
                    _ => Discovery::Failed,
                }
            } else {
                Discovery::Failed
            }
        } else if observed.searching || observed.connecting {
            // Once the adapter identifies a pending controller, show it even
            // if the rest of the inquiry is still running.
            let phase = if observed.searching && observed.connecting_name.is_none() {
                ScanPhase::Scanning
            } else {
                ScanPhase::Connecting
            };
            // A radio reset lowers cumulative counts. Use the lower baseline
            // for later events, but never count the drop itself as progress.
            initial.ready_connections = initial.ready_connections.min(observed.ready_connections);
            initial.connection_attempts = initial
                .connection_attempts
                .min(observed.connection_attempts);
            Discovery::Pending { initial, phase }
        } else if observed.ready_connections > initial.ready_connections {
            Discovery::Connected
        } else if let Some(failure) = new_failure {
            Discovery::Diagnostic(connection_failure_label(failure))
        } else if let Some((name, stage)) = self.last_named_stage {
            // The adapter may have reset between samples. Preserve the last
            // observed stage, without claiming it was a reported failure.
            Discovery::Diagnostic(uncoded_end_label(name.as_str(), stage))
        } else if observed.connection_attempts > initial.connection_attempts || initial.connecting {
            Discovery::NotConnected
        } else {
            Discovery::Empty
        };
        let name = match self.discovery {
            Discovery::Pending {
                phase: ScanPhase::Connecting,
                ..
            } => observed.connecting_name,
            _ => None,
        };
        if self.connecting_notice.as_ref().map(|(name, _)| *name) != name {
            self.connecting_notice =
                name.map(|name| (name, alloc::format!("Connecting to {}...", name.as_str())));
        }
    }

    /// Returns whether input belongs to the dashboard and whether to start discovery.
    pub fn update(
        &mut self,
        snapshot: &ControllerSnapshot,
        sync_pressed: bool,
        can_open: bool,
        allow_find_shortcuts: bool,
    ) -> (bool, bool) {
        self.sample_roster(
            snapshot,
            sync_pressed,
            can_open,
            allow_find_shortcuts,
            false,
        )
    }

    fn sample_roster(
        &mut self,
        snapshot: &ControllerSnapshot,
        sync_pressed: bool,
        can_open: bool,
        allow_find_shortcuts: bool,
        suppress_chords: bool,
    ) -> (bool, bool) {
        // Both the normal HOME roster and the direct order editor must
        // use the manager's assigned USB player, not its transport index.
        self.roster.reserve_assigned_usb(snapshot);
        if let Some(order) = &mut self.pending_order {
            order.roster.reserve_assigned_usb(snapshot);
        }
        let connected = snapshot
            .controllers()
            .iter()
            .copied()
            .filter_map(|mut state| {
                if suppress_chords {
                    state.buttons_down = Buttons::empty();
                }
                let id = snapshot.controller_id(state.source)?;
                state.connected.then_some((id, state))
            });
        let result = self.update_roster(
            connected,
            sync_pressed,
            can_open && (sync_pressed || opens_dashboard(snapshot)),
            allow_find_shortcuts,
        );
        self.metadata = SlotMetadata::sample(snapshot, self.roster.slots());
        if let Some(order) = &mut self.pending_order {
            order.metadata = SlotMetadata::sample(snapshot, order.roster.slots());
        }
        result
    }

    fn update_roster(
        &mut self,
        connected: impl Iterator<Item = (ControllerId, ControllerState)> + Clone,
        sync_pressed: bool,
        open_requested: bool,
        allow_find_shortcuts: bool,
    ) -> (bool, bool) {
        if !self.open {
            self.roster.sync_presence(connected);
            if open_requested {
                self.open_panel();
                return (true, sync_pressed && !self.is_full());
            }
            return (false, false);
        }

        if let Some(order) = &mut self.pending_order {
            self.roster.sync_presence(connected.clone());
            order.roster.collect_bluetooth_order(connected);
            return (true, false);
        }

        // The generic roster treats rails as Ready/Back and Up/Down as
        // Find shortcuts. A sideways left half uses arrows as face buttons.
        let menu = connected.map(|(id, mut state)| {
            use crate::joycon_menu::JoyConMenuProfile;
            if let Some(grip) = JoyConMenuProfile::for_kind(state.kind) {
                // The roster's universal close edge is HOME. Translate both
                // menu exits here, never in gameplay or the order editor.
                if grip
                    .keys(state.buttons_down)
                    .any(|key| matches!(key, Key::Home | Key::Back))
                {
                    state.buttons_down.insert(Buttons::HOME);
                }
                state.buttons_down.remove(Buttons::SL | Buttons::SR);
                if grip == JoyConMenuProfile::Left {
                    state.buttons_down.remove(Buttons::UP | Buttons::DOWN);
                }
            }
            (id, state)
        });
        match self.roster.update(menu) {
            RosterAction::Ready | RosterAction::Back => {
                self.open = false;
                (true, false)
            }
            action => {
                let search = sync_pressed
                    || (allow_find_shortcuts
                        && matches!(action, RosterAction::FindRemotes | RosterAction::FindPads));
                (true, search && !self.is_full())
            }
        }
    }
}

fn connection_stage_label(stage: ConnectionStage) -> &'static str {
    match stage {
        ConnectionStage::BluetoothLink => "Bluetooth link",
        ConnectionStage::NameLookup => "Name lookup",
        ConnectionStage::Authentication => "Authentication",
        ConnectionStage::InputChannels => "Input channels",
        ConnectionStage::ControllerSetup => "Controller setup",
    }
}

fn uncoded_end_label(name: &str, stage: ConnectionStage) -> alloc::string::String {
    alloc::format!(
        "{name}: Last step: {} (no code).",
        connection_stage_label(stage)
    )
}

fn connection_failure_label(failure: ConnectionFailure) -> alloc::string::String {
    let name = failure
        .name
        .as_ref()
        .map_or("Controller", BluetoothControllerName::as_str);
    if failure.detail == ConnectionFailureDetail::EndedWithoutStatus {
        return uncoded_end_label(name, failure.stage);
    }
    if let Some(trace) = failure.authentication {
        use ogc_bt_sync::{AuthenticationFailureSource as Source, PairingStep};
        let source = match trace.source {
            Source::Request => "Auth request",
            Source::Reply => "Auth reply",
            Source::AuthenticationComplete => "Auth done",
            Source::SimplePairingComplete => "SSP done",
            Source::Encryption => "Encryption",
            Source::Disconnect => "Auth disconnect",
            Source::Timeout => "Auth timeout",
        };
        let step = match trace.step {
            PairingStep::None => "no prompt",
            PairingStep::KeyFound => "key found",
            PairingStep::KeyMissing => "key miss",
            PairingStep::LegacyPin if trace.pin_reply_acknowledged => "PIN ack",
            PairingStep::LegacyPin => "PIN",
            PairingStep::IoCapabilities => "IO caps",
            PairingStep::Confirmation => "confirm",
            PairingStep::KeyReceived => "new key",
        };
        let mode = if trace.simple_pairing {
            "on"
        } else if trace.simple_pairing_supported == Some(false) {
            "n/a"
        } else {
            "off"
        };
        return match failure.detail {
            ConnectionFailureDetail::Hci(code) => {
                alloc::format!("{name}: {source} 0x{code:02X}, {step}, SSP {mode}.")
            }
            ConnectionFailureDetail::Timeout if trace.source == Source::Encryption => {
                alloc::format!("{name}: Encryption timed out, SSP {mode}.")
            }
            ConnectionFailureDetail::InvalidReply if trace.source == Source::Encryption => {
                alloc::format!("{name}: Encryption not enabled, SSP {mode}.")
            }
            _ => alloc::format!("{name}: {source}, {step}, SSP {mode}."),
        };
    }
    let stage = connection_stage_label(failure.stage);
    let detail = match failure.detail {
        ConnectionFailureDetail::Hci(code) => alloc::format!("HCI 0x{code:02X}"),
        ConnectionFailureDetail::DuplicateLink(source) => {
            let step = match source {
                ogc_bt_sync::DuplicateLinkSource::Create => "Create",
                ogc_bt_sync::DuplicateLinkSource::Accept => "Accept",
                ogc_bt_sync::DuplicateLinkSource::Complete => "Complete",
            };
            alloc::format!("{step}, HCI 0x0B")
        }
        ConnectionFailureDetail::L2capOpen(code) => alloc::format!("L2CAP open 0x{code:04X}"),
        ConnectionFailureDetail::L2capConfig(code) => alloc::format!("L2CAP config 0x{code:04X}"),
        ConnectionFailureDetail::L2capCommandReject(code) => {
            alloc::format!("L2CAP reject 0x{code:04X}")
        }
        ConnectionFailureDetail::Timeout => "no reply".into(),
        ConnectionFailureDetail::InvalidReply => "invalid reply".into(),
        ConnectionFailureDetail::EndedWithoutStatus => unreachable!(),
        ConnectionFailureDetail::NotWiiRemote => "not a Wii Remote".into(),
        ConnectionFailureDetail::Setup(error) => match error {
            SwitchSetupError::InvalidCalibration => "invalid stick calibration",
            SwitchSetupError::NegativeAck => "command rejected",
            SwitchSetupError::MalformedAck => "invalid reply",
            SwitchSetupError::RetryLimit => "retry limit",
            _ => "unexpected setup state",
        }
        .into(),
    };
    alloc::format!("{name}: {stage} failed ({detail}).")
}

fn opens_dashboard(snapshot: &ControllerSnapshot) -> bool {
    snapshot
        .controllers()
        .iter()
        .filter(|state| state.connected)
        .any(|state| {
            let chord = match state.source {
                ControllerSource::GameCube(_) | ControllerSource::UsbGameCube { .. } => {
                    return false;
                }
                _ if matches!(
                    state.kind,
                    ControllerKind::JoyConLeft | ControllerKind::JoyConRight
                ) =>
                {
                    Buttons::SL | Buttons::SR
                }
                // Wii Plus and Minus use the normalized Start and Select bits.
                _ => Buttons::START | Buttons::SELECT,
            };
            (state.buttons & chord) == chord && state.buttons_down.contains(chord)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sideways_home_and_back_close_the_dashboard_without_reassigning_the_player() {
        let id = ControllerId {
            source: ControllerSource::BluetoothHid(0),
            generation: 1,
        };
        for (kind, home, back, confirm) in [
            (
                ControllerKind::JoyConLeft,
                Buttons::CAPTURE,
                Buttons::LEFT,
                Buttons::DOWN,
            ),
            (
                ControllerKind::JoyConRight,
                Buttons::HOME,
                Buttons::A,
                Buttons::X,
            ),
        ] {
            for close in [home, back] {
                let mut dashboard = ControllerDashboard::default();
                dashboard.open_panel();
                for (held, down, open) in [
                    (confirm, confirm, true),
                    (close, Buttons::empty(), true),
                    (close, close, false),
                ] {
                    let pad = ControllerState {
                        kind,
                        ..controller(id.source, held, down)
                    };
                    assert_eq!(
                        dashboard.update_roster([(id, pad)].into_iter(), false, false, true),
                        (true, false)
                    );
                    assert_eq!(dashboard.is_open(), open, "{kind:?} {down:?}");
                    assert_eq!(dashboard.slots()[0].unwrap().id, id);
                }
            }
        }
    }

    #[test]
    fn single_joycon_rails_do_not_close_the_dashboard() {
        let id = ControllerId {
            source: ControllerSource::BluetoothHid(0),
            generation: 1,
        };
        for kind in [ControllerKind::JoyConLeft, ControllerKind::JoyConRight] {
            let mut dashboard = ControllerDashboard::default();
            dashboard.open_panel();
            for button in [Buttons::SL, Buttons::SR, Buttons::SL | Buttons::SR] {
                let state = ControllerState {
                    kind,
                    ..controller(id.source, button, button)
                };
                dashboard.update_roster([(id, state)].into_iter(), false, false, false);
                assert!(dashboard.is_open());
            }
        }
    }

    #[test]
    fn sideways_face_buttons_do_not_start_a_controller_scan() {
        let pad = |source, kind, button| {
            let id = ControllerId {
                source,
                generation: 1,
            };
            let state = ControllerState {
                kind,
                ..controller(source, button, button)
            };
            (id, state)
        };
        let face = |button| {
            pad(
                ControllerSource::BluetoothHid(0),
                ControllerKind::JoyConLeft,
                button,
            )
        };
        let mut dashboard = ControllerDashboard::default();
        dashboard.open_panel();
        for button in [Buttons::DOWN, Buttons::UP] {
            assert_eq!(
                dashboard.update_roster([face(button)].into_iter(), false, false, true),
                (true, false)
            );
        }
        let confirm = face(Buttons::DOWN);
        let wired = pad(
            ControllerSource::GameCube(1),
            ControllerKind::GameCube,
            Buttons::UP,
        );
        let pair = pad(
            ControllerSource::BluetoothHidPair(0, 1),
            ControllerKind::JoyConPair,
            Buttons::DOWN,
        );
        assert_eq!(
            dashboard.update_roster([confirm, wired].into_iter(), false, false, true),
            (true, true)
        );
        assert_eq!(
            dashboard.update_roster([confirm].into_iter(), true, false, true),
            (true, true)
        );
        assert_eq!(
            dashboard.update_roster([pair].into_iter(), false, false, true),
            (true, true)
        );
    }

    #[test]
    fn remote_preferences_follow_identity_and_calibration_is_bounded() {
        let id = |generation| ControllerId {
            source: ControllerSource::WiiBluetooth(1),
            generation,
        };
        let mut dashboard = ControllerDashboard::default();
        let mut controls = RemoteSession {
            rumble: false,
            ..RemoteSession::default()
        };
        for _ in 0..15 {
            controls.adjust_volume(false);
        }
        assert_eq!(controls.volume, 0);
        dashboard.set_remote_session(id(17), controls);
        assert_eq!(dashboard.remote_session(id(17)), controls);
        assert_eq!(dashboard.remote_session(id(18)), RemoteSession::default());
        assert!(!RemoteDetailsAction::VolumeDown.enabled(true, controls));
        assert!(RemoteDetailsAction::VolumeUp.enabled(true, controls));
        assert!(!RemoteDetailsAction::Disconnect.enabled(false, controls));
        assert!(RemoteDetailsAction::Back.enabled(false, controls));

        let mut calibration = RemoteCalibration::new(100);
        calibration.sample(5099, Some([9; 3]));
        assert_eq!(calibration.status(5099), CalibrationStatus::Waiting(1));
        calibration.sample(5100, None);
        assert_eq!(calibration.status(5100), CalibrationStatus::Measuring(0));
        for i in 0..60 {
            calibration.sample(
                5101 + i,
                Some(if i < 30 {
                    [120, 125, 156]
                } else {
                    [126, 129, 162]
                }),
            );
        }
        assert_eq!(
            calibration.status(14000),
            CalibrationStatus::Ready([123, 127, 159])
        );
        assert_eq!(
            RemoteCalibration::new(100).status(12100),
            CalibrationStatus::NoSamples
        );
    }

    #[test]
    fn home_roster_navigates_between_adjacent_find_and_test_buttons() {
        use HomeRosterFocus::*;
        let mut focus = HomeRosterFocus::default();
        for (direction, target) in [
            (Key::Up, Find(2)),
            (Key::Up, Find(0)),
            (Key::Right, Test(0)),
            (Key::Right, More(0)),
            (Key::Right, Find(1)),
            (Key::Right, Test(1)),
            (Key::Down, Test(3)),
            (Key::Down, WirelessSettings),
            (Key::Left, ChangeOrder),
            (Key::Left, Scan),
            (Key::Down, Scan),
            (Key::Right, ChangeOrder),
            (Key::Right, WirelessSettings),
            (Key::Up, Find(3)),
        ] {
            assert_eq!(focus.update([direction], None), HomeRosterAction::Pass);
            assert_eq!(focus, target);
        }
        assert_eq!(
            focus.update([], Some(Test(3))),
            HomeRosterAction::Activate(Test(3))
        );
        assert_eq!(
            focus.update([Key::Back], Some(Scan)),
            HomeRosterAction::Pass
        );
        assert_eq!(
            focus.update([Key::Home], Some(focus)),
            HomeRosterAction::Close
        );
    }

    #[test]
    fn details_are_scoped_to_a_supported_wii_remote_identity() {
        let mut player = RosterPlayer {
            id: ControllerId {
                source: ControllerSource::WiiBluetooth(2),
                generation: 3,
            },
            kind: ControllerKind::WiiRemote,
        };
        let target = WiiRemoteDetailsTarget::new(0, player).unwrap();
        assert_eq!(target.slot, 0);
        assert_eq!(target.channel(&ControllerSnapshot::empty()), None);
        player.kind = ControllerKind::WiiUPro;
        assert!(WiiRemoteDetailsTarget::new(0, player).is_none());
    }

    #[test]
    fn details_use_reborn_battery_scale_and_extension_names() {
        assert_eq!(
            WiiRemoteDetails::new(0, WiiRemoteExtension::None).battery_percent,
            0
        );
        let details = WiiRemoteDetails::new(104, WiiRemoteExtension::Classic);
        assert_eq!(details.battery_percent, 50);
        assert_eq!(details.extension.label(), "Classic Controller");
        assert_eq!(
            WiiRemoteDetails::new(208, WiiRemoteExtension::None).battery_percent,
            100
        );
        assert_eq!(
            WiiRemoteDetails::new(255, WiiRemoteExtension::Unknown).battery_percent,
            100
        );
    }

    #[test]
    fn audio_test_targets_wii_remote_channel_and_not_gamecube_port() {
        let player = |source, kind| ogc_controller::RosterPlayer {
            id: ControllerId {
                source,
                generation: 1,
            },
            kind,
        };
        assert_eq!(
            speaker_test_channel(player(
                ControllerSource::WiiBluetooth(3),
                ControllerKind::WiiRemote
            )),
            Some(3)
        );
        assert_eq!(
            speaker_test_channel(player(
                ControllerSource::GameCube(3),
                ControllerKind::GameCube
            )),
            None
        );
    }

    #[test]
    fn live_test_holds_leave_short_presses_available_for_testing() {
        use LiveTestAction::*;
        let mut test = LiveControllerTest::new(
            ogc_controller::RosterPlayer {
                id: ControllerId {
                    source: ControllerSource::GameCube(0),
                    generation: 1,
                },
                kind: ControllerKind::GameCube,
            },
            0,
        );
        assert_eq!(test.update(0, true, false), Stay);
        assert_eq!(test.update(649, true, false), Stay);
        assert_eq!(test.update(650, false, false), Stay);
        assert_eq!(test.update(700, true, false), Stay);
        assert_eq!(test.update(1350, true, true), Back);
        assert_eq!(test.update(1400, false, true), Stay);
        assert_eq!(test.update(2050, false, true), Speaker);
        let mut unidentified = ControllerSnapshot::empty();
        unidentified.push(controller(
            ControllerSource::GameCube(0),
            Buttons::A,
            Buttons::A,
        ));
        assert!(test.sample(&unidentified).is_none());
    }

    #[test]
    fn locator_availability_requires_known_output_support() {
        let player = |source, kind| ogc_controller::RosterPlayer {
            id: ControllerId {
                source,
                generation: 1,
            },
            kind,
        };
        let pad = player(ControllerSource::GameCube(0), ControllerKind::GameCube);
        assert!(has_locator(pad, ControllerConnection::Wired));
        assert!(!has_locator(pad, ControllerConnection::Wireless));
        assert!(has_locator(
            player(
                ControllerSource::BluetoothHid(0),
                ControllerKind::JoyConLeft
            ),
            ControllerConnection::Wireless
        ));
        assert!(!has_locator(
            player(ControllerSource::UsbHid(0), ControllerKind::GenericUsbHid),
            ControllerConnection::Wired
        ));
    }

    fn controller(source: ControllerSource, held: Buttons, down: Buttons) -> ControllerState {
        ControllerState {
            kind: match source {
                ControllerSource::GameCube(_) => ControllerKind::GameCube,
                _ => ControllerKind::WiiRemote,
            },
            source,
            connected: true,
            buttons: held,
            buttons_down: down,
            ..ControllerState::empty()
        }
    }

    fn gamecube(held: Buttons, down: Buttons) -> ControllerSnapshot {
        let mut snapshot = ControllerSnapshot::empty();
        snapshot.push(controller(ControllerSource::GameCube(0), held, down));
        snapshot
    }

    #[test]
    fn bluetooth_pads_and_wii_remotes_take_the_first_free_slots_without_a_chord() {
        let make = |source, kind, generation, button| {
            (
                ControllerId { source, generation },
                ControllerState {
                    kind,
                    ..controller(source, button, button)
                },
            )
        };
        let mut dashboard = ControllerDashboard::default();
        let pad = make(
            ControllerSource::BluetoothHid(1),
            ControllerKind::SwitchPro,
            1,
            Buttons::Y,
        );
        let remote = make(
            ControllerSource::WiiBluetooth(3),
            ControllerKind::WiiRemote,
            1,
            Buttons::A,
        );
        let other = make(
            ControllerSource::BluetoothHid(0),
            ControllerKind::WiiUPro,
            1,
            Buttons::B,
        );
        let players = |dashboard: &ControllerDashboard| dashboard.slots().map(|p| p.map(|p| p.id));

        dashboard.update_roster([pad].into_iter(), false, false, false);
        assert_eq!(players(&dashboard), [Some(pad.0), None, None, None]);
        dashboard.update_roster([remote, other, pad].into_iter(), false, false, false);
        assert_eq!(
            players(&dashboard),
            [Some(pad.0), Some(remote.0), Some(other.0), None]
        );

        dashboard.update_roster([remote, other].into_iter(), false, false, false);
        assert_eq!(
            players(&dashboard),
            [None, Some(remote.0), Some(other.0), None]
        );
        let woke = make(pad.0.source, pad.1.kind, 2, Buttons::empty());
        dashboard.update_roster([remote, other, woke].into_iter(), false, false, false);
        assert_eq!(
            players(&dashboard),
            [Some(woke.0), Some(remote.0), Some(other.0), None]
        );
    }

    #[test]
    fn cancelling_player_order_keeps_slots_and_applying_changes_them() {
        let mut dashboard = ControllerDashboard::default();
        let remote = |channel, held, down| {
            let source = ControllerSource::WiiBluetooth(channel);
            (
                ControllerId {
                    source,
                    generation: 1,
                },
                controller(source, held, down),
            )
        };
        let no = Buttons::empty();
        let first = remote(3, no, no);
        let second = remote(2, no, no);
        let chord = Buttons::X | Buttons::Y;
        let pressed = remote(2, chord, Buttons::Y);
        dashboard.update_roster([first, second].into_iter(), false, false, false);
        dashboard.open_panel();

        for apply in [false, true] {
            dashboard.start_player_order();
            dashboard.update_roster([first, second].into_iter(), false, false, false);
            assert_eq!(dashboard.display_slots(), &[None; 4]);
            dashboard.update_roster([first, pressed].into_iter(), false, false, false);
            assert_eq!(dashboard.display_slots()[0].unwrap().id, second.0);
            assert_eq!(dashboard.wii_player(3), Some(0));
            assert_eq!(
                dashboard.commit_order(apply, &ControllerSnapshot::empty()),
                apply
            );
            assert!(!dashboard.is_ordering());
            assert_eq!(dashboard.wii_player(3), Some(u8::from(apply)));
            assert_eq!(dashboard.wii_player(2), Some(u8::from(!apply)));
        }
    }

    #[test]
    fn direct_order_does_not_commit_after_the_selected_identity_disconnects() {
        let mut dashboard = ControllerDashboard::default();
        let source = ControllerSource::WiiBluetooth(1);
        let chord = Buttons::X | Buttons::Y;
        let first = (
            ControllerId {
                source,
                generation: 1,
            },
            controller(source, chord, chord),
        );
        let next = (
            ControllerId {
                source,
                generation: 2,
            },
            controller(source, Buttons::empty(), Buttons::empty()),
        );
        dashboard.open_panel();
        dashboard.start_player_order();
        dashboard.update_roster([first].into_iter(), false, false, false);
        assert!(dashboard.display_slots()[0].is_some());
        dashboard.update_roster([next].into_iter(), false, false, false);
        assert_eq!(dashboard.display_slots(), &[None; 4]);
        assert!(!dashboard.commit_order(true, &ControllerSnapshot::empty()));
    }

    #[test]
    fn apply_keeps_the_displayed_number_after_an_earlier_player_reconnects() {
        let pad = |source, generation, keys| {
            (
                ControllerId { source, generation },
                controller(source, keys, keys),
            )
        };
        let idle = Buttons::empty();
        let chord = Buttons::X | Buttons::Y;
        let wired = pad(ControllerSource::GameCube(1), 1, idle);
        let early = ControllerSource::WiiBluetooth(0);
        let late = ControllerSource::WiiBluetooth(1);
        let other = pad(ControllerSource::WiiBluetooth(2), 1, idle);
        let mut dashboard = ControllerDashboard::default();
        dashboard.open_panel();
        dashboard.start_player_order();
        let first = [wired, pad(early, 1, chord), pad(late, 1, chord), other];
        dashboard.update_roster(first.into_iter(), false, false, false);
        // The first player's new generation has not made a fresh claim.
        let live = [wired, pad(early, 2, idle), pad(late, 1, idle), other];
        dashboard.update_roster(live.into_iter(), false, false, false);
        let ids = |slots: &[Option<RosterPlayer>; 4]| slots.map(|p| p.map(|p| p.id));
        assert_eq!(
            ids(dashboard.display_slots()),
            [None, Some(wired.0), Some(live[2].0), None]
        );
        assert!(dashboard.commit_order(true, &ControllerSnapshot::empty()));
        assert_eq!(
            ids(dashboard.slots()),
            [
                Some(live[1].0),
                Some(wired.0),
                Some(live[2].0),
                Some(other.0)
            ]
        );
    }

    #[test]
    fn order_commands_prioritize_home_and_cancel_over_apply() {
        use PlayerOrderAction::*;
        assert_eq!(PlayerOrderAction::from_keys([], false), Stay);
        assert_eq!(PlayerOrderAction::from_keys([], true), Apply);
        assert_eq!(
            PlayerOrderAction::from_keys([Key::Back, Key::Confirm], true),
            Cancel
        );
        assert_eq!(
            PlayerOrderAction::from_keys([Key::Confirm, Key::Home], true),
            CloseHome
        );
    }

    #[test]
    fn gamecube_home_chord_does_not_open_dashboard() {
        let chord = Buttons::Z | Buttons::START;
        let held = gamecube(chord, Buttons::empty());
        let pressed = gamecube(chord, Buttons::START);
        let simultaneous = gamecube(chord, chord);
        let mut dashboard = ControllerDashboard::default();
        assert_eq!(dashboard.update(&held, false, true, true), (false, false));
        assert_eq!(
            dashboard.update(&pressed, false, false, true),
            (false, false)
        );
        assert_eq!(
            dashboard.update(&pressed, false, true, true),
            (false, false)
        );
        assert_eq!(
            dashboard.update(&simultaneous, false, true, true),
            (false, false)
        );
        assert!(!dashboard.is_open());
    }

    #[test]
    fn sync_opens_dashboard_and_requests_one_scan() {
        let mut dashboard = ControllerDashboard::default();
        let empty = ControllerSnapshot::empty();
        assert_eq!(dashboard.update(&empty, true, true, true), (true, true));
        assert_eq!(dashboard.update(&empty, false, true, true), (true, false));
    }

    #[test]
    fn full_roster_blocks_sync_and_down_until_a_port_opens() {
        let mut dashboard = ControllerDashboard::default();
        let pad = |port| {
            let source = ControllerSource::GameCube(port);
            (
                ControllerId {
                    source,
                    generation: 1,
                },
                controller(source, Buttons::DOWN, Buttons::DOWN),
            )
        };
        let full = (0..4).map(pad);
        assert_eq!(
            dashboard.update_roster(full.clone(), true, true, true),
            (true, false)
        );
        assert_eq!(
            dashboard.update_roster(full, false, false, true),
            (true, false)
        );
        // A radio link or an older scan result cannot supersede roster capacity.
        dashboard.discovery = Discovery::Connected;
        assert_eq!(dashboard.status(), Some(CONTROLLER_SLOTS_FULL));
        assert_eq!(
            dashboard.request_discovery(|| panic!("do not submit an inquiry when full")),
            Err(CONTROLLER_SLOTS_FULL)
        );
        assert!(dashboard.slots().iter().enumerate().all(|(port, player)| {
            player.is_some_and(|player| player.id.source == ControllerSource::GameCube(port as u8))
        }));
        dashboard.discovery = Discovery::Idle;

        let open = [0, 2, 3].into_iter().map(pad);
        assert_eq!(
            dashboard.update_roster(open, false, false, true),
            (true, true)
        );
        assert_eq!(dashboard.status(), None);
        assert!(dashboard.slots()[1].is_none());
        assert_eq!(
            dashboard.request_discovery(|| (true, BluetoothScan::default())),
            Ok(())
        );
        assert_eq!(
            dashboard.slots()[2].unwrap().id.source,
            ControllerSource::GameCube(2)
        );
    }

    #[test]
    fn home_lights_follow_roster_and_sample_only_the_assigned_remote_channel() {
        use HomePlayer::*;
        let mut dashboard = ControllerDashboard::default();
        let idle = Buttons::empty();
        let state = |source| {
            (
                ControllerId {
                    source,
                    generation: 1,
                },
                controller(source, idle, idle),
            )
        };
        let pad = state(ControllerSource::GameCube(0));
        let remote = state(ControllerSource::WiiBluetooth(0));
        dashboard.update_roster([pad, remote].into_iter(), false, false, false);
        let mut sampled = alloc::vec::Vec::new();
        assert_eq!(
            dashboard.home_players(|channel| {
                sampled.push(channel);
                Some(104)
            }),
            [
                Connected { battery: None },
                Connected { battery: Some(104) },
                Empty,
                Empty,
            ]
        );
        assert_eq!(sampled, [0]);
        assert_eq!(
            dashboard.home_players(|_| None)[1],
            Connected { battery: None }
        );

        dashboard.update_roster([remote].into_iter(), false, false, false);
        assert_eq!(dashboard.home_players(|_| Some(104))[0], Empty);
    }

    #[test]
    fn full_gamecube_roster_rejects_remote_and_bluetooth_join_without_eviction() {
        let mut dashboard = ControllerDashboard::default();
        dashboard.open_panel();
        let empty = Buttons::empty();
        let pads = (0..4).map(|port| controller(ControllerSource::GameCube(port), empty, empty));
        let remote = controller(ControllerSource::WiiBluetooth(0), empty, empty);
        let chord = Buttons::L | Buttons::R;
        let gamepad = ControllerState {
            kind: ControllerKind::SwitchPro,
            ..controller(ControllerSource::BluetoothHid(4), chord, chord)
        };
        let identify = |state: ControllerState| {
            (
                ControllerId {
                    source: state.source,
                    generation: 1,
                },
                state,
            )
        };
        dashboard.update_roster(
            pads.clone().chain([remote, gamepad]).map(identify),
            false,
            false,
            true,
        );
        assert_eq!(dashboard.status(), Some(CONTROLLER_SLOTS_FULL));
        for (port, slot) in dashboard.slots().iter().enumerate() {
            assert_eq!(
                slot.unwrap().id.source,
                ControllerSource::GameCube(port as u8)
            );
        }
        assert_eq!(dashboard.wii_player(0), None);

        dashboard.update_roster(
            pads.take(3).chain([remote, gamepad]).map(identify),
            false,
            false,
            true,
        );
        assert_eq!(dashboard.wii_player(0), Some(3));
    }

    #[test]
    fn retains_last_named_step_when_adapter_drops_the_link_without_a_code() {
        let mut dashboard = ControllerDashboard::default();
        let start = BluetoothScan::default();
        dashboard.request_discovery(|| (true, start)).unwrap();
        dashboard.observe_discovery(BluetoothScan {
            connecting: true,
            connecting_name: BluetoothControllerName::from_reported_name(b"Joy-Con (R)"),
            connecting_stage: Some(ConnectionStage::InputChannels),
            ..start
        });
        dashboard.observe_discovery(start);
        assert_eq!(
            dashboard.status(),
            Some("Joy-Con (R): Last step: Input channels (no code).")
        );
        dashboard.request_discovery(|| (true, start)).unwrap();
        dashboard.observe_discovery(start);
        assert_eq!(
            dashboard.status(),
            Some("Scan ended. No new controller connected.")
        );
    }

    #[test]
    fn shows_the_reported_name_while_pairing_even_if_inquiry_is_active() {
        let mut dashboard = ControllerDashboard::default();
        let initial = BluetoothScan::default();
        dashboard.discovery_requested(true, initial);
        dashboard.observe_discovery(BluetoothScan {
            searching: true,
            connecting: true,
            connecting_name: BluetoothControllerName::from_reported_name(b"Joy-Con (L)"),
            connection_attempts: 1,
            ..initial
        });
        assert_eq!(dashboard.status(), Some("Connecting to Joy-Con (L)..."));
        dashboard.observe_discovery(BluetoothScan {
            connecting: true,
            connection_attempts: 2,
            ..initial
        });
        assert_eq!(
            dashboard.status(),
            Some("Finishing Bluetooth connection...")
        );
        dashboard.observe_discovery(BluetoothScan {
            connection_attempts: 2,
            ..initial
        });
        assert_eq!(
            dashboard.status(),
            Some("Bluetooth connection did not complete.")
        );
    }

    #[test]
    fn discovery_needs_a_new_ready_event_after_a_radio_reset() {
        let mut dashboard = ControllerDashboard::default();
        let initial = BluetoothScan {
            searching: true,
            ready_connections: 4,
            connection_attempts: 4,
            ..BluetoothScan::default()
        };
        for (reset_during_scan, attempts, ready, expected) in [
            (false, 0, 0, "Scan ended. No new controller connected."),
            (true, 1, 0, "Bluetooth connection did not complete."),
            (true, 1, 1, "Bluetooth controller connected."),
        ] {
            dashboard.discovery_requested(true, initial);
            if reset_during_scan {
                dashboard.observe_discovery(BluetoothScan {
                    searching: true,
                    ..BluetoothScan::default()
                });
            }
            dashboard.observe_discovery(BluetoothScan {
                connection_attempts: attempts,
                ready_connections: ready,
                ..BluetoothScan::default()
            });
            assert_eq!(dashboard.status(), Some(expected));
        }
    }

    #[test]
    fn discovery_reports_empty_failed_and_connected_without_erasing_the_result() {
        let mut dashboard = ControllerDashboard::default();
        let sample = BluetoothScan::default();
        dashboard.observe_discovery(sample);
        assert_eq!(dashboard.status(), None);
        dashboard.discovery_requested(true, sample);
        assert_eq!(
            dashboard.status(),
            Some("Scanning. Put the controller in pairing mode.")
        );
        dashboard.observe_discovery(sample);
        dashboard.close_panel();
        dashboard.open_panel();
        assert_eq!(
            dashboard.status(),
            Some("Scan ended. No new controller connected.")
        );

        dashboard.discovery_requested(true, sample);
        dashboard.observe_discovery(BluetoothScan {
            inquiry_failed: true,
            command_failures: 1,
            ..sample
        });
        assert_eq!(dashboard.status(), Some("Scan failed. Try again."));
        dashboard.discovery_requested(false, sample);
        assert_eq!(dashboard.status(), Some("Scan failed. Try again."));

        dashboard.discovery_requested(true, sample);
        let connecting = BluetoothScan {
            connecting: true,
            connection_attempts: 1,
            ..sample
        };
        dashboard.observe_discovery(connecting);
        assert_eq!(
            dashboard.status(),
            Some("Finishing Bluetooth connection...")
        );
        dashboard.observe_discovery(BluetoothScan {
            connecting: false,
            ..connecting
        });
        assert_eq!(
            dashboard.status(),
            Some("Bluetooth connection did not complete.")
        );

        dashboard.discovery_requested(true, sample);
        dashboard.observe_discovery(connecting);
        dashboard.observe_discovery(BluetoothScan {
            connecting: false,
            ready_connections: 1,
            ..connecting
        });
        assert_eq!(dashboard.status(), Some("Bluetooth controller connected."));
    }
}
