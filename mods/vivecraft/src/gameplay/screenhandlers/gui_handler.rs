//! `org.vivecraft.gameplay.screenhandlers.GuiHandler`: where the GUI (the HUD, or the open
//! screen) floats in the room, and the controller pointing at it as the mouse.
//!
//! Vivecraft draws the whole GUI into `guiFramebuffer` and that on a quad `1.5 × scale` metres
//! wide (`GameRenderer.drawSizedQuad(guiWidth, guiHeight, 1.5)`), placed by
//! `applyGUIModelView`. A screen opening puts the quad in front of the face
//! (`onScreenChanged`), where it stays in the room; with no screen it rides the left wrist
//! (`HUDLock.WRIST`), the left hand, or the head. The right controller's ray on the quad is the
//! mouse (`processGui`, `getTexCoordsForCursor`).
//!
//! Room space here is Vivecraft's `vrdata_room_pre`: the room, metres, y up. Vivecraft's
//! "world" transforms (`room_to_world_pos`, the world rotation and scale) are the caller's.

use glam::{Quat, Vec2, Vec3};

use crate::settings::VRSettings;
use crate::settings::vr_settings::HUDLock;
use crate::utils::math::{DevicePose, rotation_x, rotation_y, rotation_z};

/// The size of `GameRenderer.drawSizedQuad`'s quad at scale 1, in metres.
pub const QUAD_SIZE: f32 = 1.5;

/// The screens `onScreenChanged` places differently (its `instanceof` checks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenKind {
    /// Any other screen.
    Other,
    /// Crafting, chest, shulker box, hopper, furnace, brewing stand, beacon, dispenser,
    /// enchantment and anvil screens: over the block when `guiAppearOverBlock`.
    BlockContainer,
    /// `ChatScreen`: a little higher.
    Chat,
    /// `BookEditScreen`, `SignEditScreen`.
    BookOrSign,
    /// `WinScreen` (the credits).
    Win,
}

/// What Vivecraft reads off `mc` and `MCVR` for the GUI, in the room.
#[derive(Clone, Copy, Debug)]
pub struct GuiContext {
    /// `vrdata_room_pre.hmd`.
    pub hmd: DevicePose,
    /// `vrdata_room_pre.getController(c)`: 0 the main (right) hand, 1 the other; None while
    /// it isn't tracked (`MCVR.isControllerTracking`).
    pub controllers: [Option<DevicePose>; 2],
    /// `MCVR.getPlayAreaSize()`.
    pub play_area: Option<[f32; 2]>,
    /// `gameRenderer.isInMenuRoom()`: no world (the title screens).
    pub in_menu_room: bool,
    /// `mc.level != null`.
    pub has_level: bool,
    /// The block the crosshair is on (`mc.hitResult`, a `BlockHitResult`): its centre at its
    /// bottom face (`x + 0.5, y, z + 0.5`), in the room.
    pub hit_block: Option<Vec3>,
    /// The player's skin is the slim one (`getModelName().equals("slim")`).
    pub slim: bool,
    /// The player sneaks (`isShiftKeyDown`).
    pub sneaking: bool,
    /// `KeyboardHandler.Showing`.
    pub keyboard_showing: bool,
}

/// Where `applyGUIModelView` puts the GUI's quad, in the room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuiQuad {
    /// Its middle.
    pub position: Vec3,
    /// Its orientation: it faces its +z.
    pub rotation: Quat,
    /// `guiScaleApplied`: its width is `QUAD_SIZE * scale`.
    pub scale: f32,
    /// The colour's alpha `renderGuiLayer` draws it with.
    pub alpha: f32,
}

impl GuiQuad {
    /// Its width and height in metres for a GUI `aspect` (height / width) tall.
    pub fn size(&self, aspect: f32) -> Vec2 {
        let width = QUAD_SIZE * self.scale;
        Vec2::new(width, width * aspect)
    }
}

