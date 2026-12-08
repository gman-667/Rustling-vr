//! `VRSettings.VrOptions`: the options the settings screens show, each with its kind (a toggle,
//! a cycle, a slider and its range), its label and value text (`getButtonDisplayString`), and
//! how a click or a slider changes it (`setOptionValue`, `setOptionFloatValue`), as Vivecraft
//! does through `@SettingField`'s field map.

use crate::settings::lang::Lang;
use crate::settings::vr_settings::{Color, OptionEnum, VRSettings};

/// `LangHelper`'s keys.
pub const YES_KEY: &str = "vivecraft.options.yes";
pub const NO_KEY: &str = "vivecraft.options.no";
pub const ON_KEY: &str = "options.on";
pub const OFF_KEY: &str = "options.off";
/// `VRSettings.DEGREE`.
pub const DEGREE: &str = "\u{00b0}";

/// An option's kind (`VrOptions(isfloat, isbool, min, max, step, decimalPlaces, true, false)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OptionKind {
    pub enum_float: bool,
    pub enum_boolean: bool,
    pub value_min: f32,
    pub value_max: f32,
    pub value_step: f32,
    /// Negative: shown as a percentage.
    pub decimal_places: i32,
    pub boolean_lang_keys: (&'static str, &'static str),
}

const fn flag(isfloat: bool, isbool: bool) -> OptionKind {
    OptionKind {
        enum_float: isfloat,
        enum_boolean: isbool,
        value_min: 0.0,
        value_max: 1.0,
        value_step: 0.0,
        decimal_places: 0,
        boolean_lang_keys: (ON_KEY, OFF_KEY),
    }
}

const fn keys(isbool: bool, t: &'static str, f: &'static str) -> OptionKind {
    let mut k = flag(false, isbool);
    k.boolean_lang_keys = (t, f);
    k
}

const fn float(min: f32, max: f32, step: f32, decimals: i32) -> OptionKind {
    OptionKind {
        enum_float: true,
        enum_boolean: false,
        value_min: min,
        value_max: max,
        value_step: step,
        decimal_places: decimals,
        boolean_lang_keys: (ON_KEY, OFF_KEY),
    }
}

macro_rules! vr_options {
    ($($variant:ident = $kind:expr),+ $(,)?) => {
        /// `VRSettings.VrOptions`, in Vivecraft's order (its ordinal is a button's id).
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum VrOptions { $($variant),+ }
        impl VrOptions {
            pub const ALL: &'static [VrOptions] = &[$(VrOptions::$variant),+];
            /// `name()`.
            pub fn name(self) -> &'static str {
                match self { $(VrOptions::$variant => stringify!($variant)),+ }
            }
            pub fn kind(self) -> OptionKind {
                match self { $(VrOptions::$variant => $kind),+ }
            }
        }
    };
}

