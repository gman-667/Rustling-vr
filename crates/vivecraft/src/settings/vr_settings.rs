//! `org.vivecraft.settings.VRSettings`: every setting, its default, and `optionsviveprofiles`'
//! `name:value` lines (Vivecraft's `loadOptions` / `saveOptions`, one line per field, named as
//! the Java field is; arrays one line per element, `name_0`, `name_1`...).
//!
//! The settings OpenVR, the desktop mirror and mixed-reality capture use are kept (a profile
//! written by Vivecraft loads here), even where Starling has nothing they change.

use std::collections::BTreeMap;
use std::str::FromStr;

/// `OptionEnum`: an enum setting, saved by its Java name.
pub trait OptionEnum: Copy + Sized + 'static {
    const VALUES: &'static [Self];
    /// The Java class's simple name (`getLangKey` uses it).
    const CLASS: &'static str;
    fn name(self) -> &'static str;
    /// `getNext` / the button that cycles it.
    fn next(self) -> Self {
        let i = Self::VALUES.iter().position(|v| v.name() == self.name()).unwrap_or(0);
        Self::VALUES[(i + 1) % Self::VALUES.len()]
    }
    fn from_name(name: &str) -> Option<Self> {
        Self::VALUES.iter().copied().find(|v| v.name() == name)
    }
}

macro_rules! option_enum {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $java:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant),+ }
        impl OptionEnum for $name {
            const VALUES: &'static [Self] = &[$(Self::$variant),+];
            const CLASS: &'static str = stringify!($name);
            fn name(self) -> &'static str {
                match self { $(Self::$variant => $java),+ }
            }
        }
    };
}

option_enum!(
    /// `InertiaFactor`.
    InertiaFactor { None = "NONE", Normal = "NORMAL", Large = "LARGE", Massive = "MASSIVE" }
);
impl InertiaFactor {
    pub fn factor(self) -> f32 {
        match self {
            Self::None => 1.0 / 0.01,
            Self::Normal => 1.0,
            Self::Large => 1.0 / 4.0,
            Self::Massive => 1.0 / 16.0,
        }
    }
}
option_enum!(BowMode { Off = "OFF", Vanilla = "VANILLA", On = "ON" });
option_enum!(RenderPointerElement { Always = "ALWAYS", WithHud = "WITH_HUD", Never = "NEVER" });
option_enum!(ChatNotifications { None = "NONE", Haptic = "HAPTIC", Sound = "SOUND", Both = "BOTH" });
option_enum!(MirrorMode {
    Off = "OFF",
    Cropped = "CROPPED",
    Single = "SINGLE",
    Dual = "DUAL",
    FirstPerson = "FIRST_PERSON",
    ThirdPerson = "THIRD_PERSON",
    MixedReality = "MIXED_REALITY",
});
option_enum!(
    /// `HUDLock`: where the HUD floats when no screen is open.
    HUDLock { Wrist = "WRIST", Hand = "HAND", Head = "HEAD" }
);
option_enum!(FreeMove { Controller = "CONTROLLER", Hmd = "HMD", RunInPlace = "RUN_IN_PLACE", Room = "ROOM" });
option_enum!(MenuWorld { Both = "BOTH", Custom = "CUSTOM", Official = "OFFICIAL", None = "NONE" });
option_enum!(WeaponCollision { Off = "OFF", On = "ON", Auto = "AUTO" });
option_enum!(RightClickDelay { Vanilla = "VANILLA", Slow = "SLOW", Slower = "SLOWER", Slowest = "SLOWEST" });
option_enum!(
    /// `PhysicalKeyboard.KeyboardTheme`.
    KeyboardTheme {
        Default = "DEFAULT",
        Red = "RED",
        Green = "GREEN",
        Blue = "BLUE",
        Black = "BLACK",
        Grass = "GRASS",
        Bees = "BEES",
        Aesthetic = "AESTHETIC",
        Dose = "DOSE",
        Custom = "CUSTOM",
    }
);
option_enum!(
    /// `Angle.Order`.
    AngleOrder { Xyz = "XYZ", Zyx = "ZYX", Yxz = "YXZ", Zxy = "ZXY", Yzx = "YZX", Xzy = "XZY" }
);