/// `GuiHandler`'s state (its statics).
#[derive(Clone, Debug)]
pub struct GuiHandler {
    controller_mouse_x: f64,
    controller_mouse_y: f64,
    pub controller_mouse_valid: bool,
    pub controller_mouse_ticks: i32,
    pub gui_scale: f32,
    pub gui_scale_applied: f32,
    pub gui_pos_room: Option<Vec3>,
    pub gui_rotation_room: Option<Quat>,
    /// `mc.vr.ignorePressesNextFrame`.
    pub ignore_presses_next_frame: bool,
}

impl Default for GuiHandler {
    fn default() -> Self {
        Self {
            controller_mouse_x: -1.0,
            controller_mouse_y: -1.0,
            controller_mouse_valid: false,
            controller_mouse_ticks: 0,
            gui_scale: 1.0,
            gui_scale_applied: 1.0,
            gui_pos_room: None,
            gui_rotation_room: None,
            ignore_presses_next_frame: false,
        }
    }
}

impl GuiHandler {
    /// `processGui`: with a screen open, where the main controller's ray meets the quad, as the
    /// mouse's place in the window's pixels (`InputSimulator.setMousePos`), smoothed. `size` is
    /// the window's (`getScreenWidth`, `getScreenHeight`) and `aspect` the GUI's height over
    /// its width.
    pub fn process_gui(
        &mut self,
        settings: &VRSettings,
        ctx: &GuiContext,
        screen_open: bool,
        size: [u32; 2],
        aspect: f32,
    ) -> Option<[f64; 2]> {
        if !screen_open || settings.seated {
            return None;
        }
        let (pos, rot) = (self.gui_pos_room?, self.gui_rotation_room?);
        let controller = ctx.controllers[0]?;
        let (w, h) = (f64::from(size[0]), f64::from(size[1]));
        let uv = get_tex_coords_for_cursor(pos, rot, self.gui_scale, aspect, &controller);
        let (f, f1) = (uv.x, uv.y);
        if !(f < 0.0) && !(f1 < 0.0) && !(f > 1.0) && !(f1 > 1.0) {
            let f2 = f64::from((f * w as f32) as i32);
            let f3 = f64::from((f1 * h as f32) as i32);
            if self.controller_mouse_x == -1.0 {
                self.controller_mouse_x = f2;
                self.controller_mouse_y = f3;
            } else {
                self.controller_mouse_x = self.controller_mouse_x * 0.7 + f2 * 0.3;
                self.controller_mouse_y = self.controller_mouse_y * 0.7 + f3 * 0.3;
            }
        } else {
            self.controller_mouse_x = -1.0;
            self.controller_mouse_y = -1.0;
        }
        if self.controller_mouse_x >= 0.0
            && self.controller_mouse_x < w
            && self.controller_mouse_y >= 0.0
            && self.controller_mouse_y < h
        {
            let d1 = f64::from((self.controller_mouse_x as i32).clamp(0, size[0] as i32));
            let d0 = f64::from((self.controller_mouse_y as i32).clamp(0, size[1] as i32));
            self.controller_mouse_valid = true;
            Some([d1, d0])
        } else {
            if self.controller_mouse_ticks == 0 {
                self.controller_mouse_valid = false;
            }
            if self.controller_mouse_ticks > 0 {
                self.controller_mouse_ticks -= 1;
            }
            None
        }
    }

    /// The pointer is on the quad (`processBindingsGui`'s check before a click).
    pub fn controller_mouse_on_screen(&self, size: [u32; 2]) -> bool {
        let (w, h) = (f64::from(size[0]), f64::from(size[1]));
        // Vivecraft compares y with the width too (a slip in the original); kept.
        self.controller_mouse_x >= 0.0
            && self.controller_mouse_x < w
            && self.controller_mouse_y >= 0.0
            && self.controller_mouse_y < w.max(h)
    }