vr_options! {
    DUMMY = flag(false, true),
    HUD_SCALE = float(0.35, 2.5, 0.01, -1),
    HUD_DISTANCE = float(0.25, 5.0, 0.01, 2),
    HUD_LOCK_TO = flag(false, true),
    HUD_OPACITY = float(0.15, 1.0, 0.05, -1),
    HUD_HIDE = flag(false, true),
    RENDER_MENU_BACKGROUND = flag(false, true),
    HUD_OCCLUSION = flag(false, true),
    MENU_ALWAYS_FOLLOW_FACE = keys(true, "vivecraft.options.always", "vivecraft.options.seated"),
    CROSSHAIR_OCCLUSION = flag(false, true),
    CROSSHAIR_SCALE = float(0.25, 1.0, 0.01, -1),
    MENU_CROSSHAIR_SCALE = float(0.25, 2.5, 0.05, -1),
    RENDER_CROSSHAIR_MODE = flag(false, true),
    CHAT_NOTIFICATIONS = flag(false, true),
    CHAT_NOTIFICATION_SOUND = flag(false, true),
    CROSSHAIR_SCALES_WITH_DISTANCE = flag(false, true),
    RENDER_BLOCK_OUTLINE_MODE = flag(false, true),
    AUTO_OPEN_KEYBOARD = flag(false, true),
    RADIAL_MODE_HOLD = keys(true, "vivecraft.options.hold", "vivecraft.options.press"),
    PHYSICAL_KEYBOARD = keys(true, "vivecraft.options.keyboard.physical", "vivecraft.options.keyboard.pointer"),
    PHYSICAL_KEYBOARD_SCALE = float(0.75, 1.5, 0.01, -1),
    PHYSICAL_KEYBOARD_THEME = flag(false, false),
    GUI_APPEAR_OVER_BLOCK = flag(false, true),
    FSAA = flag(false, true),
    MIRROR_DISPLAY = flag(false, true),
    MIRROR_EYE = keys(true, "vivecraft.options.left", "vivecraft.options.right"),
    MIXED_REALITY_KEY_COLOR = flag(false, false),
    MIXED_REALITY_RENDER_HANDS = flag(false, true),
    MIXED_REALITY_UNITY_LIKE = keys(true, "vivecraft.options.unity", "vivecraft.options.sidebyside"),
    MIXED_REALITY_UNDISTORTED = flag(false, true),
    MIXED_REALITY_ALPHA_MASK = flag(false, true),
    MIXED_REALITY_FOV = float(0.0, 179.0, 1.0, 0),
    WALK_UP_BLOCKS = flag(false, true),
    MOVEMENT_MULTIPLIER = float(0.15, 1.3, 0.01, 2),
    INERTIA_FACTOR = flag(false, true),
    SIMULATE_FALLING = flag(false, true),
    WEAPON_COLLISION = flag(false, true),
    ALLOW_CRAWLING = flag(false, true),
    LIMIT_TELEPORT = flag(false, true),
    REVERSE_HANDS = flag(false, true),
    STENCIL_ON = flag(false, true),
    BCB_ON = flag(false, true),
    WORLD_SCALE = float(0.0, 29.0, 1.0, 2),
    WORLD_ROTATION = float(0.0, 360.0, 30.0, 0),
    WORLD_ROTATION_INCREMENT = float(-1.0, 4.0, 1.0, 0),
    TOUCH_HOTBAR = flag(false, true),
    PLAY_MODE_SEATED = keys(true, "vivecraft.options.seated", "vivecraft.options.standing"),
    RENDER_SCALEFACTOR = float(0.1, 9.0, 0.1, 0),
    MONO_FOV = float(0.0, 179.0, 1.0, 0),
    HANDHELD_CAMERA_FOV = float(0.0, 179.0, 1.0, 0),
    HANDHELD_CAMERA_RENDER_SCALE = float(0.5, 3.0, 0.25, 0),
    MIXED_REALITY_RENDER_CAMERA_MODEL = keys(true, YES_KEY, NO_KEY),
    REALISTIC_JUMP = flag(false, true),
    REALISTIC_SNEAK = flag(false, true),
    PHYSICAL_GUI = flag(false, true),
    REALISTIC_CLIMB = flag(false, true),
    REALISTIC_SWIM = flag(false, true),
    REALISTIC_ROW = flag(false, true),
    WALK_MULTIPLIER = float(1.0, 10.0, 0.1, 1),
    FREEMOVE_MODE = flag(false, true),
    VEHICLE_ROTATION = flag(false, true),
    RESET_ORIGIN = flag(false, true),
    X_SENSITIVITY = float(0.1, 5.0, 0.01, 2),
    Y_SENSITIVITY = float(0.1, 5.0, 0.01, 2),
    KEYHOLE = float(0.0, 40.0, 5.0, 0),
    FOV_REDUCTION = flag(false, true),
    FOV_REDUCTION_MIN = float(0.1, 0.7, 0.05, 2),
    FOV_REDUCTION_OFFSET = float(0.0, 0.3, 0.01, 2),
    SEATED_HMD = keys(true, "vivecraft.options.hmd", "vivecraft.options.crosshair"),
    SEATED_HUD_XHAIR = keys(true, "vivecraft.options.crosshair", "vivecraft.options.hmd"),
    BACKPACK_SWITCH = flag(false, true),
    ANALOG_MOVEMENT = flag(false, true),
    AUTO_SPRINT = flag(false, true),
    AUTO_SPRINT_THRESHOLD = float(0.5, 1.0, 0.01, 2),
    THIRDPERSON_ITEMTRANSFORMS = flag(false, true),
    BOW_MODE = flag(false, true),
    TELEPORT_DOWN_LIMIT = float(0.0, 16.0, 1.0, 0),
    TELEPORT_UP_LIMIT = float(0.0, 4.0, 1.0, 0),
    TELEPORT_HORIZ_LIMIT = float(0.0, 32.0, 1.0, 0),
    ALLOW_STANDING_ORIGIN_OFFSET = keys(true, YES_KEY, NO_KEY),
    SEATED_FREE_MOVE = keys(true, "vivecraft.options.freemove", "vivecraft.options.teleport"),
    FORCE_STANDING_FREE_MOVE = keys(true, YES_KEY, NO_KEY),
    ALLOW_ADVANCED_BINDINGS = keys(true, YES_KEY, NO_KEY),
    MENU_WORLD_SELECTION = flag(false, false),
    HRTF_SELECTION = flag(false, false),
    RELOAD_EXTERNAL_CAMERA = flag(false, false),
    RIGHT_CLICK_DELAY = flag(false, false),
}

impl VrOptions {
    /// `getEnumOptions(ordinal)`.
    pub fn from_ordinal(ordinal: usize) -> Option<Self> {
        Self::ALL.get(ordinal).copied()
    }

    /// `returnEnumOrdinal()`.
    pub fn ordinal(self) -> usize {
        Self::ALL.iter().position(|o| *o == self).unwrap_or(0)
    }

    /// `snapToStep`.
    pub fn snap_to_step(self, value: f32) -> f32 {
        let step = self.kind().value_step;
        if step > 0.0 { step * (value / step).round() } else { value }
    }

