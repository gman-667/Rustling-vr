//! Starling VR: Vivecraft's VR Settings and tracker state that decide what each eye draws around
//! the aim ray and the player (`GameRenderer.shouldRenderCrosshair`, `renderCrosshairAtDepth`,
//! `shouldRenderBlockOutline`, `renderVrShadow`, `shouldOccludeGui`, the menu hand of
//! `LevelRenderer.renderLevel`, `SwingTracker.getItemFade`'s `lastWeaponSolid`, and the FOV
//! reduction of `Minecraft`'s eye loop), handed to the game and renderer through
//! `xr_bridge::set_view_options`. The game draws them (`interface/xr_view.rs`, `gfx/xr_marks.rs`).
//!
//! Also Vivecraft's physical keyboard in the world (`GameRenderer.renderPhysicalKeyboard`,
//! `PhysicalKeyboard.render`): its keys' boxes and labels as triangles for the eyes
//! (`xr_bridge::set_world_triangles`), from the keyboard `radial.rs` runs.
use super::*;

use std::sync::atomic::{AtomicBool, Ordering};

use horizon_client_render::xr_bridge::{
    self, FovReduction, PointerMode, ViewOptions, WorldVertex,
};
use mod_vivecraft::gui::physical_keyboard::KeyboardRender;
use mod_vivecraft::provider::mcvr;
use mod_vivecraft::settings::vr_settings::RenderPointerElement;

fn pointer(mode: RenderPointerElement) -> PointerMode {
    match mode {
        RenderPointerElement::Always => PointerMode::Always,
        RenderPointerElement::WithHud => PointerMode::WithHud,
        RenderPointerElement::Never => PointerMode::Never,
    }
}

/// The hand trackers' state the view needs, as `hands.rs` has it at the end of its tick.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::game) struct HandsView {
    /// `swingTracker.lastWeaponSolid`, Vivecraft's order: 0 the main (right) controller.
    pub weapon_solid: [bool; 2],
    /// `interactTracker.hotbar`: the hotbar slot the main hand touches, or -1.
    pub hotbar: i32,
    /// `bowTracker.isNotched()`.
    pub notched: bool,
}

impl Game<'_> {
    /// Publishes this tick's view options (`xr_bridge::set_view_options`).
    pub(in crate::game) fn vivecraft_publish_view(&self, hands: HandsView) {
        let s = mod_vivecraft::settings::shared().clone();
        let world_scale = super::fnr_vivecraft_xr::vivecraft_world_scale();
        // `KeyboardHandler.Showing || RadialHandler.isShowing()`. Guess: the radial menu and the
        // keyboard share one overlay quad here (`mcvr::radial_quad`), so either counts where
        // Vivecraft asks for the keyboard alone (the menu hand).
        let overlay_up =
            mcvr::radial_quad().is_some() || PHYSICAL_KEYBOARD_SHOWN.load(Ordering::Relaxed);
        let (climb, _) = super::fnr_vivecraft_body::vivecraft_climb_state();
        let aiming = super::fnr_vivecraft_teleport::vivecraft_teleport_tracker()
            .is_some_and(|t| t.is_aiming());
        // `shouldRenderCrosshair`: the keyboard, the radial menu on the right controller, a
        // notched arrow, `keyVRInteract` or `keyClimbeyGrab` on the right controller, the
        // teleport aiming, the right hand on a ladder, a world scale over 15. Guess: the
        // radial counts whichever controller uses it; the climbey grab as its key held.
        let crosshair_hidden = overlay_up
            || hands.notched
            || super::fnr_vivecraft_hands::vivecraft_interact_owns(0)
            || climb.climbey_grab_down[0]
            || aiming
            || climb.grabbing_ladder[0]
            || world_scale > 15.0;
        // `getFreeMove()`. Guess: always on, as body.rs takes it; moving is the left stick
        // pushed (the player's `zza`/`xxa` it becomes), past a small dead zone.
        let buttons = mcvr::buttons();
        let [x, y] = buttons.stick[1];
        let moving = buttons.ingame && (x * x + y * y).sqrt() > 0.05;
        let options = ViewOptions {
            crosshair: pointer(s.render_in_game_crosshair_mode),
            crosshair_hidden,
            crosshair_scale: s.crosshair_scale,
            crosshair_scales_with_distance: s.crosshair_scales_with_distance,
            crosshair_occluded: s.use_crosshair_occlusion,
            block_outline: s.render_block_outline_mode != RenderPointerElement::Never && !aiming,
            shadow: s.vr_show_blue_circle_buddy,
            hud_occlusion: s.hud_occlusion,
            overlay_up,
            // [left, right]: the keyboard for both, the hotbar for the main hand.
            menu_hands: [
                overlay_up,
                overlay_up || (hands.hotbar >= 0 && s.vr_touch_hotbar),
            ],
            weapon_in_block: [hands.weapon_solid[1], hands.weapon_solid[0]],
            world_scale,
            fov_reduction: s.use_fov_reduction.then_some(FovReduction {
                min: s.fov_reduction_min,
                offset: s.fov_redutionc_offset,
                moving,
            }),
        };
        xr_bridge::set_view_options(Some(options));
    }
}