    /// `onScreenChanged(previousGuiScreen, newScreen, unpressKeys)`.
    pub fn on_screen_changed(
        &mut self,
        settings: &mut VRSettings,
        ctx: &GuiContext,
        previous: Option<ScreenKind>,
        new: Option<ScreenKind>,
        unpress_keys: bool,
    ) {
        if unpress_keys {
            self.ignore_presses_next_frame = true;
        }
        if new.is_none() {
            self.gui_pos_room = None;
            self.gui_rotation_room = None;
            self.gui_scale = 1.0;
            // KeyboardHandler.keyboardForGui: the keyboard closes with its screen (not ported
            // yet: KeyboardHandler).
        } else {
            // RadialHandler.setOverlayShowing(false) (not ported yet: RadialHandler).
        }
        if ctx.has_level && new != Some(ScreenKind::Win) {
            if settings.world_rotation_cached != 0.0 {
                settings.world_rotation = settings.world_rotation_cached;
                settings.world_rotation_cached = 0.0;
            }
        } else {
            settings.world_rotation_cached = settings.world_rotation;
            settings.world_rotation = 0.0;
        }
        let flag = ctx.in_menu_room && !settings.seated && !settings.menu_always_follow_face;
        if flag {
            self.gui_scale = 2.0;
            let depth = ctx.play_area.map_or(0.0, |a| a[1] / 2.0).max(1.5);
            self.gui_pos_room = Some(Vec3::new(0.0, 1.3, -depth));
            self.gui_rotation_room = Some(Quat::IDENTITY);
        } else if (previous.is_none() && new.is_some())
            || new == Some(ScreenKind::Chat)
            || new == Some(ScreenKind::BookOrSign)
        {
            let flag1 = new == Some(ScreenKind::BlockContainer);
            let hmd = ctx.hmd.position();
            if flag1
                && settings.gui_appear_over_block
                && let Some(block) = ctx.hit_block
            {
                let d0 = (block - hmd).length();
                self.gui_scale = d0.sqrt();
                // `world_to_room_pos` of a point that many blocks over the block: room metres
                // are `worldScale` blocks.
                let ws = if settings.world_scale > 0.0 { settings.world_scale } else { 1.0 };
                let pos = block + Vec3::new(0.0, (1.1 + 0.5 * self.gui_scale / 2.0) / ws, 0.0);
                self.gui_pos_room = Some(pos);
                self.gui_rotation_room = Some(facing(pos - hmd));
            } else {
                let v = match new {
                    Some(ScreenKind::Chat) => Vec3::new(0.0, 0.5, -2.0),
                    Some(ScreenKind::BookOrSign) => Vec3::new(0.0, 0.25, -2.0),
                    _ => Vec3::new(0.0, 0.0, -2.0),
                };
                let vec32 = ctx.hmd.custom_vector(v);
                let mut pos = vec32 / 2.0 + hmd;
                if settings.physical_keyboard && ctx.keyboard_showing && pos.y < hmd.y + 0.2 {
                    pos.y = hmd.y + 0.2;
                }
                self.gui_pos_room = Some(pos);
                self.gui_rotation_room = Some(facing(pos - hmd));
            }
        }
        // KeyboardHandler.orientOverlay(newScreen != null) (not ported yet).
    }