    /// `normalizeValue`: a slider's place (0..1) for `value`.
    pub fn normalize_value(self, value: f32) -> f64 {
        let k = self.kind();
        f64::from((self.snap_to_step(value) - k.value_min) / (k.value_max - k.value_min))
            .clamp(0.0, 1.0)
    }

    /// `denormalizeValue`: the value at a slider's place (0..1).
    pub fn denormalize_value(self, value: f32) -> f64 {
        let k = self.kind();
        let v = k.value_min + (k.value_max - k.value_min) * value.clamp(0.0, 1.0);
        f64::from(self.snap_to_step(v))
    }

    /// The option's own display text (`getDisplayString`), where it has one.
    fn display_string(self, prefix: &str, value: &Value, lang: &Lang) -> Option<String> {
        use VrOptions as O;
        let f = || value.as_f32();
        Some(match self {
            O::HUD_DISTANCE => format!("{prefix}{:.2}m", f()),
            O::HUD_OPACITY => {
                if f() > 0.99 {
                    format!("{prefix}{}", lang.get("vivecraft.options.opaque"))
                } else {
                    return None;
                }
            }
            O::CHAT_NOTIFICATION_SOUND => {
                // Lang.get(the sound event's path).
                let Value::Str(s) = value else { return None };
                let path = s.rsplit(':').next().unwrap_or(s);
                lang.get(path)
            }
            O::MIXED_REALITY_KEY_COLOR => {
                let Value::Color(c) = value else { return None };
                match MR_COLORS.iter().find(|(color, _)| color == c) {
                    Some((_, key)) => format!("{prefix}{}", lang.get(key)),
                    None => format!("{prefix}{} {} {}", c.0, c.1, c.2),
                }
            }
            O::MIXED_REALITY_FOV | O::WORLD_ROTATION | O::HANDHELD_CAMERA_FOV | O::KEYHOLE => {
                format!("{prefix}{:.0}{DEGREE}", f())
            }
            O::WORLD_SCALE => format!("{prefix}{:.2}x", f()),
            O::WORLD_ROTATION_INCREMENT => {
                if f() == 0.0 {
                    format!("{prefix}{}", lang.get("vivecraft.options.smooth"))
                } else {
                    format!("{prefix}{:.0}{DEGREE}", f())
                }
            }
            O::HANDHELD_CAMERA_RENDER_SCALE => format!(
                "{prefix}{}x{}",
                (1920.0 * f()).round() as i32,
                (1080.0 * f()).round() as i32
            ),
            O::TELEPORT_DOWN_LIMIT | O::TELEPORT_UP_LIMIT | O::TELEPORT_HORIZ_LIMIT => {
                let i = value.as_f32() as i32;
                if i > 0 {
                    format!("{prefix}{}", lang.format("vivecraft.options.teleportlimit", &[&i.to_string()]))
                } else {
                    format!("{prefix}{}", lang.get(OFF_KEY))
                }
            }
            O::HRTF_SELECTION => {
                let i = value.as_f32() as i32;
                match i {
                    -1 => format!("{prefix}{}", lang.get(OFF_KEY)),
                    0 => format!("{prefix}{}", lang.get("vivecraft.options.default")),
                    _ => prefix.to_owned(),
                }
            }
            O::RELOAD_EXTERNAL_CAMERA => lang.get(&format!("vivecraft.options.{}", self.name())),
            _ => return None,
        })
    }

    /// `getOptionFloatValue(value)` overrides: the slider's own scale.
    fn option_float_value(self, value: f32) -> Option<f32> {
        match self {
            VrOptions::WORLD_SCALE => Some(world_scale_to_slider(value)),
            VrOptions::WORLD_ROTATION_INCREMENT => Some(match value {
                v if v == 0.0 => -1.0,
                v if v == 10.0 => 0.0,
                v if v == 36.0 => 1.0,
                v if v == 45.0 => 2.0,
                v if v == 90.0 => 3.0,
                v if v == 180.0 => 4.0,
                _ => 2.0,
            }),
            _ => None,
        }
    }

    /// `setOptionFloatValue(value)` overrides: the setting for a slider value.
    fn set_option_float_value(self, value: f32) -> Option<f32> {
        match self {
            VrOptions::WORLD_SCALE => Some(slider_to_world_scale(value)),
            VrOptions::WORLD_ROTATION_INCREMENT => Some(match value {
                v if v == -1.0 => 0.0,
                v if v == 0.0 => 10.0,
                v if v == 1.0 => 36.0,
                v if v == 2.0 => 45.0,
                v if v == 3.0 => 90.0,
                v if v == 4.0 => 180.0,
                _ => 45.0,
            }),
            _ => None,
        }
    }
}

/// `MIXED_REALITY_KEY_COLOR`'s colours.
const MR_COLORS: [(Color, &str); 7] = [
    (Color(0, 0, 0), "vivecraft.options.color.black"),
    (Color(255, 0, 0), "vivecraft.options.color.red"),
    (Color(255, 255, 0), "vivecraft.options.color.yellow"),
    (Color(0, 255, 0), "vivecraft.options.color.green"),
    (Color(0, 255, 255), "vivecraft.options.color.cyan"),
    (Color(0, 0, 255), "vivecraft.options.color.blue"),
    (Color(255, 0, 255), "vivecraft.options.color.magenta"),
];