/// The physical keyboard is drawn this frame (`KeyboardHandler.Showing` with
/// `physicalKeyboard`): it has no overlay quad of its own.
static PHYSICAL_KEYBOARD_SHOWN: AtomicBool = AtomicBool::new(false);

/// The physical keyboard showing (last frame): Vivecraft's keyboard action set (its triggers
/// and grips) is on as with the flat keyboard (`KeyboardHandler.Showing`), which has the
/// overlay quad instead (`mcvr::radial_quad`).
pub(in crate::game) fn vivecraft_physical_keyboard_shown() -> bool {
    PHYSICAL_KEYBOARD_SHOWN.load(Ordering::Relaxed)
}

/// The physical keyboard as `radial.rs` hands it over for a frame.
pub(in crate::game) struct PhysicalKeyboardFrame {
    /// `PhysicalKeyboard.render`'s boxes and labels, in the keyboard's space.
    pub render: KeyboardRender,
    /// `KeyboardHandler.Pos_room`, `Rotation_room`.
    pub pos_room: glam::Vec3,
    pub rotation_room: glam::Quat,
}

/// `drawBox`'s six faces, as corner picks of (min, max) per axis, in Vivecraft's vertex order.
const BOX_FACES: [[[bool; 3]; 4]; 6] = [
    [[false, false, false], [false, true, false], [true, true, false], [true, false, false]],
    [[false, false, false], [true, false, false], [true, false, true], [false, false, true]],
    [[false, false, false], [false, false, true], [false, true, true], [false, true, false]],
    [[true, true, true], [false, true, true], [false, false, true], [true, false, true]],
    [[true, true, true], [true, true, false], [false, true, false], [false, true, true]],
    [[true, true, true], [true, false, true], [true, false, false], [true, true, false]],
];

impl Game<'_> {
    /// This frame's physical keyboard for the eyes (None: none showing). `batch` lends its
    /// font: the labels are laid out in it as `font.drawInBatch` would lay them, then taken
    /// back out (their glyphs stay queued for the atlas).
    pub(in crate::game) fn vivecraft_physical_keyboard_frame(
        &self,
        batch: &mut HudBatch,
        keyboard: Option<PhysicalKeyboardFrame>,
        settings: &mod_vivecraft::settings::VRSettings,
    ) {
        PHYSICAL_KEYBOARD_SHOWN.store(keyboard.is_some(), Ordering::Relaxed);
        let poses = super::fnr_vivecraft_movement::vivecraft_room_poses(settings);
        let (Some(kb), Some(hmd)) = (keyboard, poses.hmd) else {
            xr_bridge::set_world_triangles(None);
            return;
        };
        // `renderPhysicalKeyboard`: the keyboard at `room_to_world_pos(Pos_room)`, turned by
        // `rotationY(world rotation) * Rotation_room` and scaled by `worldScale`. Here from the
        // game's camera, as the VR layer places the eyes: a room point `p` is at
        // `rotY(pi - yaw)((p - anchor) * scale)` from it (teleport.rs's `vrdata_world_render`).
        let anchor = poses.anchor.unwrap_or(hmd.position);
        let rotation = std::f32::consts::PI - poses.yaw.to_radians();
        let scale = super::fnr_vivecraft_xr::world_scale(settings);
        let turn = glam::Quat::from_rotation_y(rotation);
        let to_camera = |local: glam::Vec3| -> [f32; 3] {
            let room = kb.pos_room + kb.rotation_room * local;
            (turn * ((room - anchor) * scale)).to_array()
        };
        let mut out: Vec<WorldVertex> = Vec::with_capacity(kb.render.keys.len() * 36 + 1024);
        for key in &kb.render.keys {
            let (lo, hi) = (key.min, key.max);
            for face in BOX_FACES {
                let corner = |pick: [bool; 3]| {
                    to_camera(glam::Vec3::new(
                        if pick[0] { hi.x } else { lo.x },
                        if pick[1] { hi.y } else { lo.y },
                        if pick[2] { hi.z } else { lo.z },
                    ))
                };
                let c = face.map(corner);
                for i in [0, 1, 2, 0, 2, 3] {
                    out.push(WorldVertex {
                        pos: c[i],
                        uv: [0.0; 2],
                        color: key.color,
                        textured: 0.0,
                    });
                }
            }
        }
        // The labels: `translate(label)`, `scale(textScale, textScale, 1)`, the font's glyphs
        // at (0, 0) in white, no shadow, full light (the keyboard's y runs down its rows, as
        // the font's does).
        let atlas = &self.gui.atlas;
        let text_scale = kb.render.text_scale;
        let (vertices, blends) = (batch.vertices.len(), batch.blends.len());
        for key in &kb.render.keys {
            let from = batch.vertices.len();
            batch.text(atlas, &key.label, 0.0, 0.0, 0xFFFF_FFFF, false);
            for v in &batch.vertices[from..] {
                let local = key.label_pos
                    + glam::Vec3::new(v.pos[0] * text_scale, v.pos[1] * text_scale, 0.0);
                out.push(WorldVertex {
                    pos: to_camera(local),
                    uv: v.uv,
                    color: [1.0; 4],
                    textured: 1.0,
                });
            }
        }
        batch.vertices.truncate(vertices);
        batch.blends.truncate(blends);
        xr_bridge::set_world_triangles(Some(std::sync::Arc::new(out)));
    }
}