    /// `applyGUIModelView`: where the GUI's quad is drawn this frame, in the room. None where
    /// Vivecraft draws none (no world and no screen, or a screen with `floatInventory` off).
    pub fn apply_gui_model_view(
        &mut self,
        settings: &mut VRSettings,
        ctx: &GuiContext,
        screen: Option<ScreenKind>,
    ) -> Option<GuiQuad> {
        if screen.is_some() && self.gui_pos_room.is_none() {
            // Naughty mods!
            self.on_screen_changed(settings, ctx, None, screen, false);
        }
        let mut guipos = self.gui_pos_room;
        let mut guirot = self.gui_rotation_room;
        let mut guilocal = Vec3::ZERO;
        let mut scale = self.gui_scale;
        if guipos.is_none() {
            guirot = None;
            scale = 1.0;
            if ctx.has_level && (screen.is_none() || !settings.float_inventory) {
                let i = if settings.reverse_hands { -1.0 } else { 1.0 };
                if !settings.seated && settings.vr_hud_lock_mode != HUDLock::Head {
                    let left = ctx.controllers[1]?;
                    match settings.vr_hud_lock_mode {
                        HUDLock::Hand => {
                            let r = left.rotation
                                * rotation_x(-std::f32::consts::PI / 5.0)
                                * rotation_y(std::f32::consts::PI / 10.0 * i);
                            guirot = Some(r);
                            scale = 0.588_235_26;
                            guilocal = Vec3::new(0.0, 0.32 * settings.world_scale, 0.0);
                            guipos = Some(left.position());
                        }
                        HUDLock::Wrist => {
                            let mut r = left.rotation
                                * rotation_z(std::f32::consts::FRAC_PI_2 * i)
                                * rotation_y(0.942_477_9 * i);
                            guipos = Some(left.position());
                            scale = 0.4;
                            let ws = settings.world_scale;
                            guilocal = Vec3::new(
                                i * -0.136 * ws,
                                if ctx.slim { 0.13 } else { 0.12 } * ws,
                                0.06 * ws,
                            );
                            r *= rotation_y(std::f32::consts::PI / 5.0 * i);
                            guirot = Some(r);
                        }
                        HUDLock::Head => unreachable!(),
                    }
                } else {
                    let mut rotation = ctx.hmd.rotation;
                    let mut direction = ctx.hmd.direction();
                    if settings.seated
                        && settings.seated_hud_alt_mode
                        && let Some(main) = ctx.controllers[0]
                    {
                        direction = main.direction();
                        rotation = main.rotation;
                    }
                    let d = settings.world_scale * settings.hud_distance;
                    guipos = Some(ctx.hmd.position() + direction * d);
                    guirot = Some(rotation);
                    scale = settings.hud_scale;
                }
            }
        }
        if (settings.seated || settings.menu_always_follow_face) && ctx.in_menu_room {
            // The menu follows the face: Vivecraft averages the head's last positions and yaws
            // (`hmdPosSamples`, `hmdYawSamples`); the caller's head is that average here.
            scale = 2.0;
            let forward = ctx.hmd.direction();
            let yaw = (-forward.x).atan2(forward.z);
            let ahead = Vec3::new(-yaw.sin(), 0.0, yaw.cos());
            let f4 = 2.5 * settings.world_scale;
            let pos = ctx.hmd.position() + ahead * f4;
            let rot = rotation_y(135.0 - yaw);
            guipos = Some(pos);
            guirot = Some(rot);
            self.gui_rotation_room = Some(rot);
            self.gui_scale = 2.0;
            self.gui_pos_room = Some(pos);
        }
        let (pos, rot) = (guipos?, guirot?);
        let applied = scale * settings.world_scale;
        self.gui_scale_applied = applied;
        // renderGuiLayer's colour: the HUD at hudOpacity, a little fainter while sneaking.
        let mut alpha = 1.0;
        if !ctx.in_menu_room {
            if screen.is_none() {
                alpha = settings.hud_opacity;
            }
            if ctx.sneaking {
                alpha *= 0.75;
            }
        }
        Some(GuiQuad {
            position: pos + rot * guilocal,
            rotation: rot,
            scale: applied,
            alpha,
        })
    }
}

/// `onScreenChanged`'s orientation for a quad `d` from the head: turned to face it.
pub(crate) fn facing(d: Vec3) -> Quat {
    let f = (d.y / d.length()).asin();
    let f1 = std::f32::consts::PI + d.x.atan2(d.z);
    rotation_y(f1) * rotation_x(f)
}

