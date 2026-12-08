//! `GuiRadial` on its `TwoHandedScreen`: the radial menu's eight buttons, each a key binding's
//! action (`vrRadialItems`, or `vrRadialItemsAlt` with Shift), around the middle of the GUI, and
//! the two controllers' cursors over them.

use crate::settings::VRSettings;

/// One of the radial menu's buttons.
#[derive(Clone, Debug, PartialEq)]
pub struct RadialButton {
    /// Its slot, 0 (the top) to 7, clockwise.
    pub index: usize,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// The key binding's name, translated.
    pub label: String,
}

impl RadialButton {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= f64::from(self.x)
            && y >= f64::from(self.y)
            && x < f64::from(self.x + self.width)
            && y < f64::from(self.y + self.height)
    }
}

/// What a press on the radial menu does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RadialPress {
    /// `MCVR.getInputAction(name).pressBinding(); unpressBinding(2)`: the binding named, pressed
    /// for two ticks.
    Binding(String),
}

/// `GuiRadial` (with `TwoHandedScreen`'s cursors).
#[derive(Clone, Debug)]
pub struct GuiRadial {
    is_shift: bool,
    /// The items shown: `vrRadialItems`, or `vrRadialItemsAlt` with Shift.
    arr: Vec<String>,
    pub buttons: Vec<RadialButton>,
    pub width: i32,
    pub height: i32,
    /// `TwoHandedScreen.cursorX1`..: the left (1) and right (2) controllers' cursors, in the
    /// window's pixels; -1 off the menu.
    pub cursor_x1: f32,
    pub cursor_y1: f32,
    pub cursor_x2: f32,
    pub cursor_y2: f32,
    last_hovered1: Option<usize>,
    last_hovered2: Option<usize>,
    pub reinit: bool,
}

impl Default for GuiRadial {
    fn default() -> Self {
        Self {
            is_shift: false,
            arr: Vec::new(),
            buttons: Vec::new(),
            width: 0,
            height: 0,
            cursor_x1: 0.0,
            cursor_y1: 0.0,
            cursor_x2: 0.0,
            cursor_y2: 0.0,
            last_hovered1: None,
            last_hovered2: None,
            reinit: false,
        }
    }
}

/// What `TwoHandedScreen.render` found under the cursors.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hovered {
    /// The button under the left cursor, and under the right one.
    pub left: Option<usize>,
    pub right: Option<usize>,
    /// `triggerHapticPulse(LEFT/RIGHT, 300)`: a cursor came onto a button.
    pub pulse_left: bool,
    pub pulse_right: bool,
    /// Where each cursor is drawn (`drawMouseMenuQuad`), in GUI pixels: left, right.
    pub cursors: [[i32; 2]; 2],
}

impl GuiRadial {
    /// `Screen.init(minecraft, width, height)` then `init()`. `key_name` is the translated name
    /// of the key binding named (`KeyMapping.getName`, compared ignoring case), if there is one.
    pub fn init(
        &mut self,
        settings: &VRSettings,
        width: i32,
        height: i32,
        key_name: &dyn Fn(&str) -> Option<String>,
        text_width: &dyn Fn(&str) -> i32,
    ) {
        self.width = width;
        self.height = height;
        self.init_buttons(settings, key_name, text_width);
    }