/// A setting's value as `name:value` text.
pub trait SettingValue: Sized {
    fn load(text: &str) -> Option<Self>;
    fn save(&self) -> String;
}

macro_rules! plain_value {
    ($($t:ty),+) => {$(
        impl SettingValue for $t {
            fn load(text: &str) -> Option<Self> {
                <$t as FromStr>::from_str(text.trim()).ok()
            }
            fn save(&self) -> String {
                ToString::to_string(self)
            }
        }
    )+};
}
plain_value!(bool, i32, f32, f64);

impl SettingValue for String {
    fn load(text: &str) -> Option<Self> {
        Some(text.to_owned())
    }
    fn save(&self) -> String {
        self.clone()
    }
}

impl<E: OptionEnum> SettingValue for E {
    fn load(text: &str) -> Option<Self> {
        E::from_name(text.trim())
    }
    fn save(&self) -> String {
        self.name().to_owned()
    }
}

/// `Vector3` (originOffset), saved as `x,y,z`.
impl SettingValue for [f32; 3] {
    fn load(text: &str) -> Option<Self> {
        let mut parts = text.split(',').map(|p| p.trim().parse::<f32>());
        let v = [parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?];
        Some(v)
    }
    fn save(&self) -> String {
        format!("{},{},{}", self[0], self[1], self[2])
    }
}

/// `Quaternion` (the mixed-reality camera), saved as `w,x,y,z` as Vivecraft does.
impl SettingValue for [f32; 4] {
    fn load(text: &str) -> Option<Self> {
        let mut parts = text.split(',').map(|p| p.trim().parse::<f32>());
        let v = [
            parts.next()?.ok()?,
            parts.next()?.ok()?,
            parts.next()?.ok()?,
            parts.next()?.ok()?,
        ];
        Some(v)
    }
    fn save(&self) -> String {
        format!("{},{},{},{}", self[0], self[1], self[2], self[3])
    }
}

/// `Color` (mixedRealityKeyColor), saved as `r,g,b`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);
impl SettingValue for Color {
    fn load(text: &str) -> Option<Self> {
        let mut parts = text.split(',').map(|p| p.trim().parse::<u8>());
        Some(Color(parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?))
    }
    fn save(&self) -> String {
        format!("{},{},{}", self.0, self.1, self.2)
    }
}

/// `VRSettings.UNKNOWN_VERSION`.
pub const UNKNOWN_VERSION: i32 = 0;

macro_rules! settings {
    (
        scalars { $($field:ident : $ty:ty = $default:expr => $key:literal),+ $(,)? }
        arrays { $($afield:ident : [$aty:ty; $n:literal] = $adefault:expr => $akey:literal),* $(,)? }
    ) => {
        /// `VRSettings`: every field Vivecraft saves, with its default.
        #[derive(Clone, Debug, PartialEq)]
        pub struct VRSettings {
            $(pub $field: $ty,)+
            $(pub $afield: [$aty; $n],)*
            /// `worldRotationCached`: the rotation kept while a menu world has none.
            pub world_rotation_cached: f32,
            /// Lines this version doesn't know, kept and written back
            /// (`preservedSettingMap`).
            pub preserved: BTreeMap<String, String>,
        }

        impl Default for VRSettings {
            fn default() -> Self {
                Self {
                    $($field: $default,)+
                    $($afield: $adefault,)*
                    world_rotation_cached: 0.0,
                    preserved: BTreeMap::new(),
                }
            }
        }

        impl VRSettings {
            /// `loadOptions`: the `name:value` lines of an options file over the defaults.
            pub fn load(text: &str) -> Self {
                let mut settings = Self::default();
                for line in text.lines() {
                    let Some((name, value)) = line.split_once(':') else { continue };
                    if !settings.load_line(name, value) {
                        settings.preserved.insert(name.to_owned(), value.to_owned());
                    }
                }
                settings
            }

            /// One `name:value` line of the options file over these settings: a line this
            /// version doesn't know is kept (`preservedSettingMap`).
            pub fn load_entry(&mut self, name: &str, value: &str) {
                if !self.load_line(name, value) {
                    self.preserved.insert(name.to_owned(), value.to_owned());
                }
            }

            fn load_line(&mut self, name: &str, value: &str) -> bool {
                match name {
                    $($key => {
                        if let Some(v) = <$ty as SettingValue>::load(value) {
                            self.$field = v;
                        }
                        return true;
                    })+
                    _ => {}
                }
                $(
                    if let Some(index) = name.strip_prefix(concat!($akey, "_")) {
                        if let Ok(i) = index.parse::<usize>()
                            && i < $n
                            && let Some(v) = <$aty as SettingValue>::load(value)
                        {
                            self.$afield[i] = v;
                        }
                        return true;
                    }
                )*
                false
            }

            /// `saveOptions`: the options file's lines.
            pub fn save(&self) -> String {
                let mut out = String::new();
                $(
                    out.push_str($key);
                    out.push(':');
                    out.push_str(&SettingValue::save(&self.$field));
                    out.push('\n');
                )+
                $(
                    for (i, v) in self.$afield.iter().enumerate() {
                        out.push_str(&format!("{}_{}:{}\n", $akey, i, SettingValue::save(v)));
                    }
                )*
                for (name, value) in &self.preserved {
                    out.push_str(&format!("{name}:{value}\n"));
                }
                out
            }
        }
    };
}

