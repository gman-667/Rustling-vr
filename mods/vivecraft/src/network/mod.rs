//! `org.vivecraft.api.NetworkHelper` (Vivecraft 1.18's network code; later Vivecraft moved it to
//! `org.vivecraft.common.network`): the `vivecraft:data` plugin channel, its packet layouts, the
//! client's view of what the server allows (`serverWantsData`, `serverAllowsClimbey`,
//! `serverSupportsDirectTeleport`, `serverAllowsCrawling`, `VRSettings.ServerOverrides`) and the
//! server's view of a VR player (`ServerVivePlayer`, in [`server_vive_player`]).
//!
//! Every packet on the channel is one byte, the discriminator's ordinal, then its payload, in
//! Netty's (big-endian) order. The game's side (`src/game/network.rs`) sends and receives them.

pub mod server_vive_player;

use crate::settings::VRSettings;
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex, MutexGuard};

pub use server_vive_player::ServerVivePlayer;

/// `NetworkHelper.channel`.
pub const CHANNEL: &str = "vivecraft:data";

/// `minecraft:register`, which `sendVersionInfo` registers the channel on.
pub const REGISTER: &str = "minecraft:register";

/// `Minecraft.minecriftVerString` (Vivecraft 1.18.2's, two spaces included): what the client
/// sends with VERSION and Vivecraft's integrated server answers with.
pub const VERSION_STRING: &str = "Vivecraft 1.18.2  jrbudda-VR-3-r6";

/// `AutoCalibration.defaultHeight`: HEIGHT is the player's height over this.
pub const DEFAULT_HEIGHT: f32 = 1.52;

/// `NetworkHelper.PacketDiscriminators`, Vivecraft 1.18's list (the ordinal is the byte).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
#[allow(non_camel_case_types, reason = "Vivecraft's enum names")]
pub enum PacketDiscriminators {
    VERSION,
    REQUESTDATA,
    HEADDATA,
    CONTROLLER0DATA,
    CONTROLLER1DATA,
    WORLDSCALE,
    DRAW,
    MOVEMODE,
    UBERPACKET,
    TELEPORT,
    CLIMBING,
    SETTING_OVERRIDE,
    HEIGHT,
    ACTIVEHAND,
    CRAWL,
}

impl PacketDiscriminators {
    const ALL: [Self; 15] = [
        Self::VERSION,
        Self::REQUESTDATA,
        Self::HEADDATA,
        Self::CONTROLLER0DATA,
        Self::CONTROLLER1DATA,
        Self::WORLDSCALE,
        Self::DRAW,
        Self::MOVEMODE,
        Self::UBERPACKET,
        Self::TELEPORT,
        Self::CLIMBING,
        Self::SETTING_OVERRIDE,
        Self::HEIGHT,
        Self::ACTIVEHAND,
        Self::CRAWL,
    ];

    /// `PacketDiscriminators.values()[b]` (None where Java would throw).
    pub fn from_byte(b: u8) -> Option<Self> {
        Self::ALL.get(usize::from(b)).copied()
    }
}

/// `getVivecraftClientPacket` / `getVivecraftServerPacket`'s data: the ordinal, then the payload.
pub fn packet(command: PacketDiscriminators, payload: &[u8]) -> Vec<u8> {
    let mut data = Vec::with_capacity(1 + payload.len());
    data.push(command as u8);
    data.extend_from_slice(payload);
    data
}

/// `FriendlyByteBuf.writeUtf`: a VarInt byte length, then UTF-8.
pub fn write_utf(out: &mut Vec<u8>, s: &str) {
    let mut n = s.len() as u32;
    loop {
        if n & !0x7f == 0 {
            out.push(n as u8);
            break;
        }
        out.push((n as u8 & 0x7f) | 0x80);
        n >>= 7;
    }
    out.extend_from_slice(s.as_bytes());
}