    fn init_buttons(
        &mut self,
        settings: &VRSettings,
        key_name: &dyn Fn(&str) -> Option<String>,
        text_width: &dyn Fn(&str) -> i32,
    ) {
        self.arr = if self.is_shift {
            settings.vr_radial_items_alt.to_vec()
        } else {
            settings.vr_radial_items.to_vec()
        };
        self.buttons.clear();
        let i = 8;
        let j = 120;
        let l = 48;
        let i1 = self.width / 2;
        let j1 = self.height / 2;
        for k1 in 0..i {
            let Some(s) = self.arr.get(k1).and_then(|name| key_name(name)) else {
                // "?": no button.
                continue;
            };
            let i2 = j.max(text_width(&s));
            let (j2, k2) = match k1 {
                0 => (0, -l),
                1 => (i2 / 2 + 8, -l / 2),
                2 => (i2 / 2 + 32, 0),
                3 => (i2 / 2 + 8, l / 2),
                4 => (0, l),
                5 => (-i2 / 2 - 8, l / 2),
                6 => (-i2 / 2 - 32, 0),
                _ => (-i2 / 2 - 8, -l / 2),
            };
            self.buttons.push(RadialButton {
                index: k1,
                x: i1 + j2 - i2 / 2,
                y: j1 + k2 - 10,
                width: i2,
                height: 20,
                label: s,
            });
        }
    }

    pub fn is_shift(&self) -> bool {
        self.is_shift
    }

    /// `setShift`.
    pub fn set_shift(
        &mut self,
        shift: bool,
        settings: &VRSettings,
        key_name: &dyn Fn(&str) -> Option<String>,
        text_width: &dyn Fn(&str) -> i32,
    ) {
        if shift != self.is_shift {
            self.is_shift = shift;
            self.init_buttons(settings, key_name, text_width);
        }
    }

    /// `mouseClicked`: the button under (`x`, `y`) in GUI pixels, pressed.
    pub fn mouse_clicked(&self, x: f64, y: f64, button: i32) -> Option<RadialPress> {
        if button != 0 {
            return None;
        }
        let b = self.buttons.iter().find(|b| b.contains(x, y))?;
        Some(RadialPress::Binding(self.arr[b.index].clone()))
    }

    /// `TwoHandedScreen.render`'s cursors, from the window's `screen` size and the GUI's.
    pub fn hovered(&mut self, gui: [i32; 2], screen: [u32; 2]) -> Hovered {
        let (gw, gh) = (gui[0] as f32, gui[1] as f32);
        let sw = screen[0] as f32;
        let (w, h) = (self.width as f32, self.height as f32);
        let d0 = f64::from(self.cursor_x1 * w / gw) * f64::from(gw) / f64::from(sw);
        let d1 = f64::from(self.cursor_y1 * h / gh) * f64::from(gw) / f64::from(sw);
        let d2 = f64::from(self.cursor_x2 * w / gw) * f64::from(gw) / f64::from(sw);
        let d3 = f64::from(self.cursor_y2 * h / gh) * f64::from(gw) / f64::from(sw);
        let mut out = Hovered {
            cursors: [[d0 as i32, d1 as i32], [d2 as i32, d3 as i32]],
            ..Hovered::default()
        };
        for b in &self.buttons {
            // Their height taken as 20.
            let on = |x: f64, y: f64| {
                x >= f64::from(b.x)
                    && y >= f64::from(b.y)
                    && x < f64::from(b.x + b.width)
                    && y < f64::from(b.y + 20)
            };
            if on(d0, d1) {
                out.left = Some(b.index);
            }
            if on(d2, d3) {
                out.right = Some(b.index);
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

    fn names(name: &str) -> Option<String> {
        Some(name.trim_start_matches("key.").to_owned())
    }

    #[test]
    fn eight_buttons_around_the_middle() {
        let settings = VRSettings::default();
        let mut gui = GuiRadial::default();
        gui.init(&settings, 400, 240, &names, &|s| s.len() as i32 * 6);
        assert_eq!(gui.buttons.len(), 8);
        let top = &gui.buttons[0];
        assert_eq!((top.x + top.width / 2, top.y), (200, 120 - 48 - 10));
        let bottom = &gui.buttons[4];
        assert_eq!(bottom.y, 120 + 48 - 10);
        let press = gui.mouse_clicked(200.0, 70.0, 0);
        assert_eq!(press, Some(RadialPress::Binding(settings.vr_radial_items[0].clone())));
    }
}
