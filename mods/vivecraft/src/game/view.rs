//! Starling VR: Vivecraft's VR Settings and tracker state that decide what each eye draws around
//! the aim ray and the player (`GameRenderer.shouldRenderCrosshair`, `renderCrosshairAtDepth`,
//! `shouldRenderBlockOutline`, `renderVrShadow`, `shouldOccludeGui`, the menu hand of
//! `LevelRenderer.renderLevel`, `SwingTracker.getItemFade`'s `lastWeaponSolid`, and the FOV
//! reduction of `Minecraft`'s eye loop), handed to the game and renderer through
//! `xr_bridge::set_view_options`. The game draws them (`interface/xr_view.rs`, `gfx/xr_marks.rs`).
use super::*;

use horizon_client_render::xr_bridge::{self, FovReduction, PointerMode, ViewOptions};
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
        let overlay_up = mcvr::radial_quad().is_some();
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
