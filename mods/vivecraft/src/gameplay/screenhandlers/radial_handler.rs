//! `RadialHandler`: the radial menu's quad in the room (in front of the head, or of the hand
//! holding the menu's button with Hold Mode), both controllers' rays on it, and their clicks.

use glam::{Quat, Vec3};

use crate::gameplay::screenhandlers::gui_handler::{GuiContext, facing, get_tex_coords_for_cursor};
use crate::gui::gui_radial::{GuiRadial, RadialPress};
use crate::settings::VRSettings;

/// `ControllerType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerType {
    Right,
    Left,
}

/// The menu's bindings this frame (`GuiHandler.keyKeyboardShift`, `keyKeyboardClick` per
/// controller, and `keyRadialMenu`), each `[right, left]`.
#[derive(Clone, Copy, Debug, Default)]
pub struct RadialInput {
    /// `consumeClick(controller)`: pressed since the last frame.
    pub shift_pressed: [bool; 2],
    /// `isDown(controller)`.
    pub shift_down: [bool; 2],
    pub click_pressed: [bool; 2],
    pub click_down: [bool; 2],
    /// `mc.vr.keyRadialMenu.isDown()`.
    pub radial_menu_down: bool,
}

/// What the handler asks of the game.
#[derive(Clone, Debug, PartialEq)]
pub enum RadialEvent {
    Press(RadialPress),
    /// `UI.setShift(on)`: the menu's items change.
    Shift(bool),
}

/// `RadialHandler`'s statics.
#[derive(Clone, Debug)]
pub struct RadialHandler {
    showing: bool,
    pub ui: GuiRadial,
    pub pos_room: Vec3,
    pub rotation_room: Quat,
    pointed_l: bool,
    pointed_r: bool,
    active_controller: Option<ControllerType>,
    last_pressed_click_l: bool,
    last_pressed_click_r: bool,
    last_pressed_shift_l: bool,
    last_pressed_shift_r: bool,
}

impl Default for RadialHandler {
    fn default() -> Self {
        Self {
            showing: false,
            ui: GuiRadial::default(),
            pos_room: Vec3::ZERO,
            rotation_room: Quat::IDENTITY,
            pointed_l: false,
            pointed_r: false,
            active_controller: None,
            last_pressed_click_l: false,
            last_pressed_click_r: false,
            last_pressed_shift_l: false,
            last_pressed_shift_r: false,
        }
    }
}

impl RadialHandler {
    /// `setOverlayShowing`: `gui` is the GUI's scaled size; the menu's buttons are laid out
    /// with `key_name` and `text_width` (`GuiRadial.init`).
    #[allow(clippy::too_many_arguments)]
    pub fn set_overlay_showing(
        &mut self,
        mut showing_state: bool,
        controller: Option<ControllerType>,
        settings: &VRSettings,
        ctx: &GuiContext,
        gui: [i32; 2],
        key_name: &dyn Fn(&str) -> Option<String>,
        text_width: &dyn Fn(&str) -> i32,
    ) -> bool {
        if settings.seated {
            showing_state = false;
        }
        if showing_state {
            self.ui.init(settings, gui[0], gui[1], key_name, text_width);
            self.showing = true;
            self.active_controller = controller;
            self.orient_overlay(self.active_controller, settings, ctx);
        } else {
            self.showing = false;
            self.active_controller = None;
        }
        self.is_showing()
    }

    /// `processGui`: both controllers' cursors on the menu, in the window's `screen` pixels.
    pub fn process_gui(
        &mut self,
        settings: &VRSettings,
        ctx: &GuiContext,
        gui_scale: f32,
        aspect: f32,
        screen: [u32; 2],
    ) {
        self.pointed_l = false;
        self.pointed_r = false;
        if !self.is_showing() || settings.seated {
            return;
        }
        let (sw, sh) = (screen[0] as f32, screen[1] as f32);
        let uv = |c: Option<crate::utils::math::DevicePose>| {
            c.map_or(glam::Vec2::new(-1.0, -1.0), |c| {
                get_tex_coords_for_cursor(self.pos_room, self.rotation_room, gui_scale, aspect, &c)
            })
        };
        let vec2 = uv(ctx.controllers[1]);
        let vec21 = uv(ctx.controllers[0]);
        let on = |v: glam::Vec2| !(v.x < 0.0) && !(v.y < 0.0) && !(v.x > 1.0) && !(v.y > 1.0);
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
    }

    /// `orientOverlay`: 1 m ahead of the head, or 0.6 m ahead of the controller with Hold Mode,
    /// turned to face it.
    pub fn orient_overlay(
        &mut self,
        controller: Option<ControllerType>,
        settings: &VRSettings,
        ctx: &GuiContext,
    ) {
        if !self.is_showing() {
            return;
        }
        let mut pose = Some(ctx.hmd);
        let mut f = 2.0;
        let i = if controller == Some(ControllerType::Left) { 1 } else { 0 };
        if settings.radial_mode_hold {
            pose = ctx.controllers[i];
            f = 1.2;
        }
        let Some(pose) = pose else { return };
        let vec3 = pose.position();
        let vec32 = pose.custom_vector(Vec3::new(0.0, 0.0, -f));
        self.pos_room = vec32 / 2.0 + vec3;
        self.rotation_room = facing(self.pos_room - vec3);
    }