fn world_scale_to_slider(value: f32) -> f32 {
    if value == 0.1 {
        return 0.0;
    }
    if value == 0.25 {
        return 1.0;
    }
    if (0.5..=2.0).contains(&value) {
        return value / 0.1 - 3.0;
    }
    match value {
        v if v == 3.0 => 18.0,
        v if v == 4.0 => 19.0,
        v if v == 6.0 => 20.0,
        v if v == 8.0 => 21.0,
        v if v == 10.0 => 22.0,
        v if v == 12.0 => 23.0,
        v if v == 16.0 => 24.0,
        v if v == 20.0 => 25.0,
        v if v == 30.0 => 26.0,
        v if v == 50.0 => 27.0,
        v if v == 75.0 => 28.0,
        v if v == 100.0 => 29.0,
        _ => 7.0,
    }
}

fn slider_to_world_scale(value: f32) -> f32 {
    if value == 0.0 {
        0.1
    } else if value == 1.0 {
        0.25
    } else if (2.0..=17.0).contains(&value) {
        value * 0.1 + 0.3
    } else {
        match value {
            v if v == 18.0 => 3.0,
            v if v == 19.0 => 4.0,
            v if v == 20.0 => 6.0,
            v if v == 21.0 => 8.0,
            v if v == 22.0 => 10.0,
            v if v == 23.0 => 12.0,
            v if v == 24.0 => 16.0,
            v if v == 25.0 => 20.0,
            v if v == 26.0 => 30.0,
            v if v == 27.0 => 50.0,
            v if v == 28.0 => 75.0,
            v if v == 29.0 => 100.0,
            _ => 1.0,
        }
    }
}

/// A setting's value, read through the option's field.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Float(f32),
    Int(i32),
    /// An `OptionEnum`: its lang key.
    Enum(String),
    Str(String),
    Color(Color),
}

impl Value {
    fn as_f32(&self) -> f32 {
        match self {
            Value::Float(f) => *f,
            Value::Int(i) => *i as f32,
            Value::Bool(b) => f32::from(u8::from(*b)),
            _ => 0.0,
        }
    }
}

/// `OptionEnum.getLangKey`.
pub fn enum_lang_key<E: OptionEnum>(value: E) -> String {
    match value.name().to_lowercase().as_str() {
        "yes" => return YES_KEY.into(),
        "no" => return NO_KEY.into(),
        "on" => return ON_KEY.into(),
        "off" => return OFF_KEY.into(),
        _ => {}
    }
    format!(
        "vivecraft.options.{}.{}",
        E::CLASS.to_lowercase(),
        value.name().to_lowercase().replace('_', "")
    )
}

