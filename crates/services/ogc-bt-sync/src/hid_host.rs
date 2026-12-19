//! Event-driven Bluetooth HID host. No operation waits for a device reply.
use crate::*;
use alloc::{collections::VecDeque, vec::Vec};
use wiiuse_rs::{AdapterPatch, AdapterPatchAction, AdapterPatchError};

pub const HID_SLOTS: usize = 6;
// Keep enough keys for libogc's ten registered remotes plus four SYSCONF guests.
// These limits match CONF_PAD_MAX_REGISTERED / CONF_PAD_MAX_ACTIVE in ogc-conf-sys.
const REGISTERED_LINK_KEY_LIMIT: usize = 10;
const GUEST_LINK_KEY_LIMIT: usize = 4;
const LINK_KEY_CAPACITY: usize = REGISTERED_LINK_KEY_LIMIT + GUEST_LINK_KEY_LIMIT;
const QUEUE_LIMIT: usize = 64;
const HCI_CONNECTION_ALREADY_EXISTS: u8 = 0x0b;
const CREATE_CONNECTION_CANCEL: HciOpcode = HciOpcode::new(1, 0x08);

#[derive(Clone, Copy)]
struct RetiringAcl {
    address: BluetoothAddress,
    handle: Option<u16>,
}
const SWITCH_LIGHT_ACK_MS: u64 = 750;
const SWITCH_LIGHT_ATTEMPTS: u8 = 3;
const JOYCON_PEER_AUTH_WINDOW_MS: u64 = 1_000;
const SWITCH_IDLE_STICK_THRESHOLD: u16 = 8192;

#[derive(Clone, Copy)]
struct SwitchLightRequest {
    mask: u8,
    deadline: u64,
    attempts: u8,
}

const COMMAND_TIMEOUT_MS: u64 = 5_000;
const CONNECT_TIMEOUT_MS: u64 = 20_000;
// Give a legacy peer a chance to finish pairing or return the radio's
// own failure. The Bluetooth Core Link Manager response timeout is 30s.
const LEGACY_PIN_AUTH_GRACE_MS: u64 = 35_000;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum LinkKeyOrigin {
    Registered,
    Guest,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
struct StoredLinkKey {
    address: BluetoothAddress,
    key: [u8; 16],
    origin: LinkKeyOrigin,
}

#[cfg(feature = "joycon-reconnect-probe")]
#[derive(Clone, Copy)]
struct JoyConSessionBond {
    address: BluetoothAddress,
    family: ControllerFamily,
    key: [u8; 16],
    verified: bool,
}

#[cfg(feature = "joycon-reconnect-probe")]
#[derive(Clone, Copy, Eq, PartialEq)]
enum JoyConKeyReply {
    None,
    Pending,
    Acknowledged,
}

fn switch_stick_requirements(family: ControllerFamily) -> (bool, bool) {
    (
        matches!(
            family,
            ControllerFamily::SwitchPro | ControllerFamily::JoyConLeft
        ),
        matches!(
            family,
            ControllerFamily::SwitchPro | ControllerFamily::JoyConRight
        ),
    )
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ControllerFamily {
    WiiRemote,
    SwitchPro,
    JoyConLeft,
    JoyConRight,
    Xbox,
    Generic,
}
impl ControllerFamily {
    pub fn from_name(name: &[u8]) -> Self {
        // Bluetooth names are discovery hints, not device authentication.
        // Use complete known names so third-party product names cannot select
        // Nintendo's vendor-specific initialization sequence by substring.
        let name = name.split(|byte| *byte == 0).next().unwrap_or(name);
        if name.starts_with(b"Nintendo RVL-CNT") {
            Self::WiiRemote
        } else if name == b"Joy-Con (L)" || name == b"Nintendo Joy-Con (L)" {
            Self::JoyConLeft
        } else if name == b"Joy-Con (R)" || name == b"Nintendo Joy-Con (R)" {
            Self::JoyConRight
        } else if name == b"Pro Controller" || name == b"Nintendo Pro Controller" {
            Self::SwitchPro
        } else if name.eq_ignore_ascii_case(b"Xbox Wireless Controller") {
            Self::Xbox
        } else {
            Self::Generic
        }
    }
    pub fn is_switch(self) -> bool {
        matches!(self, Self::SwitchPro | Self::JoyConLeft | Self::JoyConRight)
    }
}
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum HostStage {
    Disabled,
    AdapterOpen,
    Reset,
    BufferSize,
    Configure,
    Address,
    Features,
    Pairing,
    StoredKeys,
    AdapterPatch,
    ScanEnable,
    EventFilter,
    Ready,
    Failed,
    Closing,
}
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum HidChannel {
    Control,
    Interrupt,
}
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    Transport(i32),
    Timeout,
    Protocol,
    QueueFull,
    Authentication,
    Channel,
    Unsupported,
}
/// Bounded, display-safe text from a Bluetooth Remote Name response.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct BluetoothControllerName {
    bytes: [u8; 28],
    len: u8,
}

impl BluetoothControllerName {
    pub fn from_reported_name(name: &[u8]) -> Option<Self> {
        let mut bytes = [0; 28];
        let mut len = 0;
        let mut space = false;
        for &byte in name.iter().take_while(|&&byte| byte != 0) {
            if !byte.is_ascii_graphic() {
                space = len > 0;
                continue;
            }
            if space {
                if len + 1 >= bytes.len() {
                    break;
                }
                bytes[len] = b' ';
                len += 1;
                space = false;
            }
            if len == bytes.len() {
                break;
            }
            bytes[len] = byte;
            len += 1;
        }
        (len != 0).then_some(Self {
            bytes,
            len: len as u8,
        })
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }
}

impl core::fmt::Debug for BluetoothControllerName {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("<controller name>")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectionStage {
    BluetoothLink,
    NameLookup,
    Authentication,
    InputChannels,
    ControllerSetup,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DuplicateLinkSource {
    Create,
    Accept,
    Complete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectionFailureDetail {
    Hci(u8),
    DuplicateLink(DuplicateLinkSource),
    L2capOpen(u16),
    L2capConfig(u16),
    L2capCommandReject(u16),
    Timeout,
    InvalidReply,
    Setup(switch::SwitchSetupError),
    EndedWithoutStatus,
    NotWiiRemote,
}

/// Sources of pairing failures are not interchangeable, even for one HCI code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthenticationFailureSource {
    Request,
    Reply,
    AuthenticationComplete,
    SimplePairingComplete,
    Encryption,
    Disconnect,
    Timeout,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PairingStep {
    #[default]
    None,
    KeyFound,
    KeyMissing,
    LegacyPin,
    IoCapabilities,
    Confirmation,
    KeyReceived,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AuthenticationTrace {
    pub source: AuthenticationFailureSource,
    pub step: PairingStep,
    pub simple_pairing: bool,
    /// Local controller feature bit, or None before a feature read.
    pub simple_pairing_supported: Option<bool>,
    /// The adapter acknowledged our PIN reply, not necessarily the remote peer.
    pub pin_reply_acknowledged: bool,
}

/// One bounded diagnostic for an unsuccessful connection attempt. No
/// addresses, PINs, or link keys are part of this snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConnectionFailure {
    pub sequence: u32,
    pub name: Option<BluetoothControllerName>,
    pub stage: ConnectionStage,
    pub detail: ConnectionFailureDetail,
    pub authentication: Option<AuthenticationTrace>,
}

/// Ordered, address- and key-free observations from one inbound saved Joy-Con link.
#[cfg(feature = "native-radio-diagnostics")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JoyConWakeEvent {
    #[cfg(feature = "joycon-live-auth-probe")]
    InitialLinkAuth,
    #[cfg(all(
        feature = "joycon-live-auth-probe",
        feature = "joycon-record-readback-probe"
    ))]
    InitialLinkWithMatchingRecord,
    OutboundReconnect,
    AcceptRole(u8),
    AcceptStatus(u8),
    RoleChange {
        status: u8,
        role: u8,
    },
    Link(u8),
    AuthRequest(u8),
    KeyRequest,
    KeyReply(u8),
    AuthComplete(u8),
    Encryption {
        status: u8,
        enabled: u8,
    },
}

#[cfg(feature = "native-radio-diagnostics")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JoyConWakeEnd {
    #[cfg(feature = "joycon-live-auth-probe")]
    InitialLinkVerified,
    #[cfg(feature = "joycon-live-auth-probe")]
    InitialLinkKeyNotObserved,
    InputReady,
    Failed(ConnectionStage, ConnectionFailureDetail),
}

#[cfg(feature = "native-radio-diagnostics")]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct JoyConWakeTrace {
    pub events: [Option<JoyConWakeEvent>; 10],
    pub truncated: bool,
    pub scan_active: bool,
    pub end: Option<JoyConWakeEnd>,
}

#[cfg(feature = "native-radio-diagnostics")]
impl JoyConWakeTrace {
    fn push(&mut self, event: JoyConWakeEvent) {
        if let Some(next) = self.events.iter_mut().find(|e| e.is_none()) {
            *next = Some(event);
        } else {
            self.truncated = true;
        }
    }
}

const READ_LOCAL_VERSION: HciOpcode = HciOpcode::new(4, 1);

/// Non-sensitive firmware identity returned by Read Local Version Information.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct LocalControllerVersion {
    pub hci_version: u8,
    pub hci_revision: u16,
    pub lmp_version: u8,
    pub manufacturer: u16,
    pub lmp_subversion: u16,
}

impl LocalControllerVersion {
    fn parse(params: &[u8]) -> Option<Self> {
        let &[
            hci_version,
            hci_revision_lo,
            hci_revision_hi,
            lmp_version,
            manufacturer_lo,
            manufacturer_hi,
            lmp_subversion_lo,
            lmp_subversion_hi,
        ] = params
        else {
            return None;
        };
        Some(Self {
            hci_version,
            hci_revision: u16::from_le_bytes([hci_revision_lo, hci_revision_hi]),
            lmp_version,
            manufacturer: u16::from_le_bytes([manufacturer_lo, manufacturer_hi]),
            lmp_subversion: u16::from_le_bytes([lmp_subversion_lo, lmp_subversion_hi]),
        })
    }
}

/// Last failed HID channel setup. No device addresses or keys are exposed.
#[cfg(feature = "native-radio-diagnostics")]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct InputChannelTrace {
    pub sequence: u32,
    pub ready_peers: u8,
    pub incoming: bool,
    pub authenticated: bool,
    pub control: u8,
    pub interrupt: u8,
    pub outstanding_acl: u16,
    pub adapter_credits: u16,
}

#[cfg(feature = "native-radio-diagnostics")]
fn channel_trace_bits(channel: L2capHidChannelState, pending: &PendingConfig) -> u8 {
    u8::from(channel.active)
        | (u8::from(channel.connected) << 1)
        | (u8::from(channel.local_configured) << 2)
        | (u8::from(channel.remote_configured) << 3)
        | (u8::from(pending.connection_request.is_some()) << 4)
        | (u8::from(pending.configuration_request.is_some()) << 5)
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct HostDiagnostics {
    pub stage: HostStage,
    pub failed_stage: Option<HostStage>,
    pub failure: Option<Failure>,
    pub events: u32,
    pub acl_packets: u32,
    pub reports: u32,
    pub malformed: u32,
    pub connections: u32,
    pub disconnects: u32,
    pub connection_attempts: u32,
    pub connection_failures: u32,
    pub last_connection_status: Option<u8>,
    pub hci_command_failures: u32,
    pub authentication_failures: u32,
    pub last_authentication_status: Option<u8>,
    pub link_key_requests: u32,
    pub link_key_matches: u32,
    pub switch_lights_acked: u32,
    pub switch_lights_nacked: u32,
    pub switch_lights_timed_out: u32,
    pub link_key_misses: u32,
    pub pin_code_requests: u32,
    pub searching: bool,
    /// A general Bluetooth discovery pass is currently running.
    pub general_scan_active: bool,
    /// Number of links still negotiating a connection or input setup.
    pub connecting_links: usize,
    /// An identified controller still connecting; absent when only unnamed links remain.
    pub connecting_name: Option<BluetoothControllerName>,
    pub connecting_stage: Option<ConnectionStage>,
    pub last_connection_failure: Option<ConnectionFailure>,
    #[cfg(feature = "native-radio-diagnostics")]
    pub input_channel_failure: Option<InputChannelTrace>,
    #[cfg(feature = "native-radio-diagnostics")]
    pub first_joycon_wake: Option<JoyConWakeTrace>,
    #[cfg(feature = "joycon-record-readback-probe")]
    pub joycon_pairing_record: Option<switch::PairingRecordReadback>,
    /// Count only links whose input setup has finished, not raw ACL connections.
    pub ready_connections: u32,
    /// Session keys proved by a same-peer reply, authentication, and encryption.
    pub joycon_session_bonds: u8,
    /// Manual-pairing key candidates, not yet authenticated.
    pub joycon_provisional_keys: u8,
    pub failed_opcode: Option<HciOpcode>,
    pub hci_status: Option<u8>,
    pub simple_pairing: bool,
    /// Local controller feature bit, or None before a feature read.
    pub simple_pairing_supported: Option<bool>,
    pub local_version_before_patch: Option<LocalControllerVersion>,
    pub local_version_after_patch: Option<LocalControllerVersion>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Outgoing {
    Hci { opcode: HciOpcode, params: Vec<u8> },
    Acl(Vec<u8>),
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HidEvent {
    HostSyncButton {
        held: bool,
    },
    Connected {
        slot: usize,
        address: BluetoothAddress,
        handle: u16,
        family: ControllerFamily,
        calibration: Option<switch::SwitchCalibration>,
        guest_pairing: bool,
        guest_key: Option<[u8; 16]>,
    },
    RegisteredWiiRemote {
        address: BluetoothAddress,
        name: [u8; 64],
    },
    Report {
        slot: usize,
        data: Vec<u8>,
    },
    Disconnected {
        slot: usize,
        reason: u8,
    },
    ChannelDisconnected {
        slot: usize,
        channel: HidChannel,
    },
    Failed {
        slot: Option<usize>,
        failure: Failure,
    },
}
#[derive(Clone, Default)]
struct PendingConfig {
    options: Vec<u8>,
    has_unknown: bool,
    connection_request: Option<u8>,
    configuration_request: Option<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LinkEncryption {
    Legacy,
    Required,
    Pending,
    Enabled,
}

// Only a locally initiated, manually started general inquiry on an adapter
// reporting no SSP can open this Nintendo-specific input setup session. It
// never upgrades the link's actual Bluetooth authentication state.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LegacyJoyCon {
    None,
    AwaitName,
    Setup,
}

#[derive(Clone)]
struct Link {
    address: BluetoothAddress,
    handle: Option<u16>,
    family: ControllerFamily,
    display_name: Option<BluetoothControllerName>,
    failure_recorded: bool,
    duplicate_connection: Option<DuplicateLinkSource>,
    submitted_acl: Option<HciOpcode>,
    pairing_step: PairingStep,
    #[cfg(feature = "native-radio-diagnostics")]
    wake_trace: Option<JoyConWakeTrace>,
    #[cfg(feature = "joycon-live-auth-probe")]
    initial_auth_deadline: Option<u64>,
    pin_reply_acknowledged: bool,
    legacy_pin_auth_deadline: Option<u64>,
    joycon_auth_not_before: Option<u64>,
    name_after_acl: Option<(u8, u16)>,
    channels: HidL2capState,
    deadline: u64,
    ready: bool,
    naming: bool,
    incoming: bool,
    guest_pairing: bool,
    general_scan_pending: bool,
    pairing_candidate: Option<(u8, u16)>,
    registered_name: Option<[u8; 64]>,
    registration_write_requested: bool,
    authenticated: bool,
    encryption: LinkEncryption,
    legacy_joycon: LegacyJoyCon,
    #[cfg(feature = "joycon-reconnect-probe")]
    joycon_key_reply: JoyConKeyReply,
    switch_setup: Option<switch::SwitchSetupEngine>,
    switch_setup_deadline: u64,
    switch_lights_pending: Option<SwitchLightRequest>,
    switch_last_active_ms: u64,
    switch_idle_disconnect_requested: bool,
    // Optional and separate from required input setup: no timeout or NACK
    // here can delay readiness or disconnect a playable controller.
    switch_appearance_pending: Option<bool>, // false: device info, true: colors
    switch_colors: Option<switch::SwitchColors>,
    assembly: Vec<u8>,
    outstanding_acl: u16,
    control_config: PendingConfig,
    interrupt_config: PendingConfig,
}
impl Link {
    fn new(address: BluetoothAddress, now: u64) -> Self {
        Self {
            address,
            handle: None,
            family: ControllerFamily::Generic,
            display_name: None,
            failure_recorded: false,
            duplicate_connection: None,
            submitted_acl: None,
            pairing_step: PairingStep::None,
            #[cfg(feature = "native-radio-diagnostics")]
            wake_trace: None,
            #[cfg(feature = "joycon-live-auth-probe")]
            initial_auth_deadline: None,
            pin_reply_acknowledged: false,
            legacy_pin_auth_deadline: None,
            joycon_auth_not_before: None,
            name_after_acl: None,
            channels: HidL2capState::new(),
            deadline: now + CONNECT_TIMEOUT_MS,
            ready: false,
            naming: true,
            incoming: false,
            guest_pairing: false,
            general_scan_pending: false,
            pairing_candidate: None,
            registered_name: None,
            registration_write_requested: false,
            authenticated: false,
            encryption: LinkEncryption::Legacy,
            legacy_joycon: LegacyJoyCon::None,
            #[cfg(feature = "joycon-reconnect-probe")]
            joycon_key_reply: JoyConKeyReply::None,
            switch_setup: None,
            switch_setup_deadline: 0,
            switch_lights_pending: None,
            switch_last_active_ms: now,
            switch_idle_disconnect_requested: false,
            switch_appearance_pending: None,
            switch_colors: None,
            assembly: Vec::new(),
            outstanding_acl: 0,
            control_config: PendingConfig::default(),
            interrupt_config: PendingConfig::default(),
        }
    }

    // Per-connection SSP evidence, not merely a capability of the local
    // radio. Its persistent key store does not return a pairing method.
    fn require_encryption(&mut self) {
        if self.encryption == LinkEncryption::Legacy {
            self.encryption = LinkEncryption::Required;
        }
    }

    fn prepare_joycon_reconnect(&mut self, family: ControllerFamily) {
        self.family = family;
        self.naming = false;
        self.name_after_acl = None;
        self.legacy_joycon = LegacyJoyCon::None;
        self.require_encryption();
    }

    // ACL direction does not decide who initiates HID. A waking Joy-Con
    // may page us and still wait for the host to open both HID channels.
    fn secured_joycon(&self) -> bool {
        self.authenticated
            && self.encryption == LinkEncryption::Enabled
            && matches!(
                self.family,
                ControllerFamily::JoyConLeft | ControllerFamily::JoyConRight
            )
    }

    fn hid_security_satisfied(&self) -> bool {
        matches!(
            self.encryption,
            LinkEncryption::Legacy | LinkEncryption::Enabled
        )
    }

    fn is_native_wii_pairing(&self) -> bool {
        self.family == ControllerFamily::WiiRemote
            || self.guest_pairing
            || self.registered_name.is_some()
    }

    fn awaiting_non_native_legacy_auth(&self) -> bool {
        self.handle.is_some()
            && !self.authenticated
            && self.encryption == LinkEncryption::Legacy
            && !self.is_native_wii_pairing()
    }

    fn acknowledge_pin_reply(&mut self, now: u64) {
        self.pin_reply_acknowledged = true;
        if self.awaiting_non_native_legacy_auth() {
            // Only the first matching successful reply extends the deadline.
            // A repeated PIN prompt must not make the wait unbounded.
            self.legacy_pin_auth_deadline
                .get_or_insert_with(|| now.saturating_add(LEGACY_PIN_AUTH_GRACE_MS));
        }
    }

    fn connect_deadline(&self) -> u64 {
        if self.awaiting_non_native_legacy_auth()
            && let Some(legacy_deadline) = self.legacy_pin_auth_deadline
        {
            return self.deadline.max(legacy_deadline);
        }
        self.deadline
    }

    fn complete_authentication(&mut self, now: u64) {
        self.joycon_auth_not_before = None;
        // If a peer needed the extra time, leave a normal command window
        // for HID to start without carrying the whole PIN grace into HID.
        if now >= self.deadline && self.connect_deadline() > self.deadline {
            self.deadline = now.saturating_add(COMMAND_TIMEOUT_MS);
        }
        self.authenticated = true;
    }

    fn waiting_for(&self) -> ConnectionStage {
        if self.handle.is_none() {
            ConnectionStage::BluetoothLink
        } else if self.legacy_joycon == LegacyJoyCon::AwaitName {
            ConnectionStage::NameLookup
        } else if (!self.authenticated && self.legacy_joycon != LegacyJoyCon::Setup)
            || !self.hid_security_satisfied()
        {
            ConnectionStage::Authentication
        } else if !self.channels.ready() {
            ConnectionStage::InputChannels
        } else if self.naming {
            ConnectionStage::NameLookup
        } else {
            ConnectionStage::ControllerSetup
        }
    }

    fn channel_signals_mut(
        &mut self,
        local_cid: u16,
    ) -> Option<(&mut L2capHidChannelState, &mut PendingConfig)> {
        if self.channels.control.local_cid == local_cid {
            Some((&mut self.channels.control, &mut self.control_config))
        } else if self.channels.interrupt.local_cid == local_cid {
            Some((&mut self.channels.interrupt, &mut self.interrupt_config))
        } else {
            None
        }
    }

    fn pending_config_mut(&mut self, local_cid: u16) -> Option<(&mut PendingConfig, u16)> {
        let (channel, pending) = self.channel_signals_mut(local_cid)?;
        Some((pending, channel.remote_cid))
    }

    fn configuration_response_channel(&self, source_cid: u16, id: u8) -> Option<u16> {
        [
            (&self.channels.control, &self.control_config),
            (&self.channels.interrupt, &self.interrupt_config),
        ]
        .into_iter()
        .find_map(|(channel, pending)| {
            (channel.active
                && channel.connected
                && pending.configuration_request == Some(id)
                // Core Vol 3, Part A §4.5: SCID identifies our local endpoint.
                // Keep accepting the paired DCID echo for this request only.
                && (source_cid == channel.local_cid || source_cid == channel.remote_cid))
                .then_some(channel.local_cid)
        })
    }
}
#[derive(Clone, Copy)]
struct PendingCommand {
    opcode: HciOpcode,
    deadline: u64,
    connection_handle: Option<u16>,
    stored_key_address: Option<BluetoothAddress>,
    peer_address: Option<BluetoothAddress>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SearchMode {
    General,
    WiiPermanent,
    WiiGuest,
}

// BT.DINF records at most ten registered Remotes and four active Remotes.
const MAX_SAVED_WII_REMOTES: usize = 14;
const NATIVE_REMOTE_SLOTS: usize = 4;
const NATIVE_BOARD_SLOT: usize = NATIVE_REMOTE_SLOTS;
const EMPTY_ADDRESS: BluetoothAddress = BluetoothAddress::new([0; 6]);

/// One host owns HCI event routing, pairing, channel setup, and HID reports.
pub struct HidHost {
    diagnostic: HostDiagnostics,
    links: [Option<Link>; HID_SLOTS],
    retiring_acls: [Option<RetiringAcl>; HID_SLOTS],
    hci: VecDeque<Outgoing>,
    acl: VecDeque<Vec<u8>>,
    events: VecDeque<HidEvent>,
    command: Option<PendingCommand>,
    local_address: BluetoothAddress,
    keys: [Option<StoredLinkKey>; LINK_KEY_CAPACITY],
    enable_session_bond_probe: bool,
    #[cfg(feature = "joycon-reconnect-probe")]
    joycon_bonds: [Option<JoyConSessionBond>; HID_SLOTS],
    saved_wii_remotes: [BluetoothAddress; MAX_SAVED_WII_REMOTES],
    saved_active_remotes: [BluetoothAddress; NATIVE_REMOTE_SLOTS],
    saved_balance_board: BluetoothAddress,
    acl_credits: u16,
    acl_capacity: u16,
    acl_size: usize,
    signal_id: u8,
    search_deadline: Option<u64>,
    search_peer: Option<BluetoothAddress>,
    permanent_candidate: Option<(BluetoothAddress, u8, u16)>,
    search_mode: SearchMode,
    setup_step: u8,
    stored_keys_expected: Option<u16>,
    stored_keys_returned: u16,
    #[cfg(feature = "joycon-scoped-startup-probe")]
    scoped_stored_key_read: bool,
    stored_keys_deadline: u64,
    adapter_patch: AdapterPatch,
    patch_applied: bool,
    now_ms: u64,
    switch_idle_seconds: u32,
    joycon_peripheral_probe: bool,
    joycon_peer_auth_probe: bool,
    #[cfg(feature = "joycon-live-auth-probe")]
    initial_auth_started: bool,
}
impl Default for HidHost {
    fn default() -> Self {
        Self::new()
    }
}
impl HidHost {
    pub fn new() -> Self {
        Self {
            diagnostic: HostDiagnostics {
                stage: HostStage::Disabled,
                failed_stage: None,
                failure: None,
                events: 0,
                acl_packets: 0,
                reports: 0,
                malformed: 0,
                connections: 0,
                disconnects: 0,
                connection_attempts: 0,
                connection_failures: 0,
                last_connection_status: None,
                hci_command_failures: 0,
                authentication_failures: 0,
                last_authentication_status: None,
                link_key_requests: 0,
                link_key_matches: 0,
                switch_lights_acked: 0,
                switch_lights_nacked: 0,
                switch_lights_timed_out: 0,
                link_key_misses: 0,
                pin_code_requests: 0,
                searching: false,
                general_scan_active: false,
                connecting_links: 0,
                connecting_name: None,
                connecting_stage: None,
                last_connection_failure: None,
                #[cfg(feature = "native-radio-diagnostics")]
                input_channel_failure: None,
                #[cfg(feature = "native-radio-diagnostics")]
                first_joycon_wake: None,
                #[cfg(feature = "joycon-record-readback-probe")]
                joycon_pairing_record: None,
                ready_connections: 0,
                joycon_session_bonds: 0,
                joycon_provisional_keys: 0,
                failed_opcode: None,
                hci_status: None,
                simple_pairing: false,
                simple_pairing_supported: None,
                local_version_before_patch: None,
                local_version_after_patch: None,
            },
            links: core::array::from_fn(|_| None),
            retiring_acls: [None; HID_SLOTS],
            hci: VecDeque::new(),
            acl: VecDeque::new(),
            events: VecDeque::new(),
            command: None,
            local_address: BluetoothAddress::new([0; 6]),
            keys: [None; LINK_KEY_CAPACITY],
            enable_session_bond_probe: cfg!(all(
                feature = "joycon-reconnect-probe",
                target_arch = "powerpc"
            )),
            #[cfg(feature = "joycon-reconnect-probe")]
            joycon_bonds: [None; HID_SLOTS],
            saved_wii_remotes: [EMPTY_ADDRESS; MAX_SAVED_WII_REMOTES],
            saved_active_remotes: [EMPTY_ADDRESS; NATIVE_REMOTE_SLOTS],
            saved_balance_board: EMPTY_ADDRESS,
            acl_credits: 0,
            acl_capacity: 0,
            acl_size: 0,
            signal_id: 0,
            search_deadline: None,
            search_peer: None,
            permanent_candidate: None,
            search_mode: SearchMode::General,
            setup_step: 0,
            stored_keys_expected: None,
            stored_keys_returned: 0,
            #[cfg(feature = "joycon-scoped-startup-probe")]
            scoped_stored_key_read: false,
            stored_keys_deadline: 0,
            adapter_patch: AdapterPatch::new(),
            patch_applied: false,
            now_ms: 0,
            switch_idle_seconds: 0,
            joycon_peripheral_probe: false,
            joycon_peer_auth_probe: false,
            #[cfg(feature = "joycon-live-auth-probe")]
            initial_auth_started: false,
        }
    }
    pub fn diagnostics(&self) -> HostDiagnostics {
        let mut result = HostDiagnostics {
            general_scan_active: self.general_scan_active(),
            ..self.diagnostic
        };
        #[cfg(feature = "joycon-reconnect-probe")]
        {
            for bond in self.joycon_bonds.iter().flatten() {
                if bond.verified {
                    result.joycon_session_bonds += 1;
                } else {
                    result.joycon_provisional_keys += 1;
                }
            }
        }
        for link in self.links.iter().flatten().filter(|link| !link.ready) {
            result.connecting_links += 1;
            if result.connecting_name.is_none()
                && (result.connecting_stage.is_none() || link.display_name.is_some())
            {
                result.connecting_name = link.display_name;
                result.connecting_stage = Some(link.waiting_for());
            }
        }
        result
    }
    /// Return the validated stick calibration for a ready Switch-family link.
    pub fn switch_colors(
        &self,
        slot: usize,
        handle: u16,
        peer: BluetoothAddress,
    ) -> Option<switch::SwitchColors> {
        let link = self.links.get(slot)?.as_ref()?;
        (link.ready && link.handle == Some(handle) && link.address == peer)
            .then_some(link.switch_colors)
            .flatten()
    }

    pub fn switch_calibration(&self, slot: usize) -> Option<switch::SwitchCalibration> {
        self.links
            .get(slot)
            .and_then(Option::as_ref)
            .filter(|link| link.ready && link.family.is_switch())
            .and_then(|link| link.switch_setup)
            .and_then(|setup| setup.calibration())
    }
    pub fn next_event(&mut self) -> Option<HidEvent> {
        self.events.pop_front()
    }
    pub fn peek_event(&self) -> Option<HidEvent> {
        self.events.front().cloned()
    }
    /// Whether the transport should accept one more adapter input before backpressure.
    /// One input can publish several events, so the queue can exceed its limit by that batch.
    /// Keep completed reads owned by the transport and drain events before accepting more input.
    pub fn has_event_capacity(&self) -> bool {
        self.events.len() < QUEUE_LIMIT
    }
    /// Reset HCI state while retaining the active key cache.
    pub fn reset_preserving_keys(&mut self) {
        let keys = self.keys;
        let saved_wii_remotes = self.saved_wii_remotes;
        let saved_active_remotes = self.saved_active_remotes;
        let saved_balance_board = self.saved_balance_board;
        *self = Self::new();
        self.keys = keys;
        self.saved_wii_remotes = saved_wii_remotes;
        self.saved_active_remotes = saved_active_remotes;
        self.saved_balance_board = saved_balance_board;
    }
    /// Replace saved Wii Remote classification hints. These are not link keys.
    pub fn set_saved_wii_remotes(&mut self, addresses: &[BluetoothAddress]) {
        self.saved_wii_remotes.fill(EMPTY_ADDRESS);
        let count = addresses.len().min(self.saved_wii_remotes.len());
        self.saved_wii_remotes[..count].copy_from_slice(&addresses[..count]);
    }

    /// Set preferred Wii channels and the reserved Board address from SYSCONF.
    pub fn set_saved_wii_slots(
        &mut self,
        active: [BluetoothAddress; NATIVE_REMOTE_SLOTS],
        board: BluetoothAddress,
    ) {
        self.saved_active_remotes = active;
        self.saved_balance_board = board;
    }

    /// Add a link key loaded from the platform's persistent pairing store.
    pub fn load_link_key(&mut self, address: BluetoothAddress, key: [u8; 16]) {
        self.save_key(address, key, LinkKeyOrigin::Registered);
    }
    /// Load a guest key from the platform's guest pairing store.
    pub fn load_guest_link_key(&mut self, address: BluetoothAddress, key: [u8; 16]) {
        self.save_key(address, key, LinkKeyOrigin::Guest);
    }
    /// Drop volatile guest keys while retaining normal registered keys.
    pub fn clear_guest_link_keys(&mut self) {
        for key in &mut self.keys {
            if key.is_some_and(|key| key.origin == LinkKeyOrigin::Guest) {
                *key = None;
            }
        }
    }
    fn emit(&mut self, event: HidEvent) {
        self.events.push_back(event);
    }
    pub fn adapter_opening(&mut self) {
        self.diagnostic.stage = HostStage::AdapterOpen;
    }
    pub fn start(&mut self) {
        if !matches!(
            self.diagnostic.stage,
            HostStage::Disabled | HostStage::AdapterOpen
        ) {
            return;
        }
        self.diagnostic.stage = HostStage::Reset;
        self.queue_hci(HciOpcode::RESET, &[]);
    }
    #[cfg(any(test, target_arch = "powerpc"))]
    pub(crate) fn check_retry(&self, close_result: Option<i32>) -> Result<()> {
        if self.diagnostic.stage != HostStage::Failed || !self.events.is_empty() {
            return Err(Error::UnexpectedEvent);
        }
        match close_result {
            Some(code) if code < 0 => Err(Error::Ipc(code)),
            None => Err(Error::UnexpectedEvent),
            Some(_) => Ok(()),
        }
    }

    pub fn fail_timeout(&mut self) {
        self.fail(Failure::Timeout);
    }
    pub fn fail_transport(&mut self, result: i32) {
        self.fail(Failure::Transport(result));
    }
    fn fail(&mut self, failure: Failure) {
        if self.diagnostic.stage == HostStage::Failed {
            return;
        }
        self.diagnostic.failed_stage = Some(self.diagnostic.stage);
        self.diagnostic.failure = Some(failure);
        self.diagnostic.stage = HostStage::Failed;
        self.diagnostic.searching = false;
        self.search_peer = None;
        self.search_deadline = None;
        self.permanent_candidate = None;
        self.hci.clear();
        self.acl.clear();
        self.command = None;
        self.retiring_acls.fill(None);
        for slot in 0..HID_SLOTS {
            self.remove(slot, 0x16);
        }
        self.emit(HidEvent::Failed {
            slot: None,
            failure,
        });
    }
    fn queue_hci(&mut self, opcode: HciOpcode, params: &[u8]) {
        #[cfg(feature = "joycon-scoped-startup-probe")]
        if matches!(opcode.raw(), 0x0c11 | 0x0c12) {
            // This diagnostic may read or authenticate, never change adapter storage.
            self.diagnostic.failed_opcode = Some(opcode);
            self.fail(Failure::Protocol);
            return;
        }
        if self.hci.len() >= QUEUE_LIMIT {
            self.fail(Failure::QueueFull);
            return;
        }
        self.hci.push_back(Outgoing::Hci {
            opcode,
            params: params.to_vec(),
        });
    }
    fn configure_next(&mut self) {
        self.diagnostic.stage = HostStage::Configure;
        let (opcode, params) = if self.patch_applied {
            match self.setup_step {
                // BTE_InitSub after the patch reset: inquiry mode, scan types,
                // Wii class, page timeout, local name, then page scanning.
                0 => (HciOpcode::new(3, 0x45), alloc::vec![1]),
                1 => (HciOpcode::new(3, 0x47), alloc::vec![1]),
                2 => (HciOpcode::new(3, 0x43), alloc::vec![1]),
                3 => (HciOpcode::new(3, 0x24), alloc::vec![0, 4, 0x48]),
                4 => (HciOpcode::new(3, 0x18), alloc::vec![0, 0x80]),
                5 => {
                    let mut name = alloc::vec![0; 248];
                    name[..4].copy_from_slice(b"Wii\0");
                    (HciOpcode::new(3, 0x13), name)
                }
                _ => {
                    self.diagnostic.stage = HostStage::ScanEnable;
                    self.queue_hci(HciOpcode::WRITE_SCAN_ENABLE, &[2]);
                    return;
                }
            }
        } else {
            match self.setup_step {
                0 => (HciOpcode::new(3, 0x24), alloc::vec![0, 0x1f, 0]),
                1 => (HciOpcode::new(3, 0x13), alloc::vec![0; 248]),
                2 => (HciOpcode::new(3, 0x0a), alloc::vec![0]),
                // Receive buffers hold up to 1020 ACL payload bytes plus the HCI header.
                3 => (
                    HciOpcode::new(3, 0x33),
                    alloc::vec![0xfc, 3, 0xff, 8, 0, 1, 0],
                ),
                4 => (READ_LOCAL_VERSION, Vec::new()),
                // BTE_InitCore's second phase runs before stored-key loading
                // and the adapter patch.
                5 => (HciOpcode::new(3, 0x45), alloc::vec![1]),
                6 => (HciOpcode::new(3, 0x47), alloc::vec![1]),
                7 => (HciOpcode::new(3, 0x43), alloc::vec![1]),
                8 => (HciOpcode::new(3, 0x24), alloc::vec![0x04, 0x02, 0x40]),
                9 => (HciOpcode::new(3, 0x18), alloc::vec![0, 0x20]),
                _ => {
                    self.read_keys();
                    return;
                }
            }
        };
        self.queue_hci(opcode, &params);
    }
    fn read_keys(&mut self) {
        #[cfg(feature = "joycon-scoped-startup-probe")]
        let (address, read_all) = (crate::retention_fixture::PROBE_ADDRESS, false);
        #[cfg(not(feature = "joycon-scoped-startup-probe"))]
        let (address, read_all) = (self.local_address.bytes, true);

        #[cfg(feature = "joycon-scoped-startup-probe")]
        {
            self.scoped_stored_key_read = !read_all;
        }
        self.diagnostic.stage = HostStage::StoredKeys;
        self.stored_keys_expected = None;
        self.stored_keys_returned = 0;
        let mut params = address.to_vec();
        params.push(u8::from(read_all));
        self.queue_hci(HciOpcode::new(3, 0x0d), &params);
    }
    fn read_local_features(&mut self) {
        self.diagnostic.stage = HostStage::Features;
        self.queue_hci(HciOpcode::new(4, 3), &[]);
    }

    fn continue_after_pairing(&mut self) {
        if self.patch_applied {
            self.continue_post_patch_configuration();
        } else {
            self.setup_step = 5;
            self.configure_next();
        }
    }
    fn continue_post_patch_configuration(&mut self) {
        self.setup_step = 0;
        self.configure_next();
    }
    fn start_adapter_patch(&mut self) {
        self.diagnostic.stage = HostStage::AdapterPatch;
        match self.adapter_patch.start() {
            Ok(action) => self.queue_adapter_patch_action(action),
            Err(_) => self.fail(Failure::Protocol),
        }
    }
    fn advance_after_stored_keys(&mut self) {
        if self.stored_keys_expected == Some(self.stored_keys_returned) {
            self.stored_keys_expected = None;
            self.start_adapter_patch();
        }
    }
    fn complete_adapter_patch_command(&mut self, opcode: HciOpcode, status: u8) {
        match self.adapter_patch.command_complete(opcode.raw(), status) {
            Ok(action) => self.queue_adapter_patch_action(action),
            Err(AdapterPatchError::CommandFailed { .. }) => self.fail(Failure::Protocol),
            Err(AdapterPatchError::UnexpectedOpcode { .. } | AdapterPatchError::InvalidState) => {
                self.fail(Failure::Protocol)
            }
        }
    }
    fn queue_adapter_patch_action(&mut self, action: AdapterPatchAction) {
        match action {
            AdapterPatchAction::Command { ogf, ocf, params } => {
                self.diagnostic.stage = HostStage::AdapterPatch;
                self.queue_hci(HciOpcode::new(ogf, ocf), params);
            }
            AdapterPatchAction::Reconfigure => {
                // The adapter patch just completed an HCI Reset. Its earlier
                // pairing configuration is no longer authoritative.
                self.patch_applied = true;
                self.diagnostic.simple_pairing = false;
                self.diagnostic.simple_pairing_supported = None;
                self.diagnostic.local_version_after_patch = None;
                self.diagnostic.stage = HostStage::BufferSize;
                self.queue_hci(HciOpcode::new(4, 5), &[]);
            }
        }
    }
    #[cfg(feature = "joycon-reconnect-probe")]
    fn joycon_session_bond(&self, address: BluetoothAddress) -> Option<JoyConSessionBond> {
        self.joycon_bonds
            .iter()
            .flatten()
            .find(|bond| bond.address == address)
            .copied()
    }

    fn joycon_bond_family(&self, _address: BluetoothAddress) -> Option<ControllerFamily> {
        #[cfg(feature = "joycon-reconnect-probe")]
        return self.joycon_session_bond(_address).map(|bond| bond.family);
        #[cfg(not(feature = "joycon-reconnect-probe"))]
        None
    }

    #[cfg(feature = "joycon-reconnect-probe")]
    fn remember_joycon_session_bond(&mut self, bond: JoyConSessionBond) {
        let slot = self
            .joycon_bonds
            .iter()
            .position(|entry| entry.is_some_and(|b| b.address == bond.address))
            .or_else(|| self.joycon_bonds.iter().position(Option::is_none));
        if let Some(slot) = slot {
            self.joycon_bonds[slot] = Some(bond);
        }
    }

    /// The manual-pair ACK only supplied a key candidate. Promotion requires
    /// successful radio authentication and encryption on the same link after
    /// the adapter acknowledged the reply for this peer.
    #[cfg(feature = "joycon-reconnect-probe")]
    fn verify_joycon_bond(&mut self, slot: usize) {
        if let Some(link) = self.links[slot].as_ref()
            && link.legacy_joycon == LegacyJoyCon::None
            && link.authenticated
            && link.joycon_key_reply == JoyConKeyReply::Acknowledged
            && link.encryption == LinkEncryption::Enabled
            && let Some(bond) = self
                .joycon_bonds
                .iter_mut()
                .flatten()
                .find(|bond| bond.address == link.address && bond.family == link.family)
        {
            bond.verified = true;
        }
    }

    #[cfg(all(
        feature = "joycon-live-auth-probe",
        any(
            target_arch = "powerpc",
            all(test, feature = "joycon-record-readback-probe")
        )
    ))]
    fn start_ready_initial_joycon_auth(&mut self, slot: usize) -> bool {
        #[cfg(feature = "joycon-record-readback-probe")]
        if !self.links[slot]
            .as_ref()
            .and_then(|link| link.switch_setup.as_ref())
            .and_then(switch::SwitchSetupEngine::pairing_record_readback)
            .is_some_and(|result| result == switch::PairingRecordReadback::Match)
        {
            return false;
        }
        self.start_initial_joycon_auth(slot)
    }

    /// Test the real candidate on the original ACL, with no adapter writes.
    #[cfg(feature = "joycon-live-auth-probe")]
    fn start_initial_joycon_auth(&mut self, slot: usize) -> bool {
        let Some(link) = self.links[slot].as_ref() else {
            return false;
        };
        let Some(handle) = link.handle else {
            return false;
        };
        if self.initial_auth_started
            || self.diagnostic.stage != HostStage::Ready
            || self.hci.len() >= QUEUE_LIMIT
            || !link.ready
            || link.authenticated
            || link.family != ControllerFamily::JoyConLeft
            || link.encryption != LinkEncryption::Legacy
            || link.legacy_joycon != LegacyJoyCon::Setup
            || self
                .joycon_session_bond(link.address)
                .is_none_or(|bond| bond.verified || bond.family != link.family)
        {
            return false;
        }
        self.initial_auth_started = true;
        let mut trace = JoyConWakeTrace {
            scan_active: self.general_scan_active(),
            ..Default::default()
        };
        let event = JoyConWakeEvent::InitialLinkAuth;
        #[cfg(feature = "joycon-record-readback-probe")]
        let event = if link
            .switch_setup
            .as_ref()
            .and_then(switch::SwitchSetupEngine::pairing_record_readback)
            == Some(switch::PairingRecordReadback::Match)
        {
            JoyConWakeEvent::InitialLinkWithMatchingRecord
        } else {
            event
        };
        trace.push(event);
        let link = self.links[slot].as_mut().unwrap();
        link.wake_trace = Some(trace);
        link.initial_auth_deadline = Some(self.now_ms.saturating_add(8_000));
        link.require_encryption();
        self.queue_hci(HciOpcode::AUTH_REQUESTED, &handle.to_le_bytes());
        true
    }

    #[cfg(feature = "joycon-live-auth-probe")]
    fn finish_initial_joycon_auth(&mut self, slot: usize, end: JoyConWakeEnd) -> bool {
        if self.links[slot]
            .as_mut()
            .and_then(|link| link.initial_auth_deadline.take())
            .is_none()
        {
            return false;
        }
        self.finish_joycon_wake(slot, end);
        true
    }

    fn save_key(&mut self, address: BluetoothAddress, key: [u8; 16], origin: LinkKeyOrigin) {
        let index = self
            .keys
            .iter()
            .position(|k| k.is_some_and(|stored| stored.address == address))
            .or_else(|| self.keys.iter().position(Option::is_none));
        if let Some(index) = index {
            self.keys[index] = Some(StoredLinkKey {
                address,
                key,
                origin,
            });
        }
    }
    fn store_registered_key(&mut self, address: BluetoothAddress, key: [u8; 16]) {
        self.save_key(address, key, LinkKeyOrigin::Registered);
        self.write_stored_key(address, key);
    }
    fn write_stored_key(&mut self, address: BluetoothAddress, key: [u8; 16]) {
        let mut params = alloc::vec![1];
        params.extend_from_slice(&address.bytes);
        params.extend_from_slice(&key);
        self.queue_hci(HciOpcode::new(3, 0x11), &params);
    }
    /// Set the Switch-family idle timeout (zero disables it). A changed setting
    /// gives each existing connection a full interval before disconnect.
    pub fn set_switch_idle_seconds(&mut self, seconds: u32, now: u64) {
        if self.switch_idle_seconds != seconds {
            self.switch_idle_seconds = seconds;
            for link in self.links.iter_mut().flatten() {
                link.switch_last_active_ms = now;
            }
        }
    }

    /// Change only the next inbound acceptance of a bonded Joy-Con.
    /// Authentication and encryption are required in either role.
    pub fn set_joycon_peripheral_probe(&mut self, peripheral: bool) -> bool {
        if !self.can_configure_joycon_probe() {
            return false;
        }
        self.joycon_peripheral_probe = peripheral;
        true
    }

    fn can_configure_joycon_probe(&self) -> bool {
        cfg!(all(
            feature = "joycon-reconnect-probe",
            feature = "native-radio-diagnostics"
        )) && self.diagnostic.stage == HostStage::Ready
    }

    /// Allow the peer to start the security exchange before sending our own
    /// request. The fallback still requires Authentication Complete and encryption.
    pub fn set_joycon_peer_auth_probe(&mut self, peer_first: bool) -> bool {
        if !self.can_configure_joycon_probe() {
            return false;
        }
        self.joycon_peer_auth_probe = peer_first;
        true
    }

    fn service_joycon_peer_auth(&mut self, slot: usize, now: u64) {
        if self.diagnostic.stage != HostStage::Ready || self.hci.len() >= QUEUE_LIMIT {
            return;
        }
        let Some(link) = self.links[slot].as_mut() else {
            return;
        };
        if let Some(handle) = link.handle
            && link.joycon_auth_not_before.is_some_and(|at| now >= at)
        {
            link.joycon_auth_not_before = None;
            self.queue_hci(HciOpcode::AUTH_REQUESTED, &handle.to_le_bytes());
        }
    }

    pub fn switch_idle_seconds(&self) -> u32 {
        self.switch_idle_seconds
    }

    fn observe_switch_activity(&mut self, slot: usize, report: &[u8]) {
        use ogc_controller_protocol::{ControllerKind, reports::map_switch_hid_report_calibrated};
        if self.switch_idle_seconds == 0 {
            return;
        }
        let Some(link) = self.links[slot].as_mut() else {
            return;
        };
        let kind = match link.family {
            ControllerFamily::JoyConLeft => ControllerKind::JoyConLeft,
            ControllerFamily::JoyConRight => ControllerKind::JoyConRight,
            ControllerFamily::SwitchPro => ControllerKind::SwitchPro,
            _ => return,
        };
        let Some(calibration) = link.switch_setup.and_then(|setup| setup.calibration()) else {
            return;
        };
        if let Ok(input) = map_switch_hid_report_calibrated(kind, report, calibration) {
            let axes = input.axes;
            if !input.buttons.is_empty()
                || [axes.left_x, axes.left_y, axes.right_x, axes.right_y]
                    .into_iter()
                    .any(|axis| axis.unsigned_abs() >= SWITCH_IDLE_STICK_THRESHOLD)
            {
                link.switch_last_active_ms = self.now_ms;
            }
        }
    }

    fn service_switch_idle(&mut self, slot: usize, now: u64) {
        let due = self.switch_idle_seconds != 0
            && self.links[slot].as_ref().is_some_and(|link| {
                link.ready
                    && link.family.is_switch()
                    && !link.switch_idle_disconnect_requested
                    && now.saturating_sub(link.switch_last_active_ms)
                        >= u64::from(self.switch_idle_seconds) * 1_000
            });
        // A full queue is retried on the next tick. Once submitted, keep
        // the link live until the adapter reports Disconnection Complete.
        if due && self.request_disconnect(slot).is_ok() {
            self.links[slot]
                .as_mut()
                .unwrap()
                .switch_idle_disconnect_requested = true;
        }
    }

    #[cfg(any(test, target_arch = "powerpc"))]
    pub(crate) fn service_transport(&mut self, now: u64, service: impl FnOnce(&mut Self)) {
        // Consume completed requests before expiring their protocol deadlines.
        // An empty transport poll does not extend a deadline.
        self.now_ms = now;
        service(self);
        self.tick(now);
    }

    /// Services timeouts only. Pending IOS read buffers belong to the transport.
    pub fn tick(&mut self, now: u64) {
        self.now_ms = now;
        #[cfg(feature = "joycon-live-auth-probe")]
        for slot in 0..HID_SLOTS {
            if self.links[slot]
                .as_ref()
                .and_then(|link| link.initial_auth_deadline)
                .is_some_and(|deadline| now >= deadline)
            {
                self.finish_initial_joycon_auth(
                    slot,
                    JoyConWakeEnd::Failed(
                        ConnectionStage::Authentication,
                        ConnectionFailureDetail::Timeout,
                    ),
                );
                self.disconnect(slot);
            }
        }
        if let Some(command) = self.command.filter(|c| now >= c.deadline) {
            self.diagnostic.failed_opcode = Some(command.opcode);
            self.remember_command_failure(&command, ConnectionFailureDetail::Timeout);
            self.fail(Failure::Timeout);
        }
        if self.stored_keys_expected.is_some() && now >= self.stored_keys_deadline {
            self.fail(Failure::Timeout);
        }
        if self.diagnostic.searching && self.search_deadline.is_some_and(|deadline| now >= deadline)
        {
            self.stop_search();
        }
        for slot in 0..HID_SLOTS {
            self.service_switch_lights(slot);
            self.service_switch_idle(slot, now);
            self.service_joycon_peer_auth(slot, now);
            let switch_step_timed_out = self.links[slot].as_ref().is_some_and(|link| {
                link.switch_setup.is_some_and(|setup| setup.is_pending())
                    && now >= link.switch_setup_deadline
            });
            if switch_step_timed_out {
                let retry = self.links[slot]
                    .as_mut()
                    .and_then(|link| link.switch_setup.as_mut())
                    .map(switch::SwitchSetupEngine::retry);
                #[cfg(feature = "joycon-record-readback-probe")]
                self.collect_switch_pairing_record_readback(slot);
                match retry {
                    Some(Ok(packet)) if self.send_switch_setup_packet(slot, packet) => {}
                    Some(Err(switch::SwitchSetupError::RetryLimit)) => {
                        self.fail_switch_setup(slot, Failure::Timeout)
                    }
                    _ => self.fail_switch_setup(slot, Failure::Protocol),
                }
            }
            if self.links[slot]
                .as_ref()
                .is_some_and(|l| !l.ready && now >= l.connect_deadline())
            {
                let link = self.links[slot].as_ref().unwrap();
                let stage = link.waiting_for();
                let detail = match (link.handle, link.duplicate_connection) {
                    (None, Some(source)) => ConnectionFailureDetail::DuplicateLink(source),
                    _ => ConnectionFailureDetail::Timeout,
                };
                self.remember_connection_failure(slot, stage, detail);
                self.disconnect(slot);
                self.emit(HidEvent::Failed {
                    slot: Some(slot),
                    failure: Failure::Timeout,
                });
            }
        }
    }
    pub fn next_outgoing(&mut self, now: u64) -> Option<Outgoing> {
        self.now_ms = now;
        if matches!(
            self.diagnostic.stage,
            HostStage::Disabled | HostStage::Failed | HostStage::Closing
        ) {
            return None;
        }
        if self.command.is_none()
            && let Some(out) = self.hci.pop_front()
        {
            if let Outgoing::Hci { opcode, ref params } = out {
                if Self::is_acl_open(opcode)
                    && let Some(slot) =
                        self.slot_address(BluetoothAddress::new(params[..6].try_into().unwrap()))
                {
                    self.links[slot].as_mut().unwrap().submitted_acl = Some(opcode);
                    #[cfg(feature = "native-radio-diagnostics")]
                    if opcode == HciOpcode::ACCEPT_CONNECTION_REQUEST
                        && let Some(&role) = params.get(6)
                    {
                        self.note_joycon_wake(slot, JoyConWakeEvent::AcceptRole(role));
                    }
                }
                self.command = Some(PendingCommand {
                    opcode,
                    deadline: now + COMMAND_TIMEOUT_MS,
                    stored_key_address: (opcode == HciOpcode::new(3, 0x11) && params.len() == 23)
                        .then(|| BluetoothAddress::new(params[1..7].try_into().unwrap())),
                    peer_address: (Self::peer_command_stage(opcode).is_some() && params.len() >= 6)
                        .then(|| BluetoothAddress::new(params[..6].try_into().unwrap())),
                    connection_handle: if matches!(
                        (opcode, params.len()),
                        (HciOpcode::AUTH_REQUESTED, 2)
                            | (
                                HciOpcode::SET_CONNECTION_ENCRYPTION | HciOpcode::DISCONNECT,
                                3
                            )
                    ) {
                        Some(u16::from_le_bytes([params[0], params[1]]) & 0xfff)
                    } else {
                        None
                    },
                });
            }
            return Some(out);
        }
        if self.acl_credits > 0
            && let Some(packet) = self.acl.pop_front()
        {
            let handle = u16::from_le_bytes([packet[0], packet[1]]) & 0xfff;
            if let Some(slot) = self.slot_handle(handle) {
                self.links[slot].as_mut().unwrap().outstanding_acl += 1;
                self.acl_credits -= 1;
                return Some(Outgoing::Acl(packet));
            }
        }
        None
    }
    pub fn search(&mut self, now: u64) -> bool {
        self.begin_search(now, SearchMode::General)
    }
    fn general_scan_active(&self) -> bool {
        self.diagnostic.searching && self.search_mode == SearchMode::General
    }

    pub fn pair_wii_remote(&mut self, now: u64) -> bool {
        if self.diagnostic.stage == HostStage::Ready && self.diagnostic.searching {
            // Do not queue or replace an in-flight inquiry.
            return self.search_mode == SearchMode::WiiPermanent;
        }
        self.begin_search(now, SearchMode::WiiPermanent)
    }
    pub fn search_wii_guest(&mut self, now: u64) -> bool {
        self.begin_search(now, SearchMode::WiiGuest)
    }
    /// Return a bit for each active Wii Remote link that guest search will close.
    pub fn wii_remote_link_mask(&self) -> u8 {
        self.links
            .iter()
            .enumerate()
            .filter(|(_, link)| {
                link.as_ref().is_some_and(|link| {
                    link.family == ControllerFamily::WiiRemote && link.handle.is_some()
                })
            })
            .fold(0, |mask, (slot, _)| mask | (1 << slot))
    }
    fn begin_search(&mut self, now: u64, mode: SearchMode) -> bool {
        if self.diagnostic.stage != HostStage::Ready
            || self.diagnostic.searching
            || self.hci.len() == QUEUE_LIMIT
            || (mode == SearchMode::WiiPermanent && self.links.iter().all(Option::is_some))
        {
            return false;
        }
        if mode == SearchMode::WiiGuest {
            let remote_mask = self.wii_remote_link_mask();
            let slots = (0..HID_SLOTS)
                .filter(|&slot| remote_mask & (1 << slot) != 0)
                .collect::<Vec<_>>();
            if self.hci.len().saturating_add(slots.len()).saturating_add(1) > QUEUE_LIMIT {
                return false;
            }
            for slot in slots {
                if self.request_disconnect(slot).is_err() {
                    return false;
                }
            }
            self.clear_guest_link_keys();
        }
        self.diagnostic.searching = true;
        self.search_deadline = match mode {
            SearchMode::General | SearchMode::WiiPermanent => Some(now + 15_000),
            SearchMode::WiiGuest => None,
        };
        self.search_mode = mode;
        self.permanent_candidate = None;
        // WPAD_Search uses BTE_PeriodicInquiry with LIAC. Guest Wii Remotes
        // use their own address as the PIN, including before name lookup ends.
        match mode {
            SearchMode::General => self.queue_hci(HciOpcode::INQUIRY, &[0x33, 0x8b, 0x9e, 8, 8]),
            SearchMode::WiiPermanent => self.queue_hci(HciOpcode::INQUIRY, &[0, 0x8b, 0x9e, 3, 8]),
            SearchMode::WiiGuest => self.queue_hci(
                HciOpcode::PERIODIC_INQUIRY,
                &[5, 0, 4, 0, 0, 0x8b, 0x9e, 3, 8],
            ),
        }
        self.diagnostic.stage != HostStage::Failed
    }
    pub fn stop_search(&mut self) {
        if self.diagnostic.searching {
            let opcode = match self.search_mode {
                SearchMode::General | SearchMode::WiiPermanent => HciOpcode::new(1, 2),
                SearchMode::WiiGuest => HciOpcode::EXIT_PERIODIC_INQUIRY,
            };
            self.queue_hci(opcode, &[]);
            self.clear_search_state();
        }
    }

    fn clear_search_state(&mut self) {
        self.diagnostic.searching = false;
        self.search_peer = None;
        self.search_deadline = None;
        self.permanent_candidate = None;
    }

    /// Return whether the adapter still owns a connection in this slot.
    pub fn has_link(&self, slot: usize) -> bool {
        self.links.get(slot).is_some_and(Option::is_some)
    }
    /// Submit a disconnect command. The link remains present until the adapter
    /// reports disconnection. `Ok` means submission, not completed cleanup.
    pub fn request_disconnect(&mut self, slot: usize) -> core::result::Result<(), Failure> {
        if self.diagnostic.stage == HostStage::Failed {
            return Err(self.diagnostic.failure.unwrap_or(Failure::Protocol));
        }
        let handle = self
            .links
            .get(slot)
            .and_then(Option::as_ref)
            .and_then(|link| link.handle)
            .ok_or(Failure::Protocol)?;
        if self.hci.len() >= QUEUE_LIMIT {
            return Err(Failure::QueueFull);
        }
        self.queue_disconnect(handle);
        Ok(())
    }

    fn queue_disconnect(&mut self, handle: u16) {
        // Core Vol 4, Part E, 7.1.6: 0x13 goes in the command.
        // The adapter reports 0x16 to the local host on completion.
        let [lo, hi] = handle.to_le_bytes();
        self.queue_hci(HciOpcode::DISCONNECT, &[lo, hi, 0x13]);
    }
    /// Request a probe disconnect without removing the session bond or changing
    /// scan mode. Unbonded controllers must not be used for the probe.
    pub fn disconnect_bonded_joycon(&mut self, slot: usize) -> core::result::Result<(), Failure> {
        let link = self
            .links
            .get(slot)
            .and_then(Option::as_ref)
            .ok_or(Failure::Protocol)?;
        if !link.ready || self.joycon_bond_family(link.address) != Some(link.family) {
            return Err(Failure::Protocol);
        }
        self.request_disconnect(slot)?;
        #[cfg(feature = "native-radio-diagnostics")]
        {
            self.diagnostic.first_joycon_wake = None;
        }
        Ok(())
    }

    pub fn disconnect(&mut self, slot: usize) {
        if slot >= HID_SLOTS {
            return;
        }
        if let Some(link) = self.links[slot].as_ref() {
            if link.handle.is_some() {
                if let Err(failure) = self.request_disconnect(slot) {
                    self.fail(failure);
                    return;
                }
            } else if let Some(opcode) = link.submitted_acl {
                let address = link.address;
                if let Some(entry) = self.retiring_acls.iter_mut().find(|entry| entry.is_none()) {
                    *entry = Some(RetiringAcl {
                        address,
                        handle: None,
                    });
                }
                if opcode == HciOpcode::CREATE_CONNECTION {
                    self.queue_hci(CREATE_CONNECTION_CANCEL, &address.bytes);
                }
            }
        }
        self.remove(slot, 0x16);
    }
    fn remove(&mut self, slot: usize, reason: u8) {
        // A local removal does not imply a radio-reported HCI reason. Keep a
        // fallback only if no more specific diagnostic was already recorded.
        if let Some(stage) = self.links[slot]
            .as_ref()
            .filter(|link| !link.ready)
            .map(Link::waiting_for)
        {
            self.remember_connection_failure(
                slot,
                stage,
                ConnectionFailureDetail::EndedWithoutStatus,
            );
        }
        #[cfg(feature = "joycon-live-auth-probe")]
        self.finish_initial_joycon_auth(
            slot,
            JoyConWakeEnd::Failed(
                ConnectionStage::Authentication,
                ConnectionFailureDetail::EndedWithoutStatus,
            ),
        );
        if let Some(link) = self.links[slot].take() {
            #[cfg(feature = "joycon-reconnect-probe")]
            if self.joycon_bond_family(link.address).is_some() {
                self.retire_joycon_key_reply(link.address);
            }
            if link.handle.is_none() {
                self.drop_queued_open(link.address);
            }
            self.acl_credits = self
                .acl_credits
                .saturating_add(link.outstanding_acl)
                .min(self.acl_capacity);
            if let Some(handle) = link.handle {
                self.retire_link_commands(handle, false);
                self.acl
                    .retain(|p| u16::from_le_bytes([p[0], p[1]]) & 0xfff != handle);
            }
            self.diagnostic.disconnects += 1;
            self.emit(HidEvent::Disconnected { slot, reason });
        }
    }
    fn retire_link_commands(&mut self, handle: u16, radio_closed: bool) {
        let handle_bytes = handle.to_le_bytes();
        self.hci.retain(|entry| match entry {
            Outgoing::Hci { opcode, params } if params.starts_with(&handle_bytes) => {
                !matches!(
                    *opcode,
                    HciOpcode::AUTH_REQUESTED | HciOpcode::SET_CONNECTION_ENCRYPTION
                ) && !(radio_closed && *opcode == HciOpcode::DISCONNECT)
            }
            _ => true,
        });
        if let Some(command) = self.command.as_mut()
            && command.connection_handle == Some(handle)
            && (radio_closed || command.opcode != HciOpcode::DISCONNECT)
        {
            // Keep the pending HCI command for flow control, but detach its
            // completion from the retired link and any later handle reuse.
            command.connection_handle = None;
        }
    }

    #[cfg(feature = "joycon-reconnect-probe")]
    fn retire_joycon_key_reply(&mut self, peer: BluetoothAddress) {
        self.hci.retain(|entry| {
            !matches!(entry, Outgoing::Hci {
                opcode: HciOpcode::LINK_KEY_REQUEST_REPLY, params,
            } if params.starts_with(&peer.bytes))
        });
        if let Some(command) = self.command.as_mut()
            && command.opcode == HciOpcode::LINK_KEY_REQUEST_REPLY
            && command.peer_address == Some(peer)
        {
            // Still consume its eventual Command Complete for HCI flow
            // control, but never acknowledge it on a replacement ACL.
            command.peer_address = None;
        }
    }

    fn is_acl_open(opcode: HciOpcode) -> bool {
        matches!(
            opcode,
            HciOpcode::CREATE_CONNECTION | HciOpcode::ACCEPT_CONNECTION_REQUEST
        )
    }

    fn drop_queued_open(&mut self, address: BluetoothAddress) {
        self.hci.retain(|entry| {
            !matches!(entry, Outgoing::Hci { opcode, params }
                if Self::is_acl_open(*opcode) && params.starts_with(&address.bytes))
        });
    }

    fn retiring_acl(&self, address: BluetoothAddress) -> Option<usize> {
        self.retiring_acls
            .iter()
            .position(|entry| entry.is_some_and(|entry| entry.address == address))
    }

    fn address_can_start(&self, address: BluetoothAddress) -> bool {
        // Reserve cleanup capacity for every active link. A retired attempt
        // takes no player slot, but its address cannot be reused until terminal.
        self.retiring_acl(address).is_none()
            && self.links.iter().flatten().count() + self.retiring_acls.iter().flatten().count()
                < HID_SLOTS
    }

    fn drop_queued_cancel(&mut self, address: BluetoothAddress) {
        self.hci.retain(|entry| {
            !matches!(entry, Outgoing::Hci { opcode, params }
                if *opcode == CREATE_CONNECTION_CANCEL && params.starts_with(&address.bytes))
        });
    }

    fn close_late_acl(&mut self, address: BluetoothAddress, status: u8, handle: u16) -> bool {
        let Some(index) = self.retiring_acl(address) else {
            return false;
        };
        // A duplicate is not the terminal result of the abandoned procedure.
        if self.retiring_acls[index].unwrap().handle.is_some()
            || status == HCI_CONNECTION_ALREADY_EXISTS
        {
            return true;
        }
        self.drop_queued_cancel(address);
        if status == 0 && self.slot_handle(handle).is_none() {
            self.retiring_acls[index].as_mut().unwrap().handle = Some(handle);
            self.queue_disconnect(handle);
        } else {
            self.retiring_acls[index] = None;
        }
        true
    }

    fn note_acl_open_rejected(&mut self, command: &PendingCommand, status: u8) {
        if status == 0 || !Self::is_acl_open(command.opcode) {
            return;
        }
        if let Some(address) = command.peer_address {
            if let Some(slot) = self.slot_address(address) {
                let link = self.links[slot].as_mut().unwrap();
                let submitted = link.submitted_acl.take();
                // A duplicate may still produce the original Connection Complete.
                if submitted == Some(command.opcode)
                    && status != HCI_CONNECTION_ALREADY_EXISTS
                    && link.handle.is_none()
                {
                    link.general_scan_pending = false;
                }
            } else if let Some(index) = self.retiring_acl(address)
                && self.retiring_acls[index].unwrap().handle.is_none()
                && status != HCI_CONNECTION_ALREADY_EXISTS
            {
                self.retiring_acls[index] = None;
                self.drop_queued_cancel(address);
            }
        }
    }

    fn slot_address(&self, address: BluetoothAddress) -> Option<usize> {
        self.links
            .iter()
            .position(|l| l.as_ref().is_some_and(|l| l.address == address))
    }
    fn ssp_link(&self, address: BluetoothAddress) -> Option<usize> {
        self.slot_address(address).filter(|&slot| {
            self.diagnostic.simple_pairing && self.links[slot].as_ref().unwrap().handle.is_some()
        })
    }

    fn slot_handle(&self, handle: u16) -> Option<usize> {
        self.links
            .iter()
            .position(|l| l.as_ref().is_some_and(|l| l.handle == Some(handle)))
    }
    fn allocate(&mut self, address: BluetoothAddress, now: u64) -> Option<usize> {
        if let Some(slot) = self.slot_address(address) {
            return Some(slot);
        }
        if !self.address_can_start(address) {
            return None;
        }
        // Leave all slots available to generic HID unless a Board is configured.
        let slot = self.links.iter().enumerate().position(|(slot, link)| {
            link.is_none()
                && (slot != NATIVE_BOARD_SLOT || self.saved_balance_board == EMPTY_ADDRESS)
        })?;
        self.links[slot] = Some(Link::new(address, now));
        Some(slot)
    }

    fn allocate_saved_native(
        &mut self,
        address: BluetoothAddress,
        now: u64,
        board: bool,
    ) -> Option<usize> {
        if !self.address_can_start(address) {
            return None;
        }
        let slot = if board {
            self.links[NATIVE_BOARD_SLOT]
                .is_none()
                .then_some(NATIVE_BOARD_SLOT)
        } else {
            self.saved_active_remotes
                .iter()
                .position(|&saved| saved == address)
                .filter(|&slot| self.links[slot].is_none())
                .or_else(|| {
                    self.links[..NATIVE_REMOTE_SLOTS]
                        .iter()
                        .position(Option::is_none)
                })
        }?;
        self.links[slot] = Some(Link::new(address, now));
        Some(slot)
    }

    fn request_name(&mut self, address: BluetoothAddress, repetition: u8, clock: u16) {
        let mut params = address.bytes.to_vec();
        params.extend_from_slice(&[repetition, 0]);
        params.extend_from_slice(&(clock | 0x8000).to_le_bytes());
        self.queue_hci(HciOpcode::REMOTE_NAME_REQUEST, &params);
    }
    /// Page a former controller without assuming its old slot, clock or authentication.
    /// Keep the normal post-ACL name check and serialize with other setup attempts.
    pub fn reconnect_hid(&mut self, address: BluetoothAddress, now: u64) -> bool {
        if self.diagnostic.stage != HostStage::Ready
            || self.diagnostic.searching
            || address == EMPTY_ADDRESS
            || address.bytes == [255; 6]
            || address == self.local_address
            || self.hci.len() >= QUEUE_LIMIT
            || self.slot_address(address).is_some()
            || self.links.iter().flatten().any(|link| !link.ready)
        {
            return false;
        }
        // The launch hint does not identify a device type or prove a bond.
        // Never let it claim a Wii Remote, Board or temporary guest.
        let stored = self
            .keys
            .iter()
            .flatten()
            .find(|peer| peer.address == address);
        if address == self.saved_balance_board
            || self.saved_active_remotes.contains(&address)
            || self.saved_wii_remotes.contains(&address)
            || stored.is_some_and(|peer| peer.origin == LinkKeyOrigin::Guest)
        {
            return false;
        }
        // A non-discoverable peer with a registered record may still answer
        // a page. Without that independent record retain filtered inquiry on
        // the original adapter; argv alone never authorizes legacy setup.
        let registered = stored.is_some();
        if !registered && self.diagnostic.simple_pairing_supported != Some(true) {
            if !self.search(now) {
                return false;
            }
            self.search_peer = Some(address);
            return true;
        }
        let Some(slot) = self.allocate(address, now) else {
            return false;
        };
        let link = self.links[slot].as_mut().unwrap();
        link.general_scan_pending = true;
        if registered {
            link.require_encryption();
        }
        self.prepare_general_link(slot, 2, 0);
        self.page(address, 2, 0);
        true
    }

    fn prepare_general_link(&mut self, slot: usize, repetition: u8, clock: u16) {
        let link = self.links[slot].as_mut().unwrap();
        if self.diagnostic.searching
            && self.diagnostic.simple_pairing_supported == Some(false)
            && self.local_address != EMPTY_ADDRESS
        {
            link.legacy_joycon = LegacyJoyCon::AwaitName;
        }
        // A pre-ACL name request can page the device on its own.
        link.name_after_acl = Some((repetition, clock));
    }

    fn connect_discovered(&mut self, address: BluetoothAddress, repetition: u8, clock: u16) {
        self.page(address, repetition, clock | 0x8000);
    }

    fn page(&mut self, address: BluetoothAddress, repetition: u8, clock_field: u16) {
        if self.slot_address(address).is_some_and(|slot| {
            let link = self.links[slot].as_ref().unwrap();
            link.handle.is_some() || link.incoming || link.submitted_acl.is_some()
        }) || self.retiring_acl(address).is_some()
            || self.hci.iter().any(|entry| {
                matches!(entry, Outgoing::Hci { opcode: HciOpcode::CREATE_CONNECTION, params }
                    if params.starts_with(&address.bytes))
            })
        {
            return;
        }
        let mut params = address.bytes.to_vec();
        params.extend_from_slice(&0xcc18u16.to_le_bytes());
        params.extend_from_slice(&[repetition, 0]);
        params.extend_from_slice(&clock_field.to_le_bytes());
        params.push(1);
        self.queue_hci(HciOpcode::CREATE_CONNECTION, &params);
        self.diagnostic.connection_attempts += 1;
    }
    fn remember_connection_failure(
        &mut self,
        slot: usize,
        stage: ConnectionStage,
        detail: ConnectionFailureDetail,
    ) {
        let authentication = (stage == ConnectionStage::Authentication).then(|| {
            let source = if detail == ConnectionFailureDetail::Timeout {
                if self.links[slot]
                    .as_ref()
                    .is_some_and(|link| link.authenticated && !link.hid_security_satisfied())
                {
                    AuthenticationFailureSource::Encryption
                } else {
                    AuthenticationFailureSource::Timeout
                }
            } else {
                AuthenticationFailureSource::Disconnect
            };
            self.authentication_trace(slot, source, None)
        });
        self.record_connection_failure(slot, stage, detail, authentication);
    }

    fn authentication_trace(
        &self,
        slot: usize,
        source: AuthenticationFailureSource,
        step: Option<PairingStep>,
    ) -> AuthenticationTrace {
        AuthenticationTrace {
            source,
            step: step.unwrap_or_else(|| {
                self.links[slot]
                    .as_ref()
                    .map_or(PairingStep::None, |link| link.pairing_step)
            }),
            simple_pairing: self.diagnostic.simple_pairing,
            simple_pairing_supported: self.diagnostic.simple_pairing_supported,
            pin_reply_acknowledged: self.links[slot]
                .as_ref()
                .is_some_and(|link| link.pin_reply_acknowledged),
        }
    }

    fn record_authentication_failure(
        &mut self,
        slot: usize,
        detail: ConnectionFailureDetail,
        source: AuthenticationFailureSource,
        step: Option<PairingStep>,
    ) {
        let trace = self.authentication_trace(slot, source, step);
        self.record_connection_failure(slot, ConnectionStage::Authentication, detail, Some(trace));
    }

    #[cfg(feature = "native-radio-diagnostics")]
    fn begin_joycon_wake(&mut self, slot: usize, initial: Option<JoyConWakeEvent>) {
        if self.diagnostic.first_joycon_wake.is_none()
            && !self
                .links
                .iter()
                .flatten()
                .any(|link| link.wake_trace.is_some())
        {
            let mut trace = JoyConWakeTrace {
                scan_active: self.diagnostic.searching,
                ..JoyConWakeTrace::default()
            };
            if let Some(event) = initial {
                trace.push(event);
            }
            self.links[slot].as_mut().unwrap().wake_trace = Some(trace);
        }
    }

    #[cfg(feature = "native-radio-diagnostics")]
    fn note_joycon_wake(&mut self, slot: usize, event: JoyConWakeEvent) {
        if let Some(trace) = self.links[slot]
            .as_mut()
            .and_then(|link| link.wake_trace.as_mut())
        {
            trace.push(event);
        }
    }

    #[cfg(feature = "native-radio-diagnostics")]
    fn finish_joycon_wake(&mut self, slot: usize, end: JoyConWakeEnd) {
        if let Some(mut trace) = self.links[slot]
            .as_mut()
            .and_then(|link| link.wake_trace.take())
        {
            trace.end = Some(end);
            #[cfg(all(
                feature = "joycon-live-auth-probe",
                feature = "joycon-record-readback-probe"
            ))]
            if trace.events[0] == Some(JoyConWakeEvent::InitialLinkWithMatchingRecord) {
                self.diagnostic.first_joycon_wake = Some(trace);
                return;
            }
            self.diagnostic.first_joycon_wake.get_or_insert(trace);
        }
    }

    #[cfg(feature = "native-radio-diagnostics")]
    fn note_joycon_wake_command(
        &mut self,
        command: &PendingCommand,
        status: u8,
        complete: Option<&[u8]>,
    ) {
        use JoyConWakeEvent as Event;
        let (slot, event) = match command.opcode {
            HciOpcode::ACCEPT_CONNECTION_REQUEST => (
                command.peer_address.and_then(|a| self.slot_address(a)),
                Event::AcceptStatus(status),
            ),
            HciOpcode::AUTH_REQUESTED => (
                command.connection_handle.and_then(|h| self.slot_handle(h)),
                Event::AuthRequest(status),
            ),
            HciOpcode::LINK_KEY_REQUEST_REPLY => {
                let Some(address) = command.peer_address else {
                    return;
                };
                // A successful reply must identify the same peer. The existing
                // security path independently enforces that same condition.
                if !complete.is_some_and(|params| status != 0 || params == address.bytes) {
                    return;
                }
                (self.slot_address(address), Event::KeyReply(status))
            }
            _ => return,
        };
        if let Some(slot) = slot {
            self.note_joycon_wake(slot, event);
        }
    }

    fn record_connection_failure(
        &mut self,
        slot: usize,
        stage: ConnectionStage,
        detail: ConnectionFailureDetail,
        authentication: Option<AuthenticationTrace>,
    ) {
        #[cfg(feature = "joycon-live-auth-probe")]
        self.finish_initial_joycon_auth(slot, JoyConWakeEnd::Failed(stage, detail));
        #[cfg(feature = "native-radio-diagnostics")]
        let ready_peers = self
            .links
            .iter()
            .flatten()
            .filter(|link| link.ready)
            .count() as u8;
        let Some(link) = self.links.get_mut(slot).and_then(Option::as_mut) else {
            return;
        };
        if link.ready || link.failure_recorded {
            return;
        }
        link.failure_recorded = true;
        let sequence = self
            .diagnostic
            .last_connection_failure
            .map_or(1, |last| last.sequence.wrapping_add(1));
        #[cfg(feature = "native-radio-diagnostics")]
        if stage == ConnectionStage::InputChannels {
            self.diagnostic.input_channel_failure = Some(InputChannelTrace {
                sequence,
                ready_peers,
                incoming: link.incoming,
                authenticated: link.authenticated,
                control: channel_trace_bits(link.channels.control, &link.control_config),
                interrupt: channel_trace_bits(link.channels.interrupt, &link.interrupt_config),
                outstanding_acl: link.outstanding_acl,
                adapter_credits: self.acl_credits,
            });
        }
        self.diagnostic.last_connection_failure = Some(ConnectionFailure {
            sequence,
            name: link.display_name,
            stage,
            detail,
            authentication,
        });
        #[cfg(feature = "native-radio-diagnostics")]
        self.finish_joycon_wake(slot, JoyConWakeEnd::Failed(stage, detail));
    }

    fn note_pairing(&mut self, address: BluetoothAddress, step: PairingStep) {
        if let Some(slot) = self.slot_address(address) {
            self.links[slot].as_mut().unwrap().pairing_step = step;
        }
    }

    fn reply_step(opcode: HciOpcode) -> Option<PairingStep> {
        match opcode {
            HciOpcode::PIN_CODE_REQUEST_REPLY => Some(PairingStep::LegacyPin),
            HciOpcode::LINK_KEY_REQUEST_REPLY => Some(PairingStep::KeyFound),
            HciOpcode::LINK_KEY_REQUEST_NEG_REPLY => Some(PairingStep::KeyMissing),
            op if op == HciOpcode::new(1, 0x2b) || op == HciOpcode::new(1, 0x34) => {
                Some(PairingStep::IoCapabilities)
            }
            op if op == HciOpcode::new(1, 0x2c) || op == HciOpcode::new(1, 0x2d) => {
                Some(PairingStep::Confirmation)
            }
            _ => None,
        }
    }

    fn peer_command_stage(opcode: HciOpcode) -> Option<ConnectionStage> {
        match opcode {
            HciOpcode::REMOTE_NAME_REQUEST => Some(ConnectionStage::NameLookup),
            HciOpcode::CREATE_CONNECTION | HciOpcode::ACCEPT_CONNECTION_REQUEST => {
                Some(ConnectionStage::BluetoothLink)
            }
            op if Self::reply_step(op).is_some() => Some(ConnectionStage::Authentication),
            _ => None,
        }
    }

    // The controller can reject a second Create/Accept while the first ACL
    // is completing. Keep the original attempt and its deadline; only a
    // successful Connection Complete can supply a usable handle.
    fn keep_duplicate_connection(
        &mut self,
        address: BluetoothAddress,
        source: DuplicateLinkSource,
    ) -> bool {
        let Some(slot) = self.slot_address(address) else {
            return false;
        };
        self.links[slot]
            .as_mut()
            .unwrap()
            .duplicate_connection
            .get_or_insert(source);
        true
    }

    fn duplicate_connection_command(&mut self, command: &PendingCommand, status: u8) -> bool {
        if status != HCI_CONNECTION_ALREADY_EXISTS {
            return false;
        }
        let source = match command.opcode {
            HciOpcode::CREATE_CONNECTION => DuplicateLinkSource::Create,
            HciOpcode::ACCEPT_CONNECTION_REQUEST => DuplicateLinkSource::Accept,
            _ => return false,
        };
        command
            .peer_address
            .is_some_and(|address| self.keep_duplicate_connection(address, source))
    }

    fn remember_command_failure(
        &mut self,
        command: &PendingCommand,
        detail: ConnectionFailureDetail,
    ) {
        if command.opcode == HciOpcode::DISCONNECT {
            // Disconnection has its own status handling. A live radio handle
            // is not enough to classify this command as authentication.
            return;
        }
        if let Some(slot) = command
            .connection_handle
            .and_then(|handle| self.slot_handle(handle))
        {
            self.record_authentication_failure(
                slot,
                detail,
                if command.opcode == HciOpcode::SET_CONNECTION_ENCRYPTION {
                    AuthenticationFailureSource::Encryption
                } else {
                    AuthenticationFailureSource::Request
                },
                None,
            );
        } else if let Some(slot) = command
            .peer_address
            .and_then(|address| self.slot_address(address))
            && let Some(stage) = Self::peer_command_stage(command.opcode)
        {
            // A general inquiry can still succeed with a generic device when
            // its optional name lookup fails. Wait for the actual outcome.
            if stage == ConnectionStage::Authentication {
                self.record_authentication_failure(
                    slot,
                    detail,
                    AuthenticationFailureSource::Reply,
                    Self::reply_step(command.opcode),
                );
            } else if stage != ConnectionStage::NameLookup {
                self.remember_connection_failure(slot, stage, detail);
            }
        }
    }

    fn authentication_failed(
        &mut self,
        handle: u16,
        status: u8,
        source: AuthenticationFailureSource,
    ) {
        self.diagnostic.authentication_failures += 1;
        self.diagnostic.last_authentication_status = Some(status);
        if let Some(slot) = self.slot_handle(handle) {
            self.record_authentication_failure(
                slot,
                ConnectionFailureDetail::Hci(status),
                source,
                None,
            );
            self.disconnect(slot);
            self.emit(HidEvent::Failed {
                slot: Some(slot),
                failure: Failure::Authentication,
            });
        }
    }
    fn command_failed(&mut self, opcode: HciOpcode, status: u8, connection_handle: Option<u16>) {
        self.diagnostic.failed_opcode = Some(opcode);
        self.diagnostic.hci_status = Some(status);
        self.diagnostic.hci_command_failures += 1;
        if self.diagnostic.stage != HostStage::Ready {
            self.fail(Failure::Protocol);
        } else if opcode == HciOpcode::DISCONNECT {
            let slot = connection_handle.and_then(|handle| self.slot_handle(handle));
            if let Some(link) = slot.and_then(|slot| self.links[slot].as_mut())
                && link.switch_idle_disconnect_requested
            {
                // Retry only after a full idle interval, not every frame.
                link.switch_idle_disconnect_requested = false;
                link.switch_last_active_ms = self.now_ms;
            }
            self.emit(HidEvent::Failed {
                slot,
                failure: Failure::Protocol,
            });
        } else if let Some(handle) = connection_handle {
            let source = if opcode == HciOpcode::SET_CONNECTION_ENCRYPTION {
                AuthenticationFailureSource::Encryption
            } else {
                AuthenticationFailureSource::Request
            };
            self.authentication_failed(handle, status, source);
        } else {
            let failed_search_start = match self.search_mode {
                SearchMode::General | SearchMode::WiiPermanent => opcode == HciOpcode::INQUIRY,
                SearchMode::WiiGuest => opcode == HciOpcode::PERIODIC_INQUIRY,
            };
            if failed_search_start {
                self.clear_search_state();
            }
            self.emit(HidEvent::Failed {
                slot: None,
                failure: Failure::Protocol,
            });
        }
    }
    /// Process one complete HCI event after checking `has_event_capacity`.
    pub fn receive_event(&mut self, bytes: &[u8], now: u64) {
        self.now_ms = now;
        self.diagnostic.events += 1;
        let event = match parse_event(bytes) {
            Ok(e) => e,
            Err(_) => {
                self.diagnostic.malformed += 1;
                // A truncated Command Complete can still identify a failed
                // discovery request. Report failure without tearing down live
                // controller links for this optional operation. Never infer a
                // successful status from the missing byte.
                if bytes.len() == 5 && bytes[0] == 0x0e && bytes[1] == 3 {
                    let opcode = HciOpcode::new(
                        u16::from_le_bytes([bytes[3], bytes[4]]) >> 10,
                        u16::from_le_bytes([bytes[3], bytes[4]]) & 0x03ff,
                    );
                    if self.diagnostic.stage == HostStage::Ready
                        && matches!(
                            opcode,
                            HciOpcode::INQUIRY
                                | HciOpcode::PERIODIC_INQUIRY
                                | HciOpcode::EXIT_PERIODIC_INQUIRY
                        )
                        && self
                            .command
                            .as_ref()
                            .is_some_and(|pending| pending.opcode == opcode)
                    {
                        self.command = None;
                        self.clear_search_state();
                        self.diagnostic.failed_opcode = Some(opcode);
                        self.diagnostic.hci_status = None;
                        self.diagnostic.hci_command_failures += 1;
                        self.emit(HidEvent::Failed {
                            slot: None,
                            failure: Failure::Protocol,
                        });
                    }
                }
                return;
            }
        };
        match event {
            HciEvent::CommandComplete {
                opcode,
                status,
                params,
            } => {
                if !self.command.as_ref().is_some_and(|c| c.opcode == opcode) {
                    return;
                }
                let command = self.command.take().unwrap();
                #[cfg(feature = "native-radio-diagnostics")]
                self.note_joycon_wake_command(&command, status, Some(params));
                if opcode == READ_LOCAL_VERSION
                    && self.diagnostic.stage == HostStage::Features
                    && self.patch_applied
                {
                    // The post-patch repeat is diagnostic only. On a complete
                    // rejection or short payload, proceed with the feature read.
                    if status == 0 {
                        self.diagnostic.local_version_after_patch =
                            LocalControllerVersion::parse(params);
                    }
                    self.read_local_features();
                    return;
                }
                self.note_acl_open_rejected(&command, status);
                if self.duplicate_connection_command(&command, status) {
                    return;
                }
                if status != 0 {
                    self.remember_command_failure(&command, ConnectionFailureDetail::Hci(status));
                }
                #[cfg(feature = "joycon-reconnect-probe")]
                if opcode == HciOpcode::LINK_KEY_REQUEST_REPLY
                    && let Some(address) = command.peer_address
                    && let Some(slot) = self.slot_address(address)
                    && let Some(link) = self.links[slot].as_mut()
                    && link.joycon_key_reply == JoyConKeyReply::Pending
                {
                    link.joycon_key_reply = if status == 0 && params == address.bytes {
                        JoyConKeyReply::Acknowledged
                    } else {
                        JoyConKeyReply::None
                    };
                }
                self.finish_wii_registration_write(&command, status, params);
                if status != 0 {
                    self.command_failed(opcode, status, command.connection_handle);
                    return;
                }
                if opcode == HciOpcode::PIN_CODE_REQUEST_REPLY
                    && let Some(address) = command.peer_address
                    && params == address.bytes
                    && let Some(slot) = self.slot_address(address)
                {
                    self.links[slot]
                        .as_mut()
                        .unwrap()
                        .acknowledge_pin_reply(now);
                }
                if self.diagnostic.stage == HostStage::AdapterPatch {
                    self.complete_adapter_patch_command(opcode, status);
                    return;
                }
                match (self.diagnostic.stage, opcode) {
                    (HostStage::Reset, HciOpcode::RESET) => {
                        self.diagnostic.stage = HostStage::BufferSize;
                        self.queue_hci(HciOpcode::new(4, 5), &[]);
                    }
                    (HostStage::BufferSize, op) if op == HciOpcode::new(4, 5) => {
                        if params.len() < 7 {
                            self.fail(Failure::Protocol);
                            return;
                        }
                        self.acl_size = u16::from_le_bytes([params[0], params[1]]) as usize;
                        self.acl_capacity = u16::from_le_bytes([params[3], params[4]]);
                        self.acl_credits = self.acl_capacity;
                        if self.acl_size < 8 || self.acl_capacity == 0 {
                            self.fail(Failure::Protocol);
                            return;
                        }
                        if self.patch_applied {
                            if cfg!(any(test, feature = "native-radio-diagnostics")) {
                                self.diagnostic.stage = HostStage::Features;
                                self.queue_hci(READ_LOCAL_VERSION, &[]);
                            } else {
                                self.read_local_features();
                            }
                        } else {
                            self.setup_step = 0;
                            self.configure_next();
                        }
                    }
                    (HostStage::Address, HciOpcode::READ_BD_ADDR) => {
                        if params.len() != 6 {
                            self.fail(Failure::Protocol);
                            return;
                        }
                        self.local_address.bytes.copy_from_slice(params);
                        self.read_local_features();
                    }
                    (HostStage::Configure, _) => {
                        if opcode == READ_LOCAL_VERSION && !self.patch_applied {
                            self.diagnostic.local_version_before_patch =
                                LocalControllerVersion::parse(params);
                        }
                        self.setup_step += 1;
                        if !self.patch_applied && self.setup_step == 5 {
                            self.diagnostic.stage = HostStage::Address;
                            self.queue_hci(HciOpcode::READ_BD_ADDR, &[]);
                        } else {
                            self.configure_next();
                        }
                    }
                    (HostStage::Features, op) if op == HciOpcode::new(4, 3) => {
                        if params.len() != 8 {
                            self.fail(Failure::Protocol);
                            return;
                        }
                        let supported = params[6] & 0x08 != 0;
                        self.diagnostic.simple_pairing_supported = Some(supported);
                        if supported {
                            // Core 5.4 §7.3.1: reset enables bits 0–44 only.
                            // Preserve those and enable our three SSP events:
                            // IO Capability Request, User Confirmation Request,
                            // and Simple Pairing Complete.
                            const SSP_EVENTS: u64 =
                                0x0000_1fff_ffff_ffff | (1 << 48) | (1 << 50) | (1 << 53);
                            self.diagnostic.stage = HostStage::Pairing;
                            self.queue_hci(HciOpcode::new(3, 1), &SSP_EVENTS.to_le_bytes());
                        } else {
                            self.continue_after_pairing();
                        }
                    }
                    (HostStage::Pairing, op) if op == HciOpcode::new(3, 1) => {
                        self.queue_hci(HciOpcode::new(3, 0x56), &[1]);
                    }
                    (HostStage::Pairing, op) if op == HciOpcode::new(3, 0x56) => {
                        self.diagnostic.simple_pairing = true;
                        self.continue_after_pairing();
                    }
                    (HostStage::StoredKeys, _) => {
                        // Command Complete omits Status from `params`; the
                        // remaining return values are two little-endian u16s.
                        if params.len() != 4 {
                            self.fail(Failure::Protocol);
                            return;
                        }
                        let max_keys = u16::from_le_bytes([params[0], params[1]]);
                        let keys_read = u16::from_le_bytes([params[2], params[3]]);
                        #[cfg(feature = "joycon-scoped-startup-probe")]
                        if self.scoped_stored_key_read && (max_keys == 0 || keys_read > 1) {
                            self.fail(Failure::Protocol);
                            return;
                        }
                        if keys_read > max_keys || self.stored_keys_returned > keys_read {
                            self.fail(Failure::Protocol);
                            return;
                        }
                        self.stored_keys_expected = Some(keys_read);
                        self.stored_keys_deadline = now + COMMAND_TIMEOUT_MS;
                        self.advance_after_stored_keys();
                    }
                    (HostStage::ScanEnable, HciOpcode::WRITE_SCAN_ENABLE) => {
                        self.diagnostic.stage = HostStage::EventFilter;
                        self.queue_hci(HciOpcode::SET_EVENT_FILTER, &[1, 0]);
                    }
                    (HostStage::EventFilter, HciOpcode::SET_EVENT_FILTER) => {
                        if self.patch_applied
                            && self.adapter_patch.reconfiguration_complete().is_err()
                        {
                            self.fail(Failure::Protocol);
                        } else {
                            self.diagnostic.stage = HostStage::Ready;
                        }
                    }
                    _ => {}
                }
            }
            HciEvent::CommandStatus { opcode, status } => {
                if !self.command.as_ref().is_some_and(|c| c.opcode == opcode) {
                    return;
                }
                if opcode == HciOpcode::RESET
                    && self.diagnostic.stage == HostStage::Reset
                    && status == 0
                {
                    // Reset requires Command Complete. Keep its original deadline.
                    return;
                }
                if opcode == READ_LOCAL_VERSION
                    && self.diagnostic.stage == HostStage::Features
                    && self.patch_applied
                {
                    // A successful Status is not version data; leave the
                    // command pending until its Complete (or existing timeout).
                    if status != 0 {
                        self.command = None;
                        self.read_local_features();
                    }
                    return;
                }
                if self.diagnostic.stage == HostStage::AdapterPatch {
                    // This patch contract requires HCI Command Complete. A
                    // Command Status event alone does not confirm the vendor
                    // operation, so stop instead of waiting without a timer.
                    self.diagnostic.failed_opcode = Some(opcode);
                    self.diagnostic.hci_status = Some(status);
                    self.diagnostic.hci_command_failures += 1;
                    self.fail(Failure::Protocol);
                    return;
                }
                let command = self.command.take().unwrap();
                #[cfg(feature = "native-radio-diagnostics")]
                self.note_joycon_wake_command(&command, status, None);
                self.note_acl_open_rejected(&command, status);
                if self.duplicate_connection_command(&command, status) {
                    return;
                }
                if status != 0 {
                    self.remember_command_failure(&command, ConnectionFailureDetail::Hci(status));
                    self.finish_wii_registration_write(&command, status, &[]);
                    self.command_failed(opcode, status, command.connection_handle);
                } else if opcode == HciOpcode::SET_CONNECTION_ENCRYPTION
                    && let Some(slot) = command.connection_handle.and_then(|h| self.slot_handle(h))
                    && let Some(link) = self.links[slot].as_mut()
                    && link.authenticated
                    && link.encryption == LinkEncryption::Required
                {
                    link.encryption = LinkEncryption::Pending;
                }
            }
            HciEvent::InquiryComplete { status } => {
                // An inquiry cycle can end while periodic inquiry stays active.
                if self.search_mode == SearchMode::WiiPermanent {
                    let candidate = self.permanent_candidate.take();
                    if status == 0
                        && self.diagnostic.searching
                        && let Some((address, repetition, clock)) = candidate
                        && self.slot_address(address).is_none()
                        && let Some(slot) = self.allocate(address, now)
                    {
                        self.links[slot].as_mut().unwrap().pairing_candidate =
                            Some((repetition, clock));
                        self.request_name(address, repetition, clock);
                    }
                }
                if self.search_mode != SearchMode::WiiGuest {
                    self.clear_search_state();
                }
                if status != 0 {
                    self.stop_search();
                    let opcode = if self.search_mode == SearchMode::WiiGuest {
                        HciOpcode::PERIODIC_INQUIRY
                    } else {
                        HciOpcode::INQUIRY
                    };
                    self.command_failed(opcode, status, None);
                }
            }
            HciEvent::InquiryResults { count, results } => {
                let permanent = self.search_mode == SearchMode::WiiPermanent;
                if permanent {
                    if self.diagnostic.searching && self.permanent_candidate.is_none() {
                        self.permanent_candidate = results
                            .iter()
                            .take(count)
                            .find(|result| {
                                result.address.bytes != [0; 6]
                                    && self.slot_address(result.address).is_none()
                            })
                            .map(|result| {
                                (
                                    result.address,
                                    result.page_scan_rep_mode,
                                    result.clock_offset,
                                )
                            });
                    }
                    return;
                }
                // Command Status and Inquiry Complete can both precede HID setup.
                // Only one general-scan candidate owns that attempt until ready or removed.
                if self.search_mode == SearchMode::General
                    && self
                        .links
                        .iter()
                        .flatten()
                        .any(|link| link.general_scan_pending)
                {
                    return;
                }
                let general = self.general_scan_active();
                for result in results.iter().take(count) {
                    let bonded_joycon = (self.search_mode == SearchMode::General)
                        .then(|| self.joycon_bond_family(result.address))
                        .flatten();
                    if self.search_peer.is_some_and(|peer| peer != result.address)
                        || result.address.bytes == [0; 6]
                        || (bonded_joycon.is_none()
                            && !result.class_of_device.likely_game_controller())
                        || self.slot_address(result.address).is_some()
                        || self.retiring_acl(result.address).is_some()
                    {
                        continue;
                    }
                    let Some(slot) = self.allocate(result.address, now) else {
                        break;
                    };
                    let link = self.links[slot].as_mut().unwrap();
                    link.general_scan_pending = general;
                    link.guest_pairing = self.search_mode == SearchMode::WiiGuest;
                    let repetition = result.page_scan_rep_mode;
                    let clock = result.clock_offset;
                    if let Some(family) = bonded_joycon {
                        link.prepare_joycon_reconnect(family);
                    } else if self.search_mode == SearchMode::General {
                        self.prepare_general_link(slot, repetition, clock);
                    } else {
                        self.request_name(result.address, repetition, clock);
                    }
                    #[cfg(feature = "native-radio-diagnostics")]
                    if bonded_joycon.is_some() {
                        self.begin_joycon_wake(slot, Some(JoyConWakeEvent::OutboundReconnect));
                    }
                    self.search_peer = None;
                    self.connect_discovered(result.address, repetition, clock);
                    if general {
                        break;
                    }
                }
            }
            HciEvent::ConnectionRequest {
                address,
                link_type,
                class_of_device,
            } => {
                let guest_pairing =
                    self.diagnostic.searching && self.search_mode == SearchMode::WiiGuest;
                let existing_slot = self.slot_address(address);
                let bonded_joycon = self.joycon_bond_family(address);
                let saved_board = !guest_pairing
                    && address != EMPTY_ADDRESS
                    && address == self.saved_balance_board;
                let saved_wii_remote = !guest_pairing
                    && address != EMPTY_ADDRESS
                    && (saved_board
                        || self.saved_active_remotes.contains(&address)
                        || self.saved_wii_remotes.contains(&address));
                let acceptable_device = if guest_pairing {
                    // Inquiry results start an outgoing link. Accept a guest
                    // request only when no link for this address is pending.
                    existing_slot.is_none() && bonded_joycon.is_none()
                } else {
                    // Registered peers can advertise a different class during
                    // reconnect. libogc identifies those Remotes by address.
                    saved_wii_remote
                        || bonded_joycon.is_some()
                        || ClassOfDevice::new(class_of_device).likely_game_controller()
                        || existing_slot.is_some()
                        || self
                            .keys
                            .iter()
                            .flatten()
                            .any(|paired| paired.address == address)
                };
                let reserved_pairing = existing_slot.is_some_and(|slot| {
                    let link = self.links[slot].as_ref().unwrap();
                    link.pairing_candidate.is_some() || link.registered_name.is_some()
                });
                let accepted_slot = (link_type == 1 && acceptable_device && !reserved_pairing)
                    .then(|| {
                        existing_slot.or_else(|| {
                            if saved_wii_remote {
                                self.allocate_saved_native(address, now, saved_board)
                            } else {
                                self.allocate(address, now)
                            }
                        })
                    })
                    .flatten();
                if let Some(slot) = accepted_slot {
                    let link = self.links[slot].as_ref().unwrap();
                    if link.handle.is_some() || link.submitted_acl.is_some() || link.incoming {
                        // Before submission inbound may replace a queued Create;
                        // after submission only the adapter's terminal event settles it.
                        return;
                    }
                    let defer_name = bonded_joycon.is_none()
                        && !saved_wii_remote
                        && !guest_pairing
                        && self.search_mode == SearchMode::General;
                    // If our Create has not reached the adapter yet, the
                    // inbound Accept now owns this peer's connection.
                    self.drop_queued_open(address);
                    #[cfg(feature = "native-radio-diagnostics")]
                    if bonded_joycon.is_some() {
                        // If an inbound request preempts a Create that has not
                        // been submitted, replace the direction marker.
                        if let Some(trace) = self.links[slot].as_mut().unwrap().wake_trace.as_mut()
                            && trace.events[0] == Some(JoyConWakeEvent::OutboundReconnect)
                        {
                            trace.events[0] = None;
                        }
                        self.begin_joycon_wake(slot, None);
                    }
                    let link = self.links[slot].as_mut().unwrap();
                    if defer_name {
                        link.name_after_acl.get_or_insert((1, 0));
                    }
                    link.incoming = true;
                    // A new inbound link starts in None. If this is the same
                    // peer taking over an explicitly scanned candidate, keep
                    // its pending name check; direction is independent.
                    link.guest_pairing = guest_pairing;
                    if let Some(family) = bonded_joycon {
                        link.prepare_joycon_reconnect(family);
                    } else if saved_wii_remote {
                        // Like libogc, trust BT.DINF for classification, not for
                        // authentication. Do not put a radio name lookup on the
                        // registered Remote's inbound HID handshake path.
                        link.family = ControllerFamily::WiiRemote;
                        link.naming = false;
                    }
                    let mut params = address.bytes.to_vec();
                    // Keep libogc's central role for all ordinary links.
                    // Opt in to a peripheral-role request only for a known Joy-Con.
                    params.push(u8::from(
                        bonded_joycon.is_some() && self.joycon_peripheral_probe,
                    ));
                    self.queue_hci(HciOpcode::ACCEPT_CONNECTION_REQUEST, &params);
                    self.diagnostic.connection_attempts += 1;
                    if !saved_wii_remote && !defer_name && bonded_joycon.is_none() {
                        self.request_name(address, 1, 0);
                    }
                } else {
                    let mut params = address.bytes.to_vec();
                    params.push(0x0d);
                    self.queue_hci(HciOpcode::REJECT_CONNECTION_REQUEST, &params);
                }
            }
            HciEvent::RemoteNameComplete {
                address,
                status,
                name,
            } => {
                if let Some(slot) = self.slot_address(address) {
                    let link = self.links[slot].as_mut().unwrap();
                    if !link.naming {
                        // A previously discovered peer can reconnect while a
                        // name lookup is outstanding. Ignore that stale result.
                        return;
                    }
                    if status == 0 {
                        link.family = ControllerFamily::from_name(name);
                        link.display_name = BluetoothControllerName::from_reported_name(name);
                    }
                    link.naming = false;
                    // A registered peer waking outside discovery is not a new
                    // legacy pairing. Name and authentication may finish in
                    // either order. Require the normal encrypted HID path.
                    if link.incoming
                        && !link.is_native_wii_pairing()
                        && link.legacy_joycon == LegacyJoyCon::None
                        && link.encryption == LinkEncryption::Legacy
                        && matches!(
                            link.family,
                            ControllerFamily::JoyConLeft | ControllerFamily::JoyConRight
                        )
                        && self.keys.iter().flatten().any(|peer| {
                            peer.address == address && peer.origin == LinkKeyOrigin::Registered
                        })
                    {
                        link.require_encryption();
                        if link.authenticated
                            && let Some(handle) = link.handle
                        {
                            let [low, high] = handle.to_le_bytes();
                            self.queue_hci(HciOpcode::SET_CONNECTION_ENCRYPTION, &[low, high, 1]);
                            return;
                        }
                    }
                    if link.legacy_joycon == LegacyJoyCon::AwaitName {
                        if status == 0
                            && !link.is_native_wii_pairing()
                            && link.handle.is_some()
                            && matches!(
                                link.family,
                                ControllerFamily::JoyConLeft | ControllerFamily::JoyConRight
                            )
                        {
                            link.legacy_joycon = LegacyJoyCon::Setup;
                            self.connect_channel(
                                slot,
                                L2CAP_PSM_HID_CTRL,
                                L2CAP_HID_CTRL_LOCAL_CID,
                            );
                            return;
                        }
                        link.legacy_joycon = LegacyJoyCon::None;
                        if let Some(handle) = link.handle {
                            self.queue_hci(HciOpcode::AUTH_REQUESTED, &handle.to_le_bytes());
                        }
                    }
                    if let Some((repetition, clock)) =
                        self.links[slot].as_mut().unwrap().pairing_candidate.take()
                    {
                        let link = self.links[slot].as_mut().unwrap();
                        if status != 0 || link.family != ControllerFamily::WiiRemote {
                            let detail = if status != 0 {
                                ConnectionFailureDetail::Hci(status)
                            } else {
                                ConnectionFailureDetail::NotWiiRemote
                            };
                            self.remember_connection_failure(
                                slot,
                                ConnectionStage::NameLookup,
                                detail,
                            );
                            self.links[slot] = None;
                            return;
                        }
                        let mut saved_name = [0; 64];
                        let name = name.split(|&byte| byte == 0).next().unwrap_or_default();
                        let len = name.len().min(saved_name.len() - 1);
                        saved_name[..len].copy_from_slice(&name[..len]);
                        link.registered_name = Some(saved_name);
                        self.connect_discovered(address, repetition, clock);
                    }
                    self.check_ready(slot);
                }
            }
            HciEvent::ConnectionComplete {
                status,
                address,
                handle,
                link_type,
                ..
            } => {
                let handle = handle & 0x0fff;
                // Connection Complete's handle/link type are only valid on
                // success. A cancellation can report a zeroed link type.
                if (status == 0 && link_type != 1) || self.close_late_acl(address, status, handle) {
                    return;
                }
                let Some(slot) = self.slot_address(address) else {
                    return;
                };
                if status == HCI_CONNECTION_ALREADY_EXISTS
                    && self.keep_duplicate_connection(address, DuplicateLinkSource::Complete)
                {
                    return;
                }
                // Duplicate completions must not re-authenticate or overwrite
                // an already established same-peer link.
                if self.links[slot]
                    .as_ref()
                    .is_some_and(|link| link.handle.is_some())
                {
                    return;
                }
                #[cfg(feature = "native-radio-diagnostics")]
                self.note_joycon_wake(slot, JoyConWakeEvent::Link(status));
                if status != 0 {
                    self.diagnostic.connection_failures += 1;
                    self.diagnostic.last_connection_status = Some(status);
                    self.remember_connection_failure(
                        slot,
                        ConnectionStage::BluetoothLink,
                        ConnectionFailureDetail::Hci(status),
                    );
                    self.remove(slot, status);
                    return;
                }
                self.diagnostic.last_connection_status = Some(0);
                let link = self.links[slot].as_mut().unwrap();
                link.submitted_acl = None;
                link.handle = Some(handle);
                if let Some((repetition, clock)) = link.name_after_acl.take()
                    && link.naming
                {
                    self.request_name(address, repetition, clock);
                }
                self.diagnostic.connections += 1;
                if self.links[slot]
                    .as_ref()
                    .is_some_and(|link| link.legacy_joycon != LegacyJoyCon::AwaitName)
                {
                    if self.joycon_peer_auth_probe
                        && self.links[slot].as_ref().is_some_and(|link| link.incoming)
                        && self.joycon_bond_family(address).is_some()
                    {
                        self.links[slot].as_mut().unwrap().joycon_auth_not_before =
                            Some(now.saturating_add(JOYCON_PEER_AUTH_WINDOW_MS));
                    } else {
                        self.queue_hci(HciOpcode::AUTH_REQUESTED, &(handle & 0xfff).to_le_bytes());
                    }
                }
                // Preserve native Wii Remote pairing timing. General
                // outbound links must not open HID until authentication ends.
                if self.links[slot].as_ref().is_some_and(|link| {
                    !link.incoming && (link.guest_pairing || link.registered_name.is_some())
                }) {
                    self.connect_channel(slot, L2CAP_PSM_HID_CTRL, L2CAP_HID_CTRL_LOCAL_CID);
                }
            }
            HciEvent::DisconnectionComplete {
                status: 0,
                handle,
                reason,
            } => {
                self.retire_link_commands(handle, true);
                if let Some(index) = self
                    .retiring_acls
                    .iter()
                    .position(|entry| entry.is_some_and(|entry| entry.handle == Some(handle)))
                {
                    self.retiring_acls[index] = None;
                    return;
                }
                if let Some(slot) = self.slot_handle(handle) {
                    let stage = self.links[slot].as_ref().unwrap().waiting_for();
                    self.remember_connection_failure(
                        slot,
                        stage,
                        ConnectionFailureDetail::Hci(reason),
                    );
                    self.remove(slot, reason);
                }
            }
            HciEvent::DisconnectionComplete { status, handle, .. } => {
                self.command_failed(HciOpcode::DISCONNECT, status, Some(handle));
            }
            HciEvent::PinCodeRequest { address } => {
                self.diagnostic.pin_code_requests += 1;
                let Some(slot) = self.slot_address(address) else {
                    self.queue_hci(HciOpcode::PIN_CODE_REQUEST_NEG_REPLY, &address.bytes);
                    return;
                };
                if self.links[slot].as_ref().unwrap().legacy_joycon == LegacyJoyCon::Setup
                    || self.joycon_bond_family(address).is_some()
                {
                    // Respect a peer that asks for standard security. We
                    // have no Joy-Con PIN and do not guess or waive it.
                    self.queue_hci(HciOpcode::PIN_CODE_REQUEST_NEG_REPLY, &address.bytes);
                    self.disconnect(slot);
                    return;
                }
                self.note_pairing(address, PairingStep::LegacyPin);
                self.links[slot].as_mut().unwrap().pin_reply_acknowledged = false;
                // BTE pin_req selects the peer address for guest (1+2) pairing
                // and the adapter address for normal pairing. Keep the mode
                // on the link so ending inquiry does not change an active PIN.
                let pin = if self.links[slot]
                    .as_ref()
                    .is_some_and(|link| link.guest_pairing)
                {
                    &address.bytes
                } else {
                    &self.local_address.bytes
                };
                let mut params = address.bytes.to_vec();
                params.push(pin.len() as u8);
                params.extend_from_slice(pin);
                params.resize(23, 0);
                self.queue_hci(HciOpcode::PIN_CODE_REQUEST_REPLY, &params);
            }
            HciEvent::LinkKeyRequest { address } => {
                #[cfg(feature = "native-radio-diagnostics")]
                if let Some(slot) = self.slot_address(address) {
                    self.note_joycon_wake(slot, JoyConWakeEvent::KeyRequest);
                }
                self.diagnostic.link_key_requests += 1;
                #[cfg(feature = "joycon-live-auth-probe")]
                let initial_probe = self
                    .slot_address(address)
                    .and_then(|slot| self.links[slot].as_ref())
                    .is_some_and(|link| link.initial_auth_deadline.is_some());
                #[cfg(not(feature = "joycon-live-auth-probe"))]
                let initial_probe = false;
                if !initial_probe
                    && self.slot_address(address).is_some_and(|slot| {
                        self.links[slot].as_ref().unwrap().legacy_joycon == LegacyJoyCon::Setup
                    })
                {
                    self.queue_hci(HciOpcode::LINK_KEY_REQUEST_NEG_REPLY, &address.bytes);
                    return;
                }
                #[cfg(feature = "joycon-reconnect-probe")]
                if let Some(bond) = self.joycon_session_bond(address) {
                    let expected_slot = self.slot_address(address).filter(|&slot| {
                        self.links[slot].as_ref().is_some_and(|link| {
                            (link.legacy_joycon == LegacyJoyCon::None || initial_probe)
                                && link.family == bond.family
                                && link.encryption == LinkEncryption::Required
                        })
                    });
                    if let Some(slot) = expected_slot {
                        self.links[slot].as_mut().unwrap().joycon_key_reply =
                            JoyConKeyReply::Pending;
                        let mut params = address.bytes.to_vec();
                        params.extend_from_slice(&bond.key);
                        self.diagnostic.link_key_matches += 1;
                        self.note_pairing(address, PairingStep::KeyFound);
                        self.queue_hci(HciOpcode::LINK_KEY_REQUEST_REPLY, &params);
                    } else {
                        self.queue_hci(HciOpcode::LINK_KEY_REQUEST_NEG_REPLY, &address.bytes);
                    }
                    return;
                }
                if let Some(key) = self
                    .keys
                    .iter()
                    .flatten()
                    .find(|key| key.address == address)
                {
                    self.diagnostic.link_key_matches += 1;
                    let mut params = address.bytes.to_vec();
                    params.extend_from_slice(&key.key);
                    self.note_pairing(address, PairingStep::KeyFound);
                    self.queue_hci(HciOpcode::LINK_KEY_REQUEST_REPLY, &params);
                } else {
                    self.diagnostic.link_key_misses += 1;
                    self.note_pairing(address, PairingStep::KeyMissing);
                    self.queue_hci(HciOpcode::LINK_KEY_REQUEST_NEG_REPLY, &address.bytes);
                }
            }
            HciEvent::LinkKeyNotification { address, key, .. } => {
                self.note_pairing(address, PairingStep::KeyReceived);
                if let Some(slot) = self.slot_address(address) {
                    let link = self.links[slot].as_ref().unwrap();
                    if link.legacy_joycon == LegacyJoyCon::Setup
                        || self.joycon_bond_family(address).is_some()
                    {
                        return;
                    }
                    if link.guest_pairing {
                        // Keep the guest key volatile until a ready connection
                        // reports it to WPAD.
                        self.save_key(address, key, LinkKeyOrigin::Guest);
                    } else if self.links[slot].as_ref().unwrap().registered_name.is_some() {
                        self.save_key(address, key, LinkKeyOrigin::Registered);
                        self.persist_wii_registration(slot);
                    } else {
                        self.store_registered_key(address, key);
                    }
                }
            }
            HciEvent::Unknown {
                event_code: crate::HCI_EVENT_VENDOR_SPECIFIC,
                payload,
            } => {
                // Match libogc's Nintendo adapter notifications for a tap
                // and a hold. Policy belongs to the WPAD consumer.
                let held = match payload.first() {
                    Some(0x08) => false,
                    Some(0x09) => true,
                    _ => return,
                };
                // Act on the radio state when SYNC arrived, not after a
                // later Inquiry Complete in the same event batch.
                if !self.general_scan_active() {
                    self.emit(HidEvent::HostSyncButton { held });
                }
            }
            HciEvent::Unknown {
                event_code: 0x31,
                payload,
            } => {
                if payload.len() != 6 {
                    self.diagnostic.malformed += 1;
                    return;
                }
                let mut bytes = [0; 6];
                bytes.copy_from_slice(payload);
                let address = BluetoothAddress::new(bytes);
                self.note_pairing(address, PairingStep::IoCapabilities);
                let mut params = payload.to_vec();
                if let Some(slot) = self.ssp_link(address) {
                    self.links[slot].as_mut().unwrap().require_encryption();
                    // Core 5.4, Vol 4, Part E §7.1.29: NoInputNoOutput,
                    // no OOB data, dedicated bonding without local MITM requirement.
                    const HEADLESS_DEDICATED_BONDING: [u8; 3] = [0x03, 0x00, 0x02];
                    params.extend_from_slice(&HEADLESS_DEDICATED_BONDING);
                    self.queue_hci(HciOpcode::new(1, 0x2b), &params);
                } else {
                    params.push(0x18);
                    self.queue_hci(HciOpcode::new(1, 0x34), &params);
                }
            }
            HciEvent::Unknown {
                event_code: 0x33,
                payload,
            } => {
                if payload.len() != 10 {
                    self.diagnostic.malformed += 1;
                    return;
                }
                let mut bytes = [0; 6];
                bytes.copy_from_slice(&payload[..6]);
                let address = BluetoothAddress::new(bytes);
                self.note_pairing(address, PairingStep::Confirmation);
                let slot = self.ssp_link(address);
                if let Some(slot) = slot {
                    self.links[slot].as_mut().unwrap().require_encryption();
                }
                let accepted = slot.is_some();
                self.queue_hci(
                    HciOpcode::new(1, if accepted { 0x2c } else { 0x2d }),
                    &bytes,
                );
            }
            HciEvent::Unknown {
                event_code: 0x36,
                payload,
            } => {
                if payload.len() != 7 {
                    self.diagnostic.malformed += 1;
                    return;
                }
                if payload[0] == 0 {
                    let address = BluetoothAddress::new(payload[1..].try_into().unwrap());
                    if let Some(slot) = self.ssp_link(address) {
                        self.links[slot].as_mut().unwrap().require_encryption();
                    }
                } else {
                    self.diagnostic.authentication_failures += 1;
                    self.diagnostic.last_authentication_status = Some(payload[0]);
                    let mut bytes = [0; 6];
                    bytes.copy_from_slice(&payload[1..]);
                    if let Some(slot) = self.slot_address(BluetoothAddress::new(bytes)) {
                        self.record_authentication_failure(
                            slot,
                            ConnectionFailureDetail::Hci(payload[0]),
                            AuthenticationFailureSource::SimplePairingComplete,
                            None,
                        );
                        self.disconnect(slot);
                        self.emit(HidEvent::Failed {
                            slot: Some(slot),
                            failure: Failure::Authentication,
                        });
                    }
                }
            }
            HciEvent::Unknown {
                event_code: 0x15,
                payload,
            } => {
                if payload.is_empty()
                    || payload[0] == 0
                    || payload.len() != 1 + payload[0] as usize * 22
                {
                    self.diagnostic.malformed += 1;
                    return;
                }
                if self.diagnostic.stage == HostStage::StoredKeys {
                    let Some(returned) =
                        self.stored_keys_returned.checked_add(u16::from(payload[0]))
                    else {
                        self.fail(Failure::Protocol);
                        return;
                    };
                    if self
                        .stored_keys_expected
                        .is_some_and(|expected| returned > expected)
                    {
                        self.fail(Failure::Protocol);
                        return;
                    }
                    self.stored_keys_returned = returned;
                }
                // The Wii's legacy Bluetooth firmware can return actual key
                // bytes here, as libogc's BTE path also accepts. Spec-compliant
                // controllers return zeroed key fields, which are not usable.
                #[cfg(feature = "joycon-scoped-startup-probe")]
                if self.diagnostic.stage == HostStage::StoredKeys && self.scoped_stored_key_read {
                    use crate::retention_fixture::{PROBE_ADDRESS, PROBE_KEY};
                    if self.stored_keys_returned != 1
                        || payload[1..7] != PROBE_ADDRESS
                        || payload[7..] != PROBE_KEY
                    {
                        self.fail(Failure::Protocol);
                    } else {
                        // Do not import the synthetic record into the pairing cache.
                        self.advance_after_stored_keys();
                    }
                    return;
                }
                for record in payload[1..].as_chunks::<22>().0 {
                    let mut key = [0; 16];
                    key.copy_from_slice(&record[6..]);
                    if key.iter().any(|byte| *byte != 0) {
                        let mut address = [0; 6];
                        address.copy_from_slice(&record[..6]);
                        self.save_key(
                            BluetoothAddress::new(address),
                            key,
                            LinkKeyOrigin::Registered,
                        );
                    }
                }
                self.advance_after_stored_keys();
            }
            HciEvent::Unknown {
                event_code: 0x13,
                payload,
            } => {
                if payload.is_empty() || payload.len() != 1 + payload[0] as usize * 4 {
                    self.diagnostic.malformed += 1;
                    return;
                }
                for record in payload[1..].as_chunks::<4>().0 {
                    let handle = u16::from_le_bytes([record[0], record[1]]) & 0xfff;
                    let count = u16::from_le_bytes([record[2], record[3]]);
                    if let Some(slot) = self.slot_handle(handle) {
                        let outstanding = &mut self.links[slot].as_mut().unwrap().outstanding_acl;
                        let completed = count.min(*outstanding);
                        *outstanding -= completed;
                        self.acl_credits = self
                            .acl_credits
                            .saturating_add(completed)
                            .min(self.acl_capacity);
                    }
                }
            }
            #[cfg(feature = "native-radio-diagnostics")]
            HciEvent::Unknown {
                event_code: 0x12,
                payload,
            } => {
                if let [status, a, b, c, d, e, f, role] = payload
                    && let Some(slot) =
                        self.slot_address(BluetoothAddress::new([*a, *b, *c, *d, *e, *f]))
                {
                    self.note_joycon_wake(
                        slot,
                        JoyConWakeEvent::RoleChange {
                            status: *status,
                            role: *role,
                        },
                    );
                }
            }
            HciEvent::Unknown {
                event_code: 0x06,
                payload,
            } => {
                if payload.len() != 3 {
                    self.diagnostic.malformed += 1;
                    return;
                }
                let handle = u16::from_le_bytes([payload[1], payload[2]]) & 0xfff;
                #[cfg(feature = "native-radio-diagnostics")]
                if let Some(slot) = self.slot_handle(handle) {
                    self.note_joycon_wake(slot, JoyConWakeEvent::AuthComplete(payload[0]));
                }
                if payload[0] != 0 {
                    self.authentication_failed(
                        handle,
                        payload[0],
                        AuthenticationFailureSource::AuthenticationComplete,
                    );
                } else if let Some(slot) = self.slot_handle(handle) {
                    let link = self.links[slot].as_mut().unwrap();
                    if link.authenticated {
                        return;
                    }
                    if link.legacy_joycon == LegacyJoyCon::AwaitName {
                        link.legacy_joycon = LegacyJoyCon::None;
                    }
                    link.complete_authentication(now);
                    if link.encryption == LinkEncryption::Required {
                        let [low, high] = handle.to_le_bytes();
                        self.queue_hci(HciOpcode::SET_CONNECTION_ENCRYPTION, &[low, high, 1]);
                        return;
                    }
                    self.finish_authentication(slot, handle);
                }
            }
            HciEvent::EncryptionChange {
                status,
                handle,
                enabled,
            } => {
                let Some(slot) = self.slot_handle(handle) else {
                    return;
                };
                #[cfg(feature = "native-radio-diagnostics")]
                self.note_joycon_wake(slot, JoyConWakeEvent::Encryption { status, enabled });
                let encryption = self.links[slot].as_ref().unwrap().encryption;
                if !matches!(
                    encryption,
                    LinkEncryption::Pending | LinkEncryption::Enabled
                ) {
                    return;
                }
                if status == 0 && matches!(enabled, 1 | 2) {
                    if encryption == LinkEncryption::Pending {
                        self.links[slot].as_mut().unwrap().encryption = LinkEncryption::Enabled;
                        #[cfg(feature = "joycon-live-auth-probe")]
                        {
                            let link = self.links[slot].as_ref().unwrap();
                            let end = if link.authenticated
                                && link.joycon_key_reply == JoyConKeyReply::Acknowledged
                            {
                                JoyConWakeEnd::InitialLinkVerified
                            } else {
                                JoyConWakeEnd::InitialLinkKeyNotObserved
                            };
                            if self.finish_initial_joycon_auth(slot, end) {
                                self.finish_authentication(slot, handle);
                                return;
                            }
                        }
                        #[cfg(feature = "joycon-reconnect-probe")]
                        self.verify_joycon_bond(slot);
                        self.finish_authentication(slot, handle);
                    }
                } else if status != 0 {
                    self.authentication_failed(
                        handle,
                        status,
                        AuthenticationFailureSource::Encryption,
                    );
                } else {
                    self.record_authentication_failure(
                        slot,
                        ConnectionFailureDetail::InvalidReply,
                        AuthenticationFailureSource::Encryption,
                        None,
                    );
                    self.disconnect(slot);
                    self.emit(HidEvent::Failed {
                        slot: Some(slot),
                        failure: Failure::Authentication,
                    });
                }
            }
            _ => {}
        }
    }

    fn finish_authentication(&mut self, slot: usize, handle: u16) {
        let open_hid = self.links[slot]
            .as_ref()
            .is_some_and(|link| !link.incoming && !link.channels.control.active);
        let mut params = handle.to_le_bytes().to_vec();
        params.extend_from_slice(&[5, 0]);
        self.queue_hci(HciOpcode::WRITE_LINK_POLICY, &params);
        if open_hid {
            self.connect_channel(slot, L2CAP_PSM_HID_CTRL, L2CAP_HID_CTRL_LOCAL_CID);
        }
        self.check_ready(slot);
    }

    fn next_id(&mut self) -> u8 {
        // At most two channels per link have a request pending. Do not reuse
        // one of their identifiers when the eight-bit counter wraps.
        loop {
            self.signal_id = self.signal_id.wrapping_add(1).max(1);
            let used = self.links.iter().flatten().any(|link| {
                [&link.control_config, &link.interrupt_config]
                    .into_iter()
                    .any(|pending| {
                        pending.connection_request == Some(self.signal_id)
                            || pending.configuration_request == Some(self.signal_id)
                    })
            });
            if !used {
                return self.signal_id;
            }
        }
    }
    fn connect_channel(&mut self, slot: usize, psm: u16, cid: u16) {
        let Some(link) = self.links[slot].as_mut() else {
            return;
        };
        let Some(handle) = link.handle else {
            return;
        };
        if !link.hid_security_satisfied() || link.channel_signals_mut(cid).is_none() {
            return;
        }
        let mut packet = [0; 64];
        let id = self.next_id();
        if let Ok(len) = build_l2cap_connection_request(&mut packet, handle, id, psm, cid) {
            if let Err(failure) = self.try_queue_acl(&packet[..len]) {
                self.fail(failure);
                return;
            }
            if let Some((channel, pending)) = self.links[slot]
                .as_mut()
                .and_then(|link| link.channel_signals_mut(cid))
            {
                channel.active = true;
                *pending = PendingConfig::default();
                pending.connection_request = Some(id);
            }
        }
    }

    fn request_configuration(&mut self, slot: usize, local_cid: u16) {
        let Some(link) = self.links[slot].as_mut() else {
            return;
        };
        let Some(handle) = link.handle else {
            return;
        };
        let Some((channel, _)) = link.channel_signals_mut(local_cid) else {
            return;
        };
        if !channel.active || !channel.connected {
            return;
        }
        let remote_cid = channel.remote_cid;
        let id = self.next_id();
        let mut packet = [0; 64];
        if let Ok(len) = build_l2cap_configuration_request(&mut packet, handle, id, remote_cid) {
            if let Err(failure) = self.try_queue_acl(&packet[..len]) {
                self.fail(failure);
                return;
            }
            if let Some((_, pending)) = self.links[slot]
                .as_mut()
                .and_then(|link| link.channel_signals_mut(local_cid))
            {
                pending.configuration_request = Some(id);
            }
        }
    }
    fn queue_acl(&mut self, packet: &[u8]) {
        if let Err(failure) = self.try_queue_acl(packet) {
            self.fail(failure);
        }
    }
    fn try_queue_acl(&mut self, packet: &[u8]) -> core::result::Result<(), Failure> {
        if self.acl_size == 0 || packet.len() < 4 {
            return Err(Failure::Protocol);
        }
        let handle = u16::from_le_bytes([packet[0], packet[1]]) & 0xfff;
        let size = self.acl_size.min(1020);
        let chunks = packet[4..].chunks(size);
        if self.acl.len() + chunks.len() > QUEUE_LIMIT {
            return Err(Failure::QueueFull);
        }
        for (index, data) in chunks.enumerate() {
            let flags = if index == 0 { 0x2000 } else { 0x1000 };
            let mut part = (handle | flags).to_le_bytes().to_vec();
            part.extend_from_slice(&(data.len() as u16).to_le_bytes());
            part.extend_from_slice(data);
            self.acl.push_back(part);
        }
        Ok(())
    }

    fn retire_channel_output(&mut self, handle: u16, remote_cid: u16) {
        // Only a first fragment contains the L2CAP header. Keep leading
        // continuations: their first fragment already went to the adapter.
        let mut retiring = false;
        self.acl.retain(|packet| {
            let Ok(acl) = parse_acl_packet(packet) else {
                return true;
            };
            if acl.handle != handle {
                return true;
            }
            if acl.packet_boundary == L2CAP_ACL_START {
                retiring = acl.payload.get(2..4) == Some(&remote_cid.to_le_bytes());
            }
            !retiring
        });
    }

    /// Queue a steady Nintendo player light update for the specified ready link.
    /// A successful submission does not mean the controller acknowledged it.
    pub fn set_switch_player_lights(&mut self, slot: usize, handle: u16, mask: u8) -> bool {
        let Some(link) = self.links.get(slot).and_then(Option::as_ref) else {
            return false;
        };
        if !link.ready || link.handle != Some(handle) || !link.family.is_switch() {
            return false;
        }
        if let Some(pending) = link.switch_lights_pending {
            return pending.mask == mask;
        }
        self.queue_switch_lights(slot, mask, 1)
    }

    fn queue_switch_lights(&mut self, slot: usize, mask: u8, attempts: u8) -> bool {
        let Some(packet) = self.links[slot]
            .as_mut()
            .and_then(|link| link.switch_setup.as_mut())
            .and_then(|setup| setup.player_lights(mask))
        else {
            return false;
        };
        if !self.send_hid_output(slot, packet.bytes(), false) {
            return false;
        }
        self.links[slot].as_mut().unwrap().switch_lights_pending = Some(SwitchLightRequest {
            mask,
            deadline: self.now_ms.saturating_add(SWITCH_LIGHT_ACK_MS),
            attempts,
        });
        true
    }

    fn service_switch_lights(&mut self, slot: usize) {
        let Some(request) = self.links[slot]
            .as_ref()
            .and_then(|link| link.switch_lights_pending)
        else {
            return;
        };
        if self.now_ms < request.deadline {
            return;
        }
        if request.attempts < SWITCH_LIGHT_ATTEMPTS {
            if !self.queue_switch_lights(slot, request.mask, request.attempts + 1) {
                // Do not spin with a full ACL queue or disconnect a working controller.
                self.links[slot].as_mut().unwrap().switch_lights_pending =
                    Some(SwitchLightRequest {
                        deadline: self.now_ms.saturating_add(SWITCH_LIGHT_ACK_MS),
                        attempts: request.attempts + 1,
                        ..request
                    });
            }
        } else {
            self.links[slot].as_mut().unwrap().switch_lights_pending = None;
            self.diagnostic.switch_lights_timed_out =
                self.diagnostic.switch_lights_timed_out.wrapping_add(1);
        }
    }

    fn receive_switch_lights_ack(&mut self, slot: usize, report: &[u8]) -> bool {
        let Some(ack) = switch::parse_switch_subcommand_ack(report) else {
            return false;
        };
        if ack.subcommand != switch::SWITCH_SUBCMD_SET_PLAYER_LIGHTS {
            return false;
        }
        let Some(pending) = self.links[slot]
            .as_mut()
            .and_then(|link| link.switch_lights_pending.as_mut())
        else {
            return false;
        };
        if ack.ack {
            self.links[slot].as_mut().unwrap().switch_lights_pending = None;
            self.diagnostic.switch_lights_acked =
                self.diagnostic.switch_lights_acked.wrapping_add(1);
        } else {
            // Retain the pending update for its bounded retry.
            pending.deadline = self.now_ms;
            self.diagnostic.switch_lights_nacked =
                self.diagnostic.switch_lights_nacked.wrapping_add(1);
        }
        true
    }

    /// Signal only a ready Nintendo link; stop sends an explicit neutral report.
    pub fn set_switch_locator(&mut self, slot: usize, handle: u16, mask: u8, active: bool) -> bool {
        let Some(link) = self.links.get(slot).and_then(Option::as_ref) else {
            return false;
        };
        if !link.ready || link.handle != Some(handle) || !link.family.is_switch() {
            return false;
        }
        // Commit the packet counter only when the complete request fits.
        let Some(mut setup) = link.switch_setup else {
            return false;
        };
        let enable = if active {
            setup.enable_vibration()
        } else {
            None
        };
        let Some(signal) = setup.locator_packet(mask, active) else {
            return false;
        };
        let queued = self.acl.len();
        if let Some(enable) = enable
            && !self.send_hid_output(slot, enable.bytes(), false)
        {
            return false;
        }
        if !self.send_hid_output(slot, signal.bytes(), false) {
            // Neither output has left this queue. Undo the enable fragments.
            self.acl.truncate(queued);
            return false;
        }
        // The locator overrides the steady update; don't retry the old pattern.
        let link = self.links[slot].as_mut().unwrap();
        link.switch_setup = Some(setup);
        link.switch_lights_pending = None;
        true
    }

    pub fn send_report(&mut self, slot: usize, report: &[u8]) -> bool {
        self.send_hid_output(slot, report, true)
    }

    fn send_hid_output(&mut self, slot: usize, report: &[u8], required: bool) -> bool {
        let Some(link) = self.links.get(slot).and_then(|l| l.as_ref()) else {
            return false;
        };
        let Some(handle) = link.handle else {
            return false;
        };
        if !link.channels.interrupt.ready() {
            return false;
        }
        // HIDP DATA output belongs on the interrupt channel. SET_REPORT would
        // use the control channel and a different transaction header.
        let cid = link.channels.interrupt.remote_cid;
        let mut payload = Vec::with_capacity(report.len() + 1);
        payload.push(0xa2);
        payload.extend_from_slice(report);
        let mut packet = [0; 1024];
        match build_l2cap_data(&mut packet, handle, cid, &payload) {
            Ok(len) => match self.try_queue_acl(&packet[..len]) {
                Ok(()) => true,
                Err(failure) => {
                    if required {
                        self.fail(failure);
                    }
                    false
                }
            },
            Err(_) => false,
        }
    }

    fn request_switch_appearance(&mut self, slot: usize, read_colors: bool) {
        let packet = self.links[slot]
            .as_mut()
            .and_then(|link| link.switch_setup.as_mut())
            .and_then(|setup| setup.appearance_request(read_colors));
        if packet.is_some_and(|packet| self.send_hid_output(slot, packet.bytes(), false)) {
            self.links[slot].as_mut().unwrap().switch_appearance_pending = Some(read_colors);
        }
    }

    fn receive_switch_appearance(&mut self, slot: usize, report: &[u8]) -> bool {
        let link = self.links[slot].as_mut().unwrap();
        let Some(read_colors) = link.switch_appearance_pending else {
            return false;
        };
        let Some(ack) = switch::parse_switch_subcommand_ack(report) else {
            return false;
        };
        if ack.subcommand
            != if read_colors {
                switch::SWITCH_SUBCMD_SPI_FLASH_READ
            } else {
                switch::SWITCH_SUBCMD_DEVICE_INFO
            }
        {
            return false;
        }
        link.switch_appearance_pending = None;
        if !ack.ack {
            return true;
        }
        if read_colors {
            link.switch_colors = switch::parse_switch_colors(ack.data);
        } else {
            let kind = match link.family {
                ControllerFamily::JoyConLeft => 1,
                ControllerFamily::JoyConRight => 2,
                ControllerFamily::SwitchPro => 3,
                _ => return true,
            };
            if switch::switch_reports_colors(ack.data, kind, link.address.bytes) == Some(true) {
                self.request_switch_appearance(slot, true);
            }
        }
        true
    }
    fn check_ready(&mut self, slot: usize) {
        // bte_connectasync_step2 starts only after control configuration has
        // completed. Ordinary inbound links keep listening. The explicit
        // legacy setup and secured Joy-Con wakes own both HID opens. Do
        // not race a channel the peer has already begun configuring.
        if self.links[slot].as_ref().is_some_and(|link| {
            link.incoming && link.secured_joycon() && !link.channels.control.active
        }) {
            self.connect_channel(slot, L2CAP_PSM_HID_CTRL, L2CAP_HID_CTRL_LOCAL_CID);
        }
        if self.links[slot].as_ref().is_some_and(|link| {
            link.hid_security_satisfied()
                && (!link.incoming
                    || link.legacy_joycon == LegacyJoyCon::Setup
                    || link.secured_joycon())
                && link.channels.control.ready()
                && !link.channels.interrupt.active
        }) {
            self.connect_channel(slot, L2CAP_PSM_HID_INTR, L2CAP_HID_INTR_LOCAL_CID);
        }
        let Some(link) = self.links[slot].as_ref() else {
            return;
        };
        let legacy_joycon = link.legacy_joycon == LegacyJoyCon::Setup;
        if link.ready
            || !link.channels.ready()
            || link.naming
            || (!link.authenticated && !legacy_joycon)
            || !link.hid_security_satisfied()
        {
            return;
        }
        if link.family.is_switch() {
            if link.switch_setup.is_some_and(|setup| setup.is_pending()) {
                return;
            }
            let (needs_left, needs_right) = switch_stick_requirements(link.family);
            if self.links[slot].as_ref().unwrap().switch_setup.is_none() {
                self.links[slot].as_mut().unwrap().switch_setup = Some(if legacy_joycon {
                    let mut setup = switch::SwitchSetupEngine::new_legacy_joycon(
                        needs_left,
                        self.local_address.bytes,
                        link.address.bytes,
                    );
                    if cfg!(feature = "joycon-reconnect-probe") && self.enable_session_bond_probe {
                        setup.try_session_bond();
                        #[cfg(all(
                            feature = "joycon-record-readback-probe",
                            target_arch = "powerpc"
                        ))]
                        setup.enable_pairing_record_readback();
                    }
                    setup
                } else {
                    switch::SwitchSetupEngine::new(needs_left, needs_right)
                });
            }
            let packet = self.links[slot]
                .as_mut()
                .and_then(|link| link.switch_setup.as_mut())
                .and_then(|setup| setup.start().ok());
            if !packet.is_some_and(|packet| self.send_switch_setup_packet(slot, packet)) {
                self.fail_switch_setup(slot, Failure::Protocol);
            }
            return;
        }
        self.mark_ready(slot);
    }

    #[cfg(feature = "joycon-record-readback-probe")]
    fn collect_switch_pairing_record_readback(&mut self, slot: usize) {
        if let Some(result) = self.links[slot]
            .as_ref()
            .and_then(|link| link.switch_setup.as_ref())
            .and_then(switch::SwitchSetupEngine::pairing_record_readback)
        {
            self.diagnostic.joycon_pairing_record = Some(result);
        }
    }

    fn send_switch_setup_packet(
        &mut self,
        slot: usize,
        packet: switch::SwitchOutputPacket,
    ) -> bool {
        if !self.send_report(slot, packet.bytes()) {
            return false;
        }
        if let Some(link) = self.links[slot].as_mut() {
            let bonding = link
                .switch_setup
                .as_ref()
                .is_some_and(|setup| setup.bonding());
            #[cfg(feature = "joycon-record-readback-probe")]
            let bonding = bonding
                || link
                    .switch_setup
                    .as_ref()
                    .is_some_and(switch::SwitchSetupEngine::pairing_record_read_pending);
            link.switch_setup_deadline =
                self.now_ms
                    .saturating_add(if bonding { 1200 } else { COMMAND_TIMEOUT_MS });
            true
        } else {
            false
        }
    }

    fn fail_switch_setup(&mut self, slot: usize, failure: Failure) {
        let detail = if failure == Failure::Timeout {
            ConnectionFailureDetail::Timeout
        } else {
            ConnectionFailureDetail::InvalidReply
        };
        self.remember_connection_failure(slot, ConnectionStage::ControllerSetup, detail);
        self.disconnect(slot);
        self.emit(HidEvent::Failed {
            slot: Some(slot),
            failure,
        });
    }

    fn mark_ready(&mut self, slot: usize) {
        let link = self.links[slot].as_mut().unwrap();
        if !link.ready {
            self.diagnostic.ready_connections = self.diagnostic.ready_connections.wrapping_add(1);
            link.switch_last_active_ms = self.now_ms;
        }
        link.ready = true;
        link.general_scan_pending = false;
        let address = link.address;
        let handle = link.handle.unwrap();
        let family = link.family;
        let calibration = link.switch_setup.and_then(|setup| setup.calibration());
        let guest_pairing = link.guest_pairing;
        let guest_key = if guest_pairing {
            self.keys
                .iter()
                .flatten()
                .find(|key| key.address == address && key.origin == LinkKeyOrigin::Guest)
                .map(|key| key.key)
        } else {
            None
        };
        #[cfg(feature = "joycon-reconnect-probe")]
        if link.legacy_joycon == LegacyJoyCon::Setup
            && let Some(key) = link
                .switch_setup
                .as_mut()
                .and_then(|setup| setup.take_session_key())
        {
            self.remember_joycon_session_bond(JoyConSessionBond {
                address,
                family,
                key,
                verified: false,
            });
        }
        #[cfg(feature = "native-radio-diagnostics")]
        self.finish_joycon_wake(slot, JoyConWakeEnd::InputReady);
        self.emit(HidEvent::Connected {
            slot,
            address,
            handle,
            family,
            calibration,
            guest_pairing,
            guest_key,
        });
        let appearance = self.links[slot]
            .as_ref()
            .and_then(|link| link.switch_setup)
            .map(|setup| setup.reports_colors());
        if let Some(value) = appearance
            && value != Some(false)
        {
            self.request_switch_appearance(slot, value == Some(true));
        }
        self.persist_wii_registration(slot);
        #[cfg(all(feature = "joycon-live-auth-probe", target_arch = "powerpc"))]
        self.start_ready_initial_joycon_auth(slot);
    }
    fn persist_wii_registration(&mut self, slot: usize) {
        let Some(link) = self.links[slot].as_mut() else {
            return;
        };
        if !link.ready || link.registered_name.is_none() || link.registration_write_requested {
            return;
        }
        let address = link.address;
        if let Some(key) = self
            .keys
            .iter()
            .flatten()
            .find(|key| key.address == address)
            .map(|key| key.key)
        {
            // Authentication can reuse a cached guest key. Do not register it
            // in SYSCONF until the adapter confirms writing the permanent key.
            link.registration_write_requested = true;
            self.write_stored_key(address, key);
        }
    }
    fn finish_wii_registration_write(
        &mut self,
        command: &PendingCommand,
        status: u8,
        params: &[u8],
    ) {
        let Some(address) = command.stored_key_address else {
            return;
        };
        let Some(slot) = self.slot_address(address) else {
            return;
        };
        let link = self.links[slot].as_mut().unwrap();
        if !link.registration_write_requested || link.registered_name.is_none() {
            return;
        }
        link.registration_write_requested = false;
        if status != 0 {
            // The regular command failure path reports the adapter's HCI status.
            return;
        }
        if params != [1] {
            self.diagnostic.failed_opcode = Some(command.opcode);
            self.diagnostic.hci_status = None;
            self.diagnostic.hci_command_failures += 1;
            self.emit(HidEvent::Failed {
                slot: Some(slot),
                failure: Failure::Protocol,
            });
            return;
        }
        let name = link.registered_name.take().unwrap();
        if let Some(key) = self
            .keys
            .iter_mut()
            .flatten()
            .find(|key| key.address == address)
        {
            key.origin = LinkKeyOrigin::Registered;
        }
        self.emit(HidEvent::RegisteredWiiRemote { address, name });
    }

    /// Process one complete ACL frame after checking `has_event_capacity`.
    pub fn receive_acl(&mut self, bytes: &[u8]) {
        self.diagnostic.acl_packets += 1;
        let acl = match parse_acl_packet(bytes) {
            Ok(a) => a,
            Err(_) => {
                self.diagnostic.malformed += 1;
                return;
            }
        };
        let Some(slot) = self.slot_handle(acl.handle) else {
            return;
        };
        let link = self.links[slot].as_mut().unwrap();
        if acl.packet_boundary == L2CAP_ACL_START || acl.packet_boundary == 0 {
            link.assembly.clear();
        } else if acl.packet_boundary != L2CAP_ACL_CONT || link.assembly.is_empty() {
            self.diagnostic.malformed += 1;
            return;
        }
        if link.assembly.len() + acl.payload.len() > 4096 {
            link.assembly.clear();
            self.diagnostic.malformed += 1;
            return;
        }
        link.assembly.extend_from_slice(acl.payload);
        if link.assembly.len() < 4 {
            return;
        }
        let expected = 4 + u16::from_le_bytes([link.assembly[0], link.assembly[1]]) as usize;
        if link.assembly.len() < expected {
            return;
        }
        let packet = core::mem::take(&mut link.assembly);
        if packet.len() != expected {
            self.diagnostic.malformed += 1;
            return;
        }
        let l2cap = match parse_l2cap_packet(&packet) {
            Ok(l) => l,
            Err(_) => {
                self.diagnostic.malformed += 1;
                return;
            }
        };
        if l2cap.channel_id == L2CAP_CID_SIGNALING {
            let mut signals = l2cap.payload;
            loop {
                match parse_next_l2cap_signal(&mut signals) {
                    Ok(Some(signal)) => {
                        self.signal(slot, signal);
                        if self.links[slot].is_none() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(_) => {
                        self.diagnostic.malformed += 1;
                        break;
                    }
                }
            }
            self.check_ready(slot);
        } else if l2cap.channel_id == L2CAP_HID_INTR_LOCAL_CID {
            let hid = match parse_hidp_packet(l2cap.payload) {
                Ok(h) => h,
                Err(_) => {
                    self.diagnostic.malformed += 1;
                    return;
                }
            };
            if hid.transaction != HIDP_TRANS_DATA || hid.parameter != HIDP_DATA_RTYPE_INPUT {
                return;
            }
            let pending_setup = self.links[slot]
                .as_ref()
                .and_then(|link| link.switch_setup)
                .is_some_and(|setup| setup.is_pending());
            if pending_setup {
                let progress = self.links[slot]
                    .as_mut()
                    .and_then(|link| link.switch_setup.as_mut())
                    .map(|setup| setup.receive(hid.payload));
                #[cfg(feature = "joycon-record-readback-probe")]
                self.collect_switch_pairing_record_readback(slot);
                match progress {
                    Some(Ok(switch::SwitchSetupProgress::Send(packet))) => {
                        if !self.send_switch_setup_packet(slot, packet) {
                            self.fail_switch_setup(slot, Failure::Protocol);
                        }
                    }
                    Some(Ok(switch::SwitchSetupProgress::Ready(_))) => self.mark_ready(slot),
                    Some(Ok(switch::SwitchSetupProgress::Ignored)) => {}
                    Some(Err(error)) => {
                        self.remember_connection_failure(
                            slot,
                            ConnectionStage::ControllerSetup,
                            ConnectionFailureDetail::Setup(error),
                        );
                        self.fail_switch_setup(slot, Failure::Protocol);
                    }
                    None => self.fail_switch_setup(slot, Failure::Protocol),
                }
                return;
            }
            if self.receive_switch_lights_ack(slot, hid.payload)
                || self.receive_switch_appearance(slot, hid.payload)
            {
                return;
            }
            if cfg!(feature = "joycon-reconnect-probe")
                && switch::parse_switch_subcommand_ack(hid.payload)
                    .is_some_and(|ack| ack.subcommand == switch::SWITCH_SUBCMD_MANUAL_BT_PAIRING)
            {
                return;
            }
            if self.links[slot].as_ref().is_some_and(|l| l.ready) {
                self.observe_switch_activity(slot, hid.payload);
                self.diagnostic.reports += 1;
                self.emit(HidEvent::Report {
                    slot,
                    data: hid.payload.to_vec(),
                });
            }
        }
    }
    fn signal(&mut self, slot: usize, signal: L2capSignal<'_>) {
        let payload = match parse_l2cap_signal_payload(signal) {
            Ok(p) => p,
            Err(_) => {
                self.diagnostic.malformed += 1;
                return;
            }
        };
        let handle = self.links[slot].as_ref().unwrap().handle.unwrap();
        let mut response = [0; MAX_EVENT_PACKET_BYTES];
        match payload {
            L2capSignalPayload::ConnectionRequest { psm, source_cid } => {
                let local = match psm {
                    L2CAP_PSM_HID_CTRL => L2CAP_HID_CTRL_LOCAL_CID,
                    L2CAP_PSM_HID_INTR => L2CAP_HID_INTR_LOCAL_CID,
                    _ => 0,
                };
                let link = self.links[slot].as_ref().unwrap();
                let native = link.is_native_wii_pairing();
                let active = link.channels.active_local_channel(local);
                let repeated = active
                    .is_some_and(|channel| channel.connected && channel.remote_cid == source_cid);
                let result = if local == 0 {
                    2 // PSM not supported.
                } else if link.legacy_joycon != LegacyJoyCon::None
                    || !link.hid_security_satisfied()
                    || (self.diagnostic.simple_pairing && !link.authenticated && !native)
                {
                    3 // Connection refused: security block.
                } else if active.is_some() && !repeated {
                    // The fixed local HID endpoint belongs to another open.
                    L2CAP_CONN_NO_RESOURCES
                } else {
                    L2CAP_CONN_SUCCESS
                };
                if let Ok(len) = build_l2cap_connection_response(
                    &mut response,
                    handle,
                    signal.identifier,
                    if result == L2CAP_CONN_SUCCESS {
                        local
                    } else {
                        0
                    },
                    source_cid,
                    result,
                ) && let Err(failure) = self.try_queue_acl(&response[..len])
                {
                    self.fail(failure);
                    return;
                }
                // Answer a repeat with the same channel, but don't replace
                // its pending configuration or restart an already open one.
                if result != L2CAP_CONN_SUCCESS || repeated {
                    return;
                }
                let (channel, pending) = self.links[slot]
                    .as_mut()
                    .unwrap()
                    .channel_signals_mut(local)
                    .unwrap();
                channel.active = true;
                channel.connected = true;
                channel.remote_cid = source_cid;
                *pending = PendingConfig::default();
                self.request_configuration(slot, local);
            }
            L2capSignalPayload::ConnectionResponse {
                dest_cid,
                source_cid,
                result,
                ..
            } => {
                // C matches responses to outstanding requests before using
                // the result. Also validate the local CID on this link.
                let Some((channel, pending)) = self.links[slot]
                    .as_mut()
                    .unwrap()
                    .channel_signals_mut(source_cid)
                else {
                    return;
                };
                if !channel.active || pending.connection_request != Some(signal.identifier) {
                    return;
                }
                if result == L2CAP_CONN_PENDING {
                    return;
                }
                pending.connection_request = None;
                if result != L2CAP_CONN_SUCCESS {
                    self.remember_connection_failure(
                        slot,
                        ConnectionStage::InputChannels,
                        ConnectionFailureDetail::L2capOpen(result),
                    );
                    self.disconnect(slot);
                    self.emit(HidEvent::Failed {
                        slot: Some(slot),
                        failure: Failure::Channel,
                    });
                    return;
                }
                channel.remote_cid = dest_cid;
                channel.connected = true;
                self.request_configuration(slot, source_cid);
            }
            L2capSignalPayload::ConfigurationRequest {
                dest_cid,
                flags,
                options,
            } => {
                // C looks up the active channel before processing flags or
                // options. Reserved but inactive local CIDs are not PCBs.
                if !self.links[slot]
                    .as_ref()
                    .unwrap()
                    .channels
                    .local_channel_is_active(dest_cid)
                {
                    if let Ok(len) = build_l2cap_invalid_cid_reject(
                        &mut response,
                        handle,
                        signal.identifier,
                        dest_cid,
                    ) {
                        self.queue_acl(&response[..len]);
                    }
                    return;
                }
                if flags & !1 != 0 {
                    self.remember_connection_failure(
                        slot,
                        ConnectionStage::InputChannels,
                        ConnectionFailureDetail::InvalidReply,
                    );
                    self.disconnect(slot);
                    self.emit(HidEvent::Failed {
                        slot: Some(slot),
                        failure: Failure::Channel,
                    });
                    return;
                }
                let mut segment_options = [0; MAX_EVENT_PACKET_BYTES];
                let (segment_len, segment_unknown) =
                    match collect_config_response_options(options, &mut segment_options) {
                        Ok(result) => result,
                        Err(_) => {
                            self.remember_connection_failure(
                                slot,
                                ConnectionStage::InputChannels,
                                ConnectionFailureDetail::InvalidReply,
                            );
                            self.disconnect(slot);
                            self.emit(HidEvent::Failed {
                                slot: Some(slot),
                                failure: Failure::Channel,
                            });
                            return;
                        }
                    };

                let (remote, result, accumulated) = {
                    let link = self.links[slot].as_mut().unwrap();
                    let Some((pending, remote)) = link.pending_config_mut(dest_cid) else {
                        return;
                    };
                    if segment_unknown && !pending.has_unknown {
                        pending.options.clear();
                        pending.has_unknown = true;
                    }
                    if segment_len != 0 {
                        pending
                            .options
                            .extend_from_slice(&segment_options[..segment_len]);
                    }
                    if flags & 1 != 0 {
                        (remote, L2CAP_CFG_SUCCESS, Vec::new())
                    } else {
                        let result = if pending.has_unknown {
                            L2CAP_CFG_UNKNOWN
                        } else {
                            L2CAP_CFG_SUCCESS
                        };
                        let options = core::mem::take(&mut pending.options);
                        pending.has_unknown = false;
                        (remote, result, options)
                    }
                };
                if let Ok(len) = build_l2cap_configuration_response_with_options(
                    &mut response,
                    handle,
                    signal.identifier,
                    remote,
                    result,
                    &accumulated,
                ) && let Err(failure) = self.try_queue_acl(&response[..len])
                {
                    self.fail(failure);
                    return;
                }
                if flags & 1 == 0 && result == L2CAP_CFG_SUCCESS {
                    let _ = self.links[slot]
                        .as_mut()
                        .unwrap()
                        .channels
                        .observe_signal(signal);
                }
            }
            L2capSignalPayload::ConfigurationResponse {
                source_cid,
                result,
                flags,
                ..
            } => {
                let Some(local_cid) = self.links[slot]
                    .as_ref()
                    .unwrap()
                    .configuration_response_channel(source_cid, signal.identifier)
                else {
                    return;
                };
                let (channel, pending) = self.links[slot]
                    .as_mut()
                    .unwrap()
                    .channel_signals_mut(local_cid)
                    .unwrap();
                pending.configuration_request = None;
                if flags & !1 != 0 {
                    self.remember_connection_failure(
                        slot,
                        ConnectionStage::InputChannels,
                        ConnectionFailureDetail::InvalidReply,
                    );
                    self.disconnect(slot);
                    self.emit(HidEvent::Failed {
                        slot: Some(slot),
                        failure: Failure::Channel,
                    });
                    return;
                }

                if l2cap_configuration_complete(flags, result) {
                    channel.local_configured = true;
                } else if flags & 1 == 0 && result != L2CAP_CFG_UNACCEPT {
                    self.remember_connection_failure(
                        slot,
                        ConnectionStage::InputChannels,
                        ConnectionFailureDetail::L2capConfig(result),
                    );
                    self.disconnect(slot);
                    self.emit(HidEvent::Failed {
                        slot: Some(slot),
                        failure: Failure::Channel,
                    });
                    return;
                }

                if flags & 1 != 0 || result == L2CAP_CFG_UNACCEPT {
                    // C continues non-success responses while the continuation
                    // bit is set, and retries an unacceptable final response.
                    self.request_configuration(slot, local_cid);
                }
            }
            L2capSignalPayload::DisconnectionRequest {
                dest_cid,
                source_cid,
            } => {
                let channels = &self.links[slot].as_ref().unwrap().channels;
                if let Some(endpoint) = channels.active_local_channel(dest_cid) {
                    // A close for a different peer endpoint does not own
                    // this local channel, including while its open is pending.
                    if !endpoint.connected || endpoint.remote_cid != source_cid {
                        return;
                    }
                    let channel = if endpoint.psm == L2CAP_PSM_HID_CTRL {
                        HidChannel::Control
                    } else {
                        HidChannel::Interrupt
                    };
                    if let Ok(len) = build_l2cap_disconnection_response(
                        &mut response,
                        handle,
                        signal.identifier,
                        dest_cid,
                        source_cid,
                    ) {
                        self.retire_channel_output(handle, source_cid);
                        match self.try_queue_acl(&response[..len]) {
                            // C closes and reports the channel after it has
                            // allocated the response, even if transmission
                            // fails. A full Rust ACL queue is that send-failure
                            // case; response construction above succeeded.
                            Ok(()) | Err(Failure::QueueFull) => {
                                let link = self.links[slot].as_mut().unwrap();
                                if link.channels.close_local_channel(dest_cid) {
                                    link.ready = false;
                                    if let Some((_, pending)) = link.channel_signals_mut(dest_cid) {
                                        *pending = PendingConfig::default();
                                    }
                                }
                                self.emit(HidEvent::ChannelDisconnected { slot, channel });
                            }
                            Err(failure) => self.fail(failure),
                        }
                    }
                } else if let Ok(len) = build_l2cap_invalid_cid_reject(
                    &mut response,
                    handle,
                    signal.identifier,
                    dest_cid,
                ) {
                    self.queue_acl(&response[..len]);
                }
            }
            L2capSignalPayload::Unknown { .. } if signal.code == L2CAP_ECHO_REQ => {
                // lwBT returns an empty Echo Response with the request ID.
                // Use the live ACL handle, not a possibly absent channel PCB.
                if let Ok(len) = build_l2cap_echo_response(&mut response, handle, signal.identifier)
                {
                    self.queue_acl(&response[..len]);
                }
            }
            L2capSignalPayload::Unknown { payload, .. } if signal.code == L2CAP_CMD_REJECT => {
                let Some(reason) = payload.get(..2) else {
                    self.diagnostic.malformed += 1;
                    return;
                };
                let link = self.links[slot].as_ref().unwrap();
                let id = Some(signal.identifier);
                if [&link.control_config, &link.interrupt_config]
                    .iter()
                    .any(|pending| {
                        pending.connection_request == id || pending.configuration_request == id
                    })
                {
                    self.remember_connection_failure(
                        slot,
                        ConnectionStage::InputChannels,
                        ConnectionFailureDetail::L2capCommandReject(u16::from_le_bytes([
                            reason[0], reason[1],
                        ])),
                    );
                    self.disconnect(slot);
                    self.emit(HidEvent::Failed {
                        slot: Some(slot),
                        failure: Failure::Channel,
                    });
                }
            }
            L2capSignalPayload::Unknown { .. } if signal.code != L2CAP_ECHO_RSP => {
                // Information and other unsupported commands reach C's default
                // case; Command Reject and Echo Response need no reply.
                if let Ok(len) = build_l2cap_command_reject(
                    &mut response,
                    handle,
                    signal.identifier,
                    L2CAP_CMD_NOT_UNDERSTOOD,
                ) {
                    self.queue_acl(&response[..len]);
                }
            }
            L2capSignalPayload::Unknown { .. } => {}
            _ => {}
        }
    }
}
fn collect_config_response_options(
    mut options: &[u8],
    unknown: &mut [u8],
) -> Result<(usize, bool)> {
    let mut unknown_len = 0usize;
    let mut has_unknown = false;
    while !options.is_empty() {
        if options.len() < 2 || options.len() < 2 + options[1] as usize {
            return Err(Error::MalformedL2cap);
        }
        let kind = options[0];
        let length = options[1] as usize;
        if kind & 0x80 == 0 {
            let option_len = length + 2;
            match kind {
                1 if length == 2 && u16::from_le_bytes([options[2], options[3]]) >= 48 => {}
                2 if length == 2 => {}
                3 if length == 22 => {
                    if options[3] == 2 {
                        let end = unknown_len
                            .checked_add(option_len)
                            .ok_or(Error::BufferTooSmall)?;
                        if end > unknown.len() {
                            return Err(Error::BufferTooSmall);
                        }
                        unknown[unknown_len..end].copy_from_slice(&options[..option_len]);
                        unknown_len = end;
                    }
                }
                1..=3 => return Err(Error::MalformedL2cap),
                _ => {
                    if !has_unknown {
                        unknown_len = 0;
                        has_unknown = true;
                    }
                    let end = unknown_len
                        .checked_add(option_len)
                        .ok_or(Error::BufferTooSmall)?;
                    if end > unknown.len() {
                        return Err(Error::BufferTooSmall);
                    }
                    unknown[unknown_len..end].copy_from_slice(&options[..option_len]);
                    unknown_len = end;
                }
            }
        }
        options = &options[2 + length..];
    }
    Ok((unknown_len, has_unknown))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_family_requires_complete_known_names() {
        assert_eq!(
            ControllerFamily::from_name(b"Pro Controller"),
            ControllerFamily::SwitchPro
        );
        assert_eq!(
            ControllerFamily::from_name(b"Joy-Con (L)\0"),
            ControllerFamily::JoyConLeft
        );
        assert_eq!(
            ControllerFamily::from_name(b"PDP Pro Controller"),
            ControllerFamily::Generic
        );
        assert_eq!(
            ControllerFamily::from_name(b"Joy-Con (R) clone"),
            ControllerFamily::Generic
        );
        assert_eq!(
            ControllerFamily::from_name(b"Xbox Wireless Controller"),
            ControllerFamily::Xbox
        );
        assert_eq!(
            ControllerFamily::from_name(b"Xbox compatible pad"),
            ControllerFamily::Generic
        );
    }
    fn complete(host: &mut HidHost, opcode: HciOpcode, params: &[u8]) {
        let mut event = alloc::vec![0x0e, (4 + params.len()) as u8, 1];
        event.extend_from_slice(&opcode.raw().to_le_bytes());
        event.push(0);
        event.extend_from_slice(params);
        host.receive_event(&event, 0);
    }
    fn complete_with_status(host: &mut HidHost, opcode: HciOpcode, status: u8) {
        let mut event = alloc::vec![0x0e, 4, 1];
        event.extend_from_slice(&opcode.raw().to_le_bytes());
        event.push(status);
        host.receive_event(&event, 0);
    }
    fn command_status(host: &mut HidHost, opcode: HciOpcode, status: u8) {
        let mut event = alloc::vec![0x0f, 4, status, 1];
        event.extend_from_slice(&opcode.raw().to_le_bytes());
        host.receive_event(&event, 0);
    }
    fn next_hci(host: &mut HidHost) -> (HciOpcode, Vec<u8>) {
        match host.next_outgoing(0) {
            Some(Outgoing::Hci { opcode, params }) => (opcode, params),
            other => panic!("expected HCI command, received {other:?}"),
        }
    }
    fn awaiting_patch_start() -> HidHost {
        let mut host = HidHost::new();
        host.start();
        assert_eq!(next_hci(&mut host).0, HciOpcode::RESET);
        complete(&mut host, HciOpcode::RESET, &[]);
        assert_eq!(next_hci(&mut host).0, HciOpcode::new(4, 5));
        complete(&mut host, HciOpcode::new(4, 5), &[64, 0, 0, 8, 0, 0, 0]);
        for opcode in [
            HciOpcode::new(3, 0x24),
            HciOpcode::new(3, 0x13),
            HciOpcode::new(3, 0x0a),
            HciOpcode::new(3, 0x33),
            HciOpcode::new(4, 1),
        ] {
            assert_eq!(next_hci(&mut host).0, opcode);
            complete(&mut host, opcode, &[]);
        }
        assert_eq!(next_hci(&mut host).0, HciOpcode::READ_BD_ADDR);
        complete(&mut host, HciOpcode::READ_BD_ADDR, &[1, 2, 3, 4, 5, 6]);
        assert_eq!(next_hci(&mut host).0, HciOpcode::new(4, 3));
        complete(&mut host, HciOpcode::new(4, 3), &[0; 8]);
        for (opcode, params) in [
            (HciOpcode::new(3, 0x45), &[1][..]),
            (HciOpcode::new(3, 0x47), &[1][..]),
            (HciOpcode::new(3, 0x43), &[1][..]),
            (HciOpcode::new(3, 0x24), &[0x04, 0x02, 0x40][..]),
            (HciOpcode::new(3, 0x18), &[0, 0x20][..]),
        ] {
            assert_eq!(next_hci(&mut host), (opcode, params.to_vec()));
            complete(&mut host, opcode, &[]);
        }
        assert_eq!(next_hci(&mut host).0, HciOpcode::new(3, 0x0d));
        complete(&mut host, HciOpcode::new(3, 0x0d), &[8, 0, 0, 0]);
        assert_eq!(host.diagnostics().stage, HostStage::AdapterPatch);
        host
    }

    #[cfg(feature = "joycon-scoped-startup-probe")]
    #[test]
    fn scoped_startup_probe_stops_before_a_persistent_adapter_key_write() {
        let mut host = HidHost::new();
        host.write_stored_key(BluetoothAddress::new([1; 6]), [2; 16]);
        assert_eq!(host.diagnostics().failure, Some(Failure::Protocol));
        assert!(host.next_outgoing(0).is_none());
    }

    #[cfg(feature = "joycon-scoped-startup-probe")]
    #[test]
    fn scoped_startup_waits_for_completion_and_does_not_cache_the_test_key() {
        let mut host = HidHost::new();
        host.setup_step = 10;
        host.configure_next();
        let (opcode, bytes) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::new(3, 0x0d));
        assert_eq!(bytes, [0x4b, 0xc7, 0xa2, 0x91, 0x6d, 0x02, 0]);
        let mut event = alloc::vec![0x15, 23, 1];
        event.extend_from_slice(&bytes[..6]);
        event.extend_from_slice(&crate::retention_fixture::PROBE_KEY);
        host.receive_event(&event, 1);
        assert_eq!(host.diagnostics().stage, HostStage::StoredKeys);
        assert!(host.keys.iter().all(Option::is_none));
        complete(&mut host, opcode, &[16, 0, 1, 0]);
        assert_eq!(host.diagnostics().stage, HostStage::AdapterPatch);
    }

    #[test]
    fn stored_key_read_counts_return_event_without_using_its_zeroed_keys() {
        let mut host = HidHost::new();
        host.diagnostic.stage = HostStage::StoredKeys;
        host.command = Some(PendingCommand {
            opcode: HciOpcode::new(3, 0x0d),
            deadline: COMMAND_TIMEOUT_MS,
            connection_handle: None,
            stored_key_address: None,
            peer_address: None,
        });

        // Status is decoded separately. These four bytes are Max_Num_Keys=8
        // and Num_Keys_Read=1, each encoded as little-endian u16.
        complete(&mut host, HciOpcode::new(3, 0x0d), &[8, 0, 1, 0]);
        assert_eq!(host.diagnostics().stage, HostStage::StoredKeys);
        assert!(host.next_outgoing(0).is_none());

        let address = [1, 2, 3, 4, 5, 6];
        let key = [0; 16];
        let mut event = alloc::vec![0x15, 23, 1];
        event.extend_from_slice(&address);
        event.extend_from_slice(&key);
        host.receive_event(&event, 1);

        assert_eq!(host.diagnostics().stage, HostStage::AdapterPatch);
        assert!(host.keys.iter().all(Option::is_none));
        assert_eq!(next_hci(&mut host).0, HciOpcode::new(0x3f, 0x4f));
    }

    #[test]
    fn stored_key_read_uses_legacy_adapter_key_bytes_when_present() {
        let mut host = HidHost::new();
        host.diagnostic.stage = HostStage::StoredKeys;
        host.command = Some(PendingCommand {
            opcode: HciOpcode::new(3, 0x0d),
            deadline: COMMAND_TIMEOUT_MS,
            connection_handle: None,
            stored_key_address: None,
            peer_address: None,
        });
        complete(&mut host, HciOpcode::new(3, 0x0d), &[8, 0, 1, 0]);
        let address = [6, 5, 4, 3, 2, 1];
        let key = [0x5a; 16];
        let mut event = alloc::vec![0x15, 23, 1];
        event.extend_from_slice(&address);
        event.extend_from_slice(&key);
        host.receive_event(&event, 1);

        assert!(host.keys.contains(&Some(StoredLinkKey {
            address: BluetoothAddress::new(address),
            key,
            origin: LinkKeyOrigin::Registered,
        })));
    }

    #[test]
    fn retains_all_registered_and_guest_keys_for_later_wii_remote_reconnects() {
        let mut host = HidHost::new();
        for index in 0..GUEST_LINK_KEY_LIMIT {
            host.load_guest_link_key(
                BluetoothAddress::new([0xa0, 0, 0, 0, 0, index as u8]),
                [0xb0 + index as u8; 16],
            );
        }

        host.diagnostic.stage = HostStage::StoredKeys;
        host.command = Some(PendingCommand {
            opcode: HciOpcode::new(3, 0x0d),
            deadline: COMMAND_TIMEOUT_MS,
            connection_handle: None,
            stored_key_address: None,
            peer_address: None,
        });
        complete(
            &mut host,
            HciOpcode::new(3, 0x0d),
            &[
                REGISTERED_LINK_KEY_LIMIT as u8,
                0,
                REGISTERED_LINK_KEY_LIMIT as u8,
                0,
            ],
        );

        // The Wii can have ten registered keys in its BT store. Preserve a
        // later key even when all guest keys are already loaded.
        let remote_index = REGISTERED_LINK_KEY_LIMIT - 1;
        let remote_address = [0xc0, 1, 2, 3, 4, remote_index as u8];
        let remote_key = [0xd0 + remote_index as u8; 16];
        let mut event = alloc::vec![
            0x15,
            (1 + REGISTERED_LINK_KEY_LIMIT * 22) as u8,
            REGISTERED_LINK_KEY_LIMIT as u8
        ];
        for index in 0..REGISTERED_LINK_KEY_LIMIT {
            event.extend_from_slice(&[0xc0, 1, 2, 3, 4, index as u8]);
            event.extend_from_slice(&[0xd0 + index as u8; 16]);
        }
        host.receive_event(&event, 1);

        assert_eq!(host.keys.len(), LINK_KEY_CAPACITY);
        assert!(host.keys.iter().all(Option::is_some));
        assert!(host.keys.contains(&Some(StoredLinkKey {
            address: BluetoothAddress::new(remote_address),
            key: remote_key,
            origin: LinkKeyOrigin::Registered,
        })));

        // Completing the key dump advances startup into the adapter patch.
        let _patch_command = next_hci(&mut host);
        host.command = None;
        host.diagnostic.stage = HostStage::Ready;
        let mut key_request = alloc::vec![0x17, 6];
        key_request.extend_from_slice(&remote_address);
        host.receive_event(&key_request, 2);
        let (opcode, params) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::LINK_KEY_REQUEST_REPLY);
        assert_eq!(&params[..6], &remote_address);
        assert_eq!(&params[6..], &remote_key);
    }

    #[test]
    fn stored_key_read_rejects_count_above_capacity() {
        let mut host = HidHost::new();
        host.diagnostic.stage = HostStage::StoredKeys;
        host.command = Some(PendingCommand {
            opcode: HciOpcode::new(3, 0x0d),
            deadline: COMMAND_TIMEOUT_MS,
            connection_handle: None,
            stored_key_address: None,
            peer_address: None,
        });
        complete(&mut host, HciOpcode::new(3, 0x0d), &[1, 0, 2, 0]);
        assert_eq!(host.diagnostics().stage, HostStage::Failed);
        assert_eq!(host.diagnostics().failure, Some(Failure::Protocol));
        assert!(host.next_outgoing(0).is_none());
    }

    #[test]
    fn stored_key_records_may_arrive_before_command_complete() {
        let mut host = HidHost::new();
        host.diagnostic.stage = HostStage::StoredKeys;
        host.command = Some(PendingCommand {
            opcode: HciOpcode::new(3, 0x0d),
            deadline: COMMAND_TIMEOUT_MS,
            connection_handle: None,
            stored_key_address: None,
            peer_address: None,
        });
        let mut event = alloc::vec![0x15, 23, 1];
        event.extend_from_slice(&[6, 5, 4, 3, 2, 1]);
        event.extend_from_slice(&[0; 16]);
        host.receive_event(&event, 1);
        assert_eq!(host.diagnostics().stage, HostStage::StoredKeys);

        complete(&mut host, HciOpcode::new(3, 0x0d), &[8, 0, 1, 0]);
        assert_eq!(host.diagnostics().stage, HostStage::AdapterPatch);
        assert!(host.keys.iter().all(Option::is_none));
    }
    #[test]
    fn stored_key_event_rejects_zero_record_count() {
        let mut host = HidHost::new();
        host.diagnostic.stage = HostStage::StoredKeys;
        host.receive_event(&[0x15, 1, 0], 0);
        assert_eq!(host.diagnostics().malformed, 1);
        assert_eq!(host.diagnostics().stage, HostStage::StoredKeys);
    }

    #[test]
    fn stored_key_read_times_out_if_return_events_are_missing() {
        let mut host = HidHost::new();
        host.diagnostic.stage = HostStage::StoredKeys;
        host.command = Some(PendingCommand {
            opcode: HciOpcode::new(3, 0x0d),
            deadline: COMMAND_TIMEOUT_MS,
            connection_handle: None,
            stored_key_address: None,
            peer_address: None,
        });
        complete(&mut host, HciOpcode::new(3, 0x0d), &[8, 0, 1, 0]);
        host.tick(COMMAND_TIMEOUT_MS);
        assert_eq!(host.diagnostics().stage, HostStage::Failed);
        assert_eq!(host.diagnostics().failure, Some(Failure::Timeout));
        assert!(host.next_outgoing(COMMAND_TIMEOUT_MS).is_none());
    }
    #[test]
    fn failed_adapter_waits_for_events_and_successful_close_before_retry() {
        let mut host = ready();
        assert!(host.check_retry(Some(0)).is_err());
        host.fail_transport(-4);
        assert!(!host.search(1));
        assert!(host.check_retry(Some(0)).is_err());
        while host.next_event().is_some() {}
        assert!(host.check_retry(None).is_err());
        assert!(matches!(host.check_retry(Some(-6)), Err(Error::Ipc(-6))));
        host.check_retry(Some(0)).unwrap();
        host.reset_preserving_keys();
        host.adapter_opening();
        assert!(!host.search(2));
        host.start();
        assert_eq!(next_hci(&mut host).0, HciOpcode::RESET);
    }

    fn ready() -> HidHost {
        ready_after_patch(false)
    }

    fn ready_after_patch(supports_ssp: bool) -> HidHost {
        let mut host = awaiting_patch_start();
        // Simulate pairing being enabled before the vendor patch reset.
        host.diagnostic.simple_pairing = true;
        host.diagnostic.simple_pairing_supported = Some(true);
        let vendor_start = HciOpcode::new(0x3f, 0x4f);
        let vendor_continue = HciOpcode::new(0x3f, 0x4c);
        let (opcode, params) = next_hci(&mut host);
        assert_eq!(opcode, vendor_start);
        assert_eq!(params, [0]);
        complete(&mut host, opcode, &[]);
        let (opcode, params) = next_hci(&mut host);
        assert_eq!(opcode, vendor_continue);
        assert_eq!(params.len(), 184);
        complete(&mut host, opcode, &[]);
        let (opcode, params) = next_hci(&mut host);
        assert_eq!(opcode, vendor_start);
        assert_eq!(params.len(), 92);
        complete(&mut host, opcode, &[]);
        assert_eq!(next_hci(&mut host).0, HciOpcode::RESET);
        complete(&mut host, HciOpcode::RESET, &[]);
        assert_eq!(next_hci(&mut host).0, HciOpcode::new(4, 5));
        complete(&mut host, HciOpcode::new(4, 5), &[64, 0, 0, 8, 0, 0, 0]);
        assert!(!host.diagnostics().simple_pairing);
        assert_eq!(host.diagnostics().simple_pairing_supported, None);
        assert_eq!(next_hci(&mut host).0, READ_LOCAL_VERSION);
        complete(&mut host, READ_LOCAL_VERSION, &[]);
        let features = HciOpcode::new(4, 3);
        assert_eq!(next_hci(&mut host).0, features);
        let mut mask = [0; 8];
        mask[6] = if supports_ssp { 8 } else { 0 };
        complete(&mut host, features, &mask);
        assert_eq!(
            host.diagnostics().simple_pairing_supported,
            Some(supports_ssp)
        );
        if supports_ssp {
            let event_mask = HciOpcode::new(3, 1);
            assert_eq!(
                next_hci(&mut host),
                (
                    event_mask,
                    alloc::vec![0xff, 0xff, 0xff, 0xff, 0xff, 0x1f, 0x25, 0]
                )
            );
            complete(&mut host, event_mask, &[]);
            let mode = HciOpcode::new(3, 0x56);
            assert_eq!(next_hci(&mut host), (mode, alloc::vec![1]));
            assert!(!host.diagnostics().simple_pairing);
            complete(&mut host, mode, &[]);
        }
        assert_eq!(host.diagnostics().simple_pairing, supports_ssp);
        for (opcode, expected_params) in [
            (HciOpcode::new(3, 0x45), &[1][..]),
            (HciOpcode::new(3, 0x47), &[1][..]),
            (HciOpcode::new(3, 0x43), &[1][..]),
            (HciOpcode::new(3, 0x24), &[0, 4, 0x48][..]),
            (HciOpcode::new(3, 0x18), &[0, 0x80][..]),
            (HciOpcode::new(3, 0x13), &[b'W', b'i', b'i', 0][..]),
        ] {
            let (actual, params) = next_hci(&mut host);
            assert_eq!(actual, opcode);
            if opcode == HciOpcode::new(3, 0x13) {
                assert_eq!(params.len(), 248);
                assert_eq!(&params[..4], expected_params);
                assert!(params[4..].iter().all(|byte| *byte == 0));
            } else {
                assert_eq!(params, expected_params);
            }
            complete(&mut host, opcode, &[]);
        }
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::WRITE_SCAN_ENABLE, alloc::vec![2])
        );
        complete(&mut host, HciOpcode::WRITE_SCAN_ENABLE, &[]);
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::SET_EVENT_FILTER, alloc::vec![1, 0])
        );
        complete(&mut host, HciOpcode::SET_EVENT_FILTER, &[]);
        assert_eq!(host.diagnostics().stage, HostStage::Ready);
        assert!(host.adapter_patch.is_complete());
        host
    }
    #[test]
    fn captures_only_version_fields_on_matched_pre_and_post_patch_replies() {
        let mut host = HidHost::new();
        host.setup_step = 4;
        host.configure_next();
        assert_eq!(next_hci(&mut host).0, READ_LOCAL_VERSION);
        let bytes = [3, 0x34, 0x12, 3, 0x0f, 0, 0xcd, 0xab];
        complete(&mut host, HciOpcode::new(4, 3), &bytes);
        assert_eq!(host.diagnostics().local_version_before_patch, None);
        complete(&mut host, READ_LOCAL_VERSION, &bytes);
        let before = LocalControllerVersion {
            hci_version: 3,
            hci_revision: 0x1234,
            lmp_version: 3,
            manufacturer: 15,
            lmp_subversion: 0xabcd,
        };
        assert_eq!(host.diagnostics().local_version_before_patch, Some(before));
        assert_eq!(next_hci(&mut host).0, HciOpcode::READ_BD_ADDR);
        host.command = None;
        host.queue_adapter_patch_action(AdapterPatchAction::Reconfigure);
        assert_eq!(next_hci(&mut host).0, HciOpcode::new(4, 5));
        complete(&mut host, HciOpcode::new(4, 5), &[64, 0, 0, 8, 0, 0, 0]);
        assert_eq!(next_hci(&mut host).0, READ_LOCAL_VERSION);
        complete(&mut host, HciOpcode::new(4, 3), &bytes);
        command_status(&mut host, READ_LOCAL_VERSION, 0);
        assert!(host.next_outgoing(0).is_none());
        assert_eq!(host.diagnostics().local_version_after_patch, None);

        let mut after_bytes = bytes;
        after_bytes[1] += 1;
        complete(&mut host, READ_LOCAL_VERSION, &after_bytes);
        assert_eq!(host.diagnostics().local_version_before_patch, Some(before));
        assert_eq!(
            host.diagnostics().local_version_after_patch,
            Some(LocalControllerVersion {
                hci_revision: 0x1235,
                ..before
            })
        );
        assert_eq!(next_hci(&mut host).0, HciOpcode::new(4, 3));
    }

    #[test]
    fn optional_post_patch_version_rejection_or_short_reply_keeps_legacy_setup_running() {
        for response in 0..3 {
            let mut host = HidHost::new();
            host.queue_adapter_patch_action(AdapterPatchAction::Reconfigure);
            assert_eq!(next_hci(&mut host).0, HciOpcode::new(4, 5));
            complete(&mut host, HciOpcode::new(4, 5), &[64, 0, 0, 8, 0, 0, 0]);
            assert_eq!(next_hci(&mut host).0, READ_LOCAL_VERSION);
            match response {
                0 => complete(&mut host, READ_LOCAL_VERSION, &[3, 0, 0]),
                1 => complete_with_status(&mut host, READ_LOCAL_VERSION, 1),
                _ => command_status(&mut host, READ_LOCAL_VERSION, 1),
            }
            assert_eq!(host.diagnostics().local_version_after_patch, None);
            assert_eq!(host.diagnostics().failure, None);
            let features = HciOpcode::new(4, 3);
            assert_eq!(next_hci(&mut host).0, features);
            complete(&mut host, features, &[0; 8]);
            assert_eq!(host.diagnostics().simple_pairing_supported, Some(false));
            assert_eq!(next_hci(&mut host).0, HciOpcode::new(3, 0x45));
        }
    }

    #[test]
    fn capable_adapter_restores_ssp_after_patch_reset_before_page_scan() {
        assert!(ready_after_patch(true).diagnostics().simple_pairing);
    }

    #[test]
    fn legacy_adapter_never_gets_ssp_setup_after_patch_reset() {
        let diagnostics = ready_after_patch(false).diagnostics();
        assert_eq!(diagnostics.simple_pairing_supported, Some(false));
        assert!(!diagnostics.simple_pairing);
    }

    fn configured(family: ControllerFamily) -> HidHost {
        let mut host = ready();
        let slot = host
            .allocate(BluetoothAddress::new([6, 5, 4, 3, 2, 1]), 0)
            .unwrap();
        let link = host.links[slot].as_mut().unwrap();
        link.handle = Some(1);
        link.family = family;
        link.naming = false;
        link.authenticated = true;
        for channel in [&mut link.channels.control, &mut link.channels.interrupt] {
            channel.active = true;
            channel.connected = true;
            channel.remote_cid = channel.local_cid + 0x10;
            channel.local_configured = true;
            channel.remote_configured = true;
        }
        host.check_ready(slot);
        host
    }

    #[test]
    fn malformed_discovery_completion_reports_failure_without_host_timeout() {
        let mut host = inbound_remote_awaiting_authentication();
        command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
        host.receive_event(&[0x06, 3, 0, 1, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::WRITE_LINK_POLICY);
        complete(&mut host, HciOpcode::WRITE_LINK_POLICY, &[]);
        let links_before = host.links.iter().flatten().count();
        assert!(links_before > 0);
        assert!(host.search_wii_guest(0));
        assert_eq!(next_hci(&mut host).0, HciOpcode::DISCONNECT);
        command_status(&mut host, HciOpcode::DISCONNECT, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::PERIODIC_INQUIRY);
        // Independent bytes: Command Complete, length 3, one command credit,
        // opcode 0x0403, and no mandatory status byte.
        host.receive_event(&[0x0e, 3, 1, 3, 4], 1);
        assert_eq!(host.diagnostics().stage, HostStage::Ready);
        assert_eq!(host.diagnostics().malformed, 1);
        assert_eq!(host.diagnostics().hci_command_failures, 1);
        assert_eq!(
            host.diagnostics().failed_opcode,
            Some(HciOpcode::PERIODIC_INQUIRY)
        );
        assert_eq!(host.diagnostics().hci_status, None);
        assert!(!host.diagnostics().searching);
        assert!(host.command.is_none());
        assert!(host.events.iter().any(|event| matches!(
            event,
            HidEvent::Failed {
                slot: None,
                failure: Failure::Protocol
            }
        )));
        host.tick(COMMAND_TIMEOUT_MS + 10);
        assert_eq!(host.diagnostics().stage, HostStage::Ready);
        assert_eq!(host.links.iter().flatten().count(), links_before);
        assert!(host.search(20));
        assert_eq!(next_hci(&mut host).0, HciOpcode::INQUIRY);
    }

    #[test]
    fn paired_remote_reconnects_with_non_peripheral_class() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.load_link_key(address, [0xa0; 16]);
        // Dolphin's emulated Remote uses these class bytes. Pairing identity,
        // not the advertised class, permits a registered peer to reconnect.
        host.receive_event(&[0x04, 10, 6, 5, 4, 3, 2, 1, 0, 4, 0x48, 1], 0);
        assert_eq!(
            next_hci(&mut host),
            (
                HciOpcode::ACCEPT_CONNECTION_REQUEST,
                alloc::vec![6, 5, 4, 3, 2, 1, 0]
            )
        );
        assert_eq!(host.diagnostics().connection_attempts, 1);
        assert_eq!(host.diagnostics().connections, 0);
        command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);
        assert!(host.next_outgoing(0).is_none());
        host.receive_event(&[0x03, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
    }

    #[test]
    fn saved_wii_remote_reconnects_without_lookup_but_requires_authentication() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.set_saved_wii_remotes(&[address]);
        host.load_link_key(address, [0x9a; 16]);

        for cycle in 1..=2 {
            host.receive_event(&[0x04, 10, 6, 5, 4, 3, 2, 1, 0, 4, 0x48, 1], 0);
            assert_eq!(next_hci(&mut host).0, HciOpcode::ACCEPT_CONNECTION_REQUEST);
            command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);

            // Registered identity is enough for classification, but no key is
            // sent until requested and no ready event precedes authentication.
            assert!(host.next_outgoing(0).is_none());
            host.receive_event(&[0x03, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0], 0);
            assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
            command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
            host.receive_event(&[0x17, 6, 6, 5, 4, 3, 2, 1], 0);
            let (op, params) = next_hci(&mut host);
            assert_eq!(op, HciOpcode::LINK_KEY_REQUEST_REPLY);
            assert_eq!(&params[6..], &[0x9a; 16]);
            complete(&mut host, op, &address.bytes);

            configure_peer_channel(&mut host, 0x11, 0x40, 0x50);
            configure_peer_channel(&mut host, 0x13, 0x41, 0x51);
            assert!(host.next_event().is_none());
            assert_eq!(host.diagnostics().connecting_links, 1);
            assert_eq!(host.diagnostics().ready_connections, cycle - 1);
            host.receive_event(&[0x06, 3, 0, 1, 0], 0);
            assert_eq!(host.diagnostics().connecting_links, 0);
            assert_eq!(host.diagnostics().ready_connections, cycle);
            assert!(matches!(
                host.next_event(),
                Some(HidEvent::Connected {
                    family: ControllerFamily::WiiRemote,
                    ..
                })
            ));
            assert_eq!(host.diagnostics().link_key_matches, cycle);
            assert_eq!(next_hci(&mut host).0, HciOpcode::WRITE_LINK_POLICY);
            complete(&mut host, HciOpcode::WRITE_LINK_POLICY, &[]);
            // Tear down the authenticated link before reusing the same address/
            // handle. Its next connection must build both channels from scratch.
            host.receive_event(&[0x05, 4, 0, 1, 0, 0x16], 0);
            assert!(matches!(
                host.next_event(),
                Some(HidEvent::Disconnected { slot: 0, .. })
            ));
            assert!(!host.has_link(0));
        }
    }

    #[test]
    fn saved_remote_identity_is_not_a_key_and_survives_adapter_restart() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.set_saved_wii_remotes(&[address]);
        host.reset_preserving_keys();
        assert!(host.saved_wii_remotes.contains(&address));
        host.diagnostic.stage = HostStage::Ready;

        host.receive_event(&[0x17, 6, 6, 5, 4, 3, 2, 1], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::LINK_KEY_REQUEST_NEG_REPLY);
        assert_eq!(host.diagnostics().link_key_misses, 1);
    }

    fn request_inbound(host: &mut HidHost, address: BluetoothAddress) {
        let mut packet = alloc::vec![0x04, 10];
        packet.extend_from_slice(&address.bytes);
        packet.extend_from_slice(&[4, 5, 0, 1]);
        host.receive_event(&packet, 0);
    }

    #[test]
    fn saved_remotes_keep_channels_when_they_connect_in_reverse_order() {
        let mut host = ready();
        let one = BluetoothAddress::new([1; 6]);
        let two = BluetoothAddress::new([2; 6]);
        host.set_saved_wii_slots([one, two, EMPTY_ADDRESS, EMPTY_ADDRESS], EMPTY_ADDRESS);
        host.reset_preserving_keys();
        host.diagnostic.stage = HostStage::Ready;
        request_inbound(&mut host, two);
        request_inbound(&mut host, one);
        assert_eq!(host.slot_address(one), Some(0));
        assert_eq!(host.slot_address(two), Some(1));
        assert_eq!(
            host.links[1].as_ref().unwrap().family,
            ControllerFamily::WiiRemote
        );
        assert!(!host.links[1].as_ref().unwrap().authenticated);
        assert_eq!(host.hci.len(), 2);
    }

    #[test]
    fn saved_channel_falls_back_without_eviction_and_board_is_reserved() {
        let mut host = ready();
        let generic = BluetoothAddress::new([1; 6]);
        let remote = BluetoothAddress::new([2; 6]);
        let board = BluetoothAddress::new([3; 6]);
        host.set_saved_wii_slots([remote, EMPTY_ADDRESS, EMPTY_ADDRESS, EMPTY_ADDRESS], board);
        request_inbound(&mut host, generic);
        request_inbound(&mut host, remote);
        request_inbound(&mut host, board);
        assert_eq!(host.slot_address(generic), Some(0));
        assert_eq!(host.slot_address(remote), Some(1));
        assert_eq!(host.slot_address(board), Some(4));
        let link = host.links[4].as_ref().unwrap();
        assert_eq!(link.family, ControllerFamily::WiiRemote);
        assert!(!link.authenticated);
        let mut other = HidHost::new();
        other.set_saved_wii_slots([EMPTY_ADDRESS; NATIVE_REMOTE_SLOTS], board);
        let slots =
            [7, 8, 9, 10, 11].map(|value| other.allocate(BluetoothAddress::new([value; 6]), 0));
        assert_eq!(slots, [Some(0), Some(1), Some(2), Some(3), Some(5)]);
    }

    #[test]
    fn unknown_non_peripheral_peer_is_still_rejected() {
        let mut host = ready();
        host.load_link_key(BluetoothAddress::new([1, 2, 3, 4, 5, 6]), [0xa0; 16]);
        host.receive_event(&[0x04, 10, 6, 5, 4, 3, 2, 1, 0, 4, 0x48, 1], 0);
        assert_eq!(
            next_hci(&mut host),
            (
                HciOpcode::REJECT_CONNECTION_REQUEST,
                alloc::vec![6, 5, 4, 3, 2, 1, 0x0d]
            )
        );
        assert_eq!(host.diagnostics().connection_attempts, 0);
        assert_eq!(host.diagnostics().connections, 0);
    }

    /// Controlled peer packets exercise the production event engine. This is
    /// protocol verification, not a replacement for an IOS/hardware run.
    fn inbound_remote_awaiting_authentication() -> HidHost {
        let mut host = ready();
        host.receive_event(&[0x04, 10, 6, 5, 4, 3, 2, 1, 4, 5, 0, 1], 0);
        assert_eq!(
            next_hci(&mut host),
            (
                HciOpcode::ACCEPT_CONNECTION_REQUEST,
                alloc::vec![6, 5, 4, 3, 2, 1, 0]
            )
        );
        command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);
        assert!(host.next_outgoing(0).is_none());
        host.receive_event(&[0x03, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
        command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);
        let name = b"Nintendo RVL-CNT-01";
        let mut named = alloc::vec![0x07, (7 + name.len()) as u8, 0, 6, 5, 4, 3, 2, 1];
        named.extend_from_slice(name);
        host.receive_event(&named, 0);
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::AUTH_REQUESTED, alloc::vec![1, 0])
        );
        // Accepting authentication is not completion, and inbound links do
        // not emit their own competing L2CAP Connection Request.
        assert!(host.next_outgoing(0).is_none());
        host
    }

    fn configure_peer_channel(host: &mut HidHost, psm: u16, local: u16, remote: u16) {
        let mut packet = [0; 128];
        let used = build_l2cap_connection_request(&mut packet, 1, 1, psm, remote).unwrap();
        host.receive_acl(&packet[..used]);
        let mut config_id = 0;
        for code in [3, 4] {
            let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
                panic!("missing channel reply")
            };
            let acl = parse_acl_packet(&packet).unwrap();
            let l2cap = parse_l2cap_packet(acl.payload).unwrap();
            let signal = parse_l2cap_signal(l2cap.payload).unwrap();
            assert_eq!(signal.code, code);
            if code == L2CAP_CFG_REQ {
                config_id = signal.identifier;
            }
        }
        let used = build_l2cap_configuration_request(&mut packet, 1, 2, local).unwrap();
        host.receive_acl(&packet[..used]);
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
        let used =
            build_l2cap_configuration_response(&mut packet, 1, config_id, remote, 0).unwrap();
        host.receive_acl(&packet[..used]);
    }

    #[test]
    fn inbound_guest_remote_authenticates_and_exposes_key_only_when_ready() {
        let mut host = inbound_remote_awaiting_authentication();
        // Local SSP capability alone does not change native guest timing.
        host.diagnostic.simple_pairing = true;
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.links[0].as_mut().unwrap().guest_pairing = true;
        let mut notification = alloc::vec![0x18, 23];
        notification.extend_from_slice(&address.bytes);
        notification.extend_from_slice(&[9; 16]);
        notification.push(4);
        host.receive_event(&notification, 0);
        assert!(host.hci.is_empty());
        assert!(host.next_event().is_none());
        command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
        configure_peer_channel(&mut host, 0x11, 0x40, 0x50);
        configure_peer_channel(&mut host, 0x13, 0x41, 0x51);
        assert!(host.next_event().is_none());
        assert!(host.next_outgoing(0).is_none());
        host.receive_event(&[0x06, 3, 0, 1, 0], 0);
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::WRITE_LINK_POLICY, alloc::vec![1, 0, 5, 0])
        );
        assert_eq!(
            host.next_event(),
            Some(HidEvent::Connected {
                slot: 0,
                address,
                handle: 1,
                family: ControllerFamily::WiiRemote,
                calibration: None,
                guest_pairing: true,
                guest_key: Some([9; 16]),
            })
        );
        complete(&mut host, HciOpcode::WRITE_LINK_POLICY, &[1, 0]);
        report(&mut host, &[0xa1, 0x30, 0, 8]);
        assert_eq!(
            host.next_event(),
            Some(HidEvent::Report {
                slot: 0,
                data: alloc::vec![0x30, 0, 8]
            })
        );
    }

    #[test]
    fn auth_trace_distinguishes_missing_key_from_a_later_legacy_pin() {
        for with_legacy_pin in [false, true] {
            let mut host = inbound_remote_awaiting_authentication();
            command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
            host.receive_event(&[0x17, 6, 6, 5, 4, 3, 2, 1], 0);
            assert_eq!(next_hci(&mut host).0, HciOpcode::LINK_KEY_REQUEST_NEG_REPLY);
            complete(
                &mut host,
                HciOpcode::LINK_KEY_REQUEST_NEG_REPLY,
                &[6, 5, 4, 3, 2, 1],
            );
            let (code, step) = if with_legacy_pin {
                host.receive_event(&[0x16, 6, 6, 5, 4, 3, 2, 1], 0);
                assert_eq!(next_hci(&mut host).0, HciOpcode::PIN_CODE_REQUEST_REPLY);
                complete(
                    &mut host,
                    HciOpcode::PIN_CODE_REQUEST_REPLY,
                    &[6, 5, 4, 3, 2, 1],
                );
                (5, PairingStep::LegacyPin)
            } else {
                (6, PairingStep::KeyMissing)
            };
            host.receive_event(&[0x06, 3, code, 1, 0], 0);
            let failure = host.diagnostics().last_connection_failure.unwrap();
            assert_eq!(failure.detail, ConnectionFailureDetail::Hci(code));
            assert_eq!(
                failure.authentication,
                Some(AuthenticationTrace {
                    source: AuthenticationFailureSource::AuthenticationComplete,
                    step,
                    simple_pairing: false,
                    simple_pairing_supported: Some(false),
                    pin_reply_acknowledged: with_legacy_pin,
                })
            );
        }
    }

    #[test]
    fn pin_reply_ack_requires_a_successful_completion_for_the_same_peer() {
        for (status, reply, expected) in [
            (0, [6, 5, 4, 3, 2, 1], true),
            (0, [1, 2, 3, 4, 5, 6], false),
            (0x0c, [6, 5, 4, 3, 2, 1], false),
        ] {
            let mut host = inbound_remote_awaiting_authentication();
            command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
            host.receive_event(&[0x16, 6, 6, 5, 4, 3, 2, 1], 0);
            let (opcode, _) = next_hci(&mut host);
            assert_eq!(opcode, HciOpcode::PIN_CODE_REQUEST_REPLY);
            let [low, high] = opcode.raw().to_le_bytes();
            let mut event = alloc::vec![0x0e, 10, 1, low, high, status];
            event.extend_from_slice(&reply);
            host.receive_event(&event, 0);
            host.receive_event(&[0x06, 3, 0x06, 1, 0], 0);
            let trace = host
                .diagnostics()
                .last_connection_failure
                .unwrap()
                .authentication
                .unwrap();
            assert_eq!(trace.pin_reply_acknowledged, expected);
        }
    }

    #[test]
    fn auth_trace_distinguishes_rejected_reply_from_failed_ssp_completion() {
        for reply_rejected in [true, false] {
            let mut host = inbound_remote_awaiting_authentication();
            host.diagnostic.simple_pairing = true;
            command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
            host.receive_event(&[0x31, 6, 6, 5, 4, 3, 2, 1], 0);
            let reply = HciOpcode::new(1, 0x2b);
            assert_eq!(next_hci(&mut host).0, reply);
            let (code, source, step) = if reply_rejected {
                // A request from a different peer must not alter this link.
                host.receive_event(&[0x17, 6, 9, 9, 9, 9, 9, 9], 0);
                complete_with_status(&mut host, reply, 0x12);
                (
                    0x12,
                    AuthenticationFailureSource::Reply,
                    PairingStep::IoCapabilities,
                )
            } else {
                complete(&mut host, reply, &[6, 5, 4, 3, 2, 1]);
                host.receive_event(&[0x33, 10, 6, 5, 4, 3, 2, 1, 4, 3, 2, 0], 0);
                let confirm = HciOpcode::new(1, 0x2c);
                assert_eq!(next_hci(&mut host).0, confirm);
                complete(&mut host, confirm, &[6, 5, 4, 3, 2, 1]);
                host.receive_event(&[0x36, 7, 5, 6, 5, 4, 3, 2, 1], 0);
                (
                    5,
                    AuthenticationFailureSource::SimplePairingComplete,
                    PairingStep::Confirmation,
                )
            };
            let failure = host.diagnostics().last_connection_failure.unwrap();
            assert_eq!(failure.detail, ConnectionFailureDetail::Hci(code));
            assert_eq!(
                failure.authentication,
                Some(AuthenticationTrace {
                    source,
                    step,
                    simple_pairing: true,
                    simple_pairing_supported: Some(false),
                    pin_reply_acknowledged: false,
                })
            );
        }
    }

    #[test]
    fn authentication_request_failure_and_completion_failure_remove_only_that_link() {
        for rejection_at_submission in [true, false] {
            let mut host = inbound_remote_awaiting_authentication();
            host.links[0].as_mut().unwrap().display_name =
                BluetoothControllerName::from_reported_name(b"Joy-Con (L)");
            if rejection_at_submission {
                command_status(&mut host, HciOpcode::AUTH_REQUESTED, 5);
            } else {
                command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
                host.receive_event(&[0x06, 3, 5, 1, 0], 0);
            }
            assert_eq!(host.diagnostics().stage, HostStage::Ready);
            assert_eq!(host.diagnostics().authentication_failures, 1);
            assert_eq!(host.diagnostics().last_authentication_status, Some(5));
            assert!(host.links[0].is_none());
            let trace = host.diagnostics().last_connection_failure.unwrap();
            assert_eq!(trace.sequence, 1);
            assert_eq!(trace.name.unwrap().as_str(), "Joy-Con (L)");
            assert_eq!(trace.stage, ConnectionStage::Authentication);
            assert_eq!(trace.detail, ConnectionFailureDetail::Hci(5));
            let source = if rejection_at_submission {
                AuthenticationFailureSource::Request
            } else {
                AuthenticationFailureSource::AuthenticationComplete
            };
            assert_eq!(
                trace.authentication,
                Some(AuthenticationTrace {
                    source,
                    step: PairingStep::None,
                    simple_pairing: false,
                    simple_pairing_supported: Some(false),
                    pin_reply_acknowledged: false,
                })
            );
            assert_eq!(
                next_hci(&mut host),
                (HciOpcode::DISCONNECT, alloc::vec![1, 0, 0x13])
            );
            assert_eq!(
                host.next_event(),
                Some(HidEvent::Disconnected {
                    slot: 0,
                    reason: 0x16
                })
            );
            assert_eq!(
                host.next_event(),
                Some(HidEvent::Failed {
                    slot: Some(0),
                    failure: Failure::Authentication
                })
            );
            assert!(host.next_event().is_none());
        }
    }

    #[test]
    fn guest_search_uses_liac_and_peer_pin_even_after_search_ends() {
        let mut host = ready();
        assert!(host.search_wii_guest(0));
        assert_eq!(
            next_hci(&mut host),
            (
                HciOpcode::PERIODIC_INQUIRY,
                alloc::vec![5, 0, 4, 0, 0, 0x8b, 0x9e, 3, 8]
            )
        );
        complete(&mut host, HciOpcode::PERIODIC_INQUIRY, &[]);
        host.receive_event(&[0x02, 15, 1, 6, 5, 4, 3, 2, 1, 1, 0, 0, 4, 5, 0, 0, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
        command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        command_status(&mut host, HciOpcode::CREATE_CONNECTION, 0);
        host.receive_event(&[0x01, 1, 0], 0);
        assert!(host.diagnostics().searching);
        host.stop_search();
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::EXIT_PERIODIC_INQUIRY, alloc::vec![])
        );
        complete(&mut host, HciOpcode::EXIT_PERIODIC_INQUIRY, &[]);
        host.receive_event(&[0x16, 6, 6, 5, 4, 3, 2, 1], 0);
        assert_eq!(
            next_hci(&mut host),
            (
                HciOpcode::PIN_CODE_REQUEST_REPLY,
                alloc::vec![
                    6, 5, 4, 3, 2, 1, 6, 6, 5, 4, 3, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
                ]
            )
        );
    }

    #[test]
    fn guest_periodic_search_does_not_expire_after_fifteen_seconds() {
        let mut host = ready();
        assert!(host.search_wii_guest(100));

        host.tick(15_100);

        assert!(host.diagnostics().searching);
    }

    #[test]
    fn general_search_still_expires_after_fifteen_seconds() {
        let mut host = ready();
        assert!(host.search(100));

        host.tick(15_100);

        assert!(!host.diagnostics().searching);
    }

    #[test]
    fn guest_search_disconnects_wii_remotes_before_periodic_inquiry() {
        let mut host = configured(ControllerFamily::WiiRemote);
        let _ = host.next_event();
        assert_eq!(host.wii_remote_link_mask(), 1);

        assert!(host.search_wii_guest(10));
        assert!(host.has_link(0));
        assert!(host.diagnostics().searching);
        assert_eq!(host.hci.len(), 2);
        assert!(matches!(
            host.hci.pop_front(),
            Some(Outgoing::Hci {
                opcode: HciOpcode::DISCONNECT,
                params
            }) if params == [1, 0, 0x13]
        ));
        assert!(matches!(
            host.hci.pop_front(),
            Some(Outgoing::Hci {
                opcode: HciOpcode::PERIODIC_INQUIRY,
                params
            }) if params == [5, 0, 4, 0, 0, 0x8b, 0x9e, 3, 8]
        ));
    }

    #[test]
    fn guest_search_preserves_other_hid_links_and_fails_without_partial_queueing() {
        let mut host = configured(ControllerFamily::WiiRemote);
        let _ = host.next_event();
        let guest_address = BluetoothAddress::new([3, 3, 3, 3, 3, 3]);
        let registered_address = BluetoothAddress::new([4, 4, 4, 4, 4, 4]);
        host.load_guest_link_key(guest_address, [5; 16]);
        host.load_link_key(registered_address, [6; 16]);
        let generic_slot = host
            .allocate(BluetoothAddress::new([2, 3, 4, 5, 6, 7]), 0)
            .unwrap();
        let generic = host.links[generic_slot].as_mut().unwrap();
        generic.handle = Some(2);
        generic.family = ControllerFamily::Generic;
        generic.naming = false;
        generic.ready = true;
        assert_eq!(host.wii_remote_link_mask(), 1);

        host.hci
            .extend((0..(QUEUE_LIMIT - 1)).map(|_| Outgoing::Hci {
                opcode: HciOpcode::RESET,
                params: Vec::new(),
            }));
        let queued_before = host.hci.len();
        assert!(!host.search_wii_guest(10));
        assert_eq!(host.hci.len(), queued_before);
        assert!(
            host.keys
                .iter()
                .flatten()
                .any(|key| { key.address == guest_address && key.origin == LinkKeyOrigin::Guest })
        );
        assert!(host.keys.iter().flatten().any(|key| {
            key.address == registered_address && key.origin == LinkKeyOrigin::Registered
        }));
        assert!(host.has_link(0));
        assert!(host.has_link(generic_slot));
        assert!(!host.diagnostics().searching);
    }

    const OTHER_SCAN_RESULT: &[u8] = &[0x02, 15, 1, 2, 2, 2, 2, 2, 2, 1, 0, 0, 4, 5, 0, 0, 0];

    #[test]
    fn registered_joycon_wake_secures_link_and_opens_control_in_either_name_order() {
        for auth_first in [false, true] {
            let mut host = ready();
            let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
            host.load_link_key(address, [0x33; 16]);
            host.receive_event(&[0x04, 10, 6, 5, 4, 3, 2, 1, 0, 0, 0, 1], 0);
            assert_eq!(next_hci(&mut host).0, HciOpcode::ACCEPT_CONNECTION_REQUEST);
            command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);
            host.receive_event(&[0x03, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0], 0);
            assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
            command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);
            assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
            command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
            let name = b"Joy-Con (L)";
            let mut named = alloc::vec![0x07, (7 + name.len()) as u8, 0, 6, 5, 4, 3, 2, 1];
            named.extend_from_slice(name);
            let auth = [0x06, 3, 0, 1, 0];
            if auth_first {
                host.receive_event(&auth, 1);
                assert_eq!(next_hci(&mut host).0, HciOpcode::WRITE_LINK_POLICY);
                complete(&mut host, HciOpcode::WRITE_LINK_POLICY, &[1, 0]);
                host.receive_event(&named, 2);
            } else {
                host.receive_event(&named, 1);
                host.receive_event(&auth, 2);
            }
            assert_eq!(
                next_hci(&mut host),
                (HciOpcode::SET_CONNECTION_ENCRYPTION, alloc::vec![1, 0, 1])
            );
            command_status(&mut host, HciOpcode::SET_CONNECTION_ENCRYPTION, 0);
            assert!(!host.links[0].as_ref().unwrap().channels.control.active);
            host.receive_event(&[0x08, 4, 0, 1, 0, 1], 3);
            let link = host.links[0].as_ref().unwrap();
            assert!(link.authenticated && link.encryption == LinkEncryption::Enabled);
            assert!(link.channels.control.active && !link.channels.interrupt.active);
        }
    }

    #[test]
    fn registered_handoff_pages_directly_without_legacy_setup() {
        let mut host = ready();
        let address = BluetoothAddress::new([1; 6]);
        host.load_link_key(address, [0x33; 16]);
        assert!(host.reconnect_hid(address, 1));
        let (opcode, params) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::CREATE_CONNECTION);
        assert_eq!(&params[..6], &address.bytes);
        let link = host.links[0].as_ref().unwrap();
        assert!(link.naming && link.legacy_joycon == LegacyJoyCon::None);
        assert!(link.encryption == LinkEncryption::Required);
        assert!(!link.authenticated && !link.hid_security_satisfied());
        command_status(&mut host, opcode, 0);
        host.receive_event(&[0x03, 11, 0, 1, 0, 1, 1, 1, 1, 1, 1, 1, 0], 2);
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
        command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
        command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
        host.receive_event(&[0x06, 3, 5, 1, 0], 3);
        assert_eq!(next_hci(&mut host).0, HciOpcode::DISCONNECT);
        assert_eq!(host.diagnostics().authentication_failures, 1);
        assert!(!host.diagnostics().searching);
    }

    #[test]
    fn registered_handoff_does_not_treat_native_remotes_or_guests_as_joycons() {
        for native in [true, false] {
            let mut host = ready();
            let address = BluetoothAddress::new([1; 6]);
            if native {
                host.set_saved_wii_remotes(&[address]);
                host.load_link_key(address, [0x33; 16]);
            } else {
                host.save_key(address, [0x33; 16], LinkKeyOrigin::Guest);
            }
            assert!(!host.reconnect_hid(address, 1));
            assert!(host.next_outgoing(1).is_none());
        }
    }

    #[test]
    fn handoff_on_legacy_radio_requires_matching_inquiry_and_releases_filter() {
        let mut host = ready();
        let left = BluetoothAddress::new([1; 6]);
        assert!(host.reconnect_hid(left, 1));
        assert_eq!(next_hci(&mut host).0, HciOpcode::INQUIRY);
        command_status(&mut host, HciOpcode::INQUIRY, 0);
        host.receive_event(OTHER_SCAN_RESULT, 2);
        assert!(host.next_outgoing(2).is_none());
        host.receive_event(&[0x02, 15, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 4, 5, 0, 0, 0], 3);
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        assert!(host.links[0].as_ref().unwrap().legacy_joycon == LegacyJoyCon::AwaitName);
        host.receive_event(&[0x01, 1, 0], 4);
        assert!(host.search_peer.is_none());
    }

    #[test]
    fn launch_pages_are_serial_and_recover_after_one_missing_half() {
        let mut host = ready_after_patch(true);
        let left = BluetoothAddress::new([1; 6]);
        let right = BluetoothAddress::new([2; 6]);
        assert!(!host.reconnect_hid(EMPTY_ADDRESS, 0));
        assert!(host.reconnect_hid(left, 1));
        assert!(!host.reconnect_hid(right, 1));
        let (opcode, params) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::CREATE_CONNECTION);
        assert_eq!(&params[..], &[1, 1, 1, 1, 1, 1, 0x18, 0xcc, 2, 0, 0, 0, 1]);
        command_status(&mut host, opcode, 0);
        host.receive_event(&[0x03, 11, 4, 0, 0, 1, 1, 1, 1, 1, 1, 1, 0], 2);
        assert!(host.reconnect_hid(right, 3));
        assert_eq!(&next_hci(&mut host).1[..6], &[2; 6]);
    }

    #[test]
    fn general_scan_keeps_one_outbound_attempt_until_it_ends() {
        let mut host = configured(ControllerFamily::Generic);
        assert!(host.search(0));
        assert_eq!(next_hci(&mut host).0, HciOpcode::INQUIRY);
        command_status(&mut host, HciOpcode::INQUIRY, 0);
        // One ordinary inquiry record containing two distinct peripheral peers.
        host.receive_event(
            &[
                0x02, 29, 2, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 1, 1, 0, 0, 0, 0, 4, 0x25, 0, 4,
                5, 0, 0, 0, 0, 0,
            ],
            1,
        );
        let (opcode, params) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::CREATE_CONNECTION);
        assert_eq!(&params[..6], &[1; 6]);
        command_status(&mut host, opcode, 0);
        // A command credit is not a completed connection.
        assert_eq!(
            host.next_outgoing(2).map(|out| match out {
                Outgoing::Hci { opcode, .. } => opcode,
                Outgoing::Acl(_) => panic!("unexpected ACL"),
            }),
            None
        );
        assert_eq!(host.diagnostics().connection_attempts, 1);

        host.receive_event(OTHER_SCAN_RESULT, 3);
        assert!(host.slot_address(BluetoothAddress::new([2; 6])).is_none());
        // A fresh manual inquiry still starts, but does not compete with the first link.
        host.receive_event(&[0x01, 1, 0], 4);
        assert!(host.search(5));
        assert_eq!(next_hci(&mut host).0, HciOpcode::INQUIRY);
        command_status(&mut host, HciOpcode::INQUIRY, 0);
        host.receive_event(OTHER_SCAN_RESULT, 6);
        assert!(host.next_outgoing(6).is_none());
        host.receive_event(&[0x03, 11, 4, 0, 0, 1, 1, 1, 1, 1, 1, 1, 0], 7);
        host.receive_event(OTHER_SCAN_RESULT, 8);
        let (opcode, params) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::CREATE_CONNECTION);
        assert_eq!(&params[..6], &[2; 6]);
        assert!(host.links[0].as_ref().unwrap().ready);
    }

    #[test]
    fn general_scan_releases_on_ready_without_blocking_registered_inbound() {
        let mut host = trace8_joycon_ready_channels();
        host.receive_event(OTHER_SCAN_RESULT, 1);
        assert!(host.slot_address(BluetoothAddress::new([2; 6])).is_none());
        let remote = BluetoothAddress::new([3; 6]);
        host.set_saved_wii_remotes(&[remote]);
        request_inbound(&mut host, remote);
        assert_eq!(next_hci(&mut host).0, HciOpcode::ACCEPT_CONNECTION_REQUEST);
        command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);

        host.mark_ready(0);
        host.receive_event(OTHER_SCAN_RESULT, 2);
        let (opcode, params) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::CREATE_CONNECTION);
        assert_eq!(&params[..6], &[2; 6]);
        assert!(host.slot_address(remote).is_some());
    }

    #[test]
    fn general_scan_releases_rejected_open_but_not_pending_duplicate() {
        for status in [4, HCI_CONNECTION_ALREADY_EXISTS] {
            let mut host = ready();
            assert!(host.search(0));
            assert_eq!(next_hci(&mut host).0, HciOpcode::INQUIRY);
            command_status(&mut host, HciOpcode::INQUIRY, 0);
            host.receive_event(&[0x02, 15, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 4, 5, 0, 0, 0], 1);
            assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
            command_status(&mut host, HciOpcode::CREATE_CONNECTION, status);
            host.receive_event(OTHER_SCAN_RESULT, 2);
            if status == HCI_CONNECTION_ALREADY_EXISTS {
                assert!(host.next_outgoing(2).is_none());
            } else {
                let (opcode, params) = next_hci(&mut host);
                assert_eq!(opcode, HciOpcode::CREATE_CONNECTION);
                assert_eq!(&params[..6], &[2; 6]);
            }
        }
    }

    #[test]
    fn general_scan_does_not_release_on_another_peers_rejection() {
        let mut host = trace8_joycon_ready_channels();
        request_inbound(&mut host, BluetoothAddress::new([3; 6]));
        assert_eq!(next_hci(&mut host).0, HciOpcode::ACCEPT_CONNECTION_REQUEST);
        command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 4);
        host.receive_event(OTHER_SCAN_RESULT, 2);
        assert!(host.slot_address(BluetoothAddress::new([2; 6])).is_none());
    }

    #[test]
    fn general_search_keeps_giac_and_normal_pin_and_finishes_after_one_cycle() {
        let mut host = ready();
        assert!(host.search(0));
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::INQUIRY, alloc::vec![0x33, 0x8b, 0x9e, 8, 8])
        );
        command_status(&mut host, HciOpcode::INQUIRY, 0);
        host.receive_event(
            &[0x02, 15, 1, 6, 5, 4, 3, 2, 1, 1, 0, 0, 4, 0x25, 0, 0, 0],
            0,
        );
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        command_status(&mut host, HciOpcode::CREATE_CONNECTION, 0);
        host.receive_event(&[0x01, 1, 0], 0);
        assert!(!host.diagnostics().searching);
        host.receive_event(&[0x16, 6, 6, 5, 4, 3, 2, 1], 0);
        assert_eq!(
            next_hci(&mut host),
            (
                HciOpcode::PIN_CODE_REQUEST_REPLY,
                alloc::vec![
                    6, 5, 4, 3, 2, 1, 6, 1, 2, 3, 4, 5, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
                ]
            )
        );
    }

    #[test]
    fn permanent_pairing_uses_liac_and_keeps_links_and_guest_keys() {
        let mut host = ready();
        let existing = BluetoothAddress::new([1, 2, 3, 4, 5, 6]);
        let guest = BluetoothAddress::new([2, 3, 4, 5, 6, 7]);
        let existing_slot = host.allocate(existing, 0).unwrap();
        host.links[existing_slot].as_mut().unwrap().handle = Some(2);
        host.load_guest_link_key(guest, [8; 16]);
        assert!(host.pair_wii_remote(0));
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::INQUIRY, alloc::vec![0, 0x8b, 0x9e, 3, 8])
        );
        command_status(&mut host, HciOpcode::INQUIRY, 0);
        assert!(host.links[existing_slot].is_some());
        assert!(host.keys.iter().flatten().any(|key| key.address == guest));
        host.receive_event(
            &[0x02, 15, 1, 6, 5, 4, 3, 2, 1, 1, 0, 0, 4, 0x25, 0, 0, 0],
            0,
        );
        assert!(host.next_outgoing(0).is_none());
        host.receive_event(&[0x01, 1, 0], 0);
        assert!(!host.diagnostics().searching);
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
        command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);
        let name = b"Nintendo RVL-CNT-01";
        let mut named = alloc::vec![0x07, (7 + name.len()) as u8, 0, 6, 5, 4, 3, 2, 1];
        named.extend_from_slice(name);
        host.receive_event(&named, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        command_status(&mut host, HciOpcode::CREATE_CONNECTION, 0);
        host.receive_event(&[0x16, 6, 6, 5, 4, 3, 2, 1], 0);
        let (opcode, params) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::PIN_CODE_REQUEST_REPLY);
        assert_eq!(&params[7..13], &[1, 2, 3, 4, 5, 6]);
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.slot_address(address).unwrap();
        host.load_guest_link_key(address, [9; 16]);
        let link = host.links[slot].as_mut().unwrap();
        link.handle = Some(1);
        assert!(!link.guest_pairing);
        complete(&mut host, HciOpcode::PIN_CODE_REQUEST_REPLY, &[]);
        host.mark_ready(slot);
        assert_eq!(next_hci(&mut host).0, HciOpcode::new(3, 0x11));
        assert!(
            host.keys
                .iter()
                .flatten()
                .any(|key| key.address == address && key.origin == LinkKeyOrigin::Guest)
        );
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected {
                guest_pairing: false,
                ..
            })
        ));
        assert!(host.next_event().is_none());
        complete(&mut host, HciOpcode::new(3, 0x11), &[1]);
        assert!(
            host.keys
                .iter()
                .flatten()
                .any(|key| key.address == address && key.origin == LinkKeyOrigin::Registered)
        );
        let Some(HidEvent::RegisteredWiiRemote { name: saved, .. }) = host.next_event() else {
            panic!("expected a permanent Wii registration after the key write");
        };
        assert_eq!(&saved[..name.len()], name);
        assert_eq!(saved[name.len()], 0);
    }

    #[test]
    fn duplicate_br_edr_command_waits_for_real_handle_and_does_not_authenticate_twice() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.allocate(address, 0).unwrap();
        host.connect_discovered(address, 1, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        command_status(
            &mut host,
            HciOpcode::CREATE_CONNECTION,
            HCI_CONNECTION_ALREADY_EXISTS,
        );
        assert!(host.links[slot].as_ref().unwrap().handle.is_none());
        assert!(host.next_outgoing(0).is_none());
        assert_eq!(host.diagnostics().last_connection_failure, None);

        let complete = [0x03, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0];
        host.receive_event(&complete, 1);
        assert_eq!(host.links[slot].as_ref().unwrap().handle, Some(1));
        assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
        command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
        host.receive_event(&complete, 2);
        host.receive_event(
            &[
                0x03,
                11,
                HCI_CONNECTION_ALREADY_EXISTS,
                0,
                0,
                6,
                5,
                4,
                3,
                2,
                1,
                1,
                0,
            ],
            3,
        );
        assert_eq!(host.diagnostics().connections, 1);
        assert!(host.hci.is_empty());
        assert_eq!(host.diagnostics().last_connection_failure, None);
    }

    #[test]
    fn timed_out_create_disconnects_late_success_before_allowing_retry() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.allocate(address, 0).unwrap();
        host.connect_discovered(address, 1, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        command_status(&mut host, HciOpcode::CREATE_CONNECTION, 0);

        host.tick(CONNECT_TIMEOUT_MS);
        assert!(host.links[slot].is_none());
        assert!(host.allocate(address, CONNECT_TIMEOUT_MS).is_none());
        assert_eq!(next_hci(&mut host).0, CREATE_CONNECTION_CANCEL);

        // The peer completes before the cancel command wins the race.
        host.receive_event(
            &[0x03, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0],
            CONNECT_TIMEOUT_MS + 1,
        );
        assert_eq!(host.diagnostics().connections, 0);
        let mut cancel_complete = alloc::vec![0x0e, 10, 1, 0x08, 0x04, 0x0c];
        cancel_complete.extend_from_slice(&address.bytes);
        host.receive_event(&cancel_complete, CONNECT_TIMEOUT_MS + 1);
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::DISCONNECT, alloc::vec![1, 0, 0x13])
        );
        command_status(&mut host, HciOpcode::DISCONNECT, 0);
        assert!(host.allocate(address, CONNECT_TIMEOUT_MS + 1).is_none());
        host.receive_event(&[0x05, 4, 0, 1, 0, 0x16], CONNECT_TIMEOUT_MS + 2);
        assert!(host.allocate(address, CONNECT_TIMEOUT_MS + 2).is_some());
    }

    #[test]
    fn rejected_late_create_terminal_event_releases_retirement() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.allocate(address, 0).unwrap();
        host.connect_discovered(address, 1, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        command_status(&mut host, HciOpcode::CREATE_CONNECTION, 0);
        host.tick(CONNECT_TIMEOUT_MS);

        let (_, mut cancel_params) = next_hci(&mut host);
        let mut cancel_complete = alloc::vec![0x0e, 10, 1, 0x08, 0x04, 0];
        cancel_complete.append(&mut cancel_params);
        host.receive_event(&cancel_complete, CONNECT_TIMEOUT_MS + 1);
        assert!(host.allocate(address, CONNECT_TIMEOUT_MS + 1).is_none());
        host.receive_event(
            &[0x03, 11, 2, 0, 0, 6, 5, 4, 3, 2, 1, 0, 0],
            CONNECT_TIMEOUT_MS + 1,
        );
        assert!(host.next_outgoing(CONNECT_TIMEOUT_MS + 1).is_none());
        assert!(host.allocate(address, CONNECT_TIMEOUT_MS + 1).is_some());
    }

    #[test]
    fn incoming_request_does_not_submit_accept_after_create() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.allocate(address, 0).unwrap();
        host.connect_discovered(address, 1, 0);
        host.connect_discovered(address, 1, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        host.receive_event(&[0x04, 10, 6, 5, 4, 3, 2, 1, 8, 0x25, 0, 1], 0);
        command_status(&mut host, HciOpcode::CREATE_CONNECTION, 0);
        assert!(host.next_outgoing(0).is_none());
        assert!(!host.links[slot].as_ref().unwrap().incoming);
    }

    #[test]
    fn queued_create_does_not_reach_adapter_after_slot_expiry() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.allocate(address, 0).unwrap();
        host.connect_discovered(address, 1, 0);
        host.tick(CONNECT_TIMEOUT_MS);
        assert!(host.links[slot].is_none());
        assert!(host.next_outgoing(CONNECT_TIMEOUT_MS).is_none());
        assert!(host.allocate(address, CONNECT_TIMEOUT_MS).is_some());
    }

    #[test]
    fn duplicate_br_edr_completion_without_a_real_handle_still_expires() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.allocate(address, 0).unwrap();
        host.receive_event(
            &[
                0x03,
                11,
                HCI_CONNECTION_ALREADY_EXISTS,
                0,
                0,
                6,
                5,
                4,
                3,
                2,
                1,
                1,
                0,
            ],
            3,
        );
        host.tick(CONNECT_TIMEOUT_MS);
        assert!(host.links[slot].is_none());
        let failure = host.diagnostics().last_connection_failure.unwrap();
        assert_eq!(failure.stage, ConnectionStage::BluetoothLink);
        assert_eq!(
            failure.detail,
            ConnectionFailureDetail::DuplicateLink(DuplicateLinkSource::Complete)
        );
        assert_eq!(host.diagnostics().ready_connections, 0);
    }

    #[test]
    fn local_removal_keeps_last_named_stage_without_inventing_a_radio_code() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.allocate(address, 0).unwrap();
        host.links[slot].as_mut().unwrap().display_name =
            BluetoothControllerName::from_reported_name(b"Joy-Con (R)");
        host.links[slot].as_mut().unwrap().handle = Some(1);
        assert_eq!(
            host.diagnostics().connecting_stage,
            Some(ConnectionStage::Authentication)
        );
        host.disconnect(slot);
        let trace = host.diagnostics().last_connection_failure.unwrap();
        assert_eq!(trace.name.unwrap().as_str(), "Joy-Con (R)");
        assert_eq!(trace.stage, ConnectionStage::Authentication);
        assert_eq!(trace.detail, ConnectionFailureDetail::EndedWithoutStatus);
    }

    #[test]
    fn connection_name_is_not_shown_until_resolved_and_clears_after_setup() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.allocate(address, 0).unwrap();
        assert_eq!(host.diagnostics().connecting_name, None);
        let name = b"  Joy-Con (L)\r\n\0unused";
        let mut event = alloc::vec![0x07, (7 + name.len()) as u8, 0, 6, 5, 4, 3, 2, 1];
        event.extend_from_slice(name);
        host.receive_event(&event, 1);
        assert_eq!(
            host.diagnostics().connecting_name.unwrap().as_str(),
            "Joy-Con (L)"
        );
        // Mark a fully initialized link ready; ready links must not label a later attempt.
        host.links[slot].as_mut().unwrap().ready = true;
        assert_eq!(host.diagnostics().connecting_name, None);
        assert_eq!(host.diagnostics().connecting_links, 0);
    }

    #[test]
    fn display_names_ignore_controls_and_unused_bytes_and_fit_the_ui() {
        assert_eq!(
            BluetoothControllerName::from_reported_name(b"\n\0Fake"),
            None
        );
        let safe = BluetoothControllerName::from_reported_name(b"Pad\x1b\n26").unwrap();
        assert_eq!(safe.as_str(), "Pad 26");
        let long = BluetoothControllerName::from_reported_name(&[b'A'; 120]).unwrap();
        assert_eq!(long.as_str().len(), 28);
    }

    #[test]
    fn inquiry_completion_failure_reaches_diagnostics() {
        let mut host = ready();
        assert!(host.search(0));
        assert_eq!(next_hci(&mut host).0, HciOpcode::INQUIRY);
        command_status(&mut host, HciOpcode::INQUIRY, 0);
        host.receive_event(&[0x01, 1, 0x0c], 1);
        let status = host.diagnostics();
        assert!(!status.searching);
        assert_eq!(status.failed_opcode, Some(HciOpcode::INQUIRY));
        assert_eq!(status.hci_status, Some(0x0c));
        assert_eq!(status.hci_command_failures, 1);
        assert!(matches!(host.next_event(), Some(HidEvent::Failed { .. })));
    }

    #[test]
    fn sync_during_general_scan_is_ignored_even_when_completion_is_in_the_same_batch() {
        let mut host = ready();
        assert!(host.search(0));
        assert_eq!(next_hci(&mut host).1, alloc::vec![0x33, 0x8b, 0x9e, 8, 8]);
        command_status(&mut host, HciOpcode::INQUIRY, 0);
        assert!(host.diagnostics().general_scan_active);
        assert!(!host.pair_wii_remote(1));
        host.receive_event(&[0xff, 1, 0x08], 1);
        host.receive_event(&[0xff, 1, 0x09], 1);
        host.receive_event(&[0x01, 1, 0], 2);
        host.tick(2);
        assert!(!host.diagnostics().general_scan_active);
        assert!(host.next_event().is_none());
        assert!(host.next_outgoing(2).is_none());

        host.receive_event(&[0xff, 1, 0x08], 3);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::HostSyncButton { held: false })
        ));
        assert!(host.pair_wii_remote(3));
        assert_eq!(next_hci(&mut host).1, alloc::vec![0, 0x8b, 0x9e, 3, 8]);
    }

    #[test]
    fn refused_permanent_key_write_preserves_a_working_link_and_guest_key() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.allocate(address, 0).unwrap();
        let link = host.links[slot].as_mut().unwrap();
        link.handle = Some(1);
        link.family = ControllerFamily::WiiRemote;
        link.registered_name = Some([b'W'; 64]);
        host.load_guest_link_key(address, [9; 16]);
        host.mark_ready(slot);
        assert_eq!(next_hci(&mut host).0, HciOpcode::new(3, 0x11));
        let opcode = HciOpcode::new(3, 0x11).raw().to_le_bytes();
        host.receive_event(&[0x0e, 5, 1, opcode[0], opcode[1], 0x0c, 0], 0);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected { .. })
        ));
        assert!(matches!(host.next_event(), Some(HidEvent::Failed { .. })));
        assert!(host.next_event().is_none());
        assert!(host.links[slot].as_ref().unwrap().ready);
        assert!(
            host.keys
                .iter()
                .flatten()
                .any(|key| key.address == address && key.origin == LinkKeyOrigin::Guest)
        );
    }

    #[test]
    fn permanent_pairing_does_not_connect_unrelated_devices() {
        let mut host = ready();
        assert!(host.pair_wii_remote(0));
        assert_eq!(next_hci(&mut host).0, HciOpcode::INQUIRY);
        command_status(&mut host, HciOpcode::INQUIRY, 0);
        host.receive_event(
            &[0x02, 15, 1, 6, 5, 4, 3, 2, 1, 1, 0, 0, 4, 0x25, 0, 0, 0],
            0,
        );
        host.receive_event(&[0x01, 1, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
        command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);
        host.receive_event(&[0x07, 8, 0, 6, 5, 4, 3, 2, 1, b'X'], 0);
        assert!(host.links.iter().all(Option::is_none));
        assert!(host.next_outgoing(0).is_none());
    }

    #[test]
    fn incoming_request_during_guest_search_cannot_replace_outgoing_link() {
        let mut host = ready();
        assert!(host.search_wii_guest(0));
        assert_eq!(next_hci(&mut host).0, HciOpcode::PERIODIC_INQUIRY);
        complete(&mut host, HciOpcode::PERIODIC_INQUIRY, &[]);
        host.receive_event(
            &[0x02, 15, 1, 6, 5, 4, 3, 2, 1, 1, 0, 0, 4, 0x25, 0, 0, 0],
            0,
        );
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
        command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        command_status(&mut host, HciOpcode::CREATE_CONNECTION, 0);
        host.receive_event(&[0x04, 10, 6, 5, 4, 3, 2, 1, 4, 0x25, 0, 1], 0);
        assert_eq!(
            next_hci(&mut host),
            (
                HciOpcode::REJECT_CONNECTION_REQUEST,
                alloc::vec![6, 5, 4, 3, 2, 1, 0x0d]
            )
        );
        assert!(!host.links[0].as_ref().unwrap().incoming);
        assert!(host.links[0].as_ref().unwrap().guest_pairing);
        assert_eq!(host.diagnostics().connection_attempts, 1);
        assert!(host.next_outgoing(0).is_none());
    }

    #[test]
    fn unallocated_incoming_remote_during_guest_search_uses_guest_pin() {
        let mut host = ready();
        assert!(host.search_wii_guest(0));
        assert_eq!(next_hci(&mut host).0, HciOpcode::PERIODIC_INQUIRY);
        complete(&mut host, HciOpcode::PERIODIC_INQUIRY, &[]);

        host.receive_event(&[0x04, 10, 6, 5, 4, 3, 2, 1, 4, 0x25, 0, 1], 0);
        assert_eq!(
            next_hci(&mut host),
            (
                HciOpcode::ACCEPT_CONNECTION_REQUEST,
                alloc::vec![6, 5, 4, 3, 2, 1, 0]
            )
        );
        assert!(host.links[0].as_ref().unwrap().incoming);
        assert!(host.links[0].as_ref().unwrap().guest_pairing);
        command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
        command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);

        host.receive_event(&[0x16, 6, 6, 5, 4, 3, 2, 1], 0);
        let (opcode, params) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::PIN_CODE_REQUEST_REPLY);
        assert_eq!(&params[..13], &[6, 5, 4, 3, 2, 1, 6, 6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn captures_hci_create_failure_before_the_later_deadline() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.allocate(address, 0).unwrap();
        host.links[slot].as_mut().unwrap().display_name =
            BluetoothControllerName::from_reported_name(b"Xbox Wireless Controller");
        host.connect_discovered(address, 1, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        command_status(&mut host, HciOpcode::CREATE_CONNECTION, 4);
        let failure = host.diagnostics().last_connection_failure.unwrap();
        assert_eq!(failure.stage, ConnectionStage::BluetoothLink);
        assert_eq!(failure.detail, ConnectionFailureDetail::Hci(4));
        host.tick(CONNECT_TIMEOUT_MS);
        assert_eq!(host.diagnostics().last_connection_failure, Some(failure));
    }

    #[test]
    fn wireless_pair_candidate_survives_same_peer_inbound_takeover() {
        let mut host = ready();
        let peer = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        assert!(host.search(0));
        assert_eq!(next_hci(&mut host).0, HciOpcode::INQUIRY);
        command_status(&mut host, HciOpcode::INQUIRY, 0);
        host.receive_event(&[0x02, 15, 1, 6, 5, 4, 3, 2, 1, 1, 0, 0, 4, 5, 0, 0, 0], 0);
        assert!(host.links[0].as_ref().unwrap().legacy_joycon == LegacyJoyCon::AwaitName);
        request_inbound(&mut host, peer);
        assert_eq!(next_hci(&mut host).0, HciOpcode::ACCEPT_CONNECTION_REQUEST);
        command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);
        host.receive_event(&[0x03, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0], 1);
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
        command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);
        let label = b"Joy-Con (L)";
        let mut response = alloc::vec![0x07, (7 + label.len()) as u8, 0, 6, 5, 4, 3, 2, 1];
        response.extend_from_slice(label);
        host.receive_event(&response, 2);
        let queued_normal_auth = host.hci.iter().any(|x| {
            matches!(
                x,
                Outgoing::Hci {
                    opcode: HciOpcode::AUTH_REQUESTED,
                    ..
                }
            )
        });
        assert_eq!(
            host.links[0].as_ref().unwrap().family,
            ControllerFamily::JoyConLeft
        );
        assert!(!queued_normal_auth);
        assert!(host.links[0].as_ref().unwrap().legacy_joycon == LegacyJoyCon::Setup);
        assert!(matches!(host.next_outgoing(2), Some(Outgoing::Acl(_))));
        let link = host.links[0].as_mut().unwrap();
        link.channels.control.connected = true;
        link.channels.control.remote_cid = 0x0050;
        link.channels.control.local_configured = true;
        link.channels.control.remote_configured = true;
        host.check_ready(0);
        let Some(Outgoing::Acl(packet)) = host.next_outgoing(3) else {
            panic!("expected HID interrupt channel open after the control channel");
        };
        let payload = parse_l2cap_packet(parse_acl_packet(&packet).unwrap().payload)
            .unwrap()
            .payload;
        assert!(matches!(
            parse_l2cap_signal_payload(parse_l2cap_signal(payload).unwrap()).unwrap(),
            L2capSignalPayload::ConnectionRequest {
                psm: L2CAP_PSM_HID_INTR,
                ..
            }
        ));
    }

    #[test]
    fn wireless_matched_l2cap_command_reject_is_not_just_a_timeout() {
        let mut host = ready();
        let slot = host
            .allocate(BluetoothAddress::new([6, 5, 4, 3, 2, 1]), 0)
            .unwrap();
        let link = host.links[slot].as_mut().unwrap();
        link.handle = Some(1);
        link.authenticated = true;
        host.connect_channel(slot, L2CAP_PSM_HID_CTRL, L2CAP_HID_CTRL_LOCAL_CID);
        let id = host.links[slot]
            .as_ref()
            .unwrap()
            .control_config
            .connection_request
            .unwrap();
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
        let mut packet = [0; 128];
        let len = build_l2cap_command_reject(
            &mut packet,
            1,
            id.wrapping_add(1),
            L2CAP_CMD_NOT_UNDERSTOOD,
        )
        .unwrap();
        host.receive_acl(&packet[..len]);
        assert!(host.diagnostics().last_connection_failure.is_none());

        let len = build_l2cap_command_reject(&mut packet, 1, id, L2CAP_CMD_NOT_UNDERSTOOD).unwrap();
        host.receive_acl(&packet[..len]);
        let failure = host.diagnostics().last_connection_failure.unwrap();
        assert_eq!(failure.stage, ConnectionStage::InputChannels);
        assert_eq!(
            failure.detail,
            ConnectionFailureDetail::L2capCommandReject(L2CAP_CMD_NOT_UNDERSTOOD)
        );
        assert!(host.links[slot].is_none());
    }

    #[cfg(feature = "joycon-reconnect-probe")]
    #[test]
    fn wireless_queued_joycon_key_reply_does_not_outlive_connection() {
        let mut host = ready();
        let peer = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.allocate(peer, 0).unwrap();
        host.remember_joycon_session_bond(JoyConSessionBond {
            address: peer,
            family: ControllerFamily::JoyConLeft,
            key: [0x5a; 16],
            verified: false,
        });
        let link = host.links[slot].as_mut().unwrap();
        link.handle = Some(1);
        link.prepare_joycon_reconnect(ControllerFamily::JoyConLeft);
        host.receive_event(&[0x17, 6, 6, 5, 4, 3, 2, 1], 1);
        assert!(matches!(
            host.hci.front(),
            Some(Outgoing::Hci {
                opcode: HciOpcode::LINK_KEY_REQUEST_REPLY,
                ..
            })
        ));
        host.receive_event(&[0x05, 4, 0, 1, 0, 0x13], 2);
        assert!(host.links[slot].is_none());
        assert!(
            !matches!(
                host.next_outgoing(3),
                Some(Outgoing::Hci {
                    opcode: HciOpcode::LINK_KEY_REQUEST_REPLY,
                    ..
                })
            ),
            "SDK sends the queued key reply after the ACL has disconnected"
        );
    }

    #[cfg(feature = "joycon-reconnect-probe")]
    #[test]
    fn late_key_reply_completion_cannot_acknowledge_a_replacement_acl() {
        let mut host = ready();
        let peer = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.remember_joycon_session_bond(JoyConSessionBond {
            address: peer,
            family: ControllerFamily::JoyConLeft,
            key: [0x5a; 16],
            verified: false,
        });
        for handle in [1, 2] {
            let slot = host.allocate(peer, 0).unwrap();
            let link = host.links[slot].as_mut().unwrap();
            link.handle = Some(handle);
            link.prepare_joycon_reconnect(ControllerFamily::JoyConLeft);
            host.receive_event(&[0x17, 6, 6, 5, 4, 3, 2, 1], 1);
            if handle == 1 {
                assert_eq!(next_hci(&mut host).0, HciOpcode::LINK_KEY_REQUEST_REPLY);
                host.receive_event(&[0x05, 4, 0, 1, 0, 0x13], 2);
            } else {
                complete(&mut host, HciOpcode::LINK_KEY_REQUEST_REPLY, &peer.bytes);
                assert!(
                    host.links[slot].as_ref().unwrap().joycon_key_reply == JoyConKeyReply::Pending
                );
                assert_eq!(next_hci(&mut host).0, HciOpcode::LINK_KEY_REQUEST_REPLY);
                complete(&mut host, HciOpcode::LINK_KEY_REQUEST_REPLY, &peer.bytes);
                assert!(
                    host.links[slot].as_ref().unwrap().joycon_key_reply
                        == JoyConKeyReply::Acknowledged
                );
            }
        }
    }

    #[test]
    fn input_channel_rejection_keeps_its_l2cap_code() {
        let mut host = ready();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let slot = host.allocate(address, 0).unwrap();
        host.links[slot].as_mut().unwrap().handle = Some(1);
        host.connect_channel(slot, L2CAP_PSM_HID_CTRL, L2CAP_HID_CTRL_LOCAL_CID);
        let mut packet = [0; 128];
        let used =
            build_l2cap_connection_response(&mut packet, 1, 1, 0, L2CAP_HID_CTRL_LOCAL_CID, 3)
                .unwrap();
        host.receive_acl(&packet[..used]);
        let failure = host.diagnostics().last_connection_failure.unwrap();
        assert_eq!(failure.stage, ConnectionStage::InputChannels);
        assert_eq!(failure.detail, ConnectionFailureDetail::L2capOpen(3));
    }

    #[cfg(feature = "native-radio-diagnostics")]
    #[test]
    fn channel_trace_preserves_an_unanswered_control_open_with_one_ready_peer() {
        let mut host = ready();
        let first = host
            .allocate(BluetoothAddress::new([6, 5, 4, 3, 2, 1]), 0)
            .unwrap();
        host.links[first].as_mut().unwrap().ready = true;
        let slot = host
            .allocate(BluetoothAddress::new([1, 2, 3, 4, 5, 6]), 0)
            .unwrap();
        let link = host.links[slot].as_mut().unwrap();
        link.handle = Some(2);
        link.incoming = true;
        link.authenticated = true;
        host.connect_channel(slot, L2CAP_PSM_HID_CTRL, L2CAP_HID_CTRL_LOCAL_CID);
        host.tick(CONNECT_TIMEOUT_MS);
        let trace = host.diagnostics().input_channel_failure.unwrap();
        assert_eq!(trace.ready_peers, 1);
        assert!(trace.incoming && trace.authenticated);
        assert_eq!((trace.control, trace.interrupt), (0x11, 0));
        assert_eq!(
            trace.sequence,
            host.diagnostics().last_connection_failure.unwrap().sequence
        );
    }

    #[test]
    fn inbound_request_replaces_unsent_create_without_an_extra_name_page() {
        let mut host = ready();
        host.receive_event(
            &[0x02, 15, 1, 6, 5, 4, 3, 2, 1, 1, 0, 0, 8, 0x25, 0, 0, 0],
            0,
        );
        assert!(matches!(
            host.hci.front(),
            Some(Outgoing::Hci {
                opcode: HciOpcode::CREATE_CONNECTION,
                ..
            })
        ));
        host.receive_event(&[0x04, 10, 6, 5, 4, 3, 2, 1, 8, 0x25, 0, 1], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::ACCEPT_CONNECTION_REQUEST);
        command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);
        assert!(host.next_outgoing(0).is_none());
        host.receive_event(&[0x03, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0], 1);
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
        command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
    }

    #[test]
    fn timeout_reports_which_duplicate_link_command_answered() {
        let mut host = ready();
        host.receive_event(&[0x04, 10, 6, 5, 4, 3, 2, 1, 8, 0x25, 0, 1], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::ACCEPT_CONNECTION_REQUEST);
        command_status(
            &mut host,
            HciOpcode::ACCEPT_CONNECTION_REQUEST,
            HCI_CONNECTION_ALREADY_EXISTS,
        );
        host.tick(CONNECT_TIMEOUT_MS);
        assert_eq!(
            host.diagnostics().last_connection_failure.unwrap().detail,
            ConnectionFailureDetail::DuplicateLink(DuplicateLinkSource::Accept),
        );
        assert_eq!(host.diagnostics().ready_connections, 0);
    }

    fn outbound_awaiting_authentication() -> HidHost {
        let mut host = ready();
        host.receive_event(&[0x02, 15, 1, 6, 5, 4, 3, 2, 1, 1, 0, 0, 4, 5, 0, 0, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        command_status(&mut host, HciOpcode::CREATE_CONNECTION, 0);
        assert!(host.next_outgoing(0).is_none());
        host.receive_event(&[0x03, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
        command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
        command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
        host
    }

    fn begin_ssp_encryption(host: &mut HidHost) {
        host.diagnostic.simple_pairing = true;
        // Simple Pairing Complete on an established synthetic ACL link.
        host.receive_event(&[0x36, 7, 0, 6, 5, 4, 3, 2, 1], 0);
        host.receive_event(&[0x06, 3, 0, 1, 0], 0);
        assert_eq!(
            next_hci(host),
            (HciOpcode::SET_CONNECTION_ENCRYPTION, alloc::vec![1, 0, 1])
        );
    }

    fn replay_ssp_prompts(host: &mut HidHost) {
        host.diagnostic.simple_pairing = true;
        // Common prompts in the Joy-Con L and Xbox One S Classic captures.
        // Addresses, confirmation values and any key material are synthetic.
        for (event, opcode) in [
            (
                &[0x17, 6, 6, 5, 4, 3, 2, 1][..],
                HciOpcode::LINK_KEY_REQUEST_NEG_REPLY,
            ),
            (&[0x31, 6, 6, 5, 4, 3, 2, 1][..], HciOpcode::new(1, 0x2b)),
            (
                &[0x33, 10, 6, 5, 4, 3, 2, 1, 0, 0, 0, 0][..],
                HciOpcode::new(1, 0x2c),
            ),
        ] {
            host.receive_event(event, 0);
            assert_eq!(next_hci(host).0, opcode);
            complete(host, opcode, &[6, 5, 4, 3, 2, 1]);
        }
    }

    #[test]
    fn captured_joy_con_ssp_replay_waits_for_encryption_before_hid() {
        let mut host = outbound_awaiting_authentication();
        replay_ssp_prompts(&mut host);
        begin_ssp_encryption(&mut host);
        // Ignore notifications before acceptance, from another handle, or
        // with missing bytes. A command acknowledgement alone cannot open HID.
        host.receive_event(&[0x08, 4, 0, 1, 0, 1], 0);
        assert!(host.next_outgoing(0).is_none());
        command_status(&mut host, HciOpcode::SET_CONNECTION_ENCRYPTION, 0);
        host.receive_event(&[0x08, 4, 0, 2, 0, 1], 0);
        host.receive_event(&[0x08, 3, 0, 1, 0], 0);
        assert!(host.next_outgoing(0).is_none());
        host.receive_event(&[0x08, 4, 0, 1, 0, 1], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::WRITE_LINK_POLICY);
        complete(&mut host, HciOpcode::WRITE_LINK_POLICY, &[1, 0]);
        let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
            panic!("expected the outbound HID request after encryption");
        };
        let acl = parse_acl_packet(&packet).unwrap();
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        let signal = parse_l2cap_signal(l2cap.payload).unwrap();
        assert_eq!(
            parse_l2cap_signal_payload(signal).unwrap(),
            L2capSignalPayload::ConnectionRequest {
                psm: L2CAP_PSM_HID_CTRL,
                source_cid: L2CAP_HID_CTRL_LOCAL_CID,
            }
        );
        host.receive_event(&[0x08, 4, 0, 1, 0, 1], 0);
        assert!(host.next_outgoing(0).is_none());
    }

    fn xbox_awaiting_authentication() -> HidHost {
        let mut host = outbound_awaiting_authentication();
        let name = b"Xbox Wireless Controller";
        let mut event = alloc::vec![0x07, (7 + name.len()) as u8, 0, 6, 5, 4, 3, 2, 1];
        event.extend_from_slice(name);
        host.receive_event(&event, 0);
        assert_eq!(
            host.links[0].as_ref().unwrap().family,
            ControllerFamily::Xbox
        );
        host
    }

    #[test]
    fn captured_xbox_one_s_classic_pairing_reaches_hid_after_encryption() {
        let mut host = xbox_awaiting_authentication();
        replay_ssp_prompts(&mut host);
        // blueretro_xb1_s_inquiry frames 138–146. Use a synthetic key.
        host.receive_event(&[0x36, 7, 0, 6, 5, 4, 3, 2, 1], 0);
        let mut key = alloc::vec![0x18, 23, 6, 5, 4, 3, 2, 1];
        key.extend_from_slice(&[0x55; 16]);
        key.push(4);
        host.receive_event(&key, 0);
        let (opcode, _) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::new(3, 0x11)); // Write Stored Link Key.
        complete(&mut host, opcode, &[1, 0]);
        host.receive_event(&[0x06, 3, 0, 1, 0], 0);
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::SET_CONNECTION_ENCRYPTION, alloc::vec![1, 0, 1])
        );
        command_status(&mut host, HciOpcode::SET_CONNECTION_ENCRYPTION, 0);
        assert!(host.next_outgoing(0).is_none());
        host.receive_event(&[0x08, 4, 0, 1, 0, 1], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::WRITE_LINK_POLICY);
        let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
            panic!("Xbox HID did not start");
        };
        let acl = parse_acl_packet(&packet).unwrap();
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        let signal = parse_l2cap_signal(l2cap.payload).unwrap();
        assert!(matches!(
            parse_l2cap_signal_payload(signal).unwrap(),
            L2capSignalPayload::ConnectionRequest {
                psm: L2CAP_PSM_HID_CTRL,
                ..
            }
        ));
    }

    #[test]
    fn xbox_legacy_pin_failure_stays_before_encryption_and_hid() {
        for acknowledged in [false, true] {
            let mut host = xbox_awaiting_authentication();
            host.diagnostic.simple_pairing_supported = Some(false);
            host.local_address = BluetoothAddress::new([9, 8, 7, 6, 5, 4]);
            host.receive_event(&[0x16, 6, 6, 5, 4, 3, 2, 1], 0);
            let (opcode, params) = next_hci(&mut host);
            assert_eq!(opcode, HciOpcode::PIN_CODE_REQUEST_REPLY);
            assert_eq!(&params[6..13], &[6, 9, 8, 7, 6, 5, 4]);
            if acknowledged {
                complete(&mut host, opcode, &[6, 5, 4, 3, 2, 1]);
            }
            host.receive_event(&[0x06, 3, 0x06, 1, 0], 0);
            // The old photo did not record the PIN acknowledgement. Either
            // way, it is Auth Complete, not the adapter's PIN reply, that fails.
            assert!(host.acl.is_empty());
            assert!(matches!(
                host.hci.front(),
                Some(Outgoing::Hci {
                    opcode: HciOpcode::DISCONNECT,
                    ..
                })
            ));
            assert_eq!(host.hci.len(), 1);
            let failure = host.diagnostics().last_connection_failure.unwrap();
            assert_eq!(failure.stage, ConnectionStage::Authentication);
            assert_eq!(failure.detail, ConnectionFailureDetail::Hci(0x06));
            let trace = failure.authentication.unwrap();
            assert_eq!(
                trace.source,
                AuthenticationFailureSource::AuthenticationComplete
            );
            assert_eq!(trace.step, PairingStep::LegacyPin);
            assert_eq!(trace.pin_reply_acknowledged, acknowledged);
            assert_eq!(host.diagnostics().ready_connections, 0);
        }
    }

    fn legacy_pin_reply_at(host: &mut HidHost, now: u64, matching_peer: bool) {
        host.receive_event(&[0x16, 6, 6, 5, 4, 3, 2, 1], now);
        assert!(matches!(
            host.next_outgoing(now),
            Some(Outgoing::Hci {
                opcode: HciOpcode::PIN_CODE_REQUEST_REPLY,
                ..
            })
        ));
        let peer = if matching_peer { 6 } else { 7 };
        host.receive_event(&[0x0e, 10, 1, 0x0d, 0x04, 0, peer, 5, 4, 3, 2, 1], now);
    }

    #[test]
    fn acknowledged_legacy_pin_wait_survives_scan_and_old_deadline_but_cannot_extend_twice() {
        // The physical Xbox timing-out run had no name yet.
        let mut host = outbound_awaiting_authentication();
        host.diagnostic.searching = true;
        host.search_deadline = Some(15_000);
        legacy_pin_reply_at(&mut host, 2_000, true);
        host.tick(CONNECT_TIMEOUT_MS);
        assert!(!host.diagnostics().searching);
        assert!(host.has_link(0));
        assert_eq!(next_hci(&mut host).0, HciOpcode::new(1, 2));
        complete(&mut host, HciOpcode::new(1, 2), &[]);
        legacy_pin_reply_at(&mut host, 25_000, true);
        let deadline = 2_000 + LEGACY_PIN_AUTH_GRACE_MS;
        host.tick(deadline - 1);
        assert!(host.has_link(0));
        host.tick(deadline);
        assert!(!host.has_link(0));
        assert_eq!(next_hci(&mut host).0, HciOpcode::DISCONNECT);
        let trace = host
            .diagnostics()
            .last_connection_failure
            .unwrap()
            .authentication
            .unwrap();
        assert_eq!(trace.source, AuthenticationFailureSource::Timeout);
        assert!(trace.pin_reply_acknowledged);
    }

    #[test]
    fn delayed_xbox_authentication_starts_hid_with_a_fresh_command_window() {
        let mut host = xbox_awaiting_authentication();
        legacy_pin_reply_at(&mut host, 1_000, true);
        let now = 29_000;
        host.tick(now);
        assert!(host.next_outgoing(now).is_none());
        host.receive_event(&[0x06, 3, 0, 1, 0], now);
        assert_eq!(
            host.links[0].as_ref().unwrap().connect_deadline(),
            now + COMMAND_TIMEOUT_MS
        );
        assert!(matches!(
            host.next_outgoing(now),
            Some(Outgoing::Hci {
                opcode: HciOpcode::WRITE_LINK_POLICY,
                ..
            })
        ));
        assert!(matches!(host.next_outgoing(now), Some(Outgoing::Acl(_))));
        host.tick(now + 1);
        assert!(host.has_link(0));
    }

    #[test]
    fn wrong_peer_and_native_wii_pin_replies_keep_the_original_timeout() {
        for native in [false, true] {
            let mut host = xbox_awaiting_authentication();
            if native {
                host.links[0].as_mut().unwrap().family = ControllerFamily::WiiRemote;
            }
            legacy_pin_reply_at(&mut host, 2_000, native);
            assert_eq!(
                host.links[0].as_ref().unwrap().legacy_pin_auth_deadline,
                None
            );
            host.tick(CONNECT_TIMEOUT_MS);
            assert!(!host.has_link(0));
            let trace = host
                .diagnostics()
                .last_connection_failure
                .unwrap()
                .authentication
                .unwrap();
            assert_eq!(trace.pin_reply_acknowledged, native);
        }
    }

    #[test]
    fn quick_authentication_does_not_extend_the_hid_deadline() {
        let mut host = xbox_awaiting_authentication();
        legacy_pin_reply_at(&mut host, 2_000, true);
        host.receive_event(&[0x06, 3, 0, 1, 0], 2_001);
        assert_eq!(
            host.links[0].as_ref().unwrap().connect_deadline(),
            CONNECT_TIMEOUT_MS
        );
    }

    #[test]
    fn ssp_encryption_rejection_disabled_reply_and_timeout_never_open_hid() {
        for (command, event, expected) in [
            (0x0c, None, ConnectionFailureDetail::Hci(0x0c)),
            (
                0,
                Some([0x08, 4, 0x05, 1, 0, 0]),
                ConnectionFailureDetail::Hci(0x05),
            ),
            (
                0,
                Some([0x08, 4, 0, 1, 0, 0]),
                ConnectionFailureDetail::InvalidReply,
            ),
            (0, None, ConnectionFailureDetail::Timeout),
        ] {
            let mut host = outbound_awaiting_authentication();
            begin_ssp_encryption(&mut host);
            command_status(&mut host, HciOpcode::SET_CONNECTION_ENCRYPTION, command);
            if let Some(event) = event {
                host.receive_event(&event, 0);
            } else if command == 0 {
                host.tick(CONNECT_TIMEOUT_MS);
            }
            assert!(!host.has_link(0));
            assert_eq!(next_hci(&mut host).0, HciOpcode::DISCONNECT);
            host.receive_event(&[0x08, 4, 0, 1, 0, 1], CONNECT_TIMEOUT_MS);
            assert!(host.next_outgoing(CONNECT_TIMEOUT_MS).is_none());
            let failure = host.diagnostics().last_connection_failure.unwrap();
            assert_eq!(failure.detail, expected);
            assert_eq!(
                failure.authentication.unwrap().source,
                AuthenticationFailureSource::Encryption
            );
        }
    }

    #[test]
    fn ssp_inbound_hid_refused_until_encrypted_and_disconnects_on_encryption_loss() {
        let mut host = outbound_awaiting_authentication();
        host.links[0].as_mut().unwrap().incoming = true;
        begin_ssp_encryption(&mut host);
        command_status(&mut host, HciOpcode::SET_CONNECTION_ENCRYPTION, 0);

        let mut request = [0; 64];
        for psm in [L2CAP_PSM_HID_CTRL, L2CAP_PSM_HID_INTR] {
            let len = build_l2cap_connection_request(&mut request, 1, 1, psm, 0x50).unwrap();
            host.receive_acl(&request[..len]);
            let Some(Outgoing::Acl(reply)) = host.next_outgoing(0) else {
                panic!("missing L2CAP security refusal");
            };
            let acl = parse_acl_packet(&reply).unwrap();
            let l2cap = parse_l2cap_packet(acl.payload).unwrap();
            let signal = parse_l2cap_signal(l2cap.payload).unwrap();
            assert!(matches!(
                parse_l2cap_signal_payload(signal).unwrap(),
                L2capSignalPayload::ConnectionResponse {
                    result: 3,
                    dest_cid: 0,
                    ..
                }
            ));
        }
        assert!(!host.links[0].as_ref().unwrap().channels.control.active);
        assert!(!host.links[0].as_ref().unwrap().channels.interrupt.active);
        host.receive_event(&[0x59, 5, 0, 1, 0, 2, 16], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::WRITE_LINK_POLICY);
        complete(&mut host, HciOpcode::WRITE_LINK_POLICY, &[1, 0]);
        configure_peer_channel(&mut host, 0x11, 0x40, 0x50);
        assert!(host.links[0].as_ref().unwrap().channels.control.ready());
        host.receive_event(&[0x08, 4, 0, 1, 0, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::DISCONNECT);
        assert!(!host.has_link(0));
    }

    #[test]
    fn ssp_disconnect_drops_unsent_encryption_command() {
        let mut host = outbound_awaiting_authentication();
        host.diagnostic.simple_pairing = true;
        host.receive_event(&[0x36, 7, 0, 6, 5, 4, 3, 2, 1], 0);
        host.receive_event(&[0x06, 3, 0, 1, 0], 0);
        host.receive_event(&[0x05, 4, 0, 1, 0, 0x13], 0);
        assert!(!host.has_link(0));
        assert!(host.next_outgoing(0).is_none());
    }

    #[test]
    fn outbound_authentication_failure_never_opens_hid() {
        for status in [5, 6] {
            let mut host = outbound_awaiting_authentication();
            host.receive_event(&[0x06, 3, status, 1, 0], 0);
            assert_eq!(next_hci(&mut host).0, HciOpcode::DISCONNECT);
            assert!(host.next_outgoing(0).is_none());
            assert_eq!(host.diagnostics().ready_connections, 0);
        }
    }

    #[test]
    fn outbound_hid_waits_for_authentication_and_interrupt_waits_for_control_configuration() {
        let mut host = outbound_awaiting_authentication();
        // Command acceptance is not Authentication Complete.
        assert!(host.next_outgoing(0).is_none());
        host.receive_event(&[0x06, 3, 0, 1, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::WRITE_LINK_POLICY);
        complete(&mut host, HciOpcode::WRITE_LINK_POLICY, &[]);
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
        host.receive_event(&[0x06, 3, 0, 1, 0], 0);
        assert!(host.next_outgoing(0).is_none());
        let mut packet = [0; 128];
        let used = build_l2cap_connection_response(&mut packet, 1, 1, 0x50, 0x40, 0).unwrap();
        host.receive_acl(&packet[..used]);
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
        assert!(host.next_outgoing(0).is_none());
        let used = build_l2cap_configuration_response(&mut packet, 1, 2, 0x50, 0).unwrap();
        host.receive_acl(&packet[..used]);
        assert!(host.next_outgoing(0).is_none());
        let used = build_l2cap_configuration_request(&mut packet, 1, 3, 0x40).unwrap();
        host.receive_acl(&packet[..used]);
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
        let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
            panic!("missing interrupt request")
        };
        let acl = parse_acl_packet(&packet).unwrap();
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        let signal = parse_l2cap_signal(l2cap.payload).unwrap();
        assert_eq!(
            parse_l2cap_signal_payload(signal).unwrap(),
            L2capSignalPayload::ConnectionRequest {
                psm: 0x13,
                source_cid: 0x41
            }
        );
        assert!(host.next_outgoing(0).is_none());
    }

    #[test]
    fn interrupt_close_retires_only_unsent_reports_on_that_channel() {
        let mut host = configured(ControllerFamily::Generic);
        host.acl.clear();
        host.hci.clear();

        // Preserve the rest of a frame already started on the wire.
        host.acl_size = 8;
        assert!(host.send_report(0, &[1; 8]));
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
        assert_eq!(host.acl.len(), 1);
        let mut kept = host.acl.clone();
        let local = L2CAP_HID_INTR_LOCAL_CID;
        let remote = local + 0x10;
        assert!(host.send_report(0, &[2; 16]));
        host.acl_size = 64;
        for (handle, cid) in [(1, L2CAP_HID_CTRL_LOCAL_CID + 0x10), (2, remote)] {
            let mut packet = [0; 32];
            let len = build_l2cap_data(&mut packet, handle, cid, &[3]).unwrap();
            host.try_queue_acl(&packet[..len]).unwrap();
            kept.push_back(host.acl.back().unwrap().clone());
        }
        assert!(host.send_report(0, &[4]));

        let req = [
            L2CAP_DISCONN_REQ,
            0x2a,
            4,
            0,
            local as u8,
            0,
            remote as u8,
            0,
        ];
        host.signal(0, parse_l2cap_signal(&req).unwrap());
        assert!(!host.links[0].as_ref().unwrap().channels.interrupt.ready());
        let response = host.acl.pop_back().unwrap();
        let acl = parse_acl_packet(&response).unwrap();
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        assert_eq!(l2cap.channel_id, L2CAP_CID_SIGNALING);
        assert_eq!(
            parse_l2cap_signal(l2cap.payload).unwrap().code,
            L2CAP_DISCONN_RSP
        );
        assert_eq!(host.acl, kept);
    }

    #[test]
    fn peer_channel_disconnect_queues_response_and_keeps_acl_link() {
        let mut host = configured(ControllerFamily::Generic);
        host.acl.clear();
        host.hci.clear();
        let _ = host.next_event();

        let local_cid = L2CAP_HID_CTRL_LOCAL_CID;
        let remote_cid = local_cid + 0x10;
        let request = [
            L2CAP_DISCONN_REQ,
            0x2a,
            4,
            0,
            local_cid as u8,
            (local_cid >> 8) as u8,
            remote_cid as u8,
            (remote_cid >> 8) as u8,
        ];
        host.signal(0, parse_l2cap_signal(&request).unwrap());

        let packet = match host.next_outgoing(0) {
            Some(Outgoing::Acl(packet)) => packet,
            other => panic!("expected L2CAP disconnection response, got {other:?}"),
        };
        let acl = parse_acl_packet(&packet).unwrap();
        assert_eq!(acl.handle, 1);
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        assert_eq!(l2cap.channel_id, L2CAP_CID_SIGNALING);
        let response = parse_l2cap_signal(l2cap.payload).unwrap();
        assert_eq!(response.code, L2CAP_DISCONN_RSP);
        assert_eq!(response.identifier, 0x2a);
        assert_eq!(
            parse_l2cap_signal_payload(response).unwrap(),
            L2capSignalPayload::DisconnectionResponse {
                dest_cid: local_cid,
                source_cid: remote_cid,
            }
        );
        assert!(host.hci.is_empty());
        assert!(
            host.links[0]
                .as_ref()
                .is_some_and(|link| link.handle == Some(1))
        );
        let link = host.links[0].as_ref().unwrap();
        assert!(!link.ready);
        assert!(!link.channels.control.ready());
        assert!(link.channels.interrupt.ready());
        assert_eq!(
            host.next_event(),
            Some(HidEvent::ChannelDisconnected {
                slot: 0,
                channel: HidChannel::Control,
            })
        );
        assert_eq!(host.next_event(), None);
    }

    #[test]
    fn full_outgoing_queue_still_closes_peer_disconnection_channel() {
        let mut host = configured(ControllerFamily::Generic);
        host.acl.clear();
        host.hci.clear();
        let _ = host.next_event();
        host.acl.resize(QUEUE_LIMIT, alloc::vec![0; 4]);

        let local_cid = L2CAP_HID_CTRL_LOCAL_CID;
        let remote_cid = local_cid + 0x10;
        let request = [
            L2CAP_DISCONN_REQ,
            0x2c,
            4,
            0,
            local_cid as u8,
            (local_cid >> 8) as u8,
            remote_cid as u8,
            (remote_cid >> 8) as u8,
        ];

        host.signal(0, parse_l2cap_signal(&request).unwrap());

        let link = host.links[0]
            .as_ref()
            .expect("queue full must not remove the ACL link");
        assert_eq!(link.handle, Some(1));
        assert!(!link.ready);
        assert!(!link.channels.control.ready());
        assert!(link.channels.interrupt.ready());
        assert_eq!(host.acl.len(), QUEUE_LIMIT);
        assert!(host.hci.is_empty());
        assert_eq!(
            host.next_event(),
            Some(HidEvent::ChannelDisconnected {
                slot: 0,
                channel: HidChannel::Control,
            })
        );
        assert_eq!(host.next_event(), None);
    }

    #[test]
    fn unmatched_peer_channel_disconnect_gets_invalid_cid_reject() {
        let mut host = configured(ControllerFamily::Generic);
        host.acl.clear();
        host.hci.clear();
        let _ = host.next_event();

        let requested_local_cid = 0x0042;
        let request = [
            L2CAP_DISCONN_REQ,
            0x2b,
            4,
            0,
            requested_local_cid as u8,
            (requested_local_cid >> 8) as u8,
            0x52,
            0,
        ];
        host.signal(0, parse_l2cap_signal(&request).unwrap());

        let packet = match host.next_outgoing(0) {
            Some(Outgoing::Acl(packet)) => packet,
            other => panic!("expected invalid-CID command reject, got {other:?}"),
        };
        let acl = parse_acl_packet(&packet).unwrap();
        assert_eq!(acl.handle, 1);
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        assert_eq!(l2cap.channel_id, L2CAP_CID_SIGNALING);
        let reject = parse_l2cap_signal(l2cap.payload).unwrap();
        assert_eq!(reject.code, L2CAP_CMD_REJECT);
        assert_eq!(reject.identifier, 0x2b);
        assert_eq!(
            reject.payload,
            &[L2CAP_INVALID_CID as u8, 0, 0x42, 0, L2CAP_NULL_CID as u8, 0]
        );

        let link = host.links[0].as_ref().unwrap();
        assert_eq!(link.handle, Some(1));
        assert!(link.ready);
        assert!(link.channels.control.ready());
        assert!(link.channels.interrupt.ready());
        assert!(host.hci.is_empty());
        assert_eq!(host.next_event(), None);
    }

    #[test]
    fn inactive_reserved_peer_cid_gets_invalid_cid_reject() {
        let mut host = configured(ControllerFamily::Generic);
        host.acl.clear();
        host.hci.clear();
        let _ = host.next_event();
        let initial_request = [L2CAP_DISCONN_REQ, 0x2b, 4, 0, 0x40, 0, 0x50, 0];
        host.signal(0, parse_l2cap_signal(&initial_request).unwrap());
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
        assert_eq!(
            host.next_event(),
            Some(HidEvent::ChannelDisconnected {
                slot: 0,
                channel: HidChannel::Control,
            })
        );

        let request = [L2CAP_DISCONN_REQ, 0x2c, 4, 0, 0x40, 0, 0x50, 0];
        host.signal(0, parse_l2cap_signal(&request).unwrap());

        let packet = match host.next_outgoing(0) {
            Some(Outgoing::Acl(packet)) => packet,
            other => panic!("expected invalid-CID command reject, got {other:?}"),
        };
        let acl = parse_acl_packet(&packet).unwrap();
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        let reject = parse_l2cap_signal(l2cap.payload).unwrap();
        assert_eq!(reject.code, L2CAP_CMD_REJECT);
        assert_eq!(reject.identifier, 0x2c);
        assert_eq!(reject.payload, &[2, 0, 0x40, 0, 0, 0]);
        assert!(!host.links[0].as_ref().unwrap().channels.control.active);
        assert!(host.links[0].as_ref().unwrap().channels.interrupt.active);
        assert_eq!(host.next_event(), None);
    }

    #[test]
    fn invalid_configuration_cid_rejects_before_flags_or_options() {
        // Feed the production ACL receive path, not the private signal handler.
        for (local, inactive) in [(0x0042u16, false), (L2CAP_HID_CTRL_LOCAL_CID, true)] {
            for (flags, options) in [(0u16, &[][..]), (2, &[0xff][..]), (0, &[0xff][..])] {
                let mut host = configured(ControllerFamily::Generic);
                host.acl.clear();
                host.hci.clear();
                let _ = host.next_event();
                if inactive {
                    let link = host.links[0].as_mut().unwrap();
                    assert!(link.channels.close_local_channel(local));
                    link.ready = false;
                }
                let channels = host.links[0].as_ref().unwrap().channels;
                let ready = host.links[0].as_ref().unwrap().ready;
                let mut signal = alloc::vec![L2CAP_CFG_REQ, 0x2d];
                signal.extend_from_slice(&((4 + options.len()) as u16).to_le_bytes());
                signal.extend_from_slice(&local.to_le_bytes());
                signal.extend_from_slice(&flags.to_le_bytes());
                signal.extend_from_slice(options);
                let mut packet = [0; 64];
                let len = build_l2cap_data(&mut packet, 1, L2CAP_CID_SIGNALING, &signal).unwrap();
                host.receive_acl(&packet[..len]);
                let packet = match host.next_outgoing(0) {
                    Some(Outgoing::Acl(packet)) => packet,
                    other => panic!("expected configuration Invalid CID reject, got {other:?}"),
                };
                let acl = parse_acl_packet(&packet).unwrap();
                assert_eq!(acl.handle, 1);
                let l2cap = parse_l2cap_packet(acl.payload).unwrap();
                assert_eq!(l2cap.channel_id, L2CAP_CID_SIGNALING);
                let reject = parse_l2cap_signal(l2cap.payload).unwrap();
                assert_eq!(reject.code, L2CAP_CMD_REJECT);
                assert_eq!(reject.identifier, 0x2d);
                let [lo, hi] = local.to_le_bytes();
                assert_eq!(reject.payload, &[2, 0, lo, hi, 0, 0]);
                let link = host.links[0].as_ref().unwrap();
                assert_eq!(link.handle, Some(1));
                assert_eq!(link.channels, channels);
                assert_eq!(link.ready, ready);
                assert!(link.control_config.options.is_empty());
                assert!(link.interrupt_config.options.is_empty());
                assert!(host.hci.is_empty());
                assert!(host.acl.is_empty());
                assert_eq!(host.next_event(), None);
            }
        }
    }

    #[test]
    fn echo_request_returns_empty_response_and_keeps_channels() {
        let mut host = configured(ControllerFamily::Generic);
        host.acl.clear();
        host.hci.clear();
        while host.next_event().is_some() {}
        let channels = host.links[0].as_ref().unwrap().channels;
        for (id, payload) in [(0x2a, &[][..]), (0x2b, &[1, 2, 3][..])] {
            let mut signal = alloc::vec![L2CAP_ECHO_REQ, id, payload.len() as u8, 0];
            signal.extend_from_slice(payload);
            let mut packet = [0; 64];
            let len = build_l2cap_data(&mut packet, 1, L2CAP_CID_SIGNALING, &signal).unwrap();
            host.receive_acl(&packet[..len]);
            let reply = host.acl.pop_front().expect("echo response queued");
            assert_eq!(reply, [1, 0x20, 8, 0, 4, 0, 1, 0, L2CAP_ECHO_RSP, id, 0, 0]);
            assert!(host.acl.is_empty());
            assert!(host.hci.is_empty());
            let link = host.links[0].as_ref().unwrap();
            assert_eq!(link.channels, channels);
            assert!(link.ready);
            assert_eq!(host.next_event(), None);
        }
    }

    #[test]
    fn unknown_l2cap_signal_gets_not_understood_command_reject() {
        let mut host = configured(ControllerFamily::Generic);
        host.acl.clear();
        for code in [0x0a, 0x0b, 0x80] {
            host.signal(
                0,
                L2capSignal {
                    code,
                    identifier: 0x2a,
                    payload: &[],
                },
            );

            let packet = host.acl.pop_front().expect("command reject queued");
            let l2cap = parse_l2cap_packet(&packet[4..]).unwrap();
            assert_eq!(l2cap.channel_id, L2CAP_CID_SIGNALING);
            let reject = parse_l2cap_signal(l2cap.payload).unwrap();
            assert_eq!(reject.code, L2CAP_CMD_REJECT);
            assert_eq!(reject.identifier, 0x2a);
            assert_eq!(reject.payload, &[0, 0]);
        }
    }

    fn report(host: &mut HidHost, payload: &[u8]) {
        let mut packet = [0; 256];
        let len = build_l2cap_data(&mut packet, 1, L2CAP_HID_INTR_LOCAL_CID, payload).unwrap();
        host.receive_acl(&packet[..len]);
    }

    fn switch_ack(host: &mut HidHost, subcommand: u8, accepted: bool, data: &[u8]) {
        let mut packet = alloc::vec![0u8; 16 + data.len()];
        packet[0] = 0xa1;
        packet[1] = switch::SWITCH_HID_INPUT_SUBCOMMAND_ACK;
        packet[14] = if accepted { 0x80 } else { 0 };
        packet[15] = subcommand;
        packet[16..].copy_from_slice(data);
        report(host, &packet);
    }

    fn switch_spi_echo(address: u32, data: &[u8]) -> Vec<u8> {
        let mut echo = address.to_le_bytes().to_vec();
        echo.push(data.len() as u8);
        echo.extend_from_slice(data);
        echo
    }

    fn user_calibration_fixture() -> [u8; 22] {
        [
            0xb2, 0xa1, 0xe8, 0xc3, 0x44, 0xd0, 0x47, 0x83, 0x84, 0x03, 0x32, 0xb2, 0xa1, 0xd0,
            0x47, 0x83, 0x84, 0x03, 0x32, 0xe8, 0xc3, 0x44,
        ]
    }

    fn factory_calibration_fixture() -> [u8; 18] {
        [
            0xe8, 0xc3, 0x44, 0xd0, 0x47, 0x83, 0x84, 0x03, 0x32, 0xd0, 0x47, 0x83, 0x84, 0x03,
            0x32, 0xe8, 0xc3, 0x44,
        ]
    }
    #[test]
    fn output_data_uses_interrupt_channel_for_switch_and_xbox() {
        for family in [
            ControllerFamily::SwitchPro,
            ControllerFamily::Xbox,
            ControllerFamily::WiiRemote,
        ] {
            let mut host = configured(family);
            host.acl.clear();
            assert!(host.send_report(0, &[1, 2, 3]));
            let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
                panic!()
            };
            let acl = parse_acl_packet(&packet).unwrap();
            let l2cap = parse_l2cap_packet(acl.payload).unwrap();
            assert_eq!(l2cap.channel_id, L2CAP_HID_INTR_LOCAL_CID + 0x10);
            assert_eq!(l2cap.payload, &[0xa2, 1, 2, 3]);
        }
    }
    #[test]
    fn configuration_error_preserves_opcode_status_and_failed_stage() {
        let mut host = HidHost::new();
        host.start();
        host.next_outgoing(0);
        complete(&mut host, HciOpcode::RESET, &[]);
        host.next_outgoing(0);
        complete(&mut host, HciOpcode::new(4, 5), &[64, 0, 0, 8, 0, 0, 0]);
        let opcode = HciOpcode::new(3, 0x24);
        assert_eq!(
            host.next_outgoing(0),
            Some(Outgoing::Hci {
                opcode,
                params: alloc::vec![0, 0x1f, 0]
            })
        );
        let mut event = alloc::vec![0x0e, 4, 1];
        event.extend_from_slice(&opcode.raw().to_le_bytes());
        event.push(0x12);
        host.receive_event(&event, 0);
        let diagnostic = host.diagnostics();
        assert_eq!(diagnostic.stage, HostStage::Failed);
        assert_eq!(diagnostic.failed_stage, Some(HostStage::Configure));
        assert_eq!(diagnostic.failed_opcode, Some(opcode));
        assert_eq!(diagnostic.hci_status, Some(0x12));
    }

    #[test]
    fn unsolicited_configuration_responses_leave_channel_unchanged() {
        for (flags, result) in [(0u16, 0u16), (2, 0), (0, L2CAP_CFG_UNKNOWN), (1, 0)] {
            let mut host = configured(ControllerFamily::Generic);
            host.acl.clear();
            host.events.clear();
            let link = host.links[0].as_mut().unwrap();
            link.channels.control.local_configured = false;
            let before = link.channels;
            let mut signal = [L2CAP_CFG_RSP, 0x7f, 6, 0, 0x50, 0, 0, 0, 0, 0];
            signal[6..8].copy_from_slice(&flags.to_le_bytes());
            signal[8..10].copy_from_slice(&result.to_le_bytes());
            let mut packet = [0; 64];
            let len = build_l2cap_data(&mut packet, 1, L2CAP_CID_SIGNALING, &signal).unwrap();
            host.receive_acl(&packet[..len]);
            assert_eq!(
                host.links[0].as_ref().map(|link| link.channels),
                Some(before)
            );
            assert!(host.acl.is_empty());
            assert!(host.events.is_empty());
        }
    }

    #[test]
    fn response_identifiers_match_live_requests_and_consume_final_responses() {
        let mut host = ready();
        let slot = host.allocate(BluetoothAddress::new([1; 6]), 0).unwrap();
        host.links[slot].as_mut().unwrap().handle = Some(1);
        host.connect_channel(slot, L2CAP_PSM_HID_CTRL, 0x40);
        let Some(Outgoing::Acl(request)) = host.next_outgoing(0) else {
            panic!()
        };
        let id = request[9];
        let mut packet = [0; 64];
        // Wrong ID, wrong CID and wrong response class must not consume the request.
        for (response_id, cid, result) in [(id + 1, 0x40, 2), (id, 0x41, 0)] {
            let n = build_l2cap_connection_response(&mut packet, 1, response_id, 0x50, cid, result)
                .unwrap();
            host.receive_acl(&packet[..n]);
            assert!(
                !host.links[slot]
                    .as_ref()
                    .unwrap()
                    .channels
                    .control
                    .connected
            );
            assert_eq!(
                host.links[slot]
                    .as_ref()
                    .unwrap()
                    .control_config
                    .connection_request,
                Some(id)
            );
            assert!(host.acl.is_empty());
        }
        let n = build_l2cap_configuration_response(&mut packet, 1, id, 0x50, 0).unwrap();
        host.receive_acl(&packet[..n]);
        assert_eq!(
            host.links[slot]
                .as_ref()
                .unwrap()
                .control_config
                .connection_request,
            Some(id)
        );
        // Pending is nonterminal. Success consumes the connection request.
        let n = build_l2cap_connection_response(&mut packet, 1, id, 0, 0x40, L2CAP_CONN_PENDING)
            .unwrap();
        host.receive_acl(&packet[..n]);
        assert_eq!(
            host.links[slot]
                .as_ref()
                .unwrap()
                .control_config
                .connection_request,
            Some(id)
        );
        let n = build_l2cap_connection_response(&mut packet, 1, id, 0x50, 0x40, 0).unwrap();
        host.receive_acl(&packet[..n]);
        let Some(Outgoing::Acl(config)) = host.next_outgoing(0) else {
            panic!()
        };
        let config_id = config[9];
        assert_eq!(
            host.links[slot]
                .as_ref()
                .unwrap()
                .control_config
                .connection_request,
            None
        );
        assert_eq!(
            host.links[slot]
                .as_ref()
                .unwrap()
                .control_config
                .configuration_request,
            Some(config_id)
        );
        // Duplicate connection response must not generate a second request.
        host.receive_acl(&packet[..n]);
        assert!(host.acl.is_empty());
        for (response_id, cid, result) in [(id, 0x50, 0), (config_id, 0x51, L2CAP_CFG_UNKNOWN)] {
            let n = build_l2cap_configuration_response(&mut packet, 1, response_id, cid, result)
                .unwrap();
            host.receive_acl(&packet[..n]);
            assert!(
                !host.links[slot]
                    .as_ref()
                    .unwrap()
                    .channels
                    .control
                    .local_configured
            );
            assert_eq!(
                host.links[slot]
                    .as_ref()
                    .unwrap()
                    .control_config
                    .configuration_request,
                Some(config_id)
            );
            assert!(host.acl.is_empty());
        }
        let n = build_l2cap_configuration_response(&mut packet, 1, config_id, 0x50, 0).unwrap();
        host.receive_acl(&packet[..n]);
        assert!(
            host.links[slot]
                .as_ref()
                .unwrap()
                .channels
                .control
                .local_configured
        );
        assert_eq!(
            host.links[slot]
                .as_ref()
                .unwrap()
                .control_config
                .configuration_request,
            None
        );
        let n =
            build_l2cap_configuration_response(&mut packet, 1, config_id, 0x50, L2CAP_CFG_UNKNOWN)
                .unwrap();
        host.receive_acl(&packet[..n]);
        assert!(
            host.links[slot]
                .as_ref()
                .unwrap()
                .channels
                .control
                .local_configured
        );
        assert!(host.acl.is_empty());
        assert!(host.events.is_empty());
    }

    #[test]
    fn configuration_response_matches_the_requesters_cid_and_live_identifier() {
        let mut host = configured(ControllerFamily::Generic);
        let link = host.links[0].as_mut().unwrap();
        link.channels.control.local_configured = false;
        link.channels.interrupt.local_configured = false;
        host.request_configuration(0, 0x40);
        host.request_configuration(0, 0x41);
        let link = host.links[0].as_ref().unwrap();
        let control = link.control_config.configuration_request.unwrap();
        let interrupt = link.interrupt_config.configuration_request.unwrap();
        let mut packet = [0; 64];
        for (handle, id, cid) in [(2, control, 0x40), (1, control, 0x41), (1, interrupt, 0x40)] {
            let n = build_l2cap_configuration_response(&mut packet, handle, id, cid, 0).unwrap();
            host.receive_acl(&packet[..n]);
            let link = host.links[0].as_ref().unwrap();
            assert_eq!(link.control_config.configuration_request, Some(control));
            assert_eq!(link.interrupt_config.configuration_request, Some(interrupt));
        }
        let n = build_l2cap_configuration_response(&mut packet, 1, control, 0x40, 0).unwrap();
        host.receive_acl(&packet[..n]);
        let link = host.links[0].as_ref().unwrap();
        assert!(link.channels.control.local_configured);
        assert_eq!(link.control_config.configuration_request, None);
        assert!(!link.channels.interrupt.local_configured);
        assert_eq!(link.interrupt_config.configuration_request, Some(interrupt));
    }

    #[test]
    fn signalling_identifier_wrap_skips_outstanding_requests() {
        let mut host = configured(ControllerFamily::Generic);
        let link = host.links[0].as_mut().unwrap();
        link.control_config.connection_request = Some(255);
        link.interrupt_config.configuration_request = Some(1);
        host.signal_id = 254;
        assert_eq!(host.next_id(), 2);
        assert_eq!(host.next_id(), 3);
    }

    #[test]
    fn configuration_reply_queue_failure_does_not_access_removed_link() {
        let mut host = configured(ControllerFamily::Generic);
        host.events.clear();
        host.acl.resize(QUEUE_LIMIT, alloc::vec![1, 0, 0, 0]);
        let mut packet = [0; 64];
        let n = build_l2cap_configuration_request(&mut packet, 1, 4, 0x40).unwrap();
        host.receive_acl(&packet[..n]);
        assert!(host.links[0].is_none());
        assert_eq!(host.diagnostics().failure, Some(Failure::QueueFull));
    }

    #[test]
    fn connection_reply_queue_failure_does_not_access_removed_link() {
        let mut host = ready();
        let slot = host.allocate(BluetoothAddress::new([1; 6]), 0).unwrap();
        host.links[slot].as_mut().unwrap().handle = Some(1);
        host.acl.resize(QUEUE_LIMIT, alloc::vec![1, 0, 0, 0]);
        let mut packet = [0; 64];
        let n =
            build_l2cap_connection_request(&mut packet, 1, 4, L2CAP_PSM_HID_CTRL, 0x50).unwrap();
        host.receive_acl(&packet[..n]);
        assert!(host.links[slot].is_none());
        assert_eq!(host.diagnostics().failure, Some(Failure::QueueFull));
    }

    #[test]
    fn hid_waits_for_final_control_configuration_before_interrupt_open() {
        let mut host = configured(ControllerFamily::Generic);
        host.acl.clear();
        let link = host.links[0].as_mut().unwrap();
        link.ready = false;
        link.channels.control.local_configured = false;
        link.channels.interrupt =
            L2capHidChannelState::new(L2CAP_PSM_HID_INTR, L2CAP_HID_INTR_LOCAL_CID);
        host.request_configuration(0, L2CAP_HID_CTRL_LOCAL_CID);
        let id = host.links[0]
            .as_ref()
            .unwrap()
            .control_config
            .configuration_request
            .unwrap();
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));

        // The peer still has configuration response options to send.
        let continuation = [L2CAP_CFG_RSP, id, 6, 0, 0x50, 0, 1, 0, 0, 0];
        let mut packet = [0; 64];
        let len = build_l2cap_data(&mut packet, 1, L2CAP_CID_SIGNALING, &continuation).unwrap();
        host.receive_acl(&packet[..len]);

        let link = host.links[0].as_ref().unwrap();
        assert!(
            !link.channels.interrupt.active,
            "interrupt channel opened while control configuration was still continued"
        );
    }

    #[test]
    fn hid_unmatched_remote_cid_does_not_close_control_channel() {
        let mut host = configured(ControllerFamily::Generic);
        let link = host.links[0].as_ref().unwrap();
        assert!(link.ready && link.channels.control.ready());
        let local = link.channels.control.local_cid;
        let stale_peer_cid = link.channels.control.remote_cid + 1;
        let mut request = alloc::vec![L2CAP_DISCONN_REQ, 12, 4, 0];
        request.extend_from_slice(&local.to_le_bytes());
        request.extend_from_slice(&stale_peer_cid.to_le_bytes());
        host.signal(0, parse_l2cap_signal(&request).unwrap());
        assert!(
            host.links[0].as_ref().unwrap().channels.control.ready(),
            "a stale remote CID still closed the live local controller channel"
        );
    }

    #[test]
    fn hid_repeated_control_open_keeps_existing_configuration() {
        let mut host = configured(ControllerFamily::Generic);
        let link = host.links[0].as_ref().unwrap();
        assert!(link.ready && link.channels.control.ready());
        let remote = link.channels.control.remote_cid;
        let mut request = alloc::vec![L2CAP_CONN_REQ, 12, 4, 0];
        request.extend_from_slice(&L2CAP_PSM_HID_CTRL.to_le_bytes());
        request.extend_from_slice(&remote.to_le_bytes());

        host.signal(0, parse_l2cap_signal(&request).unwrap());
        let link = host.links[0].as_ref().unwrap();
        assert!(
            link.channels.control.ready() && link.control_config.configuration_request.is_none(),
            "a repeated open restarted configuration while the link still advertised input ready"
        );
        let Some(Outgoing::Acl(response)) = host.next_outgoing(0) else {
            panic!("missing repeat-open response");
        };
        let l2cap = parse_l2cap_packet(parse_acl_packet(&response).unwrap().payload).unwrap();
        let reply = parse_l2cap_signal(l2cap.payload).unwrap();
        assert!(matches!(
            parse_l2cap_signal_payload(reply).unwrap(),
            L2capSignalPayload::ConnectionResponse {
                dest_cid: L2CAP_HID_CTRL_LOCAL_CID,
                result: L2CAP_CONN_SUCCESS,
                ..
            }
        ));
        assert!(
            host.next_outgoing(0).is_none(),
            "repeat queued a new configuration"
        );

        request[1] += 1;
        request[6..8].copy_from_slice(&(remote + 2).to_le_bytes());
        host.signal(0, parse_l2cap_signal(&request).unwrap());
        let Some(Outgoing::Acl(response)) = host.next_outgoing(0) else {
            panic!("missing response to a different peer endpoint");
        };
        let l2cap = parse_l2cap_packet(parse_acl_packet(&response).unwrap().payload).unwrap();
        let reply = parse_l2cap_signal(l2cap.payload).unwrap();
        assert!(matches!(
            parse_l2cap_signal_payload(reply).unwrap(),
            L2capSignalPayload::ConnectionResponse {
                result: L2CAP_CONN_NO_RESOURCES,
                ..
            }
        ));
        assert_eq!(
            host.links[0].as_ref().unwrap().channels.control.remote_cid,
            remote
        );
        assert!(host.next_outgoing(0).is_none());
    }

    #[test]
    fn continued_configuration_response_sends_empty_request() {
        let mut host = configured(ControllerFamily::WiiRemote);
        host.acl.clear();
        host.links[0]
            .as_mut()
            .unwrap()
            .channels
            .control
            .local_configured = false;

        host.request_configuration(0, 0x40);
        let id = host.links[0]
            .as_ref()
            .unwrap()
            .control_config
            .configuration_request
            .unwrap();
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
        let response = [L2CAP_CFG_RSP, id, 6, 0, 0x50, 0, 1, 0, 0, 0];
        host.signal(0, parse_l2cap_signal(&response).unwrap());

        assert!(
            !host.links[0]
                .as_ref()
                .unwrap()
                .channels
                .control
                .local_configured
        );
        let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
            panic!("expected the continuation configuration request");
        };
        let acl = parse_acl_packet(&packet).unwrap();
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        let signal = parse_l2cap_signal(l2cap.payload).unwrap();
        assert_eq!(signal.code, L2CAP_CFG_REQ);
        assert_eq!(
            parse_l2cap_signal_payload(signal).unwrap(),
            L2capSignalPayload::ConfigurationRequest {
                dest_cid: 0x0050,
                flags: 0,
                options: &[],
            }
        );

        let final_response = [L2CAP_CFG_RSP, signal.identifier, 6, 0, 0x50, 0, 0, 0, 0, 0];
        host.signal(0, parse_l2cap_signal(&final_response).unwrap());
        assert!(
            host.links[0]
                .as_ref()
                .unwrap()
                .channels
                .control
                .local_configured
        );
    }

    #[test]
    fn simple_pairing_is_enabled_only_when_adapter_supports_it() {
        let mut host = HidHost::new();
        host.diagnostic.stage = HostStage::Features;
        host.queue_hci(HciOpcode::new(4, 3), &[]);
        host.next_outgoing(0);
        complete(&mut host, HciOpcode::new(4, 3), &[0, 0, 0, 0, 0, 0, 8, 0]);
        assert!(!host.diagnostics().simple_pairing);
        assert_eq!(
            next_hci(&mut host),
            (
                HciOpcode::new(3, 1),
                alloc::vec![0xff, 0xff, 0xff, 0xff, 0xff, 0x1f, 0x25, 0]
            )
        );
        complete(&mut host, HciOpcode::new(3, 1), &[]);
        assert!(!host.diagnostics().simple_pairing);
        assert_eq!(
            host.next_outgoing(0),
            Some(Outgoing::Hci {
                opcode: HciOpcode::new(3, 0x56),
                params: alloc::vec![1]
            })
        );
        complete(&mut host, HciOpcode::new(3, 0x56), &[]);
        assert!(host.diagnostics().simple_pairing);
        for (opcode, params) in [
            (HciOpcode::new(3, 0x45), &[1][..]),
            (HciOpcode::new(3, 0x47), &[1][..]),
            (HciOpcode::new(3, 0x43), &[1][..]),
            (HciOpcode::new(3, 0x24), &[0x04, 0x02, 0x40][..]),
            (HciOpcode::new(3, 0x18), &[0, 0x20][..]),
        ] {
            assert_eq!(next_hci(&mut host), (opcode, params.to_vec()));
            complete(&mut host, opcode, &[]);
        }
        assert_eq!(host.diagnostics().stage, HostStage::StoredKeys);
    }

    #[test]
    fn adapter_patch_command_failure_stops_host_initialization() {
        let mut host = awaiting_patch_start();
        let opcode = HciOpcode::new(0x3f, 0x4f);
        assert_eq!(next_hci(&mut host).0, opcode);
        complete_with_status(&mut host, opcode, 0x0c);
        let diagnostics = host.diagnostics();
        assert_eq!(diagnostics.stage, HostStage::Failed);
        assert_eq!(diagnostics.failed_stage, Some(HostStage::AdapterPatch));
        assert_eq!(diagnostics.failed_opcode, Some(opcode));
        assert_eq!(diagnostics.hci_status, Some(0x0c));
        assert_eq!(diagnostics.failure, Some(Failure::Protocol));
        assert!(host.next_outgoing(0).is_none());
    }

    #[test]
    fn malformed_stored_key_completion_does_not_start_adapter_patch() {
        let mut host = HidHost::new();
        host.diagnostic.stage = HostStage::StoredKeys;
        host.command = Some(PendingCommand {
            opcode: HciOpcode::new(3, 0x0d),
            deadline: COMMAND_TIMEOUT_MS,
            connection_handle: None,
            stored_key_address: None,
            peer_address: None,
        });
        complete(&mut host, HciOpcode::new(3, 0x0d), &[]);
        assert_eq!(host.diagnostics().stage, HostStage::Failed);
        assert_eq!(host.diagnostics().failed_stage, Some(HostStage::StoredKeys));
        assert!(host.next_outgoing(0).is_none());
    }

    #[test]
    fn adapter_patch_requires_command_complete_not_command_status() {
        let mut host = awaiting_patch_start();
        let opcode = HciOpcode::new(0x3f, 0x4f);
        assert_eq!(next_hci(&mut host).0, opcode);
        command_status(&mut host, opcode, 0);
        assert_eq!(host.diagnostics().stage, HostStage::Failed);
        assert_eq!(
            host.diagnostics().failed_stage,
            Some(HostStage::AdapterPatch)
        );
        assert_eq!(host.diagnostics().failure, Some(Failure::Protocol));
        assert!(host.next_outgoing(0).is_none());
    }

    #[test]
    fn ssp_rejects_unknown_confirmation_and_advertises_headless_dedicated_bonding() {
        let mut host = ready();
        host.diagnostic.simple_pairing = true;
        host.receive_event(&[0x33, 10, 1, 2, 3, 4, 5, 6, 0, 0, 0, 0], 0);
        assert_eq!(
            host.next_outgoing(0),
            Some(Outgoing::Hci {
                opcode: HciOpcode::new(1, 0x2d),
                params: alloc::vec![1, 2, 3, 4, 5, 6]
            })
        );
        host.command = None;
        let slot = host
            .allocate(BluetoothAddress::new([1, 2, 3, 4, 5, 6]), 0)
            .unwrap();
        host.links[slot].as_mut().unwrap().handle = Some(1);
        host.receive_event(&[0x31, 6, 1, 2, 3, 4, 5, 6], 0);
        assert_eq!(
            host.next_outgoing(0),
            Some(Outgoing::Hci {
                opcode: HciOpcode::new(1, 0x2b),
                params: alloc::vec![1, 2, 3, 4, 5, 6, 3, 0, 2]
            })
        );
    }
    #[test]
    fn link_key_notification_updates_the_cached_key() {
        let mut host = ready();
        let address = BluetoothAddress::new([1; 6]);
        host.keys[2] = Some(StoredLinkKey {
            address,
            key: [1; 16],
            origin: LinkKeyOrigin::Guest,
        });
        let slot = host.allocate(address, 0).unwrap();
        host.links[slot].as_mut().unwrap().guest_pairing = true;
        let mut event = alloc::vec![0x18, 23];
        event.extend_from_slice(&address.bytes);
        event.extend_from_slice(&[2; 16]);
        event.push(4);
        host.receive_event(&event, 0);
        assert_eq!(
            host.keys[2],
            Some(StoredLinkKey {
                address,
                key: [2; 16],
                origin: LinkKeyOrigin::Guest,
            })
        );
        assert!(host.keys[0].is_none());
        assert!(host.next_event().is_none());
        assert!(host.hci.is_empty());
    }
    #[test]
    fn normal_pairing_writes_registered_key_without_guest_config_event() {
        let mut host = ready();
        let address = BluetoothAddress::new([2; 6]);
        host.allocate(address, 0).unwrap();
        let mut event = alloc::vec![0x18, 23];
        event.extend_from_slice(&address.bytes);
        event.extend_from_slice(&[3; 16]);
        event.push(4);

        host.receive_event(&event, 0);

        assert_eq!(
            host.keys
                .iter()
                .flatten()
                .find(|key| key.address == address),
            Some(&StoredLinkKey {
                address,
                key: [3; 16],
                origin: LinkKeyOrigin::Registered,
            })
        );
        assert_eq!(
            next_hci(&mut host),
            (
                HciOpcode::new(3, 0x11),
                alloc::vec![
                    1, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3
                ]
            )
        );
        assert!(host.next_event().is_none());
    }
    #[test]
    fn guest_search_clears_guest_key_cache_and_preserves_registered_keys() {
        let mut host = ready();
        let guest_address = BluetoothAddress::new([3; 6]);
        let registered_address = BluetoothAddress::new([4; 6]);
        host.load_guest_link_key(guest_address, [5; 16]);
        host.load_link_key(registered_address, [6; 16]);
        host.clear_guest_link_keys();
        assert!(
            host.keys
                .iter()
                .flatten()
                .all(|key| key.address != guest_address)
        );
        assert!(
            host.keys
                .iter()
                .flatten()
                .any(|key| key.address == registered_address)
        );
        host.load_guest_link_key(guest_address, [5; 16]);
        assert!(host.search_wii_guest(1));
        assert!(host.next_event().is_none());
        assert_eq!(next_hci(&mut host).0, HciOpcode::PERIODIC_INQUIRY);
        complete(&mut host, HciOpcode::PERIODIC_INQUIRY, &[]);

        let mut request = alloc::vec![0x17, 6];
        request.extend_from_slice(&guest_address.bytes);
        host.receive_event(&request, 2);
        assert_eq!(
            next_hci(&mut host),
            (
                HciOpcode::LINK_KEY_REQUEST_NEG_REPLY,
                guest_address.bytes.to_vec()
            )
        );
        complete(&mut host, HciOpcode::LINK_KEY_REQUEST_NEG_REPLY, &[]);

        request[2..].copy_from_slice(&registered_address.bytes);
        host.receive_event(&request, 3);
        let mut expected = registered_address.bytes.to_vec();
        expected.extend_from_slice(&[6; 16]);
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::LINK_KEY_REQUEST_REPLY, expected)
        );
    }
    #[test]
    fn event_backpressure_retains_events_until_the_consumer_makes_space() {
        let mut host = HidHost::new();
        for value in 0..QUEUE_LIMIT {
            assert!(host.has_event_capacity());
            host.emit(HidEvent::Report {
                slot: 0,
                data: alloc::vec![0x30, value as u8],
            });
        }
        assert!(!host.has_event_capacity());
        assert_eq!(
            host.next_event(),
            Some(HidEvent::Report {
                slot: 0,
                data: alloc::vec![0x30, 0],
            })
        );
        assert!(host.has_event_capacity());
        for value in 1..QUEUE_LIMIT {
            assert_eq!(
                host.next_event(),
                Some(HidEvent::Report {
                    slot: 0,
                    data: alloc::vec![0x30, value as u8],
                })
            );
        }
        assert!(host.next_event().is_none());
        assert_eq!(host.diagnostics().failure, None);
    }

    #[test]
    fn acl_connection_failure_preserves_all_events_when_queue_has_one_slot() {
        let mut host = configured(ControllerFamily::Generic);
        host.next_event(); // discard the initial Connected event
        for value in 0..(QUEUE_LIMIT - 1) {
            host.emit(HidEvent::Report {
                slot: 4,
                data: alloc::vec![0x30, value as u8],
            });
        }

        host.connect_channel(0, L2CAP_PSM_HID_CTRL, L2CAP_HID_CTRL_LOCAL_CID);
        let id = host.links[0]
            .as_ref()
            .unwrap()
            .control_config
            .connection_request
            .unwrap();
        let mut packet = [0; 64];
        let used =
            build_l2cap_connection_response(&mut packet, 1, id, 0, L2CAP_HID_CTRL_LOCAL_CID, 2)
                .unwrap();
        host.receive_acl(&packet[..used]);

        assert_eq!(host.events.len(), QUEUE_LIMIT + 1);
        assert!(matches!(
            host.events[QUEUE_LIMIT - 1],
            HidEvent::Disconnected { slot: 0, .. }
        ));
        assert!(!host.has_event_capacity());

        for value in 0..(QUEUE_LIMIT - 1) {
            assert!(matches!(
                host.next_event(),
                Some(HidEvent::Report { slot: 4, data }) if data == [0x30, value as u8]
            ));
        }
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Disconnected { slot: 0, .. })
        ));
        assert_eq!(
            host.next_event(),
            Some(HidEvent::Failed {
                slot: Some(0),
                failure: Failure::Channel,
            })
        );
    }

    #[test]
    fn peek_event_preserves_event_until_processing_succeeds() {
        let mut host = HidHost::new();
        let event = HidEvent::Failed {
            slot: None,
            failure: Failure::Protocol,
        };
        host.emit(event.clone());

        assert_eq!(host.peek_event(), Some(event.clone()));
        assert_eq!(host.peek_event(), Some(event.clone()));
        assert_eq!(host.next_event(), Some(event));
        assert!(host.peek_event().is_none());
    }
    #[test]
    fn host_reset_keeps_guest_keys_in_volatile_cache() {
        let mut host = HidHost::new();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.load_guest_link_key(address, [9; 16]);
        host.reset_preserving_keys();

        assert!(host.next_event().is_none());
        host.diagnostic.stage = HostStage::Ready;
        let mut request = alloc::vec![0x17, 6];
        request.extend_from_slice(&address.bytes);
        host.receive_event(&request, 0);
        let mut expected = address.bytes.to_vec();
        expected.extend_from_slice(&[9; 16]);
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::LINK_KEY_REQUEST_REPLY, expected)
        );
    }
    #[test]
    fn foreign_command_status_does_not_fail_startup() {
        let mut host = HidHost::new();
        host.start();
        host.next_outgoing(0);
        host.receive_event(&[0x0f, 4, 0x12, 1, 0xff, 0xff], 0);
        assert_eq!(host.diagnostics().stage, HostStage::Reset);
        complete(&mut host, HciOpcode::RESET, &[]);
        assert_eq!(host.diagnostics().stage, HostStage::BufferSize);
    }
    #[test]
    fn reset_transport_services_waiting_completion_at_deadline() {
        let mut host = HidHost::new();
        host.start();
        assert_eq!(next_hci(&mut host).0, HciOpcode::RESET);

        host.service_transport(COMMAND_TIMEOUT_MS, |host| {
            host.receive_event(&[0x0e, 4, 1, 0x03, 0x0c, 0], COMMAND_TIMEOUT_MS);
        });

        assert_eq!(host.diagnostics().stage, HostStage::BufferSize);
        assert_eq!(host.diagnostics().failure, None);
    }

    #[test]
    fn reset_transport_missing_completion_times_out_at_deadline() {
        let mut host = HidHost::new();
        host.start();
        assert_eq!(next_hci(&mut host).0, HciOpcode::RESET);
        host.service_transport(COMMAND_TIMEOUT_MS, |_| {});
        assert_eq!(host.diagnostics().failure, Some(Failure::Timeout));
        assert_eq!(host.diagnostics().failed_opcode, Some(HciOpcode::RESET));
    }

    #[test]
    fn reset_transport_success_status_does_not_replace_complete() {
        let mut host = HidHost::new();
        host.start();
        assert_eq!(next_hci(&mut host).0, HciOpcode::RESET);
        command_status(&mut host, HciOpcode::RESET, 0);
        assert_eq!(host.diagnostics().stage, HostStage::Reset);
        complete(&mut host, HciOpcode::RESET, &[]);
        assert_eq!(host.diagnostics().stage, HostStage::BufferSize);
    }

    #[test]
    fn reset_transport_success_status_preserves_deadline() {
        let mut host = HidHost::new();
        host.start();
        assert_eq!(next_hci(&mut host).0, HciOpcode::RESET);
        command_status(&mut host, HciOpcode::RESET, 0);
        host.tick(COMMAND_TIMEOUT_MS);
        assert_eq!(host.diagnostics().failure, Some(Failure::Timeout));
        assert_eq!(host.diagnostics().failed_opcode, Some(HciOpcode::RESET));
    }

    #[test]
    fn startup_timeout_is_terminal_and_idempotent_start_does_not_duplicate_reset() {
        let mut host = HidHost::new();
        host.start();
        host.start();
        assert!(host.next_outgoing(0).is_some());
        assert_eq!(host.next_outgoing(0), None);
        host.tick(COMMAND_TIMEOUT_MS);
        assert_eq!(host.diagnostics().failure, Some(Failure::Timeout));
        assert_eq!(host.diagnostics().stage, HostStage::Failed);
        assert_eq!(host.diagnostics().failed_opcode, Some(HciOpcode::RESET));
        assert_eq!(host.diagnostics().hci_status, None);
    }
    #[test]
    fn six_byte_scan_completion_is_valid() {
        let _ = ready();
    }
    #[test]
    fn controller_allocator_uses_all_six_wpad_slots() {
        let mut host = HidHost::new();
        let slots = (0..HID_SLOTS)
            .map(|address| {
                host.allocate(BluetoothAddress::new([address as u8 + 1; 6]), 0)
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(slots, [0, 1, 2, 3, 4, 5]);
        assert_eq!(host.allocate(BluetoothAddress::new([7; 6]), 0), None);
    }
    #[test]
    fn switch_ready_waits_for_calibration_and_exposes_user_axes() {
        let mut host = configured(ControllerFamily::SwitchPro);
        assert_eq!(host.next_event(), None);
        let Some(Outgoing::Acl(low_power)) = host.next_outgoing(0) else {
            panic!("missing low-power request");
        };
        assert_eq!(
            &low_power[8..],
            &[0xa2, 1, 0, 0, 1, 64, 64, 0, 1, 64, 64, 8, 0]
        );
        switch_ack(&mut host, switch::SWITCH_SUBCMD_LOW_POWER_MODE, true, &[]);
        let Some(Outgoing::Acl(report_mode)) = host.next_outgoing(0) else {
            panic!("missing report-mode request");
        };
        assert_eq!(
            &report_mode[8..],
            &[0xa2, 1, 1, 0, 1, 64, 64, 0, 1, 64, 64, 3, 48]
        );
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SET_REPORT_MODE, true, &[]);
        let Some(Outgoing::Acl(user_read)) = host.next_outgoing(0) else {
            panic!("missing user calibration read");
        };
        assert_eq!(
            &user_read[8..],
            &[
                0xa2, 1, 2, 0, 1, 64, 64, 0, 1, 64, 64, 16, 16, 128, 0, 0, 22
            ]
        );
        let user = user_calibration_fixture();
        let echo = switch_spi_echo(switch::SWITCH_USER_CALIBRATION_ADDRESS, &user);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SPI_FLASH_READ, true, &echo);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected {
                family: ControllerFamily::SwitchPro,
                ..
            })
        ));
        assert_eq!(host.next_event(), None);
        let calibration = host.switch_calibration(0).unwrap();
        let left = calibration.left.unwrap();
        assert_eq!((left.x.min, left.x.center, left.x.max), (1100, 2000, 3000));
        assert_eq!(left.source, switch::SwitchCalibrationSource::User);
        let handle = host.links[0].as_ref().unwrap().handle.unwrap();
        assert!(!host.set_switch_player_lights(0, handle ^ 1, 0x40));
        host.receive_event(&[0x13, 5, 1, 1, 0, 3, 0], 0); // completed setup ACLs
        // The cosmetic request comes after Connected and uses the same
        // packet counter as lights. Interleaved input is tested below.
        assert_eq!(
            trace8_last_output(&mut host)[11],
            switch::SWITCH_SUBCMD_DEVICE_INFO
        );
        for (counter, mask) in [(4, 0x40), (5, 0x04)] {
            assert!(host.set_switch_player_lights(0, handle, mask));
            let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
                panic!("missing locator output");
            };
            let acl = parse_acl_packet(&packet).unwrap();
            let l2cap = parse_l2cap_packet(acl.payload).unwrap();
            assert_eq!(l2cap.channel_id, L2CAP_HID_INTR_LOCAL_CID + 0x10);
            assert_eq!(
                l2cap.payload,
                &[0xa2, 0x01, counter, 0, 1, 64, 64, 0, 1, 64, 64, 0x30, mask]
            );
            switch_ack(
                &mut host,
                switch::SWITCH_SUBCMD_SET_PLAYER_LIGHTS,
                true,
                &[],
            );
        }
        assert!(!host.set_switch_locator(0, handle ^ 1, 0x40, true));
        assert!(host.set_switch_locator(0, handle, 0x40, true));
        assert!(host.set_switch_locator(0, handle, 0x04, false));
        for expected in [
            [0xa2, 1, 6, 0, 1, 64, 64, 0, 1, 64, 64, 0x48, 1],
            [
                0xa2, 1, 7, 0x80, 0x65, 0x40, 0x59, 0x80, 0x65, 0x40, 0x59, 0x30, 0x40,
            ],
            [0xa2, 1, 8, 0, 1, 64, 64, 0, 1, 64, 64, 0x30, 4],
        ] {
            let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
                panic!("missing Switch rumble start or stop");
            };
            let acl = parse_acl_packet(&packet).unwrap();
            let l2cap = parse_l2cap_packet(acl.payload).unwrap();
            assert_eq!(l2cap.channel_id, L2CAP_HID_INTR_LOCAL_CID + 0x10);
            assert_eq!(l2cap.payload, expected);
        }
        report(&mut host, &[0xa1, 0x30, 1, 2, 3]);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Report { data, .. }) if data == [0x30, 1, 2, 3]
        ));
    }

    #[test]
    fn switch_color_lookup_is_optional_read_only_and_scoped_to_the_live_link() {
        let mut host = trace8_joycon_ready_channels();
        assert_eq!(trace8_last_output(&mut host)[11], 0x02);
        switch_ack(&mut host, 0x02, true, &[3, 1, 2, 0, 1, 2, 3, 4, 5, 6, 0, 1]);
        for (subcommand, data) in [(0x08, &[][..]), (0x01, &[][..]), (0x03, &[][..])] {
            assert_eq!(trace8_last_output(&mut host)[11], subcommand);
            switch_ack(&mut host, subcommand, true, data);
        }
        assert_eq!(trace8_last_output(&mut host)[11], 0x10);
        let calibration = switch_spi_echo(
            switch::SWITCH_USER_CALIBRATION_ADDRESS,
            &user_calibration_fixture(),
        );
        switch_ack(&mut host, 0x10, true, &calibration);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected { .. })
        ));
        assert_eq!(
            host.switch_colors(0, 1, BluetoothAddress::new([6, 5, 4, 3, 2, 1])),
            None
        );
        assert_eq!(
            &trace8_last_output(&mut host)[11..],
            &[0x10, 0x50, 0x60, 0, 0, 6]
        );
        report(&mut host, &[0xa1, 0x30, 1, 2, 3]);
        assert!(matches!(host.next_event(), Some(HidEvent::Report { .. })));
        let color_echo = switch_spi_echo(0x6050, &[0, 0x82, 0xda, 0, 0, 0]);
        switch_ack(&mut host, 0x10, true, &color_echo);
        assert_eq!(host.next_event(), None);
        assert_eq!(
            host.switch_colors(0, 1, BluetoothAddress::new([6, 5, 4, 3, 2, 1])),
            Some(switch::SwitchColors {
                body: [0, 0x82, 0xda],
                buttons: [0; 3],
            })
        );
        assert_eq!(
            host.switch_colors(0, 2, BluetoothAddress::new([6, 5, 4, 3, 2, 1])),
            None
        );
        assert_eq!(
            host.switch_colors(0, 1, BluetoothAddress::new([1; 6])),
            None
        );
        host.disconnect(0);
        assert_eq!(
            host.switch_colors(0, 1, BluetoothAddress::new([6, 5, 4, 3, 2, 1])),
            None
        );
    }

    #[test]
    fn optional_pro_color_request_validates_identity_and_never_blocks_input() {
        let addr = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let colors = switch::SwitchColors {
            body: [0; 3],
            buttons: [1; 3],
        };
        let color_echo = switch_spi_echo(0x6050, &[0, 0, 0, 1, 1, 1]);
        for (info_type, info_flag, reply, expected) in [
            (2, 1, 0, None), // wrong model
            (3, 0, 0, None), // defaults, no reported color
            (3, 1, 0, None), // no reply
            (3, 1, 1, None), // NACK
            (3, 1, 2, None), // wrong SPI echo
            (3, 1, 3, Some(colors)),
        ] {
            let mut host = configured(ControllerFamily::SwitchPro);
            for subcommand in [0x08, 0x03] {
                assert_eq!(trace8_last_output(&mut host)[11], subcommand);
                switch_ack(&mut host, subcommand, true, &[]);
            }
            assert_eq!(trace8_last_output(&mut host)[11], 0x10);
            let calibration = switch_spi_echo(
                switch::SWITCH_USER_CALIBRATION_ADDRESS,
                &user_calibration_fixture(),
            );
            switch_ack(&mut host, 0x10, true, &calibration);
            assert!(matches!(
                host.next_event(),
                Some(HidEvent::Connected { .. })
            ));
            assert_eq!(trace8_last_output(&mut host)[11], 0x02);
            switch_ack(
                &mut host,
                0x02,
                true,
                &[3, 1, info_type, 0, 1, 2, 3, 4, 5, 6, 0, info_flag],
            );
            if info_type == 3 && info_flag == 1 {
                assert_eq!(
                    &trace8_last_output(&mut host)[11..],
                    &[0x10, 0x50, 0x60, 0, 0, 6]
                );
                match reply {
                    1 => switch_ack(&mut host, 0x10, false, &[]),
                    2 => switch_ack(&mut host, 0x10, true, &calibration),
                    3 => switch_ack(&mut host, 0x10, true, &color_echo),
                    _ => host.tick(60_000),
                }
            } else {
                assert!(host.next_outgoing(0).is_none());
            }
            assert_eq!(host.switch_colors(0, 1, addr), expected);
            report(&mut host, &[0xa1, 0x30, 1, 2, 3]);
            assert!(matches!(host.next_event(), Some(HidEvent::Report { .. })));
        }
    }

    #[test]
    fn connected_event_keeps_calibration_after_later_disconnect() {
        let mut host = configured(ControllerFamily::SwitchPro);
        let _ = host.next_outgoing(0).expect("low-power request");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_LOW_POWER_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("report-mode request");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SET_REPORT_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("user-calibration request");
        let user = user_calibration_fixture();
        let echo = switch_spi_echo(switch::SWITCH_USER_CALIBRATION_ADDRESS, &user);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SPI_FLASH_READ, true, &echo);
        let expected = host.switch_calibration(0).unwrap();
        host.disconnect(0);
        assert_eq!(host.switch_calibration(0), None);

        assert_eq!(
            host.next_event(),
            Some(HidEvent::Connected {
                slot: 0,
                address: BluetoothAddress::new([6, 5, 4, 3, 2, 1]),
                handle: 1,
                family: ControllerFamily::SwitchPro,
                calibration: Some(expected),
                guest_pairing: false,
                guest_key: None,
            })
        );
        assert_eq!(
            host.next_event(),
            Some(HidEvent::Disconnected {
                slot: 0,
                reason: 0x16,
            })
        );
    }

    #[test]
    fn connected_event_can_be_stale_when_disconnect_is_processed_first() {
        let mut host = configured(ControllerFamily::WiiRemote);
        assert!(host.has_link(0));
        host.disconnect(0);

        assert!(!host.has_link(0));
        assert!(matches!(
            host.peek_event(),
            Some(HidEvent::Connected {
                slot: 0,
                handle: 1,
                ..
            })
        ));
        assert!(matches!(
            host.events.get(1),
            Some(HidEvent::Disconnected { slot: 0, .. })
        ));
    }

    #[test]
    fn switch_reads_factory_data_only_when_user_magic_is_absent() {
        let mut host = configured(ControllerFamily::SwitchPro);
        let _ = host.next_outgoing(0).expect("low-power request");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_LOW_POWER_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("report mode");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SET_REPORT_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("user calibration read");
        let absent = [0u8; 22];
        let echo = switch_spi_echo(switch::SWITCH_USER_CALIBRATION_ADDRESS, &absent);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SPI_FLASH_READ, true, &echo);
        let Some(Outgoing::Acl(factory_read)) = host.next_outgoing(0) else {
            panic!("missing factory calibration read");
        };
        assert_eq!(
            &factory_read[8..],
            &[0xa2, 1, 3, 0, 1, 64, 64, 0, 1, 64, 64, 16, 61, 96, 0, 0, 18]
        );
        let factory = factory_calibration_fixture();
        let echo = switch_spi_echo(switch::SWITCH_FACTORY_CALIBRATION_ADDRESS, &factory);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SPI_FLASH_READ, true, &echo);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected { .. })
        ));
        let calibration = host.switch_calibration(0).unwrap();
        assert_eq!(
            calibration.left.unwrap().source,
            switch::SwitchCalibrationSource::Factory
        );
        assert_eq!(
            calibration.right.unwrap().source,
            switch::SwitchCalibrationSource::Factory
        );
    }

    #[test]
    fn switch_bad_spi_echo_and_invalid_present_user_data_fail_protocol() {
        let mut host = configured(ControllerFamily::SwitchPro);
        let _ = host.next_outgoing(0).expect("low-power request");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_LOW_POWER_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("report mode");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SET_REPORT_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("user calibration read");
        let user = user_calibration_fixture();
        let mut echo = switch_spi_echo(switch::SWITCH_USER_CALIBRATION_ADDRESS, &user);
        echo[0] ^= 1;
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SPI_FLASH_READ, true, &echo);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Disconnected { reason: 0x16, .. })
        ));
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Failed {
                failure: Failure::Protocol,
                ..
            })
        ));
        assert_eq!(host.switch_calibration(0), None);

        let mut host = configured(ControllerFamily::JoyConLeft);
        let _ = host.next_outgoing(0).expect("low-power request");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_LOW_POWER_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("report mode");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SET_REPORT_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("user calibration read");
        let mut malformed = user_calibration_fixture();
        malformed[2..11].fill(0);
        let echo = switch_spi_echo(switch::SWITCH_USER_CALIBRATION_ADDRESS, &malformed);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SPI_FLASH_READ, true, &echo);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Disconnected { reason: 0x16, .. })
        ));
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Failed {
                failure: Failure::Protocol,
                ..
            })
        ));
    }

    fn trace8_joycon_scan_candidate(
        scanned: bool,
        known_legacy_radio: bool,
        name: &[u8],
    ) -> HidHost {
        let mut host = ready();
        host.diagnostic.simple_pairing_supported = known_legacy_radio.then_some(false);
        if scanned {
            assert!(host.search(0));
            assert_eq!(next_hci(&mut host).0, HciOpcode::INQUIRY);
            command_status(&mut host, HciOpcode::INQUIRY, 0);
        }
        host.receive_event(&[0x02, 15, 1, 6, 5, 4, 3, 2, 1, 1, 0, 0, 4, 5, 0, 0, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
        command_status(&mut host, HciOpcode::CREATE_CONNECTION, 0);
        host.receive_event(&[0x03, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::REMOTE_NAME_REQUEST);
        command_status(&mut host, HciOpcode::REMOTE_NAME_REQUEST, 0);
        let mut event = alloc::vec![0x07, (7 + name.len()) as u8, 0, 6, 5, 4, 3, 2, 1];
        event.extend_from_slice(name);
        host.receive_event(&event, 0);
        host
    }

    fn trace8_joycon_ready_channels() -> HidHost {
        trace8_joycon_ready_channels_for(b"Joy-Con (R)")
    }

    fn trace8_joycon_ready_channels_for(name: &[u8]) -> HidHost {
        let mut host = trace8_joycon_scan_candidate(true, true, name);
        assert!(host.hci.is_empty());
        assert_eq!(host.acl.len(), 1);
        host.acl.clear();
        let link = host.links[0].as_mut().unwrap();
        assert!(link.legacy_joycon == LegacyJoyCon::Setup && !link.authenticated);
        for channel in [&mut link.channels.control, &mut link.channels.interrupt] {
            channel.active = true;
            channel.connected = true;
            channel.remote_cid = channel.local_cid + 0x10;
            channel.local_configured = true;
            channel.remote_configured = true;
        }
        host.check_ready(0);
        host
    }

    fn trace8_last_output(host: &mut HidHost) -> Vec<u8> {
        let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
            panic!("Joy-Con setup output not queued");
        };
        let acl = parse_acl_packet(&packet).unwrap();
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        assert_eq!(l2cap.channel_id, L2CAP_HID_INTR_LOCAL_CID + 0x10);
        l2cap.payload.to_vec()
    }

    #[test]
    fn legacy_joycon_requires_explicit_scan_and_exact_classification() {
        for (scan, legacy, name) in [
            (false, true, &b"Joy-Con (R)"[..]),
            (true, false, &b"Joy-Con (R)"[..]),
            (true, true, &b"Xbox Wireless Controller"[..]),
            (true, true, &b"Pro Controller"[..]),
        ] {
            let mut host = trace8_joycon_scan_candidate(scan, legacy, name);
            assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
            assert!(host.acl.is_empty());
        }
    }

    #[test]
    fn legacy_joycon_pair_sequence_validates_peer_and_never_claims_standard_auth() {
        let mut host = trace8_joycon_ready_channels();
        assert_eq!(trace8_last_output(&mut host)[11], 0x02);
        report(&mut host, &[0xa1, 0x30, 1, 2, 3]);
        assert!(host.next_event().is_none());
        switch_ack(&mut host, 0x02, true, &[3, 1, 2, 0, 1, 2, 3, 4, 5, 6, 0, 0]);
        assert_eq!(trace8_last_output(&mut host)[11], 0x08);
        switch_ack(&mut host, 0x08, true, &[]);
        let pair = trace8_last_output(&mut host);
        assert_eq!(pair.len(), 44);
        assert_eq!(&pair[11..19], &[0x01, 0x04, 1, 2, 3, 4, 5, 6]);
        switch_ack(&mut host, 0x01, true, &[]);
        assert_eq!(&trace8_last_output(&mut host)[11..], &[0x03, 0x30]);
        switch_ack(&mut host, 0x03, true, &[]);
        assert_eq!(trace8_last_output(&mut host)[11], 0x10);
        let echo = switch_spi_echo(
            switch::SWITCH_USER_CALIBRATION_ADDRESS,
            &user_calibration_fixture(),
        );
        switch_ack(&mut host, 0x10, true, &echo);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected {
                family: ControllerFamily::JoyConRight,
                guest_key: None,
                ..
            })
        ));
        assert!(!host.links[0].as_ref().unwrap().authenticated);
        assert!(host.keys.iter().all(Option::is_none));
    }

    #[cfg(feature = "joycon-reconnect-probe")]
    fn joycon_bond_probe_start() -> HidHost {
        joycon_bond_probe_start_for(b"Joy-Con (R)")
    }

    #[cfg(feature = "joycon-reconnect-probe")]
    fn joycon_bond_probe_start_for(name: &[u8]) -> HidHost {
        let mut host = trace8_joycon_ready_channels_for(name);
        host.enable_session_bond_probe = true;
        host.acl.clear();
        host.links[0].as_mut().unwrap().switch_setup = None;
        host.check_ready(0);
        assert_eq!(trace8_last_output(&mut host)[11], 0x02);
        let device_type = if name == b"Joy-Con (L)" { 1 } else { 2 };
        switch_ack(
            &mut host,
            0x02,
            true,
            &[3, 1, device_type, 0, 1, 2, 3, 4, 5, 6, 0, 0],
        );
        assert_eq!(trace8_last_output(&mut host)[11], 0x08);
        switch_ack(&mut host, 0x08, true, &[]);
        assert_eq!(
            &trace8_last_output(&mut host)[11..],
            &[1, 1, 1, 2, 3, 4, 5, 6]
        );
        host
    }

    #[cfg(feature = "joycon-reconnect-probe")]
    #[test]
    fn joycon_bond_probe_falls_back_without_remembering_wrong_peer() {
        let mut host = joycon_bond_probe_start();
        switch_ack(&mut host, 1, true, &[1, 6, 5, 4, 3, 2, 9]);
        assert_eq!(&trace8_last_output(&mut host)[11..13], &[1, 4]);
        assert!(host.joycon_bonds.iter().all(Option::is_none));
    }

    #[cfg(all(
        feature = "joycon-reconnect-probe",
        feature = "native-radio-diagnostics"
    ))]
    #[test]
    fn bonded_joycon_peer_first_delays_local_auth_but_never_skips_security() {
        let mut host = configured(ControllerFamily::Generic);
        host.links[0] = None;
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.remember_joycon_session_bond(JoyConSessionBond {
            address,
            family: ControllerFamily::JoyConLeft,
            key: [0x5a; 16],
            verified: false,
        });
        assert!(host.set_joycon_peer_auth_probe(true));
        host.receive_event(&[4, 10, 6, 5, 4, 3, 2, 1, 0, 0, 0, 1], 1);
        assert_eq!(next_hci(&mut host).0, HciOpcode::ACCEPT_CONNECTION_REQUEST);
        command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);
        host.receive_event(&[3, 11, 0, 2, 0, 6, 5, 4, 3, 2, 1, 1, 0], 5);
        assert!(host.next_outgoing(5).is_none());
        host.receive_event(&[0x17, 6, 6, 5, 4, 3, 2, 1], 25);
        assert_eq!(next_hci(&mut host).0, HciOpcode::LINK_KEY_REQUEST_REPLY);
        complete(&mut host, HciOpcode::LINK_KEY_REQUEST_REPLY, &address.bytes);
        assert!(!host.links[0].as_ref().unwrap().hid_security_satisfied());
        host.tick(1004);
        assert!(host.next_outgoing(1004).is_none());
        host.tick(1005);
        assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
        command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
        host.receive_event(&[6, 3, 0, 2, 0], 1006);
        assert_eq!(next_hci(&mut host).0, HciOpcode::SET_CONNECTION_ENCRYPTION);
        assert!(!host.links[0].as_ref().unwrap().hid_security_satisfied());
        command_status(&mut host, HciOpcode::SET_CONNECTION_ENCRYPTION, 0);
        host.receive_event(&[8, 4, 0, 2, 0, 1], 1007);
        assert!(host.links[0].as_ref().unwrap().hid_security_satisfied());
    }

    #[cfg(all(
        feature = "joycon-reconnect-probe",
        feature = "native-radio-diagnostics"
    ))]
    #[test]
    fn joycon_role_probe_changes_only_bonded_inbound_accept_role() {
        for (bonded, peripheral, expected) in [(true, true, 1), (true, false, 0), (false, true, 0)]
        {
            let mut host = configured(ControllerFamily::Generic);
            host.links[0] = None;
            let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
            if bonded {
                host.remember_joycon_session_bond(JoyConSessionBond {
                    address,
                    family: ControllerFamily::JoyConLeft,
                    key: [0x5a; 16],
                    verified: false,
                });
            } else {
                host.set_saved_wii_remotes(&[address]);
            }
            assert!(host.set_joycon_peripheral_probe(peripheral));
            host.receive_event(&[4, 10, 6, 5, 4, 3, 2, 1, 0, 0, 0, 1], 1);
            let (opcode, params) = next_hci(&mut host);
            assert_eq!(opcode, HciOpcode::ACCEPT_CONNECTION_REQUEST);
            assert_eq!(params[6], expected);
            if bonded {
                assert!(host.links[0].as_ref().unwrap().encryption == LinkEncryption::Required);
            }
        }
    }

    #[cfg(all(
        feature = "joycon-reconnect-probe",
        feature = "native-radio-diagnostics"
    ))]
    #[test]
    fn joycon_trace_keeps_first_bonded_wake_failure_in_wire_order() {
        use JoyConWakeEvent as E;
        let mut host = configured(ControllerFamily::Generic);
        host.links[0] = None;
        host.events.clear();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.remember_joycon_session_bond(JoyConSessionBond {
            address,
            family: ControllerFamily::JoyConLeft,
            key: [0x5a; 16],
            verified: false,
        });
        host.receive_event(&[4, 10, 6, 5, 4, 3, 2, 1, 0, 0, 0, 1], 1);
        assert_eq!(next_hci(&mut host).0, HciOpcode::ACCEPT_CONNECTION_REQUEST);
        command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);
        host.receive_event(&[0x12, 8, 0, 6, 5, 4, 3, 2, 1, 0], 2);
        host.receive_event(&[3, 11, 0, 2, 0, 6, 5, 4, 3, 2, 1, 1, 0], 3);
        assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
        command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
        host.receive_event(&[0x17, 6, 6, 5, 4, 3, 2, 1], 4);
        assert_eq!(next_hci(&mut host).0, HciOpcode::LINK_KEY_REQUEST_REPLY);
        complete(&mut host, HciOpcode::LINK_KEY_REQUEST_REPLY, &address.bytes);
        host.receive_event(&[6, 3, 5, 2, 0], 5);
        assert_eq!(
            host.diagnostics().joycon_session_bonds,
            0,
            "a failed wake can never verify a bond"
        );
        let trace = host
            .diagnostics()
            .first_joycon_wake
            .expect("terminal wake trace");
        assert_eq!(
            trace.events.into_iter().flatten().collect::<Vec<_>>(),
            [
                E::AcceptRole(0),
                E::AcceptStatus(0),
                E::RoleChange { status: 0, role: 0 },
                E::Link(0),
                E::AuthRequest(0),
                E::KeyRequest,
                E::KeyReply(0),
                E::AuthComplete(5),
            ]
        );
        assert_eq!(
            trace.end,
            Some(JoyConWakeEnd::Failed(
                ConnectionStage::Authentication,
                ConnectionFailureDetail::Hci(5)
            ))
        );
        assert!(!trace.scan_active);
        assert_eq!(host.diagnostics().first_joycon_wake, Some(trace));
    }

    #[cfg(feature = "joycon-live-auth-probe")]
    fn initial_left_joycon_candidate() -> (HidHost, BluetoothAddress, [u8; 16]) {
        let mut host = configured(ControllerFamily::JoyConLeft);
        let address = host.links[0].as_ref().unwrap().address;
        let key = [0x5a; 16];
        host.remember_joycon_session_bond(JoyConSessionBond {
            address,
            family: ControllerFamily::JoyConLeft,
            key,
            verified: false,
        });
        let link = host.links[0].as_mut().unwrap();
        link.ready = true;
        link.authenticated = false;
        link.legacy_joycon = LegacyJoyCon::Setup;
        (host, address, key)
    }

    #[cfg(all(
        feature = "joycon-live-auth-probe",
        feature = "joycon-record-readback-probe"
    ))]
    #[test]
    fn combined_joycon_auth_requires_readback_on_the_same_link() {
        let (mut host, _, _) = initial_left_joycon_candidate();
        host.diagnostic.joycon_pairing_record = Some(switch::PairingRecordReadback::Match);
        assert!(!host.start_ready_initial_joycon_auth(0));
        assert!(host.hci.is_empty());
        assert!(!host.initial_auth_started);
    }

    #[cfg(all(
        feature = "joycon-live-auth-probe",
        feature = "joycon-record-readback-probe"
    ))]
    #[test]
    fn combined_joycon_auth_records_readback_and_failure_on_original_link() {
        let mut host = joycon_bond_probe_start_for(b"Joy-Con (L)");
        host.links[0]
            .as_mut()
            .unwrap()
            .switch_setup
            .as_mut()
            .unwrap()
            .enable_pairing_record_readback();
        let address = host.links[0].as_ref().unwrap().address;
        let key = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        switch_ack(&mut host, 1, true, &[1, 6, 5, 4, 3, 2, 1]);
        assert_eq!(&trace8_last_output(&mut host)[11..], &[1, 2]);
        switch_ack(
            &mut host,
            1,
            true,
            &[
                2, 0xaa, 0xbb, 0x88, 0x99, 0xee, 0xff, 0xcc, 0xdd, 0x22, 0x33, 0x00, 0x11, 0x66,
                0x77, 0x44, 0x55,
            ],
        );
        assert_eq!(&trace8_last_output(&mut host)[11..], &[1, 3]);
        switch_ack(&mut host, 1, true, &[3]);
        assert_eq!(
            &trace8_last_output(&mut host)[11..],
            &[0x10, 0, 0x20, 0, 0, 10]
        );
        let header = switch_spi_echo(0x2000, &[0x95, 0x22, 0, 0, 6, 5, 4, 3, 2, 1]);
        switch_ack(&mut host, 0x10, true, &header);
        assert_eq!(
            &trace8_last_output(&mut host)[11..],
            &[0x10, 10, 0x20, 0, 0, 16]
        );
        switch_ack(&mut host, 0x10, true, &switch_spi_echo(0x200a, &key));
        assert_eq!(&trace8_last_output(&mut host)[11..], &[3, 0x30]);
        host.receive_event(&[0x13, 5, 1, 1, 0, 1, 0], 0);
        switch_ack(&mut host, 3, true, &[]);
        assert_eq!(trace8_last_output(&mut host)[11], 0x10);
        let calibration = switch_spi_echo(
            switch::SWITCH_USER_CALIBRATION_ADDRESS,
            &user_calibration_fixture(),
        );
        switch_ack(&mut host, 0x10, true, &calibration);
        assert!(host.start_ready_initial_joycon_auth(0));
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::AUTH_REQUESTED, alloc::vec![1, 0])
        );
        command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
        let mut request = alloc::vec![0x17, 6];
        request.extend_from_slice(&address.bytes);
        host.receive_event(&request, 1);
        let (opcode, reply) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::LINK_KEY_REQUEST_REPLY);
        assert_eq!(&reply[..6], &address.bytes);
        assert_eq!(&reply[6..], &key);
        complete(&mut host, opcode, &address.bytes);
        host.receive_event(&[0x06, 3, 5, 1, 0], 2);
        let trace = host.diagnostics().first_joycon_wake.unwrap();
        assert_eq!(
            &trace.events[..5],
            &[
                Some(JoyConWakeEvent::InitialLinkWithMatchingRecord),
                Some(JoyConWakeEvent::AuthRequest(0)),
                Some(JoyConWakeEvent::KeyRequest),
                Some(JoyConWakeEvent::KeyReply(0)),
                Some(JoyConWakeEvent::AuthComplete(5)),
            ]
        );
        assert_eq!(
            trace.end,
            Some(JoyConWakeEnd::Failed(
                ConnectionStage::Authentication,
                ConnectionFailureDetail::Hci(5),
            ))
        );
        assert_eq!(host.diagnostics().joycon_session_bonds, 0);
    }

    #[cfg(feature = "joycon-live-auth-probe")]
    #[test]
    fn initial_joycon_auth_keeps_hci_failure_and_does_not_promote_an_unobserved_key() {
        for auth_status in [0, 5] {
            let (mut host, _, _) = initial_left_joycon_candidate();
            assert!(host.start_initial_joycon_auth(0));
            assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
            command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
            host.receive_event(&[0x06, 3, auth_status, 1, 0], 1);
            let expected = if auth_status == 0 {
                assert_eq!(next_hci(&mut host).0, HciOpcode::SET_CONNECTION_ENCRYPTION);
                command_status(&mut host, HciOpcode::SET_CONNECTION_ENCRYPTION, 0);
                host.receive_event(&[0x08, 4, 0, 1, 0, 1], 2);
                JoyConWakeEnd::InitialLinkKeyNotObserved
            } else {
                JoyConWakeEnd::Failed(
                    ConnectionStage::Authentication,
                    ConnectionFailureDetail::Hci(5),
                )
            };
            assert_eq!(
                host.diagnostics().first_joycon_wake.unwrap().end,
                Some(expected)
            );
            assert_eq!(host.diagnostics().joycon_session_bonds, 0);
        }
    }

    #[cfg(feature = "joycon-live-auth-probe")]
    #[test]
    fn initial_joycon_link_auth_requires_acknowledged_candidate_and_encryption() {
        let (mut host, address, key) = initial_left_joycon_candidate();
        assert!(host.start_initial_joycon_auth(0));
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::AUTH_REQUESTED, alloc::vec![1, 0])
        );
        command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
        let mut event = alloc::vec![0x17, 6];
        event.extend_from_slice(&address.bytes);
        host.receive_event(&event, 1);
        let (opcode, reply) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::LINK_KEY_REQUEST_REPLY);
        assert_eq!(&reply[..6], &address.bytes);
        assert_eq!(&reply[6..], &key);
        complete(&mut host, opcode, &address.bytes);
        host.receive_event(&[0x06, 3, 0, 1, 0], 2);
        assert!(host.diagnostics().first_joycon_wake.is_none());
        assert_eq!(next_hci(&mut host).0, HciOpcode::SET_CONNECTION_ENCRYPTION);
        command_status(&mut host, HciOpcode::SET_CONNECTION_ENCRYPTION, 0);
        host.receive_event(&[0x08, 4, 0, 1, 0, 1], 3);
        let trace = host.diagnostics().first_joycon_wake.unwrap();
        assert_eq!(trace.events[0], Some(JoyConWakeEvent::InitialLinkAuth));
        assert_eq!(trace.end, Some(JoyConWakeEnd::InitialLinkVerified));
        assert!(host.keys.iter().all(Option::is_none));
        assert_eq!(
            host.diagnostics().joycon_session_bonds,
            0,
            "not a verified reconnect"
        );
        assert!(!host.start_initial_joycon_auth(0), "a one-shot probe");
    }

    #[cfg(feature = "joycon-reconnect-probe")]
    #[test]
    fn joycon_bond_reconnect_uses_its_session_key_and_requires_encryption() {
        let mut host = joycon_bond_probe_start();
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        switch_ack(&mut host, 1, true, &[1, 6, 5, 4, 3, 2, 1]);
        assert_eq!(&trace8_last_output(&mut host)[11..], &[1, 2]);
        // A retransmitted host-address ACK belongs to the previous action.
        switch_ack(&mut host, 1, true, &[1, 6, 5, 4, 3, 2, 1]);
        assert!(host.next_outgoing(0).is_none());
        let response = [
            2, 0xaa, 0xbb, 0x88, 0x99, 0xee, 0xff, 0xcc, 0xdd, 0x22, 0x33, 0x00, 0x11, 0x66, 0x77,
            0x44, 0x55,
        ];
        let expected_key = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        switch_ack(&mut host, 1, true, &response);
        assert_eq!(&trace8_last_output(&mut host)[11..], &[1, 3]);
        assert!(host.joycon_session_bond(address).is_none());
        switch_ack(&mut host, 1, true, &[3]);
        assert_eq!(&trace8_last_output(&mut host)[11..], &[3, 0x30]);
        switch_ack(&mut host, 3, true, &[]);
        assert_eq!(trace8_last_output(&mut host)[11], 0x10);
        let echo = switch_spi_echo(
            switch::SWITCH_USER_CALIBRATION_ADDRESS,
            &user_calibration_fixture(),
        );
        switch_ack(&mut host, 0x10, true, &echo);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected {
                guest_key: None,
                ..
            })
        ));
        assert_eq!(host.joycon_session_bond(address).unwrap().key, expected_key);
        assert_eq!(
            host.diagnostics().joycon_session_bonds,
            0,
            "manual setup is not a verified bond"
        );
        assert_eq!(host.diagnostics().joycon_provisional_keys, 1);
        assert!(host.keys.iter().all(Option::is_none));

        let _ = host.links[0].take();
        host.receive_event(&[0x04, 10, 6, 5, 4, 3, 2, 1, 0, 0, 0, 1], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::ACCEPT_CONNECTION_REQUEST);
        command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);
        host.receive_event(&[0x03, 11, 0, 2, 0, 6, 5, 4, 3, 2, 1, 1, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
        command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
        host.receive_event(&[0x17, 6, 6, 5, 4, 3, 2, 1], 0);
        let (opcode, reply) = next_hci(&mut host);
        assert_eq!(opcode, HciOpcode::LINK_KEY_REQUEST_REPLY);
        assert_eq!(&reply[6..], &expected_key);
        complete(&mut host, HciOpcode::LINK_KEY_REQUEST_REPLY, &address.bytes);
        assert_eq!(
            host.diagnostics().joycon_session_bonds,
            0,
            "adapter acknowledgement is not peer authentication"
        );
        host.receive_event(&[0x06, 3, 0, 2, 0], 0);
        assert_eq!(
            host.diagnostics().joycon_session_bonds,
            0,
            "encryption must also be enabled"
        );
        assert_eq!(next_hci(&mut host).0, HciOpcode::SET_CONNECTION_ENCRYPTION);
        assert!(!host.links[0].as_ref().unwrap().hid_security_satisfied());
        assert!(!host.links[0].as_ref().unwrap().ready);
        command_status(&mut host, HciOpcode::SET_CONNECTION_ENCRYPTION, 0);
        host.receive_event(&[0x08, 4, 0, 2, 0, 1], 0);
        assert!(host.links[0].as_ref().unwrap().hid_security_satisfied());
        assert_eq!(
            host.links[0].as_ref().unwrap().family,
            ControllerFamily::JoyConRight
        );
        assert_eq!(host.diagnostics().joycon_session_bonds, 1);
        assert_eq!(host.diagnostics().joycon_provisional_keys, 0);
    }

    #[cfg(feature = "joycon-reconnect-probe")]
    #[test]
    fn scan_reconnects_a_known_joycon_with_its_saved_key_before_opening_hid() {
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        let key = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        for status in [0, 5] {
            let mut host = ready();
            host.diagnostic.simple_pairing_supported = Some(false);
            host.remember_joycon_session_bond(JoyConSessionBond {
                address,
                family: ControllerFamily::JoyConLeft,
                key,
                verified: false,
            });
            assert!(host.search(0));
            assert_eq!(next_hci(&mut host).0, HciOpcode::INQUIRY);
            command_status(&mut host, HciOpcode::INQUIRY, 0);
            host.receive_event(&[0x02, 15, 1, 6, 5, 4, 3, 2, 1, 1, 0, 0, 4, 5, 0, 0, 0], 0);
            assert_eq!(next_hci(&mut host).0, HciOpcode::CREATE_CONNECTION);
            command_status(&mut host, HciOpcode::CREATE_CONNECTION, 0);
            host.receive_event(&[0x03, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0], 0);
            assert_eq!(
                next_hci(&mut host),
                (HciOpcode::AUTH_REQUESTED, alloc::vec![1, 0])
            );
            command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
            assert!(host.acl.is_empty());

            host.receive_event(&[0x17, 6, 6, 5, 4, 3, 2, 1], 1);
            let (opcode, reply) = next_hci(&mut host);
            assert_eq!(opcode, HciOpcode::LINK_KEY_REQUEST_REPLY);
            assert_eq!(&reply[..6], &address.bytes);
            assert_eq!(&reply[6..], &key);
            complete(&mut host, opcode, &address.bytes);
            assert!(host.acl.is_empty());
            host.receive_event(&[0x06, 3, status, 1, 0], 2);
            assert!(host.acl.is_empty());
            assert!(!host.joycon_session_bond(address).unwrap().verified);

            if status == 0 {
                assert_eq!(
                    next_hci(&mut host),
                    (HciOpcode::SET_CONNECTION_ENCRYPTION, alloc::vec![1, 0, 1])
                );
                command_status(&mut host, HciOpcode::SET_CONNECTION_ENCRYPTION, 0);
                assert!(host.acl.is_empty());
                host.receive_event(&[0x08, 4, 0, 1, 0, 1], 3);
                assert_eq!(next_hci(&mut host).0, HciOpcode::WRITE_LINK_POLICY);
                assert!(matches!(host.next_outgoing(3), Some(Outgoing::Acl(_))));
                assert_eq!(
                    host.links[0].as_ref().unwrap().family,
                    ControllerFamily::JoyConLeft
                );
                assert!(host.joycon_session_bond(address).unwrap().verified);
            } else {
                assert_eq!(next_hci(&mut host).0, HciOpcode::DISCONNECT);
                assert_eq!(host.diagnostics().last_authentication_status, Some(5));
                #[cfg(feature = "native-radio-diagnostics")]
                {
                    let trace = host.diagnostics().first_joycon_wake.unwrap();
                    assert_eq!(trace.events[0], Some(JoyConWakeEvent::OutboundReconnect));
                    assert!(
                        trace
                            .events
                            .contains(&Some(JoyConWakeEvent::AuthComplete(5)))
                    );
                }
                assert!(!host.joycon_session_bond(address).unwrap().verified);
            }
            assert_eq!(host.joycon_session_bond(address).unwrap().key, key);
            assert!(host.keys.iter().all(Option::is_none));
        }
    }

    #[cfg(feature = "joycon-reconnect-probe")]
    #[test]
    fn encrypted_link_does_not_verify_a_key_reply_for_the_wrong_peer() {
        let mut host = configured(ControllerFamily::Generic);
        host.links[0] = None;
        let address = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.remember_joycon_session_bond(JoyConSessionBond {
            address,
            family: ControllerFamily::JoyConLeft,
            key: [0x5a; 16],
            verified: false,
        });
        host.receive_event(&[4, 10, 6, 5, 4, 3, 2, 1, 0, 0, 0, 1], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::ACCEPT_CONNECTION_REQUEST);
        command_status(&mut host, HciOpcode::ACCEPT_CONNECTION_REQUEST, 0);
        host.receive_event(&[3, 11, 0, 2, 0, 6, 5, 4, 3, 2, 1, 1, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::AUTH_REQUESTED);
        command_status(&mut host, HciOpcode::AUTH_REQUESTED, 0);
        host.receive_event(&[0x17, 6, 6, 5, 4, 3, 2, 1], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::LINK_KEY_REQUEST_REPLY);
        complete(
            &mut host,
            HciOpcode::LINK_KEY_REQUEST_REPLY,
            &[7, 5, 4, 3, 2, 1],
        );
        host.receive_event(&[6, 3, 0, 2, 0], 0);
        assert_eq!(next_hci(&mut host).0, HciOpcode::SET_CONNECTION_ENCRYPTION);
        command_status(&mut host, HciOpcode::SET_CONNECTION_ENCRYPTION, 0);
        host.receive_event(&[8, 4, 0, 2, 0, 1], 0);
        assert!(host.links[0].as_ref().unwrap().hid_security_satisfied());
        assert_eq!(host.diagnostics().joycon_session_bonds, 0);
        assert_eq!(host.diagnostics().joycon_provisional_keys, 1);
    }

    #[test]
    fn switch_locator_backpressure_is_atomic_and_nonfatal() {
        let mut host = configured(ControllerFamily::JoyConLeft);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_LOW_POWER_MODE, true, &[]);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SET_REPORT_MODE, true, &[]);
        let echo = switch_spi_echo(
            switch::SWITCH_USER_CALIBRATION_ADDRESS,
            &user_calibration_fixture(),
        );
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SPI_FLASH_READ, true, &echo);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected { .. })
        ));
        assert!(host.set_switch_player_lights(0, 1, 0x03));

        // Leave room for enable alone, including when it needs three fragments.
        for (mtu, free, active) in [(64, 1, true), (8, 3, true), (64, 0, false)] {
            host.acl.clear();
            host.acl_size = mtu;
            for _ in 0..QUEUE_LIMIT - free {
                assert!(host.send_report(0, &[1]));
            }
            let queued = host.acl.clone();
            let setup = host.links[0].as_ref().unwrap().switch_setup;
            assert!(!host.set_switch_locator(0, 1, 0x30, active));
            assert_eq!(host.diagnostics().stage, HostStage::Ready);
            assert_eq!(host.acl, queued);
            let link = host.links[0].as_ref().unwrap();
            assert!(link.ready && link.switch_setup == setup);
            assert!(link.switch_lights_pending.is_some());
        }
        host.acl.clear();
        assert!(host.set_switch_locator(0, 1, 0x30, true));
        assert_eq!(host.acl.len(), 2);
    }

    #[test]
    fn single_joycon_retries_a_lost_player_lights_ack_without_dropping_input() {
        let mut host = trace8_joycon_ready_channels();
        trace8_last_output(&mut host);
        switch_ack(&mut host, 0x02, true, &[3, 1, 2, 0, 1, 2, 3, 4, 5, 6, 0, 0]);
        trace8_last_output(&mut host);
        switch_ack(&mut host, 0x08, true, &[]);
        trace8_last_output(&mut host);
        switch_ack(&mut host, 0x01, true, &[]);
        trace8_last_output(&mut host);
        switch_ack(&mut host, 0x03, true, &[]);
        trace8_last_output(&mut host);
        let echo = switch_spi_echo(
            switch::SWITCH_USER_CALIBRATION_ADDRESS,
            &user_calibration_fixture(),
        );
        switch_ack(&mut host, 0x10, true, &echo);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected {
                family: ControllerFamily::JoyConRight,
                ..
            })
        ));

        assert!(host.set_switch_player_lights(0, 1, 0x03));
        assert_eq!(&trace8_last_output(&mut host)[11..], &[0x30, 0x03]);
        host.tick(750);
        assert_eq!(&trace8_last_output(&mut host)[11..], &[0x30, 0x03]);
        switch_ack(&mut host, 0x30, true, &[]);
        assert_eq!(host.diagnostics().switch_lights_acked, 1);
        host.tick(1_500);
        assert!(host.next_outgoing(1_500).is_none());
        report(&mut host, &[0xa1, 0x30, 1, 2, 3]);
        assert!(matches!(host.next_event(), Some(HidEvent::Report { .. })));
    }

    #[test]
    fn legacy_joycon_bad_device_info_never_gets_pair_command_or_input() {
        for (type_id, last_address_byte) in [(1, 6), (2, 7)] {
            let mut host = trace8_joycon_ready_channels();
            assert_eq!(trace8_last_output(&mut host)[11], 0x02);
            switch_ack(
                &mut host,
                0x02,
                true,
                &[3, 1, type_id, 0, 1, 2, 3, 4, 5, last_address_byte, 0, 0],
            );
            assert!(!host.has_link(0));
            assert_eq!(next_hci(&mut host).0, HciOpcode::DISCONNECT);
            assert!(host.acl.is_empty());
            assert_eq!(host.diagnostics().ready_connections, 0);
        }
    }

    #[test]
    fn joycon_left_ignores_malformed_calibration_for_unused_right_stick() {
        let mut host = configured(ControllerFamily::JoyConLeft);
        let _ = host.next_outgoing(0).expect("low-power request");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_LOW_POWER_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("report mode");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SET_REPORT_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("user calibration read");
        let mut user = user_calibration_fixture();
        user[13..22].fill(0);
        switch_ack(
            &mut host,
            switch::SWITCH_SUBCMD_SPI_FLASH_READ,
            true,
            &switch_spi_echo(switch::SWITCH_USER_CALIBRATION_ADDRESS, &user),
        );
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected { .. })
        ));
        let calibration = host.switch_calibration(0).unwrap();
        assert!(calibration.left.is_some());
        assert!(calibration.right.is_none());
    }

    #[test]
    fn switch_nack_and_setup_timeout_retry_then_fail_without_ready() {
        let mut host = configured(ControllerFamily::SwitchPro);
        let _ = host.next_outgoing(0).expect("low-power request");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_LOW_POWER_MODE, false, &[]);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Disconnected { reason: 0x16, .. })
        ));
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Failed {
                failure: Failure::Protocol,
                ..
            })
        ));

        let failure = host.diagnostics().last_connection_failure.unwrap();
        assert_eq!(failure.stage, ConnectionStage::ControllerSetup);
        assert_eq!(
            failure.detail,
            ConnectionFailureDetail::Setup(switch::SwitchSetupError::NegativeAck)
        );

        let mut host = configured(ControllerFamily::SwitchPro);
        let Some(Outgoing::Acl(first)) = host.next_outgoing(0) else {
            panic!("missing first setup packet");
        };
        host.tick(COMMAND_TIMEOUT_MS);
        let Some(Outgoing::Acl(retry)) = host.next_outgoing(COMMAND_TIMEOUT_MS) else {
            panic!("missing bounded retry");
        };
        assert_eq!(first[8], retry[8]);
        assert_eq!(first[9], retry[9]);
        assert_ne!(first[10], retry[10]);
        host.tick(COMMAND_TIMEOUT_MS * 2);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Disconnected { reason: 0x16, .. })
        ));
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Failed {
                failure: Failure::Timeout,
                ..
            })
        ));
        assert_eq!(host.switch_calibration(0), None);
        let failure = host.diagnostics().last_connection_failure.unwrap();
        assert_eq!(failure.stage, ConnectionStage::ControllerSetup);
        assert_eq!(failure.detail, ConnectionFailureDetail::Timeout);
    }

    #[test]
    fn switch_calibration_getter_waits_for_the_applicable_single_joycon_stick() {
        let mut host = configured(ControllerFamily::JoyConLeft);
        let _ = host.next_outgoing(0).expect("low-power request");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_LOW_POWER_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("report mode");
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SET_REPORT_MODE, true, &[]);
        let _ = host.next_outgoing(0).expect("user calibration read");
        let mut user = user_calibration_fixture();
        user[11..13].fill(0);
        let echo = switch_spi_echo(switch::SWITCH_USER_CALIBRATION_ADDRESS, &user);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SPI_FLASH_READ, true, &echo);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected { .. })
        ));
        let calibration = host.switch_calibration(0).unwrap();
        assert!(calibration.left.is_some());
        assert!(calibration.right.is_none());
    }

    #[test]
    fn output_queue_failure_is_not_submission_success() {
        let mut host = configured(ControllerFamily::Generic);
        host.next_event();
        for _ in 0..QUEUE_LIMIT {
            assert!(host.send_report(0, &[1]));
        }
        assert!(!host.send_report(0, &[1]));
        assert_eq!(host.diagnostics().failure, Some(Failure::QueueFull));
    }
    #[cfg(feature = "joycon-reconnect-probe")]
    #[test]
    fn reconnect_probe_disconnect_keeps_the_selected_joycon_bond() {
        let mut host = configured(ControllerFamily::Generic);
        host.next_event();
        let link = host.links[0].as_mut().unwrap();
        link.family = ControllerFamily::JoyConRight;
        let address = link.address;
        assert_eq!(host.disconnect_bonded_joycon(0), Err(Failure::Protocol));
        host.remember_joycon_session_bond(JoyConSessionBond {
            address,
            family: ControllerFamily::JoyConRight,
            key: [0x5a; 16],
            verified: false,
        });
        assert_eq!(host.disconnect_bonded_joycon(0), Ok(()));
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::DISCONNECT, alloc::vec![1, 0, 0x13])
        );
        assert!(host.has_link(0));
        command_status(&mut host, HciOpcode::DISCONNECT, 0);
        host.receive_event(&[5, 4, 0, 1, 0, 0x16], 1);
        assert!(!host.has_link(0));
        assert!(host.joycon_session_bond(address).is_some());
    }

    #[test]
    fn switch_idle_requests_disconnect_without_removing_live_link() {
        let mut host = configured(ControllerFamily::SwitchPro);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_LOW_POWER_MODE, true, &[]);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SET_REPORT_MODE, true, &[]);
        let echo = switch_spi_echo(
            switch::SWITCH_USER_CALIBRATION_ADDRESS,
            &user_calibration_fixture(),
        );
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SPI_FLASH_READ, true, &echo);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected { slot: 0, .. })
        ));
        host.acl.clear();
        host.set_switch_idle_seconds(1, 100);
        assert_eq!(host.switch_idle_seconds(), 1);
        host.tick(1099);
        assert!(host.hci.is_empty());
        host.tick(1100);
        host.tick(1101);
        assert_eq!(host.hci.len(), 1);
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::DISCONNECT, alloc::vec![1, 0, 0x13])
        );
        assert!(host.has_link(0));
        command_status(&mut host, HciOpcode::DISCONNECT, 0);
        host.receive_event(&[5, 4, 0, 1, 0, 0x16], 1102);
        assert!(!host.has_link(0));
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Disconnected { slot: 0, .. })
        ));
    }

    #[test]
    fn review_disconnect_is_not_sent_after_peer_already_closed() {
        let mut host = configured(ControllerFamily::Generic);
        host.next_event();
        assert_eq!(host.request_disconnect(0), Ok(()));
        host.receive_event(&[5, 4, 0, 1, 0, 0x13], 10);
        assert!(!host.has_link(0));
        assert!(
            host.next_outgoing(11).is_none(),
            "sent a disconnect for the retired radio handle"
        );
    }

    #[test]
    fn review_rejected_guest_start_releases_scan_state() {
        let mut host = ready();
        assert!(host.search_wii_guest(100));
        assert_eq!(next_hci(&mut host).0, HciOpcode::PERIODIC_INQUIRY);
        host.receive_event(&[0x0e, 4, 1, 0x03, 0x04, 0x0c], 101);
        assert_eq!(host.diagnostics().hci_status, Some(0x0c));
        host.tick(30_000);
        assert!(
            host.search(30_001),
            "rejected periodic inquiry still blocks ordinary scan"
        );
    }

    #[test]
    fn review_rejected_idle_disconnect_does_not_disable_later_idle_requests() {
        let mut host = configured(ControllerFamily::SwitchPro);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_LOW_POWER_MODE, true, &[]);
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SET_REPORT_MODE, true, &[]);
        let echo = switch_spi_echo(
            switch::SWITCH_USER_CALIBRATION_ADDRESS,
            &user_calibration_fixture(),
        );
        switch_ack(&mut host, switch::SWITCH_SUBCMD_SPI_FLASH_READ, true, &echo);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected { slot: 0, .. })
        ));
        host.acl.clear();
        host.set_switch_idle_seconds(1, 100);
        host.tick(1100);
        assert_eq!(next_hci(&mut host).0, HciOpcode::DISCONNECT);
        command_status(&mut host, HciOpcode::DISCONNECT, 0x0c);
        assert!(host.has_link(0));
        host.set_switch_idle_seconds(2, 1200);
        host.tick(3201);
        assert!(
            matches!(
                host.next_outgoing(3201),
                Some(Outgoing::Hci {
                    opcode: HciOpcode::DISCONNECT,
                    ..
                })
            ),
            "rejected idle request disables idle disconnect even after reconfiguring the timeout"
        );
    }

    #[test]
    fn review_peer_disconnect_retires_a_queued_authentication_command() {
        let mut host = ready();
        let peer = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.allocate(peer, 0).unwrap();
        host.receive_event(&[3, 11, 0, 1, 0, 6, 5, 4, 3, 2, 1, 1, 0], 9);
        assert!(host.has_link(0));
        host.receive_event(&[5, 4, 0, 1, 0, 0x13], 10);
        assert!(!host.has_link(0));
        assert!(
            host.next_outgoing(11).is_none(),
            "sent an authentication request for a link the radio already closed"
        );
    }

    #[test]
    fn review_registration_with_zero_keys_written_reports_failure() {
        let mut host = configured(ControllerFamily::Generic);
        let address = host.links[0].as_ref().unwrap().address;
        host.links[0].as_mut().unwrap().registered_name = Some([b'R'; 64]);
        host.save_key(address, [0x44; 16], LinkKeyOrigin::Guest);
        while host.next_event().is_some() {}
        host.persist_wii_registration(0);
        let write = HciOpcode::new(3, 0x11);
        assert_eq!(next_hci(&mut host).0, write);
        complete(&mut host, write, &[0]);
        assert!(host.has_link(0));
        assert!(
            matches!(host.next_event(), Some(HidEvent::Failed { .. })),
            "adapter wrote zero keys but the caller got no terminal failure"
        );
    }

    #[test]
    fn disconnect_command_rejection_is_not_an_authentication_failure() {
        let mut host = ready();
        let peer = BluetoothAddress::new([6, 5, 4, 3, 2, 1]);
        host.allocate(peer, 0).unwrap();
        host.links[0].as_mut().unwrap().handle = Some(1);
        assert_eq!(host.request_disconnect(0), Ok(()));
        assert_eq!(next_hci(&mut host).0, HciOpcode::DISCONNECT);
        command_status(&mut host, HciOpcode::DISCONNECT, 0x0c);
        assert_eq!(
            host.diagnostics().failed_opcode,
            Some(HciOpcode::DISCONNECT)
        );
        assert_eq!(host.diagnostics().hci_status, Some(0x0c));
        assert!(host.diagnostics().last_connection_failure.is_none());
    }

    #[test]
    fn disconnect_request_waits_for_adapter_completion() {
        let mut host = configured(ControllerFamily::Generic);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected { slot: 0, .. })
        ));
        assert_eq!(host.request_disconnect(0), Ok(()));
        assert!(host.has_link(0));
        assert!(!host.has_link(HID_SLOTS));
        assert_eq!(host.next_event(), None);
        assert_eq!(
            next_hci(&mut host),
            (HciOpcode::DISCONNECT, alloc::vec![1, 0, 0x13])
        );
        host.receive_event(&[5, 4, 0, 1, 0, 0x16], 0);
        assert!(!host.has_link(0));
        assert!(!host.has_link(HID_SLOTS));
        assert_eq!(
            host.next_event(),
            Some(HidEvent::Disconnected {
                slot: 0,
                reason: 0x16
            })
        );
    }
    #[test]
    fn rejected_disconnect_request_preserves_the_live_link() {
        let mut host = configured(ControllerFamily::Generic);
        host.next_event();
        assert_eq!(host.request_disconnect(HID_SLOTS), Err(Failure::Protocol));
        for _ in 0..QUEUE_LIMIT {
            host.hci.push_back(Outgoing::Hci {
                opcode: HciOpcode::RESET,
                params: Vec::new(),
            });
        }
        assert_eq!(host.request_disconnect(0), Err(Failure::QueueFull));
        assert!(host.links[0].is_some());
        assert_eq!(host.hci.len(), QUEUE_LIMIT);
        assert_eq!(host.next_event(), None);
    }
    #[test]
    fn disconnect_clears_only_the_matching_slot() {
        let mut host = configured(ControllerFamily::Generic);
        host.next_event();
        let slot = host.allocate(BluetoothAddress::new([2; 6]), 0).unwrap();
        host.links[slot].as_mut().unwrap().handle = Some(2);
        host.receive_event(&[5, 4, 0, 1, 0, 0x13], 0);
        assert!(host.links[0].is_none());
        assert!(host.links[1].is_some());
        assert_eq!(
            host.next_event(),
            Some(HidEvent::Disconnected {
                slot: 0,
                reason: 0x13
            })
        );
    }
    #[test]
    fn disconnect_ignores_out_of_range_slots() {
        let mut host = HidHost::new();
        host.disconnect(usize::MAX);
        assert_eq!(host.next_event(), None);
    }
    #[test]
    fn fragmented_acl_reassembles_before_report_decode() {
        let mut host = configured(ControllerFamily::Generic);
        host.next_event();
        let mut packet = [0; 64];
        let len = build_l2cap_data(
            &mut packet,
            1,
            L2CAP_HID_INTR_LOCAL_CID,
            &[0xa1, 1, 2, 3, 4, 5],
        )
        .unwrap();
        let mut first = packet[..9].to_vec();
        first[2..4].copy_from_slice(&5u16.to_le_bytes());
        host.receive_acl(&first);
        assert_eq!(host.next_event(), None);
        let mut rest = alloc::vec![1, 0x10, (len - 9) as u8, 0];
        rest.extend_from_slice(&packet[9..len]);
        host.receive_acl(&rest);
        assert!(
            matches!(host.next_event(), Some(HidEvent::Report { data, .. }) if data == [1,2,3,4,5])
        );
    }
    #[test]
    fn foreign_or_duplicate_completions_do_not_create_acl_credits() {
        let mut host = configured(ControllerFamily::Generic);
        host.next_event();
        host.acl_credits = 1;
        assert!(host.send_report(0, &[1]));
        host.next_outgoing(0);
        host.receive_event(&[0x13, 5, 1, 2, 0, 20, 0], 0);
        assert_eq!(host.acl_credits, 0);
        host.receive_event(&[0x13, 5, 1, 1, 0, 20, 0], 0);
        assert_eq!(host.acl_credits, 1);
        host.receive_event(&[0x13, 5, 1, 1, 0, 20, 0], 0);
        assert_eq!(host.acl_credits, 1);
    }
    #[test]
    fn credits_prevent_unbounded_acl_writes() {
        let mut host = configured(ControllerFamily::Generic);
        host.next_event();
        host.acl_credits = 1;
        assert!(host.send_report(0, &[1, 2]));
        assert!(host.send_report(0, &[3, 4]));
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
        assert_eq!(host.next_outgoing(0), None);
        host.receive_event(&[0x13, 5, 1, 1, 0, 1, 0], 0);
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
    }
    #[test]
    fn malformed_packets_and_foreign_handles_do_not_change_buttons() {
        let mut host = configured(ControllerFamily::Generic);
        host.next_event();
        host.receive_acl(&[1]);
        host.receive_event(&[0x0e, 4], 0);
        assert_eq!(host.diagnostics().malformed, 2);
        assert_eq!(host.next_event(), None);
    }
    #[test]
    fn wii_pin_uses_adapter_address_and_cached_keys_reply() {
        let mut host = configured(ControllerFamily::WiiRemote);
        host.next_event();
        let address = [6, 5, 4, 3, 2, 1];
        let mut event = alloc::vec![0x16, 6];
        event.extend_from_slice(&address);
        host.receive_event(&event, 0);
        assert!(
            matches!(host.next_outgoing(0), Some(Outgoing::Hci { opcode:HciOpcode::PIN_CODE_REQUEST_REPLY,params }) if params[6]==6 && params[7..13]==[1,2,3,4,5,6])
        );
        host.keys[0] = Some(StoredLinkKey {
            address: BluetoothAddress::new(address),
            key: [7; 16],
            origin: LinkKeyOrigin::Registered,
        });
        host.command = None;
        event[0] = 0x17;
        host.receive_event(&event, 0);
        assert!(
            matches!(host.next_outgoing(0), Some(Outgoing::Hci { opcode:HciOpcode::LINK_KEY_REQUEST_REPLY,params }) if params[6..]==[7;16])
        );
    }
    #[test]
    fn inbound_hid_channel_gets_a_connection_and_config_response() {
        let mut host = ready();
        let slot = host.allocate(BluetoothAddress::new([1; 6]), 0).unwrap();
        host.links[slot].as_mut().unwrap().handle = Some(1);
        let mut packet = [0; 64];
        let len =
            build_l2cap_connection_request(&mut packet, 1, 3, L2CAP_PSM_HID_CTRL, 0x55).unwrap();
        host.receive_acl(&packet[..len]);
        let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
            panic!()
        };
        let acl = parse_acl_packet(&packet).unwrap();
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        let signal = parse_l2cap_signal(l2cap.payload).unwrap();
        assert_eq!(
            parse_l2cap_signal_payload(signal).unwrap(),
            L2capSignalPayload::ConnectionResponse {
                dest_cid: 0x40,
                source_cid: 0x55,
                result: 0,
                status: 0
            }
        );
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
    }

    #[test]
    fn continued_configuration_request_accumulates_unknown_options() {
        let mut host = configured(ControllerFamily::Generic);
        while host.next_outgoing(0).is_some() {}
        host.links[0]
            .as_mut()
            .unwrap()
            .channels
            .control
            .remote_configured = false;

        let first = [L2CAP_CFG_REQ, 8, 7, 0, 0x40, 0, 1, 0, 4, 1, 0xaa];
        host.signal(0, parse_l2cap_signal(&first).unwrap());
        let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
            panic!("expected continuation response");
        };
        let acl = parse_acl_packet(&packet).unwrap();
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        let response = parse_l2cap_signal(l2cap.payload).unwrap();
        assert_eq!(
            parse_l2cap_signal_payload(response).unwrap(),
            L2capSignalPayload::ConfigurationResponse {
                source_cid: 0x50,
                flags: 0,
                result: L2CAP_CFG_SUCCESS,
                options: &[],
            }
        );

        let final_segment = [L2CAP_CFG_REQ, 9, 4, 0, 0x40, 0, 0, 0];
        host.signal(0, parse_l2cap_signal(&final_segment).unwrap());
        let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
            panic!("expected final configuration response");
        };
        let acl = parse_acl_packet(&packet).unwrap();
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        let response = parse_l2cap_signal(l2cap.payload).unwrap();
        assert_eq!(
            parse_l2cap_signal_payload(response).unwrap(),
            L2capSignalPayload::ConfigurationResponse {
                source_cid: 0x50,
                flags: 0,
                result: L2CAP_CFG_UNKNOWN,
                options: &[4, 1, 0xaa],
            }
        );
        assert!(
            !host.links[0]
                .as_ref()
                .unwrap()
                .channels
                .control
                .remote_configured
        );
    }

    #[test]
    fn continued_non_success_configuration_response_does_not_disconnect() {
        let mut host = configured(ControllerFamily::Generic);
        assert!(matches!(
            host.next_event(),
            Some(HidEvent::Connected {
                family: ControllerFamily::Generic,
                ..
            })
        ));
        while host.next_outgoing(0).is_some() {}
        host.request_configuration(0, 0x40);
        let id = host.links[0]
            .as_ref()
            .unwrap()
            .control_config
            .configuration_request
            .unwrap();
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
        let signal = [
            L2CAP_CFG_RSP,
            id,
            6,
            0,
            0x50,
            0,
            1,
            0,
            L2CAP_CFG_UNKNOWN as u8,
            0,
        ];
        host.signal(0, parse_l2cap_signal(&signal).unwrap());
        assert!(host.links[0].is_some());
        assert!(matches!(host.next_outgoing(0), Some(Outgoing::Acl(_))));
        assert_eq!(host.next_event(), None);
    }

    #[test]
    fn required_unknown_configuration_option_gets_unknown_response() {
        let mut host = configured(ControllerFamily::Generic);
        while host.next_outgoing(0).is_some() {}
        host.links[0]
            .as_mut()
            .unwrap()
            .channels
            .control
            .remote_configured = false;
        let signal = [L2CAP_CFG_REQ, 7, 7, 0, 0x40, 0, 0, 0, 4, 1, 0xaa];

        host.signal(0, parse_l2cap_signal(&signal).unwrap());

        let Some(Outgoing::Acl(packet)) = host.next_outgoing(0) else {
            panic!("expected a configuration response");
        };
        let acl = parse_acl_packet(&packet).unwrap();
        let l2cap = parse_l2cap_packet(acl.payload).unwrap();
        let response = parse_l2cap_signal(l2cap.payload).unwrap();
        assert_eq!(response.code, L2CAP_CFG_RSP);
        assert_eq!(
            parse_l2cap_signal_payload(response).unwrap(),
            L2capSignalPayload::ConfigurationResponse {
                source_cid: 0x50,
                flags: 0,
                result: L2CAP_CFG_UNKNOWN,
                options: &[4, 1, 0xaa],
            }
        );
        assert!(host.links[0].is_some());
        assert!(
            !host.links[0]
                .as_ref()
                .unwrap()
                .channels
                .control
                .remote_configured
        );
    }
}

#[cfg(test)]
#[test]
fn console_sync_events_keep_tap_and_hold_distinct() {
    let mut host = HidHost::new();
    host.receive_event(&[0xff, 1, 0x08], 0);
    host.receive_event(&[0xff, 1, 0x09], 1);
    host.receive_event(&[0xff, 1, 0xfe], 2);
    host.receive_event(&[0xff, 0], 3);
    assert_eq!(
        host.next_event(),
        Some(HidEvent::HostSyncButton { held: false })
    );
    assert_eq!(
        host.next_event(),
        Some(HidEvent::HostSyncButton { held: true })
    );
    assert_eq!(host.next_event(), None);
}
