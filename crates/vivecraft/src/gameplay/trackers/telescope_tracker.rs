//! `TelescopeTracker`: the spyglass held up to an eye. The tracker itself does nothing each
//! tick (`isActive` is false); its statics say how far an eye looks through a hand's lens.

use glam::Vec3;

use crate::gameplay::trackers::interact_tracker::{RenderPass, VRData};
use crate::settings::VRSettings;

/// `scopeModel`.
pub const SCOPE_MODEL: &str = "vivecraft:spyglass_in_hand#inventory";
const LENS_DIST_MAX: f64 = 0.05;
const LENS_DIST_MIN: f64 = 0.185;
const LENS_DOT_MAX: f64 = 0.9;
const LENS_DOT_MIN: f64 = 0.75;

/// What `isTelescope` reads of an `ItemStack`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TelescopeItem {
    /// `getItem() == Items.SPYGLASS`.
    pub is_spyglass: bool,
    /// `isEmpty()`.
    pub is_empty: bool,
    /// `hasCustomHoverName()`.
    pub has_custom_hover_name: bool,
    /// `getItem() == Items.ENDER_EYE`.
    pub is_ender_eye: bool,
    /// `hasTag() && getTag().getBoolean("Unbreakable")`.
    pub unbreakable: bool,
    /// `getHoverName()`'s key when it is a `TranslatableComponent`.
    pub hover_name_key: Option<String>,
    /// `getHoverName().getString()`.
    pub hover_name: String,
}

/// `TelescopeTracker`: no state of its own.
#[derive(Clone, Copy, Debug, Default)]
pub struct TelescopeTracker;

impl TelescopeTracker {
    /// `isActive`.
    pub fn is_active(&self) -> bool {
        false
    }

    /// `doProcess`.
    pub fn do_process(&mut self) {}
}

/// `isTelescope(stack)`.
pub fn is_telescope(i: &TelescopeItem) -> bool {
    i.is_spyglass || is_legacy_telescope(i)
}

/// `isLegacyTelescope(stack)`: the old Eye of the Farseer (an unbreakable, renamed eye of
/// ender).
pub fn is_legacy_telescope(i: &TelescopeItem) -> bool {
    if i.is_empty {
        false
    } else if !i.has_custom_hover_name {
        false
    } else if !i.is_ender_eye {
        false
    } else if !i.unbreakable {
        false
    } else {
        i.hover_name_key.as_deref() == Some("vivecraft.item.telescope")
            || i.hover_name == "Eye of the Farseer"
    }
}

/// `getLensOrigin(controller)`, in `room_pre` (`vrdata_room_pre`).
fn get_lens_origin(room_pre: &VRData, controller: usize) -> Vec3 {
    let pose = room_pre.get_controller(controller);
    pose.position() + (get_view_vector(room_pre, controller) * -0.2 + pose.direction() * 0.05)
}

/// `getViewVector(controller)`: the lens looks down the controller's -y.
fn get_view_vector(room_pre: &VRData, controller: usize) -> Vec3 {
    room_pre
        .get_controller(controller)
        .custom_vector(Vec3::new(0.0, -1.0, 0.0))
}

/// `isViewing(controller)`.
pub fn is_viewing(
    room_pre: &VRData,
    settings: &VRSettings,
    player_use_item: Option<&TelescopeItem>,
    controller: usize,
) -> bool {
    view_percent(room_pre, settings, player_use_item, controller) > 0.0
}

/// `viewPercent(controller)`: how far either eye looks through the controller's lens, 0 to 1.
/// `player_use_item` is `mc.player.getUseItem()`, `None` with no player.
pub fn view_percent(
    room_pre: &VRData,
    settings: &VRSettings,
    player_use_item: Option<&TelescopeItem>,
    controller: usize,
) -> f32 {
    if let Some(use_item) = player_use_item
        && settings.seated
    {
        return if is_telescope(use_item) { 1.0 } else { 0.0 };
    }
    let mut out = 0.0;
    for e in 0..2 {
        let tmp = view_percent_eye(room_pre, controller, e);
        if tmp > out {
            out = tmp;
        }
    }
    out
}

/// `viewPercent(controller, e)`: eye `e` (`RenderPass.values()[e]`, LEFT or RIGHT).
fn view_percent_eye(room_pre: &VRData, controller: usize, e: i32) -> f32 {
    if e == -1 {
        return 0.0;
    }
    let eye = room_pre.get_eye(RenderPass::VALUES[e as usize]);
    let dist = f64::from((eye.position() - get_lens_origin(room_pre, controller)).length());
    let look = eye.direction();
    let dot = f64::from(look.dot(get_view_vector(room_pre, controller)).abs());
    let mut dfact = 0.0;
    let mut distfact = 0.0;
    if dot > LENS_DOT_MIN {
        if dot > LENS_DOT_MAX {
            dfact = 1.0;
        } else {
            dfact = (dot - LENS_DOT_MIN) / (LENS_DOT_MAX - LENS_DOT_MIN);
        }
    }
    if dist < LENS_DIST_MIN {
        if dist < LENS_DIST_MAX {
            distfact = 1.0;
        } else {
            distfact = 1.0 - (dist - LENS_DIST_MAX) / (LENS_DIST_MIN - LENS_DIST_MAX);
        }
    }
    f64::min(dfact, distfact) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gameplay::trackers::interact_tracker::tests::{data_at, pose};
    use glam::Quat;

    #[test]
    fn eye_at_the_lens_looking_down_it_sees_through() {
        // The controller pitched 90° down... its -y looks forward (-z) when it is pitched
        // 90° about x: -y turned by +90° about x is -z.
        let rot = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let mut data = data_at(Vec3::new(0.0, 1.6, 0.0));
        let view = rot * Vec3::NEG_Y;
        assert!((view - Vec3::NEG_Z).length() < 1e-6);
        // Put the controller so its lens origin is at the eye.
        let dir = rot * Vec3::NEG_Z;
        let lens_offset = view * -0.2 + dir * 0.05;
        data.c0 = pose(Vec3::new(0.0, 1.6, 0.0) - lens_offset, rot);
        let settings = VRSettings::default();
        assert!((view_percent(&data, &settings, None, 0) - 1.0).abs() < 1e-6);
        // Looking sideways: nothing.
        data.eye0.rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        data.eye1.rotation = data.eye0.rotation;
        assert_eq!(view_percent(&data, &settings, None, 0), 0.0);
    }

    #[test]
    fn legacy_telescope_needs_every_mark() {
        let mut i = TelescopeItem {
            has_custom_hover_name: true,
            is_ender_eye: true,
            unbreakable: true,
            hover_name: "Eye of the Farseer".into(),
            ..TelescopeItem::default()
        };
        assert!(is_telescope(&i));
        i.unbreakable = false;
        assert!(!is_telescope(&i));
    }
}