impl VRSettings {
    /// The option's value (`fieldEnumMap.get(option)`'s field); None for an option with no
    /// field.
    pub fn option_value(&self, option: VrOptions) -> Option<Value> {
        use Value as V;
        use VrOptions as O;
        let e = |key: String| Some(V::Enum(key));
        match option {
            O::REVERSE_HANDS => Some(V::Bool(self.reverse_hands)),
            O::WORLD_SCALE => Some(V::Float(self.world_scale)),
            O::WORLD_ROTATION => Some(V::Float(self.world_rotation)),
            O::WORLD_ROTATION_INCREMENT => Some(V::Float(self.world_rotation_increment)),
            O::X_SENSITIVITY => Some(V::Float(self.x_sensitivity)),
            O::Y_SENSITIVITY => Some(V::Float(self.y_sensitivity)),
            O::KEYHOLE => Some(V::Float(self.keyhole_x)),
            O::BOW_MODE => e(enum_lang_key(self.bow_mode)),
            O::HRTF_SELECTION => Some(V::Int(self.hrtf_selection)),
            O::RIGHT_CLICK_DELAY => e(enum_lang_key(self.rightclick_delay)),
            O::THIRDPERSON_ITEMTRANSFORMS => Some(V::Bool(self.third_person_items)),
            O::INERTIA_FACTOR => e(enum_lang_key(self.inertia_factor)),
            O::WALK_UP_BLOCKS => Some(V::Bool(self.walk_up_blocks)),
            O::SIMULATE_FALLING => Some(V::Bool(self.simulate_falling)),
            O::WEAPON_COLLISION => e(enum_lang_key(self.weapon_collision)),
            O::MOVEMENT_MULTIPLIER => Some(V::Float(self.movement_speed_multiplier)),
            O::FREEMOVE_MODE => e(enum_lang_key(self.vr_free_move_mode)),
            O::LIMIT_TELEPORT => Some(V::Bool(self.vr_limited_survival_teleport)),
            O::TELEPORT_UP_LIMIT => Some(V::Int(self.vr_teleport_up_limit)),
            O::TELEPORT_DOWN_LIMIT => Some(V::Int(self.vr_teleport_down_limit)),
            O::TELEPORT_HORIZ_LIMIT => Some(V::Int(self.vr_teleport_horiz_limit)),
            O::PLAY_MODE_SEATED => Some(V::Bool(self.seated)),
            O::SEATED_HMD => Some(V::Bool(self.seated_use_hmd)),
            O::REALISTIC_JUMP => Some(V::Bool(self.realistic_jump_enabled)),
            O::REALISTIC_SNEAK => Some(V::Bool(self.realistic_sneak_enabled)),
            O::REALISTIC_CLIMB => Some(V::Bool(self.realistic_climb_enabled)),
            O::REALISTIC_SWIM => Some(V::Bool(self.realistic_swim_enabled)),
            O::REALISTIC_ROW => Some(V::Bool(self.realistic_row_enabled)),
            O::BACKPACK_SWITCH => Some(V::Bool(self.backpack_switching)),
            O::PHYSICAL_GUI => Some(V::Bool(self.physical_gui_enabled)),
            O::WALK_MULTIPLIER => Some(V::Float(self.walk_multiplier)),
            O::ALLOW_CRAWLING => Some(V::Bool(self.allow_crawling)),
            O::BCB_ON => Some(V::Bool(self.vr_show_blue_circle_buddy)),
            O::VEHICLE_ROTATION => Some(V::Bool(self.vehicle_rotation)),
            O::ANALOG_MOVEMENT => Some(V::Bool(self.analog_movement)),
            O::AUTO_SPRINT => Some(V::Bool(self.auto_sprint)),
            O::AUTO_SPRINT_THRESHOLD => Some(V::Float(self.auto_sprint_threshold)),
            O::ALLOW_STANDING_ORIGIN_OFFSET => Some(V::Bool(self.allow_standing_origin_offset)),
            O::SEATED_FREE_MOVE => Some(V::Bool(self.seated_free_move)),
            O::FORCE_STANDING_FREE_MOVE => Some(V::Bool(self.force_standing_free_move)),
            O::FSAA => Some(V::Bool(self.use_fsaa)),
            O::FOV_REDUCTION => Some(V::Bool(self.use_fov_reduction)),
            O::FOV_REDUCTION_OFFSET => Some(V::Float(self.fov_redutionc_offset)),
            O::FOV_REDUCTION_MIN => Some(V::Float(self.fov_reduction_min)),
            O::STENCIL_ON => Some(V::Bool(self.vr_use_stencil)),
            O::RENDER_SCALEFACTOR => Some(V::Float(self.render_scale_factor)),
            O::MIRROR_DISPLAY => e(enum_lang_key(self.display_mirror_mode)),
            O::MIRROR_EYE => Some(V::Bool(self.display_mirror_left_eye)),
            O::MENU_WORLD_SELECTION => e(enum_lang_key(self.menu_world_selection)),
            O::MIXED_REALITY_KEY_COLOR => Some(V::Color(self.mixed_reality_key_color)),
            O::MIXED_REALITY_RENDER_HANDS => Some(V::Bool(self.mixed_reality_render_hands)),
            O::MIXED_REALITY_UNITY_LIKE => Some(V::Bool(self.mixed_reality_unity_like)),
            O::MIXED_REALITY_UNDISTORTED => Some(V::Bool(self.mixed_reality_undistorted)),
            O::MIXED_REALITY_ALPHA_MASK => Some(V::Bool(self.mixed_reality_alpha_mask)),
            O::MIXED_REALITY_FOV => Some(V::Float(self.mixed_reality_fov)),
            O::HANDHELD_CAMERA_FOV => Some(V::Float(self.hand_camera_fov)),
            O::HANDHELD_CAMERA_RENDER_SCALE => Some(V::Float(self.hand_camera_res_scale)),
            O::MIXED_REALITY_RENDER_CAMERA_MODEL => {
                Some(V::Bool(self.mixed_reality_render_camera_model))
            }
            O::TOUCH_HOTBAR => Some(V::Bool(self.vr_touch_hotbar)),
            O::HUD_SCALE => Some(V::Float(self.hud_scale)),
            O::HUD_DISTANCE => Some(V::Float(self.hud_distance)),
            O::MENU_ALWAYS_FOLLOW_FACE => Some(V::Bool(self.menu_always_follow_face)),
            O::HUD_LOCK_TO => e(enum_lang_key(self.vr_hud_lock_mode)),
            O::HUD_OCCLUSION => Some(V::Bool(self.hud_occlusion)),
            O::CROSSHAIR_SCALE => Some(V::Float(self.crosshair_scale)),
            O::CROSSHAIR_SCALES_WITH_DISTANCE => Some(V::Bool(self.crosshair_scales_with_distance)),
            O::RENDER_CROSSHAIR_MODE => e(enum_lang_key(self.render_in_game_crosshair_mode)),
            O::RENDER_BLOCK_OUTLINE_MODE => e(enum_lang_key(self.render_block_outline_mode)),
            O::HUD_OPACITY => Some(V::Float(self.hud_opacity)),
            O::RENDER_MENU_BACKGROUND => Some(V::Bool(self.menu_background)),
            O::MENU_CROSSHAIR_SCALE => Some(V::Float(self.menu_crosshair_scale)),
            O::CROSSHAIR_OCCLUSION => Some(V::Bool(self.use_crosshair_occlusion)),
            O::SEATED_HUD_XHAIR => Some(V::Bool(self.seated_hud_alt_mode)),
            O::AUTO_OPEN_KEYBOARD => Some(V::Bool(self.auto_open_keyboard)),
            O::RADIAL_MODE_HOLD => Some(V::Bool(self.radial_mode_hold)),
            O::PHYSICAL_KEYBOARD => Some(V::Bool(self.physical_keyboard)),
            O::PHYSICAL_KEYBOARD_SCALE => Some(V::Float(self.physical_keyboard_scale)),
            O::PHYSICAL_KEYBOARD_THEME => e(enum_lang_key(self.physical_keyboard_theme)),
            O::ALLOW_ADVANCED_BINDINGS => Some(V::Bool(self.allow_advanced_bindings)),
            O::CHAT_NOTIFICATIONS => e(enum_lang_key(self.chat_notifications)),
            O::CHAT_NOTIFICATION_SOUND => Some(V::Str(self.chat_notification_sound.clone())),
            O::GUI_APPEAR_OVER_BLOCK => Some(V::Bool(self.gui_appear_over_block)),
            O::HUD_HIDE => Some(V::Bool(self.hide_gui)),
            O::MONO_FOV => Some(V::Float(self.mono_fov)),
            O::DUMMY | O::RESET_ORIGIN | O::RELOAD_EXTERNAL_CAMERA => None,
        }
    }

