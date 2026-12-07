//! `org.vivecraft.gui.PhysicalKeyboard`: the 3D keyboard floating under the face, whose keys
//! are pressed by poking them with the controllers.
//!
//! Each key is a box in the keyboard's own space (metres; x along a row, y down the rows, z
//! out of its face), laid out as Vivecraft lays them. `KeyboardHandler` places the keyboard in
//! the room (`Pos_room`, `Rotation_room`). Key presses come back as `KeyboardEvent`s
//! (Vivecraft's `InputSimulator` calls, the click sound and the haptic pulses) and `render`
//! returns the boxes, their colours (per `KeyboardTheme`) and labels for the game to draw.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use glam::{Quat, Vec3};

use crate::gameplay::screenhandlers::radial_handler::ControllerType;
use crate::settings::VRSettings;
use crate::settings::vr_settings::KeyboardTheme;

/// The GLFW key codes Vivecraft's keyboards press (`GLFW.GLFW_KEY_*`).
pub mod glfw {
    pub const KEY_C: i32 = 67;
    pub const KEY_V: i32 = 86;
    pub const KEY_X: i32 = 88;
    pub const KEY_SLASH: i32 = 47;
    pub const KEY_ESCAPE: i32 = 256;
    pub const KEY_ENTER: i32 = 257;
    pub const KEY_TAB: i32 = 258;
    pub const KEY_BACKSPACE: i32 = 259;
    pub const KEY_RIGHT: i32 = 262;
    pub const KEY_LEFT: i32 = 263;
    pub const KEY_DOWN: i32 = 264;
    pub const KEY_UP: i32 = 265;
    pub const KEY_LEFT_CONTROL: i32 = 341;
}

/// What the keyboards ask of the game, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyboardEvent {
    /// `InputSimulator.typeChar(c)`: `keyboardHandler.charTyped(window, c, 0)`.
    TypeChar(char),
    /// `InputSimulator.pressKey(key)`: a GLFW key code pressed.
    PressKey(i32),
    /// `InputSimulator.releaseKey(key)`.
    ReleaseKey(i32),
    /// `SimpleSoundInstance.forUI(SoundEvents.UI_BUTTON_CLICK, 1.0F)` played.
    ClickSound,
    /// `MCVR.triggerHapticPulse(controller, duration)`.
    HapticPulse(ControllerType, i32),
}

/// `RGBAColor`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RgbaColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl RgbaColor {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// `RGBAColor(int, int, int, int)`: 0..255 each.
    pub fn from_ints(r: i32, g: i32, b: i32, a: i32) -> Self {
        Self::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0)
    }

    /// `RGBAColor.fromHSB`.
    pub fn from_hsb(hue: f32, saturation: f32, brightness: f32) -> Self {
        let mut color = Self::new(1.0, 1.0, 1.0, 1.0);
        if saturation == 0.0 {
            color.r = brightness;
            color.g = brightness;
            color.b = brightness;
        } else {
            let f = (hue - hue.floor()) * 6.0;
            let f1 = f - f.floor();
            let f2 = brightness * (1.0 - saturation);
            let f3 = brightness * (1.0 - saturation * f1);
            let f4 = brightness * (1.0 - saturation * (1.0 - f1));
            let (r, g, b) = match f as i32 {
                0 => (brightness, f4, f2),
                1 => (f3, brightness, f2),
                2 => (f2, brightness, f4),
                3 => (f2, f3, brightness),
                4 => (f4, f2, brightness),
                5 => (brightness, f2, f3),
                _ => (color.r, color.g, color.b),
            };
            color.r = r;
            color.g = g;
            color.b = b;
        }
        color
    }

    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

/// Minecraft's `AABB`, in doubles as Vivecraft's keys keep them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: f64,
}

impl Aabb {
    /// `new AABB(x1, y1, z1, x2, y2, z2)`: the corners sorted.
    pub fn new(x1: f64, y1: f64, z1: f64, x2: f64, y2: f64, z2: f64) -> Self {
        Self {
            min_x: x1.min(x2),
            min_y: y1.min(y2),
            min_z: z1.min(z2),
            max_x: x1.max(x2),
            max_y: y1.max(y2),
            max_z: z1.max(z2),
        }
    }

