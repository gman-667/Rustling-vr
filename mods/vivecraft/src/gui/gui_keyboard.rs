//! `GuiKeyboard` on its `TwoHandedScreen`: the flat keyboard (when `physicalKeyboard` is off),
//! a screen of buttons drawn on a quad in the room that both controllers point at. Its buttons
//! are kept as a model (where each is, its label, what a click does); Starling draws them with
//! vanilla buttons and the clicks come back as `KeyboardEvent`s.

use crate::gui::gui_radial::Hovered;
use crate::gui::physical_keyboard::{KeyboardEvent, glfw};
use crate::settings::VRSettings;

/// `GuiKeyboard.render`'s title: `drawCenteredString("Keyboard", width / 2, 2, 0xFFFFFF)`
/// over `renderBackground`.
pub const TITLE: &str = "Keyboard";

/// What a button's `onPress` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuiKeyAction {
    /// `InputSimulator.typeChars(s)`.
    Type(String),
    /// Shift: `setShift(!isShift)`.
    Shift,
    /// The key pressed and released.
    Key(i32),
    /// The key pressed and released with Left Control held (Cut, Copy, Paste).
    Ctrl(i32),
}

/// One of the keyboard's `Button`s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardButton {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub label: String,
    pub action: GuiKeyAction,
}

impl KeyboardButton {
    /// `AbstractWidget.clicked`.
    fn clicked(&self, x: f64, y: f64) -> bool {
        x >= f64::from(self.x)
            && y >= f64::from(self.y)
            && x < f64::from(self.x + self.width)
            && y < f64::from(self.y + self.height)
    }
}

/// `GuiKeyboard` (with `TwoHandedScreen`'s cursors).
#[derive(Clone, Debug, Default)]
pub struct GuiKeyboard {
    is_shift: bool,
    pub buttons: Vec<KeyboardButton>,
    pub width: i32,
    pub height: i32,
    /// `TwoHandedScreen.cursorX1`..: the left (1) and right (2) controllers' cursors, in the
    /// window's pixels; -1 off the keyboard.
    pub cursor_x1: f32,
    pub cursor_y1: f32,
    pub cursor_x2: f32,
    pub cursor_y2: f32,
    last_hovered1: Option<usize>,
    last_hovered2: Option<usize>,
    /// Shift changed: laid out again at the next `hovered` (`TwoHandedScreen.render`).
    pub reinit: bool,
}

impl GuiKeyboard {
    /// `Screen.init(minecraft, width, height)` then `init()`.
    pub fn init(&mut self, settings: &VRSettings, width: i32, height: i32) {
        self.width = width;
        self.height = height;
        self.init_buttons(settings);
    }

    /// `init()`.
    fn init_buttons(&mut self, settings: &VRSettings) {
        let mut s: Vec<char> = settings.keyboard_keys.chars().collect();
        let s1: Vec<char> = settings.keyboard_keys_shift.chars().collect();
        self.buttons.clear();
        if self.is_shift {
            s = s1;
        }
        let i = 13;
        let k = 32;
        let l = 2;
        let i1 = 25;
        let d0 = s.len() as f64 / f64::from(i);
        let j = if d0.floor() == d0 { d0 as i32 } else { (d0 + 1.0) as i32 };
        let mut add = |x: i32, y: i32, w: i32, label: &str, action: GuiKeyAction| {
            self.buttons.push(KeyboardButton {
                x,
                y,
                width: w,
                height: 20,
                label: label.to_owned(),
                action,
            });
        };
        for j1 in 0..j {
            for k1 in 0..i {
                let l1 = (j1 * i + k1) as usize;
                let c0 = s.get(l1).copied().unwrap_or(' ');
                let s2 = c0.to_string();
                add(k + k1 * (i1 + l), k + j1 * (20 + l), i1, &s2, GuiKeyAction::Type(s2.clone()));
            }
        }
        // Shift sits on row 3 whatever `j` is; kept.
        add(0, k + 3 * (20 + l), 30, "Shift", GuiKeyAction::Shift);
        add(k + 4 * (i1 + l), k + j * (20 + l), 5 * (i1 + l), " ", GuiKeyAction::Type(" ".into()));
        add(i * (i1 + l) + k, k, 35, "BKSP", GuiKeyAction::Key(glfw::KEY_BACKSPACE));
        add(i * (i1 + l) + k, k + 2 * (20 + l), 35, "ENTER", GuiKeyAction::Key(glfw::KEY_ENTER));
        add(0, k + 20 + l, 30, "TAB", GuiKeyAction::Key(glfw::KEY_TAB));
        add(0, k, 30, "ESC", GuiKeyAction::Key(glfw::KEY_ESCAPE));
        add((i - 1) * (i1 + l) + k, k + j * (20 + l), i1, "\u{2191}", GuiKeyAction::Key(glfw::KEY_UP));
        add((i - 1) * (i1 + l) + k, k + (j + 1) * (20 + l), i1, "\u{2193}", GuiKeyAction::Key(glfw::KEY_DOWN));
        add((i - 2) * (i1 + l) + k, k + (j + 1) * (20 + l), i1, "\u{2190}", GuiKeyAction::Key(glfw::KEY_LEFT));
        add(i * (i1 + l) + k, k + (j + 1) * (20 + l), i1, "\u{2192}", GuiKeyAction::Key(glfw::KEY_RIGHT));
        add(k, k - (20 + l), 35, "CUT", GuiKeyAction::Ctrl(glfw::KEY_X));
        add(35 + l + k, k - (20 + l), 35, "COPY", GuiKeyAction::Ctrl(glfw::KEY_C));
        add(2 * (35 + l) + k, k - (20 + l), 35, "PASTE", GuiKeyAction::Ctrl(glfw::KEY_V));
    }