    /// `getButtonDisplayString(option)`.
    pub fn get_button_display_string(&self, option: VrOptions, lang: &Lang) -> String {
        let var2 = lang.get(&format!("vivecraft.options.{}", option.name()));
        let var4 = format!("{var2}: ");
        let Some(obj) = self.option_value(option) else {
            return var2;
        };
        if option == VrOptions::HUD_HIDE {
            // Minecraft's own hideGui.
            let yes = if self.hide_gui { YES_KEY } else { NO_KEY };
            return format!("{var4}{}", lang.get(yes));
        }
        if let Some(s) = option.display_string(&var4, &obj, lang) {
            return s;
        }
        let kind = option.kind();
        match obj {
            Value::Bool(b) => {
                let (t, f) = kind.boolean_lang_keys;
                format!("{var4}{}", lang.get(if b { t } else { f }))
            }
            Value::Float(v) => {
                if kind.decimal_places < 0 {
                    format!("{var4}{}%", (v * 100.0).round() as i32)
                } else {
                    format!("{var4}{:.*}", kind.decimal_places as usize, v)
                }
            }
            Value::Enum(key) => format!("{var4}{}", lang.get(&key)),
            Value::Int(i) => format!("{var4}{i}"),
            Value::Str(s) => format!("{var4}{s}"),
            Value::Color(c) => format!("{var4}{} {} {}", c.0, c.1, c.2),
        }
    }

    /// `getOptionFloatValue(option)`: a slider's value.
    pub fn get_option_float_value(&self, option: VrOptions) -> f32 {
        let Some(value) = self.option_value(option) else { return 0.0 };
        let value = value.as_f32();
        option.option_float_value(value).unwrap_or(value)
    }