    /// `move(x, y, z)`.
    pub fn moved(&self, x: f64, y: f64, z: f64) -> Self {
        Self::new(
            self.min_x + x,
            self.min_y + y,
            self.min_z + z,
            self.max_x + x,
            self.max_y + y,
            self.max_z + z,
        )
    }

    /// `expandTowards(x, y, z)`.
    pub fn expand_towards(&self, x: f64, y: f64, z: f64) -> Self {
        let mut b = *self;
        if x < 0.0 {
            b.min_x += x;
        } else if x > 0.0 {
            b.max_x += x;
        }
        if y < 0.0 {
            b.min_y += y;
        } else if y > 0.0 {
            b.max_y += y;
        }
        if z < 0.0 {
            b.min_z += z;
        } else if z > 0.0 {
            b.max_z += z;
        }
        b
    }

    /// `contains(Vec3)`.
    pub fn contains(&self, x: f64, y: f64, z: f64) -> bool {
        x >= self.min_x
            && x < self.max_x
            && y >= self.min_y
            && y < self.max_y
            && z >= self.min_z
            && z < self.max_z
    }
}

/// What a key's `onPressed` does (Vivecraft's anonymous `KeyButton` subclasses).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    /// A character key (ids 0..): types it, drops a non-sticky Shift, and presses GLFW's `/`
    /// too when no screen is open.
    Char(char),
    /// The two Shift keys (1000, 1001): toggles Shift; twice within 400 ms makes it sticky.
    Shift,
    /// Space (1002): types ' '.
    Space,
    /// Tab, Esc, Bksp, Enter and the arrows: the key pressed and released.
    Key(i32),
    /// Cut, Copy, Paste: the key pressed and released with Left Control held.
    Ctrl(i32),
}

/// `PhysicalKeyboard.KeyButton`.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyButton {
    pub id: i32,
    pub label: String,
    pub bounding_box: Aabb,
    pub color: RgbaColor,
    pub pressed: bool,
    pub kind: KeyKind,
}

impl KeyButton {
    /// `KeyButton(id, label, x, y, width, height)`, `scale` being the keyboard's.
    #[allow(clippy::too_many_arguments)]
    fn new(id: i32, label: String, kind: KeyKind, x: f32, y: f32, w: f32, h: f32, scale: f32) -> Self {
        Self {
            id,
            label,
            bounding_box: Aabb::new(
                f64::from(x),
                f64::from(y),
                0.0,
                f64::from(x + w),
                f64::from(y + h),
                0.028 * f64::from(scale),
            ),
            color: RgbaColor::new(1.0, 1.0, 1.0, 0.5),
            pressed: false,
            kind,
        }
    }

    /// `getRenderBoundingBox`: a pressed key sinks 12 mm (at scale 1).
    pub fn render_bounding_box(&self, scale: f32) -> Aabb {
        if self.pressed {
            self.bounding_box.moved(0.0, 0.0, 0.012 * f64::from(scale))
        } else {
            self.bounding_box
        }
    }

    /// `getCollisionBoundingBox`: a pressed key stays pressed 8 cm further in (unscaled).
    pub fn collision_bounding_box(&self) -> Aabb {
        if self.pressed {
            self.bounding_box.expand_towards(0.0, 0.0, 0.08)
        } else {
            self.bounding_box
        }
    }

    /// `getRenderColor` (with the Shift keys' override).
    pub fn render_color(&self, shift: bool, shift_sticky: bool) -> RgbaColor {
        if self.kind == KeyKind::Shift && shift {
            let v = if self.pressed { 1.0 } else { 0.5 };
            let mut color = RgbaColor::new(v, v, 0.0, 0.5);
            if !shift_sticky {
                color.r = 0.0;
            }
            return color;
        }
        let mut color = self.color;
        if !self.pressed {
            color.r *= 0.5;
            color.g *= 0.5;
            color.b *= 0.5;
        }
        color
    }
}