/// A reader over a packet's bytes, as `FriendlyByteBuf` reads them.
pub struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }
    pub fn readable_bytes(&self) -> usize {
        self.data.len() - self.at
    }
    pub fn read_bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let bytes = self.data.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(bytes)
    }
    pub fn read_byte(&mut self) -> Option<u8> {
        self.read_bytes(1).map(|b| b[0])
    }
    pub fn read_boolean(&mut self) -> Option<bool> {
        self.read_byte().map(|b| b != 0)
    }
    pub fn read_float(&mut self) -> Option<f32> {
        self.read_bytes(4)
            .map(|b| f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn read_long(&mut self) -> Option<i64> {
        self.read_bytes(8).map(|b| {
            let mut a = [0; 8];
            a.copy_from_slice(b);
            i64::from_be_bytes(a)
        })
    }
    pub fn read_var_int(&mut self) -> Option<i32> {
        let mut value = 0u32;
        for i in 0..5 {
            let b = self.read_byte()?;
            value |= u32::from(b & 0x7f) << (7 * i);
            if b & 0x80 == 0 {
                return Some(value as i32);
            }
        }
        None
    }
    /// `readUtf(max)`.
    pub fn read_utf(&mut self, max: usize) -> Option<String> {
        let len = usize::try_from(self.read_var_int()?).ok()?;
        if len > max * 4 {
            return None;
        }
        let s = String::from_utf8(self.read_bytes(len)?.to_vec()).ok()?;
        (s.chars().count() <= max).then_some(s)
    }
}

/// HEADDATA's and CONTROLLERnDATA's 29 bytes: a flag (`seated` for the head, `reverseHands`
/// for a controller), the device's position relative to the player's feet
/// (`getPosition().subtract(player.position())`), and its world rotation as a quaternion, w first
/// (`new Quaternion(matrix)` of `getMatrix()`).
pub fn pose_data(flag: bool, position: [f32; 3], rotation: glam::Quat) -> Vec<u8> {
    let mut out = Vec::with_capacity(29);
    out.push(u8::from(flag));
    for f in position {
        out.extend_from_slice(&f.to_be_bytes());
    }
    for f in [rotation.w, rotation.x, rotation.y, rotation.z] {
        out.extend_from_slice(&f.to_be_bytes());
    }
    out
}

/// A float payload (`ByteBuf.writeFloat`, `ByteBuffer.putFloat`).
pub fn float_data(f: f32) -> Vec<u8> {
    f.to_be_bytes().to_vec()
}

/// `VRSettings.ServerOverrides.Setting`'s value.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    Str(String),
}

/// The options a server may override (`ServerOverrides`' constructor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverrideOption {
    LimitTeleport,
    TeleportUpLimit,
    TeleportDownLimit,
    TeleportHorizLimit,
    WorldScale,
}

impl OverrideOption {
    const ALL: [Self; 5] = [
        Self::LimitTeleport,
        Self::TeleportUpLimit,
        Self::TeleportDownLimit,
        Self::TeleportHorizLimit,
        Self::WorldScale,
    ];

    /// The setting's network name (`registerSetting`).
    pub fn network_name(self) -> &'static str {
        match self {
            Self::LimitTeleport => "limitedTeleport",
            Self::TeleportUpLimit => "teleportLimitUp",
            Self::TeleportDownLimit => "teleportLimitDown",
            Self::TeleportHorizLimit => "teleportLimitHoriz",
            Self::WorldScale => "worldScale",
        }
    }

    /// The `Supplier<Object> originalValue`: the player's own setting.
    fn original(self, s: &VRSettings) -> SettingValue {
        match self {
            Self::LimitTeleport => SettingValue::Bool(s.vr_limited_survival_teleport),
            Self::TeleportUpLimit => SettingValue::Int(s.vr_teleport_up_limit),
            Self::TeleportDownLimit => SettingValue::Int(s.vr_teleport_down_limit),
            Self::TeleportHorizLimit => SettingValue::Int(s.vr_teleport_horiz_limit),
            Self::WorldScale => SettingValue::Float(s.world_scale),
        }
    }
}

