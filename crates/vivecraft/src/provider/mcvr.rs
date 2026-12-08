//! `MCVR`: the parts the game's menus call. Starling's VR layer (horizon-xr) is the provider and
//! reads these each frame, where Vivecraft's menus call `MCVR.get()` directly.
use std::sync::atomic::{AtomicBool, Ordering};

static RESET_POSITION: AtomicBool = AtomicBool::new(false);

/// `MCVR.resetPosition()`, asked for (Reset Origin): the provider does it on its next frame.
pub fn request_reset_position() {
    RESET_POSITION.store(true, Ordering::Relaxed);
}

/// Whether a reset was asked for since the last call.
pub fn take_reset_position() -> bool {
    RESET_POSITION.swap(false, Ordering::Relaxed)
}

use crate::utils::math::DevicePose;
use std::sync::Mutex;

/// The tracked devices this frame, in the room (`MCVR`'s poses: OpenXR's STAGE space, the
/// floor at y 0, metres), as the VR layer read them. Index 0 is the main (right) hand.
#[derive(Clone, Copy, Debug, Default)]
pub struct RoomPoses {
    pub hmd: Option<DevicePose>,
    /// The left and right eyes (`getEyePose(LEFT/RIGHT)`).
    pub eyes: [Option<DevicePose>; 2],
    /// The controllers' aim poses (`controllerPose`): 0 right, 1 left.
    pub controllers: [Option<DevicePose>; 2],
    /// The controllers' grip poses (`handRotation` / the hand): 0 right, 1 left.
    pub hands: [Option<DevicePose>; 2],
    /// Counts the frames the VR layer published.
    pub frame: u64,
    /// Whether the room space is a real standing space (STAGE) with the floor at 0; false on
    /// a runtime without one, where y 0 is where the head started.
    pub standing: bool,
    /// Where the room meets the game (Starling's own frame, not Vivecraft's): the room spot
    /// under the player's feet (`anchor`, room metres; y unused), and the game yaw (degrees,
    /// Minecraft's: 0 faces +z, 90 faces -x) the room's -z faces. A room point `p` is in the
    /// world at `feet + rotY(yaw)(p - anchor)` horizontally, with `p.y` above the feet in a
    /// standing room. One frame old.
    pub anchor: Option<glam::Vec3>,
    pub yaw: f32,
}

static POSES: Mutex<RoomPoses> = Mutex::new(RoomPoses {
    hmd: None,
    eyes: [None, None],
    controllers: [None, None],
    hands: [None, None],
    frame: 0,
    standing: false,
    anchor: None,
    yaw: 0.0,
});

/// The VR layer's side: this frame's poses.
pub fn publish(poses: RoomPoses) {
    *POSES.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = poses;
}

/// The latest poses the VR layer published.
pub fn room_poses() -> RoomPoses {
    *POSES.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The radial menu's quad in the room while it shows (`RadialHandler.Pos_room`,
/// `Rotation_room`), for the VR layer to draw the menu's picture there.
static RADIAL_QUAD: Mutex<Option<(glam::Vec3, glam::Quat)>> = Mutex::new(None);

/// The game's side: where the radial menu is, or None while it is hidden.
pub fn set_radial_quad(quad: Option<(glam::Vec3, glam::Quat)>) {
    *RADIAL_QUAD.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = quad;
}

pub fn radial_quad() -> Option<(glam::Vec3, glam::Quat)> {
    *RADIAL_QUAD.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The controllers' buttons this frame, each `[right, left]` (Vivecraft's controller order),
/// for the bindings the game's side reads (`VRInputAction.isButtonPressed`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Buttons {
    pub trigger: [bool; 2],
    pub grip: [bool; 2],
    /// A on the right, X on the left.
    pub primary: [bool; 2],
    /// B on the right, Y on the left.
    pub secondary: [bool; 2],
    pub stick_click: [bool; 2],
    pub stick: [[f32; 2]; 2],
    /// The world is shown (no screen): the in-game action set is the active one.
    pub ingame: bool,
}

static BUTTONS: Mutex<Buttons> = Mutex::new(Buttons {
    trigger: [false; 2],
    grip: [false; 2],
    primary: [false; 2],
    secondary: [false; 2],
    stick_click: [false; 2],
    stick: [[0.0; 2]; 2],
    ingame: false,
});

pub fn publish_buttons(buttons: Buttons) {
    *BUTTONS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = buttons;
}

pub fn buttons() -> Buttons {
    *BUTTONS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