/// `KeyboardTheme.assignColor(button)`.
pub fn assign_color(theme: KeyboardTheme, button: &mut KeyButton) {
    let c = &mut button.color;
    match theme {
        KeyboardTheme::Default => (c.r, c.g, c.b) = (1.0, 1.0, 1.0),
        KeyboardTheme::Red => (c.r, c.g, c.b) = (1.0, 0.0, 0.0),
        KeyboardTheme::Green => (c.r, c.g, c.b) = (0.0, 1.0, 0.0),
        KeyboardTheme::Blue => (c.r, c.g, c.b) = (0.0, 0.0, 1.0),
        KeyboardTheme::Black => (c.r, c.g, c.b) = (0.0, 0.0, 0.0),
        KeyboardTheme::Grass => {
            // The top row grass, the rest dirt (at scale 1).
            if button.bounding_box.max_y < 0.07 {
                (c.r, c.g, c.b) = (0.321, 0.584, 0.184);
            } else {
                (c.r, c.g, c.b) = (0.607, 0.462, 0.325);
            }
        }
        KeyboardTheme::Bees => {
            let val = if button.bounding_box.max_x % 0.2 < 0.1 { 1.0 } else { 0.0 };
            (c.r, c.g, c.b) = (val, val, 0.0);
        }
        KeyboardTheme::Aesthetic => {
            if button.id >= 1000 {
                (c.r, c.g, c.b) = (0.0, 1.0, 1.0);
            } else {
                (c.r, c.g, c.b) = (1.0, 0.0, 1.0);
            }
        }
        KeyboardTheme::Dose => {
            let even = button.id % 2 == 0;
            c.r = if even { 0.5 } else { 0.0 };
            c.g = if even { 0.0 } else { 1.0 };
            c.b = if even { 1.0 } else { 0.0 };
        }
        // Handled elsewhere (the theme file, in `render`).
        KeyboardTheme::Custom => {}
    }
}

/// One key as `render` draws it, in the keyboard's space after `render`'s
/// `translate(-center)`: the caller puts that at `KeyboardHandler.pos_room`, turned by
/// `rotation_room` and scaled by the world scale (`GameRenderer.renderPhysicalKeyboard`).
#[derive(Clone, Debug, PartialEq)]
pub struct KeyBox {
    pub id: i32,
    /// `getRenderBoundingBox`'s corners: drawn as a box (`drawBox`, six quads, no culling,
    /// depth ignored, alpha blended).
    pub min: Vec3,
    pub max: Vec3,
    /// `getRenderColor`.
    pub color: [f32; 4],
    pub label: String,
    /// Where its label is drawn: `font.drawInBatch(label, 0, 0, 0xFFFFFFFF, no shadow, full
    /// light)` after `translate(label_pos)` and `scale(text_scale, text_scale, 1)`.
    pub label_pos: Vec3,
}

/// What `render` draws.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyboardRender {
    pub keys: Vec<KeyBox>,
    /// `textScale`: `0.002 * scale`.
    pub text_scale: f32,
}

/// `pressedKey[i]`: Vivecraft holds the `KeyButton` object itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PressedKey {
    /// The key at this index of `keys`.
    Live(usize),
    /// A key from before `init` with no key of its id now: Vivecraft keeps the old object,
    /// which no new key is and whose unpress changes nothing; kept.
    Orphan,
}

const ROWS: i32 = 4;
const COLUMNS: i32 = 13;
const SPACING: f32 = 0.0064;
const KEY_WIDTH: f32 = 0.04;
const KEY_HEIGHT: f32 = 0.04;
const KEY_WIDTH_SPECIAL: f32 = KEY_WIDTH * 2.0 + SPACING;

/// `PhysicalKeyboard`.
#[derive(Clone, Debug)]
pub struct PhysicalKeyboard {
    reinit: bool,
    shift: bool,
    shift_sticky: bool,
    keys: Vec<KeyButton>,
    rows: i32,
    columns: i32,
    spacing: f32,
    key_width: f32,
    key_height: f32,
    key_width_special: f32,
    scale: f32,
    pressed_key: [Option<PressedKey>; 2],
    press_time: [i64; 2],
    press_repeat_time: [i64; 2],
    shift_press_time: i64,
    last_pressed_shift: bool,
    easter_egg_index: usize,
    easter_egg_active: bool,
    custom_theme: HashMap<i32, RgbaColor>,
    /// `mc.gameDirectory`, where the Custom theme's `keyboardtheme.txt` is; None skips the file.
    pub game_directory: Option<PathBuf>,
}