/// `ClientDataHolder.vrSettings`: the one `VRSettings` the game's menus and the VR layer share.
static SHARED: std::sync::LazyLock<std::sync::Mutex<VRSettings>> =
    std::sync::LazyLock::new(Default::default);

/// The shared settings, locked: hold the guard only as long as a read or a change takes.
pub fn shared() -> std::sync::MutexGuard<'static, VRSettings> {
    SHARED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn strings<const N: usize>(list: [&str; N]) -> [String; N] {
    list.map(str::to_owned)
}

settings! {
    scalars {
        version: i32 = UNKNOWN_VERSION => "version",
        stereo_provider_plugin_id: String = "openvr".into() => "stereoProviderPluginID",
        bad_stereo_provider_plugin_id: String = String::new() => "badStereoProviderPluginID",
        smooth_run_tick_count: i32 = 20 => "smoothRunTickCount",
        smooth_tick: bool = false => "smoothTick",
        reverse_hands: bool = false => "reverseHands",
        reverse_shooting_eye: bool = false => "reverseShootingEye",
        world_scale: f32 = 1.0 => "worldScale",
        world_rotation: f32 = 0.0 => "worldRotation",
        world_rotation_increment: f32 = 45.0 => "vrWorldRotationIncrement",
        x_sensitivity: f32 = 1.0 => "xSensitivity",
        y_sensitivity: f32 = 1.0 => "ySensitivity",
        keyhole_x: f32 = 15.0 => "keyholeX",
        head_to_hmd_length: f64 = 0.10 => "headToHmdLength",
        auto_calibration: f32 = -1.0 => "autoCalibration",
        manual_calibration: f32 = -1.0 => "manualCalibration",
        always_simulate_keyboard: bool = false => "alwaysSimulateKeyboard",
        bow_mode: BowMode = BowMode::On => "bowMode",
        keyboard_keys: String = "`1234567890-=qwertyuiop[]\\asdfghjkl;':\"zxcvbnm,./?<>".into() => "keyboardKeys",
        keyboard_keys_shift: String = "~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL;':\"ZXCVBNM,./?<>".into() => "keyboardKeysShift",
        hrtf_selection: i32 = 0 => "hrtfSelection",
        disable_fun: bool = false => "disableFun",
        first_run: bool = true => "firstRun",
        rightclick_delay: RightClickDelay = RightClickDelay::Vanilla => "rightclickDelay",
        third_person_items: bool = false => "thirdPersonItems",
        inertia_factor: InertiaFactor = InertiaFactor::Normal => "inertiaFactor",
        walk_up_blocks: bool = true => "walkUpBlocks",
        simulate_falling: bool = true => "simulateFalling",
        weapon_collision: WeaponCollision = WeaponCollision::Auto => "weaponCollisionNew",
        movement_speed_multiplier: f32 = 1.0 => "movementSpeedMultiplier",
        vr_free_move_mode: FreeMove = FreeMove::Controller => "vrFreeMoveMode",
        vr_limited_survival_teleport: bool = true => "limitedTeleport",
        vr_teleport_up_limit: i32 = 1 => "teleportLimitUp",
        vr_teleport_down_limit: i32 = 4 => "teleportLimitDown",
        vr_teleport_horiz_limit: i32 = 16 => "teleportLimitHoriz",
        seated: bool = false => "seated",
        seated_use_hmd: bool = false => "seatedhmd",
        jump_threshold: f32 = 0.05 => "jumpThreshold",
        sneak_threshold: f32 = 0.4 => "sneakThreshold",
        crawl_threshold: f32 = 0.82 => "crawlThreshold",
        realistic_jump_enabled: bool = true => "realisticJumpEnabled",
        realistic_sneak_enabled: bool = true => "realisticSneakEnabled",
        realistic_climb_enabled: bool = true => "realisticClimbEnabled",
        realistic_swim_enabled: bool = true => "realisticSwimEnabled",
        realistic_row_enabled: bool = true => "realisticRowEnabled",
        backpack_switching: bool = true => "backpackSwitching",
        physical_gui_enabled: bool = false => "physicalGuiEnabled",
        walk_multiplier: f32 = 1.0 => "walkMultiplier",
        allow_crawling: bool = true => "allowCrawling",
        vr_show_blue_circle_buddy: bool = true => "bcbOn",
        vehicle_rotation: bool = true => "vehicleRotation",
        analog_movement: bool = true => "analogMovement",
        auto_sprint: bool = true => "autoSprint",
        auto_sprint_threshold: f32 = 0.9 => "autoSprintThreshold",
        origin_offset: [f32; 3] = [0.0, 0.0, 0.0] => "originOffset",
        allow_standing_origin_offset: bool = false => "allowStandingOriginOffset",
        seated_free_move: bool = false => "seatedFreeMove",
        force_standing_free_move: bool = false => "forceStandingFreeMove",
        use_fsaa: bool = true => "useFsaa",
        use_fov_reduction: bool = false => "fovReduction",
        fov_redutionc_offset: f32 = 0.1 => "fovRedutioncOffset",
        fov_reduction_min: f32 = 0.25 => "fovReductionMin",
        vr_use_stencil: bool = true => "stencilOn",
        inside_block_solid_color: bool = false => "insideBlockSolidColor",
        render_scale_factor: f32 = 1.0 => "renderScaleFactor",
        display_mirror_mode: MirrorMode = MirrorMode::Cropped => "displayMirrorMode",
        display_mirror_left_eye: bool = false => "displayMirrorLeftEye",
        should_render_self: bool = false => "shouldRenderSelf",
        menu_world_selection: MenuWorld = MenuWorld::Both => "menuWorldSelection",
        mixed_reality_key_color: Color = Color(0, 0, 0) => "mixedRealityKeyColor",
        mixed_reality_aspect_ratio: f32 = 16.0 / 9.0 => "mixedRealityAspectRatio",
        mixed_reality_render_hands: bool = false => "mixedRealityRenderHands",
        mixed_reality_unity_like: bool = true => "mixedRealityUnityLike",
        mixed_reality_undistorted: bool = true => "mixedRealityUndistorted",
        mixed_reality_alpha_mask: bool = false => "mixedRealityAlphaMask",
        mixed_reality_fov: f32 = 40.0 => "mixedRealityFov",
        vr_fixed_campos_x: f32 = -1.0 => "vrFixedCamposX",
        vr_fixed_campos_y: f32 = 2.4 => "vrFixedCamposY",
        vr_fixed_campos_z: f32 = 2.7 => "vrFixedCamposZ",
        vr_fixed_camrot_quat: [f32; 4] = [0.962, 0.125, 0.239, 0.041] => "vrFixedCamrotQuat",
        mr_moving_cam_offset_x: f32 = 0.0 => "mrMovingCamOffsetX",
        mr_moving_cam_offset_y: f32 = 0.0 => "mrMovingCamOffsetY",
        mr_moving_cam_offset_z: f32 = 0.0 => "mrMovingCamOffsetZ",
        mr_moving_cam_offset_rot_quat: [f32; 4] = [1.0, 0.0, 0.0, 0.0] => "mrMovingCamOffsetRotQuat",
        external_camera_angle_order: AngleOrder = AngleOrder::Xzy => "externalCameraAngleOrder",
        hand_camera_fov: f32 = 70.0 => "handCameraFov",
        hand_camera_res_scale: f32 = 1.0 => "handCameraResScale",
        mixed_reality_render_camera_model: bool = true => "mixedRealityRenderCameraModel",
        vr_touch_hotbar: bool = true => "vrTouchHotbar",
        hud_scale: f32 = 1.0 => "headHudScale",
        hud_distance: f32 = 1.25 => "hudDistance",
        hud_pitch_offset: f32 = -2.0 => "hudPitchOffset",
        hud_yaw_offset: f32 = 0.0 => "hudYawOffset",
        menu_always_follow_face: bool = false => "menuAlwaysFollowFace",
        vr_hud_lock_mode: HUDLock = HUDLock::Wrist => "vrHudLockMode",
        hud_occlusion: bool = true => "hudOcclusion",
        crosshair_scale: f32 = 1.0 => "crosshairScale",
        crosshair_scales_with_distance: bool = false => "crosshairScalesWithDistance",
        render_in_game_crosshair_mode: RenderPointerElement = RenderPointerElement::Always => "renderInGameCrosshairMode",
        render_block_outline_mode: RenderPointerElement = RenderPointerElement::Always => "renderBlockOutlineMode",
        hud_opacity: f32 = 1.0 => "hudOpacity",
        menu_background: bool = false => "menuBackground",
        menu_crosshair_scale: f32 = 1.0 => "menuCrosshairScale",
        use_crosshair_occlusion: bool = true => "useCrosshairOcclusion",
        seated_hud_alt_mode: bool = true => "seatedHudAltMode",
        auto_open_keyboard: bool = false => "autoOpenKeyboard",
        force_hardware_detection: i32 = 0 => "forceHardwareDetection",
        radial_mode_hold: bool = true => "radialModeHold",
        physical_keyboard: bool = true => "physicalKeyboard",
        physical_keyboard_scale: f32 = 1.0 => "physicalKeyboardScale",
        physical_keyboard_theme: KeyboardTheme = KeyboardTheme::Default => "physicalKeyboardTheme",
        allow_advanced_bindings: bool = false => "allowAdvancedBindings",
        chat_notifications: ChatNotifications = ChatNotifications::None => "chatNotifications",
        chat_notification_sound: String = "block.note_block.bell".into() => "chatNotificationSound",
        gui_appear_over_block: bool = true => "guiAppearOverBlock",
        float_inventory: bool = true => "floatInventory",
        // @Deprecated fields: Minecraft's own hideGui and fov, kept in VR's file.
        hide_gui: bool = false => "hideGUI",
        mono_fov: f32 = 70.0 => "monoFOV",
    }
    arrays {
        vr_quick_commands: [String; 12] = strings([
            "/gamemode survival",
            "/gamemode creative",
            "/help",
            "/home",
            "/sethome",
            "/spawn",
            "hi!",
            "bye!",
            "follow me!",
            "take this!",
            "thank you!",
            "praise the sun!",
        ]) => "QUICKCOMMAND",
        vr_radial_items: [String; 8] = strings([
            "key.drop",
            "key.chat",
            "vivecraft.key.rotateRight",
            "key.pickItem",
            "vivecraft.key.toggleHandheldCam",
            "vivecraft.key.togglePlayerList",
            "vivecraft.key.rotateLeft",
            "vivecraft.key.quickTorch",
        ]) => "RADIAL",
        vr_radial_items_alt: [String; 8] = strings(["", "", "", "", "", "", "", ""]) => "RADIALALT",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_settings_load_back() {
        let mut s = VRSettings {
            vr_hud_lock_mode: HUDLock::Head,
            hud_distance: 2.0,
            ..VRSettings::default()
        };
        s.vr_radial_items[3] = "key.jump".into();
        let back = VRSettings::load(&s.save());
        assert_eq!(back, s);
    }

    #[test]
    fn unknown_lines_are_kept() {
        let s = VRSettings::load("someNewOption:3\nheadHudScale:0.5\n");
        assert_eq!(s.hud_scale, 0.5);
        assert!(s.save().contains("someNewOption:3"));
    }
}
