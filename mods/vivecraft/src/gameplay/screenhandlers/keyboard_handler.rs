//! `KeyboardHandler`: the keyboard in the room (the 3D `PhysicalKeyboard` under the face, or
//! the flat `GuiKeyboard` under the open screen or ahead of the head), both controllers on it,
//! and its bindings. Typed keys come back as `KeyboardEvent`s.

use glam::{Quat, Vec2, Vec3};

use crate::gameplay::screenhandlers::gui_handler::{GuiContext, GuiHandler, ScreenKind, get_tex_coords_for_cursor};
use crate::gameplay::screenhandlers::radial_handler::{ControllerType, RadialHandler};
use crate::gui::gui_keyboard::GuiKeyboard;
use crate::gui::physical_keyboard::{KeyboardEvent, PhysicalKeyboard};
use crate::settings::VRSettings;
use crate::utils::math::{rotation_x, rotation_y};

/// The keyboard's bindings this frame (`GuiHandler.keyKeyboardShift`, and
/// `keyKeyboardClick` per controller, `[right, left]`).
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyboardInput {
    /// `keyKeyboardShift.consumeClick()`: pressed since the last frame.
    pub shift_pressed: bool,
    /// `keyKeyboardShift.isDown()`.
    pub shift_down: bool,
    /// `keyKeyboardClick.consumeClick(controller)`.
    pub click_pressed: [bool; 2],
    /// `keyKeyboardClick.isDown(controller)`.
    pub click_down: [bool; 2],
}

/// `KeyboardHandler`'s statics (its `Framebuffer`, the flat keyboard's render target, is the
/// caller's).
#[derive(Clone, Debug)]
pub struct KeyboardHandler {
    showing: bool,
    pub ui: GuiKeyboard,
    pub physical_keyboard: PhysicalKeyboard,
    pub pos_room: Vec3,
    pub rotation_room: Quat,
    pointed_l: bool,
    pointed_r: bool,
    /// The keyboard was opened for a screen (and closes with it).
    pub keyboard_for_gui: bool,
    last_pressed_click_l: bool,
    last_pressed_click_r: bool,
    last_pressed_shift: bool,
}

impl Default for KeyboardHandler {
    fn default() -> Self {
        Self {
            showing: false,
            ui: GuiKeyboard::default(),
            physical_keyboard: PhysicalKeyboard::default(),
            pos_room: Vec3::ZERO,
            rotation_room: Quat::IDENTITY,
            pointed_l: false,
            pointed_r: false,
            keyboard_for_gui: false,
            last_pressed_click_l: false,
            last_pressed_click_r: false,
            last_pressed_shift: false,
        }
    }
}

impl KeyboardHandler {
    /// `setOverlayShowing`: `kiosk` is `Main.kiosk`, `screen` `mc.screen`, `gui` the GUI's
    /// scaled size. Opening closes the radial menu and, with the physical keyboard over a
    /// screen, places the screen again (`GuiHandler.onScreenChanged(screen, screen, false)`,
    /// which ends with `orientOverlay` here).
    #[allow(clippy::too_many_arguments)]
    pub fn set_overlay_showing(
        &mut self,
        mut showing_state: bool,
        kiosk: bool,
        settings: &mut VRSettings,
        ctx: &GuiContext,
        screen: Option<ScreenKind>,
        gui: [i32; 2],
        gui_handler: &mut GuiHandler,
        radial: &mut RadialHandler,
    ) -> bool {
        if kiosk {
            return false;
        }
        if settings.seated {
            showing_state = false;
        }
        if showing_state {
            let (j, k) = (gui[0], gui[1]);
            if settings.physical_keyboard {
                self.physical_keyboard.show(settings);
            } else {
                self.ui.init(settings, j, k);
            }
            self.showing = true;
            self.orient_overlay(screen.is_some(), settings, ctx, gui_handler);
            radial.set_overlay_showing(false, None, settings, ctx, [0, 0], &|_| None, &|_| 0);
            if settings.physical_keyboard && screen.is_some() {
                let ctx = GuiContext {
                    keyboard_showing: self.showing,
                    ..*ctx
                };
                gui_handler.on_screen_changed(settings, &ctx, screen, screen, false);
                // The end of onScreenChanged: KeyboardHandler.orientOverlay(newScreen != null).
                self.orient_overlay(screen.is_some(), settings, &ctx, gui_handler);
            }
        } else {
            self.showing = false;
        }
        self.showing
    }