impl Default for PhysicalKeyboard {
    fn default() -> Self {
        Self {
            reinit: false,
            shift: false,
            shift_sticky: false,
            keys: Vec::new(),
            rows: 0,
            columns: 0,
            spacing: 0.0,
            key_width: 0.0,
            key_height: 0.0,
            key_width_special: 0.0,
            scale: 1.0,
            pressed_key: [None, None],
            press_time: [0, 0],
            press_repeat_time: [0, 0],
            shift_press_time: 0,
            last_pressed_shift: false,
            easter_egg_index: 0,
            easter_egg_active: false,
            custom_theme: HashMap::new(),
            game_directory: None,
        }
    }
}

/// `easterEggText`: Vivecraft keeps it XORed with 0xce.
fn easter_egg_text() -> String {
    let data: [u8; 13] = [0xbc, 0xa1, 0xb7, 0xaf, 0xa2, 0xee, 0xbc, 0xaf, 0xa7, 0xa0, 0xac, 0xa1, 0xb9];
    let bytes: Vec<u8> = data.iter().map(|b| b ^ 0xce).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

impl PhysicalKeyboard {
    /// `init`: every key laid out again (for the scale and Shift), the held keys found again by
    /// id, and the Custom theme's file read (or its template written).
    pub fn init(&mut self, settings: &VRSettings) {
        let old_pressed_ids = self.pressed_key.map(|p| match p {
            Some(PressedKey::Live(i)) => Some(Some(self.keys[i].id)),
            Some(PressedKey::Orphan) => Some(None),
            None => None,
        });
        self.keys.clear();
        self.rows = ROWS;
        self.columns = COLUMNS;
        self.spacing = SPACING * self.scale;
        self.key_width = KEY_WIDTH * self.scale;
        self.key_height = KEY_HEIGHT * self.scale;
        self.key_width_special = KEY_WIDTH_SPECIAL * self.scale;
        let scale = self.scale;
        let (s, kw, kh, kws) = (self.spacing, self.key_width, self.key_height, self.key_width_special);

        let chars: Vec<char> = if self.shift {
            settings.keyboard_keys_shift.chars().collect()
        } else {
            settings.keyboard_keys.chars().collect()
        };
        let calc_rows = chars.len() as f32 / self.columns as f32;
        if (self.rows as f32 - calc_rows).abs() > 0.01 {
            // Mth.ceil
            self.rows = calc_rows.ceil() as i32;
        }

        for i in 0..self.rows {
            for j in 0..self.columns {
                let k = i * self.columns + j;
                let c0 = chars.get(k as usize).copied().unwrap_or(' ');
                self.keys.push(KeyButton::new(
                    k,
                    c0.to_string(),
                    KeyKind::Char(c0),
                    kws + s + j as f32 * (kw + s),
                    i as f32 * (kh + s),
                    kw,
                    kh,
                    scale,
                ));
            }
        }
        let cols = self.columns as f32;
        let rows = self.rows as f32;
        for l in 0..2 {
            let x = if l == 1 { kws + s + cols * (kw + s) } else { 0.0 };
            self.keys.push(KeyButton::new(
                1000 + l,
                "Shift".into(),
                KeyKind::Shift,
                x,
                3.0 * (kh + s),
                kws,
                kh,
                scale,
            ));
        }
        let keys = &mut self.keys;
        let mut add = |id: i32, label: &str, kind: KeyKind, x: f32, y: f32, w: f32| {
            keys.push(KeyButton::new(id, label.into(), kind, x, y, w, kh, scale));
        };
        add(
            1002,
            " ",
            KeyKind::Space,
            kws + s + (cols - 5.0) / 2.0 * (kw + s),
            rows * (kh + s),
            5.0 * (kw + s) - s,
        );
        add(1003, "Tab", KeyKind::Key(glfw::KEY_TAB), 0.0, kh + s, kws);
        add(1004, "Esc", KeyKind::Key(glfw::KEY_ESCAPE), 0.0, 0.0, kws);
        add(1005, "Bksp", KeyKind::Key(glfw::KEY_BACKSPACE), kws + s + cols * (kw + s), 0.0, kws);
        add(1006, "Enter", KeyKind::Key(glfw::KEY_ENTER), kws + s + cols * (kw + s), 2.0 * (kh + s), kws);
        // The arrows are placed at rows 4 and 5 whatever `rows` is; kept.
        add(1007, "\u{2191}", KeyKind::Key(glfw::KEY_UP), kws + s + (cols + 1.0) * (kw + s), 4.0 * (kh + s), kw);
        add(1008, "\u{2193}", KeyKind::Key(glfw::KEY_DOWN), kws + s + (cols + 1.0) * (kw + s), 5.0 * (kh + s), kw);
        add(1009, "\u{2190}", KeyKind::Key(glfw::KEY_LEFT), kws + s + cols * (kw + s), 5.0 * (kh + s), kw);
        add(1010, "\u{2192}", KeyKind::Key(glfw::KEY_RIGHT), kws + s + (cols + 2.0) * (kw + s), 5.0 * (kh + s), kw);
        add(1011, "Cut", KeyKind::Ctrl(glfw::KEY_X), 1.0 * (kws + s), -1.0 * (kh + s), kws);
        add(1012, "Copy", KeyKind::Ctrl(glfw::KEY_C), 2.0 * (kws + s), -1.0 * (kh + s), kws);
        add(1013, "Paste", KeyKind::Ctrl(glfw::KEY_V), 3.0 * (kws + s), -1.0 * (kh + s), kws);

        for i1 in 0..2 {
            let Some(old) = old_pressed_ids[i1] else { continue };
            let found = old.and_then(|id| self.keys.iter().position(|k| k.id == id));
            self.pressed_key[i1] = Some(match found {
                Some(idx) => {
                    self.keys[idx].pressed = true;
                    PressedKey::Live(idx)
                }
                None => PressedKey::Orphan,
            });
        }

        if settings.physical_keyboard_theme == KeyboardTheme::Custom {
            self.custom_theme.clear();
            if let Some(dir) = &self.game_directory {
                let theme_file = dir.join("keyboardtheme.txt");
                if !theme_file.exists() {
                    // Write template theme file.
                    // Guess: "\n" line ends (Java's println writes the platform's).
                    let mut pw = String::new();
                    for (i, c) in settings.keyboard_keys.chars().enumerate() {
                        let _ = writeln!(pw, "# {c} (Normal)");
                        let _ = writeln!(pw, "{i}=255,255,255");
                    }
                    for (i, c) in settings.keyboard_keys_shift.chars().enumerate() {
                        let _ = writeln!(pw, "# {c} (Shifted)");
                        let _ = writeln!(pw, "{}=255,255,255", i + 500);
                    }
                    for button in self.keys.iter().filter(|b| b.id >= 1000) {
                        let _ = writeln!(pw, "# {}", button.label);
                        let _ = writeln!(pw, "{}=255,255,255", button.id);
                    }
                    // Vivecraft prints the IOException and goes on.
                    let _ = std::fs::write(&theme_file, pw);
                } else if let Ok(text) = std::fs::read_to_string(&theme_file) {
                    self.load_custom_theme(&text);
                }
            }
        }

        self.reinit = false;
    }

    /// The theme file's lines (`init`'s "Load theme file"): `id=r,g,b`, `#` comments.
    pub fn load_custom_theme(&mut self, text: &str) {
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parsed = (|| {
                let (id, rest) = line.split_once('=')?;
                let id: i32 = id.parse().ok()?;
                let mut c = rest.split(',');
                let r: i32 = c.next()?.parse().ok()?;
                let g: i32 = c.next()?.parse().ok()?;
                let b: i32 = c.next()?.parse().ok()?;
                Some((id, RgbaColor::from_ints(r, g, b, 255)))
            })();
            // A bad line is skipped ("Bad theme line").
            if let Some((id, color)) = parsed {
                self.custom_theme.insert(id, color);
            }
        }
    }

    /// `process`: each controller (right, then left) on a key presses it (again every 100 ms
    /// after 500 ms held). `pos_room` and `rotation_room` are `KeyboardHandler`'s, `controllers`
    /// the controllers' positions in the room ([right, left]), `now_ms` `Utils.milliTime()`.
    pub fn process(
        &mut self,
        settings: &VRSettings,
        pos_room: Vec3,
        rotation_room: Quat,
        controllers: [Option<Vec3>; 2],
        screen_open: bool,
        now_ms: i64,
    ) -> Vec<KeyboardEvent> {
        let mut out = Vec::new();
        if self.reinit {
            self.init(settings);
        }
        for i in 0..2 {
            let controller = if i == 0 { ControllerType::Right } else { ControllerType::Left };
            // Guess: an untracked controller touches nothing.
            let touched = controllers[i].and_then(|p| self.find_touched_key(pos_room, rotation_room, p));
            if let Some(key) = touched {
                let same = self.pressed_key[i] == Some(PressedKey::Live(key));
                if !same && now_ms - self.press_time[i] >= 150 {
                    if let Some(p) = self.pressed_key[i].take() {
                        self.unpress(p);
                    }
                    self.press(key, controller, false, screen_open, now_ms, &mut out);
                    self.pressed_key[i] = Some(PressedKey::Live(key));
                    self.press_time[i] = now_ms;
                    self.press_repeat_time[i] = now_ms;
                } else if same && now_ms - self.press_time[i] >= 500 && now_ms - self.press_repeat_time[i] >= 100 {
                    self.press(key, controller, true, screen_open, now_ms, &mut out);
                    self.press_repeat_time[i] = now_ms;
                }
            } else if let Some(p) = self.pressed_key[i].take() {
                self.unpress(p);
                self.press_time[i] = now_ms;
            }
        }
        out
    }

    /// `processBindings`: the keyboard Shift binding holds a sticky Shift while down.
    /// `shift_pressed` is `keyKeyboardShift.consumeClick()`, `shift_down` its `isDown()`.
    pub fn process_bindings(&mut self, shift_pressed: bool, shift_down: bool) {
        if shift_pressed {
            self.set_shift(true, true);
            self.last_pressed_shift = true;
        }
        if !shift_down && self.last_pressed_shift {
            self.set_shift(false, false);
            self.last_pressed_shift = false;
        }
    }

    /// `getCenterPos`.
    pub fn center_pos(&self) -> Vec3 {
        let cols = self.columns as f32;
        Vec3::new(
            ((self.key_width + self.spacing) * (cols + cols % 2.0 / 2.0)
                + (self.key_width_special + self.spacing) * 2.0)
                / 2.0,
            (self.key_height + self.spacing) * (self.rows + 1) as f32,
            0.0,
        )
    }

    /// `findTouchedKey`: the first key whose collision box holds the controller, in the
    /// keyboard's space (`translate(center) * inverse(Rotation_room) * translate(-Pos_room)`).
    fn find_touched_key(&self, pos_room: Vec3, rotation_room: Quat, controller: Vec3) -> Option<usize> {
        let v = self.center_pos() + rotation_room.inverse() * (controller - pos_room);
        let (x, y, z) = (f64::from(v.x), f64::from(v.y), f64::from(v.z));
        self.keys.iter().position(|k| k.collision_bounding_box().contains(x, y, z))
    }

    /// `KeyButton.press`.
    fn press(
        &mut self,
        key: usize,
        controller: ControllerType,
        is_repeat: bool,
        screen_open: bool,
        now_ms: i64,
        out: &mut Vec<KeyboardEvent>,
    ) {
        if !is_repeat {
            out.push(KeyboardEvent::ClickSound);
        }
        out.push(KeyboardEvent::HapticPulse(controller, if is_repeat { 300 } else { 600 }));
        self.keys[key].pressed = true;
        self.on_pressed(key, screen_open, now_ms, out);
        let label = self.keys[key].label.clone();
        self.update_easter_egg(&label);
    }

    /// `KeyButton.unpress`.
    fn unpress(&mut self, p: PressedKey) {
        if let PressedKey::Live(i) = p {
            self.keys[i].pressed = false;
        }
    }

    /// The keys' `onPressed`.
    fn on_pressed(&mut self, key: usize, screen_open: bool, now_ms: i64, out: &mut Vec<KeyboardEvent>) {
        match self.keys[key].kind {
            KeyKind::Char(c1) => {
                out.push(KeyboardEvent::TypeChar(c1));
                if !self.shift_sticky {
                    self.set_shift(false, false);
                }
                if c1 == '/' && !screen_open {
                    out.push(KeyboardEvent::PressKey(glfw::KEY_SLASH));
                    out.push(KeyboardEvent::ReleaseKey(glfw::KEY_SLASH));
                }
            }
            KeyKind::Shift => {
                if self.shift && !self.shift_sticky && now_ms - self.shift_press_time < 400 {
                    self.set_shift(true, true);
                } else {
                    self.set_shift(!self.shift, false);
                }
                self.shift_press_time = now_ms;
            }
            KeyKind::Space => out.push(KeyboardEvent::TypeChar(' ')),
            KeyKind::Key(k) => {
                out.push(KeyboardEvent::PressKey(k));
                out.push(KeyboardEvent::ReleaseKey(k));
            }
            KeyKind::Ctrl(k) => {
                out.push(KeyboardEvent::PressKey(glfw::KEY_LEFT_CONTROL));
                out.push(KeyboardEvent::PressKey(k));
                out.push(KeyboardEvent::ReleaseKey(k));
                out.push(KeyboardEvent::ReleaseKey(glfw::KEY_LEFT_CONTROL));
            }
        }
    }

    /// `updateEasterEgg`: typing its text then Enter toggles the rainbow.
    fn update_easter_egg(&mut self, label: &str) {
        let text: Vec<char> = easter_egg_text().chars().collect();
        if self.easter_egg_index < text.len() {
            if label.to_lowercase() == text[self.easter_egg_index].to_string() {
                self.easter_egg_index += 1;
            } else {
                self.easter_egg_index = 0;
            }
        } else if label == "Enter" {
            self.easter_egg_active = !self.easter_egg_active;
        } else {
            self.easter_egg_index = 0;
        }
    }

    /// `render`: the keys' colours set (the rainbow, the Custom theme's file, or the theme)
    /// and the boxes and labels to draw. `time` is `mc.tickCounter + mc.getFrameTime()`;
    /// `text_width` is `font.width` and `line_height` `font.lineHeight`.
    pub fn render(
        &mut self,
        settings: &VRSettings,
        time: f32,
        text_width: &dyn Fn(&str) -> i32,
        line_height: i32,
    ) -> KeyboardRender {
        let center = self.center_pos();
        if self.easter_egg_active {
            for button in &mut self.keys {
                let bb = button.bounding_box;
                let color = RgbaColor::from_hsb(
                    time / 100.0 + (bb.min_x + (bb.max_x - bb.min_x) / 2.0) as f32 / 2.0,
                    1.0,
                    1.0,
                );
                button.color.r = color.r;
                button.color.g = color.g;
                button.color.b = color.b;
            }
        } else {
            let theme = settings.physical_keyboard_theme;
            for button in &mut self.keys {
                if theme == KeyboardTheme::Custom {
                    let id = if self.shift && button.id < 1000 { button.id + 500 } else { button.id };
                    if let Some(color) = self.custom_theme.get(&id) {
                        button.color.r = color.r;
                        button.color.g = color.g;
                        button.color.b = color.b;
                    }
                } else {
                    assign_color(theme, button);
                }
            }
        }

        let text_scale = 0.002 * self.scale;
        let keys = self
            .keys
            .iter()
            .map(|key| {
                let b = key.render_bounding_box(self.scale);
                let (min_x, min_y, min_z) = (b.min_x as f32, b.min_y as f32, b.min_z as f32);
                let (max_x, max_y, max_z) = (b.max_x as f32, b.max_y as f32, b.max_z as f32);
                let string_width = text_width(&key.label) as f32 * text_scale;
                let string_height = line_height as f32 * text_scale;
                let text_x = min_x + (max_x - min_x) / 2.0 - string_width / 2.0;
                let text_y = min_y + (max_y - min_y) / 2.0 - string_height / 2.0;
                let text_z = min_z + (max_z - min_z) / 2.0;
                KeyBox {
                    id: key.id,
                    min: Vec3::new(min_x, min_y, min_z) - center,
                    max: Vec3::new(max_x, max_y, max_z) - center,
                    color: key.render_color(self.shift, self.shift_sticky).to_array(),
                    label: key.label.clone(),
                    label_pos: Vec3::new(text_x, text_y, text_z) - center,
                }
            })
            .collect();
        KeyboardRender { keys, text_scale }
    }

    /// `show`: a non-sticky Shift dropped, the scale taken from the settings, laid out again
    /// at the next `process`.
    pub fn show(&mut self, settings: &VRSettings) {
        if !self.shift_sticky {
            self.shift = false;
        }
        self.scale = settings.physical_keyboard_scale;
        self.reinit = true;
    }

    pub fn keys(&self) -> &[KeyButton] {
        &self.keys
    }

    pub fn is_shift(&self) -> bool {
        self.shift
    }

    pub fn is_shift_sticky(&self) -> bool {
        self.shift_sticky
    }

    /// `setShift`.
    pub fn set_shift(&mut self, shift: bool, sticky: bool) {
        if shift != self.shift || sticky != self.shift_sticky {
            self.shift = shift;
            self.shift_sticky = shift && sticky;
            self.reinit = true;
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// `setScale`.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
        self.reinit = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyboard() -> (PhysicalKeyboard, VRSettings) {
        let settings = VRSettings::default();
        let mut kb = PhysicalKeyboard::default();
        kb.show(&settings);
        kb.init(&settings);
        (kb, settings)
    }

    #[test]
    fn layout_matches_vivecraft() {
        let (kb, _) = keyboard();
        // 52 characters, 2 Shift, Space, Tab, Esc, Bksp, Enter, 4 arrows, Cut, Copy, Paste.
        assert_eq!(kb.keys().len(), 52 + 14);
        let q = kb.keys().iter().find(|k| k.label == "q").unwrap();
        assert_eq!(q.id, 13);
        let x = f64::from(KEY_WIDTH_SPECIAL + SPACING);
        let y = f64::from(KEY_HEIGHT + SPACING);
        assert!((q.bounding_box.min_x - x).abs() < 1e-6);
        assert!((q.bounding_box.min_y - y).abs() < 1e-6);
        assert!((q.bounding_box.max_z - 0.028).abs() < 1e-9);
        let space = kb.keys().iter().find(|k| k.id == 1002).unwrap();
        assert!((space.bounding_box.min_y - 4.0 * y).abs() < 1e-6);
    }

    #[test]
    fn poking_a_key_types_it_once_then_repeats() {
        let (mut kb, settings) = keyboard();
        let q = kb.keys().iter().find(|k| k.label == "q").unwrap().clone();
        let b = q.bounding_box;
        let local = Vec3::new(
            ((b.min_x + b.max_x) / 2.0) as f32,
            ((b.min_y + b.max_y) / 2.0) as f32,
            0.01,
        );
        let pos = Vec3::new(0.0, 1.0, -0.3);
        let finger = pos + (local - kb.center_pos());
        let ev = kb.process(&settings, pos, Quat::IDENTITY, [Some(finger), None], true, 10_000);
        assert_eq!(
            ev,
            vec![
                KeyboardEvent::ClickSound,
                KeyboardEvent::HapticPulse(ControllerType::Right, 600),
                KeyboardEvent::TypeChar('q'),
            ]
        );
        let ev = kb.process(&settings, pos, Quat::IDENTITY, [Some(finger), None], true, 10_200);
        assert!(ev.is_empty());
        let ev = kb.process(&settings, pos, Quat::IDENTITY, [Some(finger), None], true, 10_600);
        assert_eq!(ev[0], KeyboardEvent::HapticPulse(ControllerType::Right, 300));
        assert_eq!(ev[1], KeyboardEvent::TypeChar('q'));
    }

    #[test]
    fn shift_twice_quickly_is_sticky_and_themes_colour() {
        let (mut kb, mut settings) = keyboard();
        let shift = kb.keys().iter().position(|k| k.id == 1000).unwrap();
        let mut out = Vec::new();
        kb.on_pressed(shift, true, 1000, &mut out);
        assert!(kb.is_shift() && !kb.is_shift_sticky());
        kb.on_pressed(shift, true, 1200, &mut out);
        assert!(kb.is_shift_sticky());
        settings.physical_keyboard_theme = KeyboardTheme::Aesthetic;
        let r = kb.render(&settings, 0.0, &|s| s.len() as i32 * 6, 9);
        let esc = r.keys.iter().find(|k| k.id == 1004).unwrap();
        assert_eq!(esc.color, [0.0, 0.5, 0.5, 0.5]);
        assert_eq!(easter_egg_text(), "royal rainbow");
    }
}