/// One `ServerOverrides.Setting`.
#[derive(Clone, Debug, Default)]
pub struct Setting {
    value: Option<SettingValue>,
    value_min: Option<f32>,
    value_max: Option<f32>,
}

impl Setting {
    /// `getValueMin()`: `Float.MIN_VALUE` unless the server set one.
    pub fn get_value_min(&self) -> f32 {
        self.value_min.unwrap_or(f32::from_bits(1))
    }
    /// `getValueMax()`: `Float.MAX_VALUE` unless the server set one.
    pub fn get_value_max(&self) -> f32 {
        self.value_max.unwrap_or(f32::MAX)
    }
    /// `isValueOverridden()`.
    pub fn is_value_overridden(&self) -> bool {
        self.value.is_some()
    }
}

/// `VRSettings.ServerOverrides`.
#[derive(Clone, Debug, Default)]
pub struct ServerOverrides {
    settings: [Setting; 5],
}

impl ServerOverrides {
    fn index(option: OverrideOption) -> usize {
        OverrideOption::ALL.iter().position(|o| *o == option).unwrap_or(0)
    }
    /// `resetAll()`.
    pub fn reset_all(&mut self) {
        self.settings = Default::default();
    }
    /// `hasSetting(networkName)`, as the option it names.
    pub fn option_named(name: &str) -> Option<OverrideOption> {
        OverrideOption::ALL.into_iter().find(|o| o.network_name() == name)
    }
    pub fn setting(&self, option: OverrideOption) -> &Setting {
        &self.settings[Self::index(option)]
    }
    fn setting_mut(&mut self, option: OverrideOption) -> &mut Setting {
        &mut self.settings[Self::index(option)]
    }
    /// `getSetting(option).getValue()`: the server's value, else the player's, an int or a float
    /// clamped to the server's min and max.
    pub fn get_value(&self, option: OverrideOption, s: &VRSettings) -> SettingValue {
        let setting = self.setting(option);
        let value = setting.value.clone().unwrap_or_else(|| option.original(s));
        match value {
            // `Mth.clamp(int, (int) getValueMin(), (int) getValueMax())`.
            SettingValue::Int(i) => SettingValue::Int(
                i.max(setting.get_value_min() as i32)
                    .min(setting.get_value_max() as i32),
            ),
            SettingValue::Float(f) => SettingValue::Float(
                f.max(setting.get_value_min()).min(setting.get_value_max()),
            ),
            other => other,
        }
    }
    /// `getBoolean()`.
    pub fn get_boolean(&self, option: OverrideOption, s: &VRSettings) -> bool {
        matches!(self.get_value(option, s), SettingValue::Bool(true))
    }
    /// `getInt()`.
    pub fn get_int(&self, option: OverrideOption, s: &VRSettings) -> i32 {
        match self.get_value(option, s) {
            SettingValue::Int(i) => i,
            SettingValue::Float(f) => f as i32,
            _ => 0,
        }
    }
    /// `getFloat()`.
    pub fn get_float(&self, option: OverrideOption, s: &VRSettings) -> f32 {
        match self.get_value(option, s) {
            SettingValue::Int(i) => i as f32,
            SettingValue::Float(f) => f,
            _ => 0.0,
        }
    }
    /// The SETTING_OVERRIDE handler's body for one `name = value` pair
    /// (`ClientPacketListener.handleCustomPayload`): `name.min`/`name.max` set the float range,
    /// else the value, parsed as the player's own setting's type. False where Java would throw
    /// (and print the stack trace) or the setting is unknown.
    pub fn apply(&mut self, name: &str, value: &str, s: &VRSettings) -> bool {
        let mut parts = name.splitn(2, '.');
        let base = parts.next().unwrap_or("");
        let Some(option) = Self::option_named(base) else {
            return false;
        };
        let original = option.original(s);
        let setting = self.setting_mut(option);
        match parts.next() {
            Some(range) => {
                let Ok(f) = value.parse::<f32>() else {
                    return false;
                };
                match range {
                    "min" => setting.value_min = Some(f),
                    "max" => setting.value_max = Some(f),
                    _ => {}
                }
            }
            None => {
                setting.value = Some(match original {
                    SettingValue::Bool(_) => SettingValue::Bool(value == "true"),
                    SettingValue::Int(_) => match value.parse::<i32>() {
                        Ok(i) => SettingValue::Int(i),
                        Err(_) => return false,
                    },
                    SettingValue::Float(_) => match value.parse::<f32>() {
                        Ok(f) => SettingValue::Float(f),
                        Err(_) => return false,
                    },
                    SettingValue::Str(_) => SettingValue::Str(value.to_owned()),
                });
            }
        }
        true
    }
}