    /// `processGui`: the physical keyboard's keys poked, or both controllers' cursors on the
    /// flat one in the window's `screen` pixels. `gui_scale` is `GuiHandler.guiScale`,
    /// `aspect` the GUI's height over its width, `screen_open` `mc.screen != null` and `now_ms`
    /// `Utils.milliTime()`.
    #[allow(clippy::too_many_arguments)]
    pub fn process_gui(
        &mut self,
        settings: &VRSettings,
        ctx: &GuiContext,
        gui_scale: f32,
        aspect: f32,
        screen: [u32; 2],
        screen_open: bool,
        now_ms: i64,
    ) -> Vec<KeyboardEvent> {
        self.pointed_l = false;
        self.pointed_r = false;
        if !self.showing || settings.seated {
            return Vec::new();
        }
        if settings.physical_keyboard {
            let controllers = ctx.controllers.map(|c| c.map(|c| c.position()));
            return self.physical_keyboard.process(
                settings,
                self.pos_room,
                self.rotation_room,
                controllers,
                screen_open,
                now_ms,
            );
        }
        let (sw, sh) = (screen[0] as f32, screen[1] as f32);
        let uv = |c: Option<crate::utils::math::DevicePose>| {
            // Guess: an untracked controller is off the keyboard.
            c.map_or(Vec2::new(-1.0, -1.0), |c| {
                get_tex_coords_for_cursor(self.pos_room, self.rotation_room, gui_scale, aspect, &c)
            })
        };
        let vec2 = uv(ctx.controllers[1]);
        let vec21 = uv(ctx.controllers[0]);
        let on = |v: Vec2| !(v.x < 0.0) && !(v.y < 0.0) && !(v.x > 1.0) && !(v.y > 1.0);
        let ui = &mut self.ui;
        if on(vec21) {
            let (f2, f3) = (((vec21.x * sw) as i32) as f32, ((vec21.y * sh) as i32) as f32);
            if ui.cursor_x2 == -1.0 {
                ui.cursor_x2 = f2;
                ui.cursor_y2 = f3;
            } else {
                ui.cursor_x2 = ui.cursor_x2 * 0.7 + f2 * 0.3;
                ui.cursor_y2 = ui.cursor_y2 * 0.7 + f3 * 0.3;
            }
            self.pointed_r = true;
        } else {
            ui.cursor_x2 = -1.0;
            ui.cursor_y2 = -1.0;
            self.pointed_r = false;
        }
        if on(vec2) {
            let (f4, f5) = (((vec2.x * sw) as i32) as f32, ((vec2.y * sh) as i32) as f32);
            if ui.cursor_x1 == -1.0 {
                ui.cursor_x1 = f4;
                ui.cursor_y1 = f5;
            } else {
                ui.cursor_x1 = ui.cursor_x1 * 0.7 + f4 * 0.3;
                ui.cursor_y1 = ui.cursor_y1 * 0.7 + f5 * 0.3;
            }
            self.pointed_l = true;
        } else {
            ui.cursor_x1 = -1.0;
            ui.cursor_y1 = -1.0;
            self.pointed_l = false;
        }
        Vec::new()
    }

    /// `orientOverlay(guiRelative)`: the physical keyboard 0.5 m under and 0.3 m ahead of the
    /// head, by its yaw (`(0, -0.5, 0.3).yRot(-yaw)`), tilted 144° to face up; the flat one
    /// under the screen and tilted 30° back when `gui_relative`, else 1 m ahead and 0.25 m under
    /// the head, turned to it about y only.
    pub fn orient_overlay(
        &mut self,
        gui_relative: bool,
        settings: &VRSettings,
        ctx: &GuiContext,
        gui_handler: &GuiHandler,
    ) {
        self.keyboard_for_gui = false;
        if !self.showing {
            return;
        }
        self.keyboard_for_gui = gui_relative;
        let hmd = ctx.hmd;
        if settings.physical_keyboard {
            let vec3 = hmd.position();
            // VRDevicePose.getYaw: degrees(atan2(-dir.x, dir.z)).
            let dir = hmd.direction();
            let yaw = (-dir.x).atan2(dir.z).to_degrees();
            // Vec3.yRot(a) is the same turn as rotation_y(a).
            let vec31 = rotation_y((-yaw).to_radians()) * Vec3::new(0.0, -0.5, 0.3);
            self.pos_room = vec3 + vec31;
            let f = std::f32::consts::PI + (-yaw).to_radians();
            self.rotation_room = rotation_y(f) * rotation_x(2.513_274_2);
        } else if gui_relative
            && let (Some(gui_rot), Some(gui_pos)) =
                (gui_handler.gui_rotation_room, gui_handler.gui_pos_room)
        {
            // Vivecraft checks only guiRotation_room; a missing guiPos_room would throw there.
            let vec35 = gui_rot * Vec3::Y * 0.8;
            let vec37 = gui_rot * Vec3::Z * 0.25;
            // translate(guiPos - up * 0.8), translate(forward * 0.25), * guiRotation,
            // rotate(30°, (-1, 0, 0)).
            self.pos_room = gui_pos - vec35 + vec37;
            self.rotation_room = gui_rot * rotation_x(-30f32.to_radians());
        } else {
            let vec33 = hmd.position();
            let vec36 = hmd.custom_vector(Vec3::new(0.0, -0.5, -2.0));
            self.pos_room = vec36 / 2.0 + vec33;
            let d = self.pos_room - hmd.position();
            // Vivecraft works out the pitch (asin(y / length)) but turns it about y only; kept.
            let f2 = std::f32::consts::PI + d.x.atan2(d.z);
            self.rotation_room = rotation_y(f2);
        }
    }