    /// `processBindings`: Shift and clicks on the menu; with Hold Mode, letting go of the menu's
    /// button presses what the holding hand points at and closes it.
    pub fn process_bindings(
        &mut self,
        settings: &VRSettings,
        input: &RadialInput,
        gui: [i32; 2],
        screen: [u32; 2],
        key_name: &dyn Fn(&str) -> Option<String>,
        text_width: &dyn Fn(&str) -> i32,
    ) -> Vec<RadialEvent> {
        let mut out = Vec::new();
        if !self.is_showing() {
            return out;
        }
        let (r, l) = (0, 1);
        let shift = |on: bool, ui: &mut GuiRadial, out: &mut Vec<RadialEvent>| {
            if on != ui.is_shift() {
                out.push(RadialEvent::Shift(on));
            }
            ui.set_shift(on, settings, key_name, text_width);
        };
        if self.pointed_l && input.shift_pressed[l] {
            shift(true, &mut self.ui, &mut out);
            self.last_pressed_shift_l = true;
        }
        if !input.shift_down[l] && self.last_pressed_shift_l {
            shift(false, &mut self.ui, &mut out);
            self.last_pressed_shift_l = false;
        }
        if self.pointed_r && input.shift_pressed[r] {
            shift(true, &mut self.ui, &mut out);
            self.last_pressed_shift_r = true;
        }
        if !input.shift_down[r] && self.last_pressed_shift_r {
            shift(false, &mut self.ui, &mut out);
            self.last_pressed_shift_r = false;
        }
        let (gw, gh) = (f64::from(gui[0]), f64::from(gui[1]));
        let (sw, sh) = (f64::from(screen[0]), f64::from(screen[1]));
        let clamp = |c: f32| f64::from((c as i32).clamp(0, screen[0] as i32));
        let d0 = clamp(self.ui.cursor_x1) * gw / sw;
        // Vivecraft clamps y to the width too; kept.
        let d1 = clamp(self.ui.cursor_y1) * gh / sh;
        let d2 = clamp(self.ui.cursor_x2) * gw / sw;
        let d3 = clamp(self.ui.cursor_y2) * gh / sh;
        let click = |x: f64, y: f64, ui: &GuiRadial, out: &mut Vec<RadialEvent>| {
            if let Some(press) = ui.mouse_clicked(f64::from(x as i32), f64::from(y as i32), 0) {
                out.push(RadialEvent::Press(press));
            }
        };
        if settings.radial_mode_hold {
            let Some(active) = self.active_controller else { return out };
            if !input.radial_menu_down {
                if active == ControllerType::Left {
                    click(d0, d1, &self.ui, &mut out);
                } else {
                    click(d2, d3, &self.ui, &mut out);
                }
                self.showing = false;
                self.active_controller = None;
            }
        } else {
            if self.pointed_l && input.click_pressed[l] {
                click(d0, d1, &self.ui, &mut out);
                self.last_pressed_click_l = true;
            }
            if !input.click_down[l] && self.last_pressed_click_l {
                self.last_pressed_click_l = false;
            }
            if self.pointed_r && input.click_pressed[r] {
                click(d2, d3, &self.ui, &mut out);
                self.last_pressed_click_r = true;
            }
            if !input.click_down[r] && self.last_pressed_click_r {
                self.last_pressed_click_r = false;
            }
        }
        out
    }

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
        let pose = |x: f32| DevicePose {
            position: Vec3::new(x, 1.2, -0.2),
            rotation: Quat::IDENTITY,
        };
        GuiContext {
            hmd: DevicePose {
                position: Vec3::new(0.0, 1.6, 0.0),
                rotation: Quat::IDENTITY,
            },
            controllers: [Some(pose(0.2)), Some(pose(-0.2))],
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
    fn hold_mode_opens_ahead_of_the_hand_and_presses_on_release() {
        let mut settings = VRSettings::default();
        settings.radial_mode_hold = true;
        let mut h = RadialHandler::default();
        let names = |n: &str| Some(n.to_owned());
        let width = |s: &str| s.len() as i32 * 6;
        assert!(h.set_overlay_showing(
            true,
            Some(ControllerType::Right),
            &settings,
            &ctx(),
            [400, 240],
            &names,
            &width
        ));
        assert!((h.pos_room - Vec3::new(0.2, 1.2, -0.8)).length() < 1e-5);
        let input = RadialInput {
            radial_menu_down: false,
            ..RadialInput::default()
        };
        h.process_bindings(&settings, &input, [400, 240], [1600, 960], &names, &width);
        assert!(!h.is_showing());
    }
}