    pub fn is_shift(&self) -> bool {
        self.is_shift
    }

    /// `setShift`: laid out again at the next render.
    pub fn set_shift(&mut self, shift: bool) {
        if shift != self.is_shift {
            self.is_shift = shift;
            self.reinit = true;
        }
    }

    /// `mouseClicked` (`Screen`'s, then `AbstractWidget`'s): the first button under (`x`, `y`)
    /// in GUI pixels clicks (its sound, then its action).
    pub fn mouse_clicked(&mut self, x: f64, y: f64, button: i32) -> Vec<KeyboardEvent> {
        let mut out = Vec::new();
        if button != 0 {
            return out;
        }
        let Some(b) = self.buttons.iter().position(|b| b.clicked(x, y)) else { return out };
        out.push(KeyboardEvent::ClickSound);
        match self.buttons[b].action.clone() {
            GuiKeyAction::Type(s) => out.extend(s.chars().map(KeyboardEvent::TypeChar)),
            GuiKeyAction::Shift => self.set_shift(!self.is_shift),
            GuiKeyAction::Key(key) => {
                out.push(KeyboardEvent::PressKey(key));
                out.push(KeyboardEvent::ReleaseKey(key));
            }
            GuiKeyAction::Ctrl(key) => {
                out.push(KeyboardEvent::PressKey(glfw::KEY_LEFT_CONTROL));
                out.push(KeyboardEvent::PressKey(key));
                out.push(KeyboardEvent::ReleaseKey(key));
                out.push(KeyboardEvent::ReleaseKey(glfw::KEY_LEFT_CONTROL));
            }
        }
        out
    }

    /// `mouseReleased`: vanilla buttons do nothing on release.
    pub fn mouse_released(&mut self, _x: f64, _y: f64, _button: i32) {}

    /// `TwoHandedScreen.render`'s re-init and cursors, from the window's `screen` size and the
    /// GUI's.
    pub fn hovered(&mut self, settings: &VRSettings, gui: [i32; 2], screen: [u32; 2]) -> Hovered {
        if self.reinit {
            self.init_buttons(settings);
            self.reinit = false;
        }
        let (gw, gh) = (gui[0] as f32, gui[1] as f32);
        let sw = screen[0] as f32;
        let (w, h) = (self.width as f32, self.height as f32);
        // Vivecraft scales y by the widths too; kept.
        let d0 = f64::from(self.cursor_x1 * w / gw) * f64::from(gw) / f64::from(sw);
        let d1 = f64::from(self.cursor_y1 * h / gh) * f64::from(gw) / f64::from(sw);
        let d2 = f64::from(self.cursor_x2 * w / gw) * f64::from(gw) / f64::from(sw);
        let d3 = f64::from(self.cursor_y2 * h / gh) * f64::from(gw) / f64::from(sw);
        let mut out = Hovered {
            cursors: [[d0 as i32, d1 as i32], [d2 as i32, d3 as i32]],
            ..Hovered::default()
        };
        for (idx, b) in self.buttons.iter().enumerate() {
            // Their height taken as 20.
            let on = |x: f64, y: f64| {
                x >= f64::from(b.x)
                    && y >= f64::from(b.y)
                    && x < f64::from(b.x + b.width)
                    && y < f64::from(b.y + 20)
            };
            if on(d0, d1) {
                out.left = Some(idx);
            }
            if on(d2, d3) {
                out.right = Some(idx);
            }
        }
        if out.left.is_some() && self.last_hovered1 != out.left {
            out.pulse_left = true;
        }
        self.last_hovered1 = out.left;
        if out.right.is_some() && self.last_hovered2 != out.right {
            out.pulse_right = true;
        }
        self.last_hovered2 = out.right;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_shift() {
        let settings = VRSettings::default();
        let mut kb = GuiKeyboard::default();
        kb.init(&settings, 480, 270);
        assert_eq!(kb.buttons.len(), 52 + 13);
        // "q" starts row 1.
        let ev = kb.mouse_clicked(33.0, 32.0 + 22.0 + 1.0, 0);
        assert_eq!(ev, vec![KeyboardEvent::ClickSound, KeyboardEvent::TypeChar('q')]);
        let ev = kb.mouse_clicked(1.0, 32.0 + 66.0 + 1.0, 0);
        assert_eq!(ev, vec![KeyboardEvent::ClickSound]);
        assert!(kb.is_shift() && kb.reinit);
        kb.hovered(&settings, [480, 270], [1920, 1080]);
        let ev = kb.mouse_clicked(33.0, 32.0 + 22.0 + 1.0, 0);
        assert_eq!(ev[1], KeyboardEvent::TypeChar('Q'));
        let ev = kb.mouse_clicked(32.0 + 37.0 + 1.0, 32.0 - 22.0 + 1.0, 0);
        assert_eq!(
            ev[1..],
            [
                KeyboardEvent::PressKey(glfw::KEY_LEFT_CONTROL),
                KeyboardEvent::PressKey(glfw::KEY_C),
                KeyboardEvent::ReleaseKey(glfw::KEY_C),
                KeyboardEvent::ReleaseKey(glfw::KEY_LEFT_CONTROL),
            ]
        );
    }
}