/// The client's side of `NetworkHelper` and the `VRPlayer` fields its packets set.
#[derive(Clone, Debug)]
pub struct ClientNetwork {
    /// `displayedChatMessage`.
    pub displayed_chat_message: bool,
    /// `serverWantsData`: the server sent REQUESTDATA.
    pub server_wants_data: bool,
    /// `serverAllowsClimbey`: CLIMBING's first byte.
    pub server_allows_climbey: bool,
    /// `serverSupportsDirectTeleport`: the server sent TELEPORT.
    pub server_supports_direct_teleport: bool,
    /// `serverAllowsCrawling`: the server sent CRAWL.
    pub server_allows_crawling: bool,
    /// `worldScallast` and `heightlast`: what was last sent.
    pub world_scale_last: f32,
    pub height_last: f32,
    /// `VRPlayer.noTeleportClient` negated (`isTeleportSupported`): the server answered VERSION.
    pub teleport_supported: bool,
    /// `VRPlayer.teleportWarningTimer`: ticks until "no server plugin" is said, -1 off.
    pub teleport_warning_timer: i32,
    /// `climbTracker.serverblockmode` and `blocklist`, from CLIMBING.
    pub climb_block_mode: i8,
    pub climb_blocklist: HashSet<String>,
    /// `vrSettings.overrides`.
    pub overrides: ServerOverrides,
    /// `LocalPlayer.teleported`: a direct teleport to send with the next position.
    pub teleported: bool,
}

impl Default for ClientNetwork {
    fn default() -> Self {
        Self {
            displayed_chat_message: false,
            server_wants_data: false,
            server_allows_climbey: false,
            server_supports_direct_teleport: false,
            server_allows_crawling: false,
            world_scale_last: 0.0,
            height_last: 0.0,
            teleport_supported: false,
            teleport_warning_timer: -1,
            climb_block_mode: 0,
            climb_blocklist: HashSet::new(),
            overrides: ServerOverrides::default(),
            teleported: false,
        }
    }
}

/// What a server's packet asks the game to show.
#[derive(Clone, Debug, PartialEq)]
pub enum ClientMessage {
    /// `vivecraft.messages.serverplugin` with the server's version.
    ServerPlugin(String),
    /// `vivecraft.messages.calibrateheight`.
    CalibrateHeight,
}

impl ClientNetwork {
    /// `resetServerSettings()`.
    pub fn reset_server_settings(&mut self) {
        self.world_scale_last = 0.0;
        self.height_last = 0.0;
        self.server_allows_climbey = false;
        self.server_wants_data = false;
        self.server_supports_direct_teleport = false;
        self.server_allows_crawling = false;
        self.overrides.reset_all();
    }

    /// `isLimitedSurvivalTeleport()`.
    pub fn is_limited_survival_teleport(&self, s: &VRSettings) -> bool {
        self.overrides.get_boolean(OverrideOption::LimitTeleport, s)
    }