    /// `setOptionValue(option)`: a click on a non-slider option: a toggle flips, a cycle goes
    /// on to the next value. Then `onOptionChange` and `saveOptions` (the caller saves).
    pub fn set_option_value(&mut self, option: VrOptions) {
        use VrOptions as O;
        fn flip(b: &mut bool) {
            *b = !*b;
        }
        match option {
            O::REVERSE_HANDS => flip(&mut self.reverse_hands),
            O::BOW_MODE => self.bow_mode = self.bow_mode.next(),
            O::HRTF_SELECTION => {
                // No HRTF list on Android's audio: Off and Default only.
                self.hrtf_selection = if self.hrtf_selection >= 0 { -1 } else { 0 };
            }
            O::RIGHT_CLICK_DELAY => self.rightclick_delay = self.rightclick_delay.next(),
            O::THIRDPERSON_ITEMTRANSFORMS => flip(&mut self.third_person_items),
            O::INERTIA_FACTOR => self.inertia_factor = self.inertia_factor.next(),
            O::WALK_UP_BLOCKS => flip(&mut self.walk_up_blocks),
            O::SIMULATE_FALLING => flip(&mut self.simulate_falling),
            O::WEAPON_COLLISION => self.weapon_collision = self.weapon_collision.next(),
            O::FREEMOVE_MODE => self.vr_free_move_mode = self.vr_free_move_mode.next(),
            O::LIMIT_TELEPORT => flip(&mut self.vr_limited_survival_teleport),
            O::PLAY_MODE_SEATED => flip(&mut self.seated),
            O::SEATED_HMD => flip(&mut self.seated_use_hmd),
            O::REALISTIC_JUMP => flip(&mut self.realistic_jump_enabled),
            O::REALISTIC_SNEAK => flip(&mut self.realistic_sneak_enabled),
            O::REALISTIC_CLIMB => flip(&mut self.realistic_climb_enabled),
            O::REALISTIC_SWIM => flip(&mut self.realistic_swim_enabled),
            O::REALISTIC_ROW => flip(&mut self.realistic_row_enabled),
            O::BACKPACK_SWITCH => flip(&mut self.backpack_switching),
            O::PHYSICAL_GUI => flip(&mut self.physical_gui_enabled),
            O::ALLOW_CRAWLING => flip(&mut self.allow_crawling),
            O::BCB_ON => flip(&mut self.vr_show_blue_circle_buddy),
            O::VEHICLE_ROTATION => flip(&mut self.vehicle_rotation),
            O::ANALOG_MOVEMENT => flip(&mut self.analog_movement),
            O::AUTO_SPRINT => flip(&mut self.auto_sprint),
            O::ALLOW_STANDING_ORIGIN_OFFSET => flip(&mut self.allow_standing_origin_offset),
            O::SEATED_FREE_MOVE => flip(&mut self.seated_free_move),
            O::FORCE_STANDING_FREE_MOVE => flip(&mut self.force_standing_free_move),
            O::FSAA => flip(&mut self.use_fsaa),
            O::FOV_REDUCTION => flip(&mut self.use_fov_reduction),
            O::STENCIL_ON => flip(&mut self.vr_use_stencil),
            O::MIRROR_DISPLAY => {
                let mut mode = self.display_mirror_mode.next();
                if mode == crate::settings::vr_settings::MirrorMode::MixedReality {
                    mode = mode.next();
                }
                self.display_mirror_mode = mode;
            }
            O::MIRROR_EYE => flip(&mut self.display_mirror_left_eye),
            O::MENU_WORLD_SELECTION => {
                self.menu_world_selection = self.menu_world_selection.next();
            }
            O::MIXED_REALITY_KEY_COLOR => {
                let index = MR_COLORS
                    .iter()
                    .position(|(c, _)| *c == self.mixed_reality_key_color);
                self.mixed_reality_key_color = match index {
                    Some(i) if i + 1 < MR_COLORS.len() => MR_COLORS[i + 1].0,
                    _ => MR_COLORS[0].0,
                };
            }
            O::MIXED_REALITY_RENDER_HANDS => flip(&mut self.mixed_reality_render_hands),
            O::MIXED_REALITY_UNITY_LIKE => flip(&mut self.mixed_reality_unity_like),
            O::MIXED_REALITY_UNDISTORTED => flip(&mut self.mixed_reality_undistorted),
            O::MIXED_REALITY_ALPHA_MASK => flip(&mut self.mixed_reality_alpha_mask),
            O::MIXED_REALITY_RENDER_CAMERA_MODEL => {
                flip(&mut self.mixed_reality_render_camera_model);
            }
            O::TOUCH_HOTBAR => flip(&mut self.vr_touch_hotbar),
            O::MENU_ALWAYS_FOLLOW_FACE => flip(&mut self.menu_always_follow_face),
            O::HUD_LOCK_TO => self.vr_hud_lock_mode = self.vr_hud_lock_mode.next(),
            O::HUD_OCCLUSION => flip(&mut self.hud_occlusion),
            O::CROSSHAIR_SCALES_WITH_DISTANCE => flip(&mut self.crosshair_scales_with_distance),
            O::RENDER_CROSSHAIR_MODE => {
                self.render_in_game_crosshair_mode = self.render_in_game_crosshair_mode.next();
            }
            O::RENDER_BLOCK_OUTLINE_MODE => {
                self.render_block_outline_mode = self.render_block_outline_mode.next();
            }
            O::RENDER_MENU_BACKGROUND => flip(&mut self.menu_background),
            O::CROSSHAIR_OCCLUSION => flip(&mut self.use_crosshair_occlusion),
            O::SEATED_HUD_XHAIR => flip(&mut self.seated_hud_alt_mode),
            O::AUTO_OPEN_KEYBOARD => flip(&mut self.auto_open_keyboard),
            O::RADIAL_MODE_HOLD => flip(&mut self.radial_mode_hold),
            O::PHYSICAL_KEYBOARD => flip(&mut self.physical_keyboard),
            O::PHYSICAL_KEYBOARD_THEME => {
                self.physical_keyboard_theme = self.physical_keyboard_theme.next();
            }
            O::ALLOW_ADVANCED_BINDINGS => flip(&mut self.allow_advanced_bindings),
            O::CHAT_NOTIFICATIONS => self.chat_notifications = self.chat_notifications.next(),
            O::CHAT_NOTIFICATION_SOUND => {
                // Vivecraft steps through the sound registry; the bell and a few others here.
                const SOUNDS: [&str; 4] = [
                    "block.note_block.bell",
                    "block.note_block.chime",
                    "block.note_block.pling",
                    "entity.experience_orb.pickup",
                ];
                let i = SOUNDS
                    .iter()
                    .position(|s| *s == self.chat_notification_sound)
                    .map_or(0, |i| (i + 1) % SOUNDS.len());
                self.chat_notification_sound = SOUNDS[i].into();
            }
            O::GUI_APPEAR_OVER_BLOCK => flip(&mut self.gui_appear_over_block),
            O::HUD_HIDE => flip(&mut self.hide_gui),
            _ => return,
        }
        self.on_option_change(option);
    }