    /// `processBindings`: the physical keyboard's Shift, or the flat one's clicks (both
    /// controllers) and Shift. `gui` is the GUI's scaled size and `screen` the window's.
    pub fn process_bindings(
        &mut self,
        settings: &VRSettings,
        input: &KeyboardInput,
        gui: [i32; 2],
        screen: [u32; 2],
    ) -> Vec<KeyboardEvent> {
        let mut out = Vec::new();
        if !self.showing {
            return out;
        }
        if settings.physical_keyboard {
            self.physical_keyboard.process_bindings(input.shift_pressed, input.shift_down);
            return out;
        }
        let (r, l) = (0, 1);
        let (gw, gh) = (f64::from(gui[0]), f64::from(gui[1]));
        let (sw, sh) = (f64::from(screen[0]), f64::from(screen[1]));
        // Vivecraft clamps y to the width too; kept.
        let clamp = |c: f32| f64::from((c as i32).clamp(0, screen[0] as i32));
        let d0 = clamp(self.ui.cursor_x1) * gw / sw;
        let d1 = clamp(self.ui.cursor_y1) * gh / sh;
        if self.pointed_l && input.click_pressed[l] {
            out.extend(self.ui.mouse_clicked(f64::from(d0 as i32), f64::from(d1 as i32), 0));
            self.last_pressed_click_l = true;
        }
        if !input.click_down[l] && self.last_pressed_click_l {
            self.ui.mouse_released(f64::from(d0 as i32), f64::from(d1 as i32), 0);
            self.last_pressed_click_l = false;
        }
        let d0 = clamp(self.ui.cursor_x2) * gw / sw;
        let d1 = clamp(self.ui.cursor_y2) * gh / sh;
        if self.pointed_r && input.click_pressed[r] {
            out.extend(self.ui.mouse_clicked(f64::from(d0 as i32), f64::from(d1 as i32), 0));
            self.last_pressed_click_r = true;
        }
        if !input.click_down[r] && self.last_pressed_click_r {
            self.ui.mouse_released(f64::from(d0 as i32), f64::from(d1 as i32), 0);
            self.last_pressed_click_r = false;
        }
        if input.shift_pressed {
            self.ui.set_shift(true);
            self.last_pressed_shift = true;
        }
        if !input.shift_down && self.last_pressed_shift {
            self.ui.set_shift(false);
            self.last_pressed_shift = false;
        }
        out
    }

    /// `KeyboardHandler.Showing`.
    pub fn is_showing(&self) -> bool {
        self.showing
    }

    /// `isUsingController`.
    pub fn is_using_controller(&self, controller: ControllerType) -> bool {
        match controller {
            ControllerType::Left => self.pointed_l,
            ControllerType::Right => self.pointed_r,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::math::DevicePose;

    fn ctx() -> GuiContext {
        GuiContext {
            hmd: DevicePose {
                position: Vec3::new(0.0, 1.6, 0.0),
                rotation: Quat::IDENTITY,
            },
            controllers: [None, None],
            play_area: None,
            in_menu_room: false,
            has_level: true,
            hit_block: None,
            slim: false,
            sneaking: false,
            keyboard_showing: false,
        }
    }

    #[test]
    fn physical_keyboard_opens_under_the_face() {
        let mut settings = VRSettings::default();
        let mut h = KeyboardHandler::default();
        let mut gui = GuiHandler::default();
        let mut radial = RadialHandler::default();
        assert!(h.set_overlay_showing(true, false, &mut settings, &ctx(), None, [480, 270], &mut gui, &mut radial));
        // Facing -z: yaw 180°, (0, -0.5, 0.3) turned to (0, -0.5, -0.3).
        assert!((h.pos_room - Vec3::new(0.0, 1.1, -0.3)).length() < 1e-5, "{}", h.pos_room);
        assert!(!h.keyboard_for_gui);
        assert!(!h.set_overlay_showing(true, true, &mut settings, &ctx(), None, [480, 270], &mut gui, &mut radial));
    }

    #[test]
    fn flat_keyboard_opens_ahead_and_shift_follows_the_binding() {
        let mut settings = VRSettings::default();
        settings.physical_keyboard = false;
        let mut h = KeyboardHandler::default();
        let mut gui = GuiHandler::default();
        let mut radial = RadialHandler::default();
        h.set_overlay_showing(true, false, &mut settings, &ctx(), None, [480, 270], &mut gui, &mut radial);
        assert!((h.pos_room - Vec3::new(0.0, 1.35, -1.0)).length() < 1e-5, "{}", h.pos_room);
        let input = KeyboardInput {
            shift_pressed: true,
            shift_down: true,
            ..KeyboardInput::default()
        };
        h.process_bindings(&settings, &input, [480, 270], [1920, 1080]);
        assert!(h.ui.is_shift());
        h.process_bindings(&settings, &KeyboardInput::default(), [480, 270], [1920, 1080]);
        assert!(!h.ui.is_shift());
    }
}