    /// The `vivecraft:data` branch of `ClientPacketListener.handleCustomPayload`.
    pub fn handle(&mut self, data: &[u8], s: &VRSettings) -> Vec<ClientMessage> {
        let mut out = Vec::new();
        let mut r = Reader::new(data);
        let Some(command) = r.read_byte().and_then(PacketDiscriminators::from_byte) else {
            return out;
        };
        use PacketDiscriminators as P;
        match command {
            P::VERSION => {
                let version = r.read_utf(1024).unwrap_or_default();
                // vrPlayer.setTeleportSupported(true); teleportWarningTimer = -1.
                self.teleport_supported = true;
                self.teleport_warning_timer = -1;
                if !self.displayed_chat_message {
                    self.displayed_chat_message = true;
                    out.push(ClientMessage::ServerPlugin(version));
                }
                if s.manual_calibration == -1.0 && !s.seated {
                    out.push(ClientMessage::CalibrateHeight);
                }
            }
            P::REQUESTDATA => self.server_wants_data = true,
            P::CLIMBING => {
                self.server_allows_climbey = r.read_boolean().unwrap_or(false);
                if r.readable_bytes() > 0 {
                    self.climb_block_mode = r.read_byte().unwrap_or(0) as i8;
                    self.climb_blocklist.clear();
                    while r.readable_bytes() > 0 {
                        let Some(block) = r.read_utf(16384) else {
                            break;
                        };
                        // `Registry.BLOCK.get(new ResourceLocation(s))`: a bare path is minecraft's.
                        let block = if block.contains(':') {
                            block
                        } else {
                            format!("minecraft:{block}")
                        };
                        self.climb_blocklist.insert(block);
                    }
                }
            }
            P::TELEPORT => self.server_supports_direct_teleport = true,
            // Other players' poses for `PlayerModelController` (not ported: no VR player models).
            P::UBERPACKET => {}
            P::SETTING_OVERRIDE => {
                while r.readable_bytes() > 0 {
                    let (Some(name), Some(value)) = (r.read_utf(16384), r.read_utf(16384)) else {
                        break;
                    };
                    // Vivecraft prints "Server setting override: name = value".
                    self.overrides.apply(&name, &value, s);
                }
            }
            P::CRAWL => self.server_allows_crawling = true,
            _ => {}
        }
        out
    }
}

static CLIENT: LazyLock<Mutex<ClientNetwork>> = LazyLock::new(Default::default);

/// The client's network state (`NetworkHelper`'s statics).
pub fn client() -> MutexGuard<'static, ClientNetwork> {
    CLIENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discriminators_are_the_ordinals() {
        assert_eq!(PacketDiscriminators::CRAWL as u8, 14);
        assert_eq!(PacketDiscriminators::from_byte(8), Some(PacketDiscriminators::UBERPACKET));
        assert_eq!(PacketDiscriminators::from_byte(15), None);
    }

    #[test]
    fn version_then_flags() {
        let s = VRSettings::default();
        let mut c = ClientNetwork::default();
        let mut v = vec![0];
        write_utf(&mut v, VERSION_STRING);
        let said = c.handle(&v, &s);
        assert!(c.teleport_supported);
        assert_eq!(said[0], ClientMessage::ServerPlugin(VERSION_STRING.into()));
        c.handle(&[1], &s);
        c.handle(&[10, 1, 0], &s);
        c.handle(&[9], &s);
        c.handle(&[14], &s);
        assert!(c.server_wants_data && c.server_allows_climbey);
        assert!(c.server_supports_direct_teleport && c.server_allows_crawling);
    }

    #[test]
    fn overrides_clamp_and_set() {
        let s = VRSettings::default();
        let mut c = ClientNetwork::default();
        let mut v = vec![11];
        write_utf(&mut v, "limitedTeleport");
        write_utf(&mut v, "false");
        write_utf(&mut v, "worldScale.max");
        write_utf(&mut v, "0.5");
        c.handle(&v, &s);
        assert!(!c.is_limited_survival_teleport(&s));
        assert_eq!(c.overrides.get_float(OverrideOption::WorldScale, &s), 0.5);
        assert_eq!(c.overrides.get_int(OverrideOption::TeleportHorizLimit, &s), 16);
    }

    #[test]
    fn pose_is_29_bytes() {
        assert_eq!(pose_data(true, [0.0; 3], glam::Quat::IDENTITY).len(), 29);
    }
}