/// `getTexCoordsForCursor`: where the controller's ray meets the quad at `gui_pos` turned by
/// `gui_rot`, as (0, 0) at its top left to (1, 1) at its bottom right; (-1, -1) off it.
/// `aspect` is the GUI's height over its width (`getGuiScaledHeight / getGuiScaledWidth`).
pub fn get_tex_coords_for_cursor(
    gui_pos: Vec3,
    gui_rot: Quat,
    gui_scale: f32,
    aspect: f32,
    controller: &DevicePose,
) -> Vec2 {
    let vector3 = controller.position();
    let vector31 = controller.direction();
    let vector33 = gui_rot * Vec3::Z;
    let vector34 = gui_rot * Vec3::X;
    let vector35 = gui_rot * Vec3::Y;
    let f = vector33.dot(vector31);
    if f.abs() > 1.0e-5 {
        let f1 = 1.0;
        let f2 = f1 * 0.5;
        let f3 = 1.0;
        let f4 = f3 * 0.5;
        let vector37 = gui_pos - vector35 * f4 - vector34 * f2;
        let f5 = -vector33.dot(vector3 - vector37) / f;
        if f5 > 0.0 {
            let vector38 = vector3 + vector31 * f5;
            let vector39 = vector38 - vector37;
            let mut f6 = vector39.dot(vector34 * f1);
            let mut f7 = vector39.dot(vector35 * f1);
            let f8 = aspect;
            f6 = (f6 - 0.5) / QUAD_SIZE / gui_scale + 0.5;
            f7 = (f7 - 0.5) / f8 / QUAD_SIZE / gui_scale + 0.5;
            f7 = 1.0 - f7;
            return Vec2::new(f6, f7);
        }
    }
    Vec2::new(-1.0, -1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head() -> DevicePose {
        DevicePose {
            position: Vec3::new(0.0, 1.6, 0.0),
            rotation: Quat::IDENTITY,
        }
    }

    fn ctx() -> GuiContext {
        GuiContext {
            hmd: head(),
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
    fn a_screen_opens_a_metre_ahead_facing_the_head() {
        let mut gui = GuiHandler::default();
        let mut settings = VRSettings::default();
        gui.on_screen_changed(&mut settings, &ctx(), None, Some(ScreenKind::Other), true);
        let pos = gui.gui_pos_room.unwrap();
        assert!((pos - Vec3::new(0.0, 1.6, -1.0)).length() < 1e-5);
        let normal = gui.gui_rotation_room.unwrap() * Vec3::Z;
        assert!((normal - Vec3::Z).length() < 1e-5, "{normal}");
    }

    #[test]
    fn pointing_at_the_middle_is_the_middle() {
        let mut gui = GuiHandler::default();
        let mut settings = VRSettings::default();
        let mut c = ctx();
        gui.on_screen_changed(&mut settings, &c, None, Some(ScreenKind::Other), false);
        c.controllers[0] = Some(DevicePose {
            position: Vec3::new(0.0, 1.6, -0.3),
            rotation: Quat::IDENTITY,
        });
        let uv = get_tex_coords_for_cursor(
            gui.gui_pos_room.unwrap(),
            gui.gui_rotation_room.unwrap(),
            1.0,
            9.0 / 16.0,
            &c.controllers[0].unwrap(),
        );
        assert!((uv - Vec2::splat(0.5)).length() < 1e-5, "{uv}");
        // Up and to the right: the quad is 1.5 m wide.
        c.controllers[0] = Some(DevicePose {
            position: Vec3::new(0.375, 1.6 + 0.75 * 9.0 / 16.0 / 2.0, -0.3),
            rotation: Quat::IDENTITY,
        });
        let uv = get_tex_coords_for_cursor(
            gui.gui_pos_room.unwrap(),
            gui.gui_rotation_room.unwrap(),
            1.0,
            9.0 / 16.0,
            &c.controllers[0].unwrap(),
        );
        assert!((uv - Vec2::new(0.75, 0.25)).length() < 1e-4, "{uv}");
        let at = gui.process_gui(&settings, &c, true, [1600, 900], 9.0 / 16.0);
        assert_eq!(at, Some([1200.0, 225.0]));
    }

    #[test]
    fn the_hud_rides_the_left_wrist() {
        let mut gui = GuiHandler::default();
        let mut settings = VRSettings::default();
        let mut c = ctx();
        c.controllers[1] = Some(DevicePose {
            position: Vec3::new(-0.2, 1.0, -0.3),
            rotation: Quat::IDENTITY,
        });
        let quad = gui.apply_gui_model_view(&mut settings, &c, None).unwrap();
        assert!((quad.scale - 0.4).abs() < 1e-6);
        assert!((quad.position - Vec3::new(-0.2, 1.0, -0.3)).length() < 0.25);
    }
}