    /// `setOptionFloatValue(option, value)`: a slider moved to `value`.
    pub fn set_option_float_value(&mut self, option: VrOptions, value: f32) {
        use VrOptions as O;
        if option == O::WORLD_ROTATION {
            // `mc.vr.seatedRot = value` (seated play's turn), and no field change.
            self.world_rotation = value;
            self.on_option_change(option);
            return;
        }
        let f = option.set_option_float_value(value).unwrap_or(value);
        match option {
            O::WORLD_SCALE => self.world_scale = f,
            O::WORLD_ROTATION_INCREMENT => self.world_rotation_increment = f,
            O::X_SENSITIVITY => self.x_sensitivity = f,
            O::Y_SENSITIVITY => self.y_sensitivity = f,
            O::KEYHOLE => self.keyhole_x = f,
            O::MOVEMENT_MULTIPLIER => self.movement_speed_multiplier = f,
            O::TELEPORT_UP_LIMIT => self.vr_teleport_up_limit = f as i32,
            O::TELEPORT_DOWN_LIMIT => self.vr_teleport_down_limit = f as i32,
            O::TELEPORT_HORIZ_LIMIT => self.vr_teleport_horiz_limit = f as i32,
            O::WALK_MULTIPLIER => self.walk_multiplier = f,
            O::AUTO_SPRINT_THRESHOLD => self.auto_sprint_threshold = f,
            O::FOV_REDUCTION_OFFSET => self.fov_redutionc_offset = f,
            O::FOV_REDUCTION_MIN => self.fov_reduction_min = f,
            O::RENDER_SCALEFACTOR => self.render_scale_factor = f,
            O::MIXED_REALITY_FOV => self.mixed_reality_fov = f,
            O::HANDHELD_CAMERA_FOV => self.hand_camera_fov = f,
            O::HANDHELD_CAMERA_RENDER_SCALE => self.hand_camera_res_scale = f,
            O::HUD_SCALE => self.hud_scale = f,
            O::HUD_DISTANCE => self.hud_distance = f,
            O::CROSSHAIR_SCALE => self.crosshair_scale = f,
            O::HUD_OPACITY => self.hud_opacity = f,
            O::MENU_CROSSHAIR_SCALE => self.menu_crosshair_scale = f,
            O::PHYSICAL_KEYBOARD_SCALE => self.physical_keyboard_scale = f,
            O::MONO_FOV => self.mono_fov = f,
            _ => return,
        }
        self.on_option_change(option);
    }

    /// `onOptionChange`, what it does to the settings themselves.
    fn on_option_change(&mut self, option: VrOptions) {
        if option == VrOptions::WORLD_ROTATION_INCREMENT {
            self.world_rotation = 0.0;
        }
    }

    /// `loadDefault(option)`: the option back to its default.
    pub fn load_default(&mut self, option: VrOptions) {
        let defaults = VRSettings::default();
        let hide_gui = self.hide_gui;
        let mut copy = defaults.clone();
        // Copy the one field over: through its value, set on a default copy and read back.
        if let Some(value) = defaults.option_value(option) {
            copy = self.clone();
            copy.set_value(option, value);
        }
        *self = copy;
        if option != VrOptions::HUD_HIDE {
            self.hide_gui = hide_gui;
        }
    }

    /// Sets the option's field to `value` (as `option_value` gives it).
    fn set_value(&mut self, option: VrOptions, value: Value) {
        // A toggle or a cycle steps until it reads `value`; a slider is set directly.
        match value {
            Value::Float(f) => {
                let f = option.option_float_value(f).unwrap_or(f);
                self.set_option_float_value(option, f);
            }
            Value::Int(i) if option.kind().enum_float => {
                self.set_option_float_value(option, i as f32);
            }
            other => {
                for _ in 0..32 {
                    if self.option_value(option).as_ref() == Some(&other) {
                        break;
                    }
                    self.set_option_value(option);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_lock_cycles_and_reads_as_vivecraft() {
        let lang = Lang::en_us();
        let mut s = VRSettings::default();
        assert_eq!(
            s.get_button_display_string(VrOptions::HUD_LOCK_TO, &lang),
            "HUD Orientation Lock: Wrist"
        );
        s.set_option_value(VrOptions::HUD_LOCK_TO);
        assert_eq!(
            s.get_button_display_string(VrOptions::HUD_LOCK_TO, &lang),
            "HUD Orientation Lock: Hand"
        );
        s.load_default(VrOptions::HUD_LOCK_TO);
        assert_eq!(s.vr_hud_lock_mode, crate::settings::vr_settings::HUDLock::Wrist);
    }

    #[test]
    fn world_scale_slider() {
        let mut s = VRSettings::default();
        assert_eq!(s.get_option_float_value(VrOptions::WORLD_SCALE), 7.0);
        s.set_option_float_value(VrOptions::WORLD_SCALE, 18.0);
        assert_eq!(s.world_scale, 3.0);
    }
}
