//! A VR mod's way in (the Vivecraft `.hnmod`): what the headset and controllers read each frame,
//! and where the mod wants the GUI. Starling VR itself knows no mod: with none set, a screen
//! floats where it opened and the HUD in front of the face, and the controllers' laser points.
//!
//! Poses are in the room (the STAGE space where the runtime has one, else LOCAL): metres, y up,
//! the headset's forward -z. Hand index 0 is the right controller, 1 the left, as Vivecraft's
//! controller 0 is the main hand.
use std::sync::{Mutex, PoisonError};

/// A pose in the room.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub position: [f32; 3],
    /// x, y, z, w.
    pub rotation: [f32; 4],
}

/// The controllers' buttons this frame, each `[right, left]`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Buttons {
    /// The triggers, in a world only (a menu's trigger is the pointer's click).
    pub trigger: [bool; 2],
    /// The triggers as they are, menus too: for a mod's own overlay over a menu (Vivecraft's
    /// keyboard), which the pointer's clicks don't reach.
    pub pointer_trigger: [bool; 2],
    pub grip: [bool; 2],
    /// A and X.
    pub primary: [bool; 2],
    /// B and Y.
    pub secondary: [bool; 2],
    pub stick_click: [bool; 2],
    /// The sticks, y up.
    pub stick: [[f32; 2]; 2],
    /// The menu button (left).
    pub menu: bool,
    /// Playing in a world, no screen open.
    pub ingame: bool,
}

/// What the headset sees this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub hmd: Pose,
    pub eyes: [Pose; 2],
    /// The controllers' aim poses.
    pub controllers: [Option<Pose>; 2],
    /// The room has a floor at y 0 (STAGE).
    pub standing: bool,
    /// The room's spot under the player; None before the first frame placed it.
    pub anchor: Option<[f32; 3]>,
    /// The snap turns so far: the game's yaw the room's -z faces, in degrees.
    pub yaw: f32,
    /// Counts the frames, so a reader can tell a new one.
    pub frame: u64,
    /// A screen is open over the world (or there is no world).
    pub screen_open: bool,
    /// The GUI's picture, in pixels, and its height / width.
    pub pixels: [u32; 2],
    pub aspect: f32,
    /// The body crouches (the headset is low).
    pub sneaking: bool,
}

/// A quad in the room, facing its +z.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quad {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    /// Width and height in metres.
    pub size: [f32; 2],
    pub alpha: f32,
}

/// Where the mod puts the GUI this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Layout {
    /// The screen or HUD; None hides it.
    pub gui: Option<Quad>,
    /// The cursor on the GUI is the mod's (`gui_cursor`), so it is drawn.
    pub cursor_valid: bool,
    /// A second quad drawn over the world (Vivecraft's radial menu), from the HUD's vertices
    /// after `HudBatch::xr_radial_from`.
    pub overlay: Option<Quad>,
    /// Degrees to add to the headset's turn (the world's yaw around the player), as a snap turn
    /// does: Vivecraft's `VehicleTracker` turning the view with a boat or minecart.
    pub turn: f32,
}

/// A VR mod. Every method runs on the render thread, once a frame, in this order: `begin`,
/// `buttons`, `gui_cursor` (only with a screen open), `overlay_up`, `layout`.
pub trait Extension: Send {
    /// The frame starts (the poses read before the controllers' buttons).
    fn begin(&mut self, _frame: &Frame) {}
    /// The controllers' buttons.
    fn buttons(&mut self, _buttons: &Buttons) {}
    /// With a screen open: the GUI's pointer, in GUI pixels, from the controllers in `frame`.
    /// None leaves the screen to the controllers' laser on the window.
    fn gui_cursor(&mut self, _frame: &Frame) -> Option<[f64; 2]> {
        None
    }
    /// An overlay (a radial menu, a keyboard) takes the triggers and grips from the game.
    fn overlay_up(&self) -> bool {
        false
    }
    /// Where the GUI goes; None keeps Starling VR's own placement.
    fn layout(&mut self, _frame: &Frame) -> Option<Layout> {
        None
    }
}

static EXTENSION: Mutex<Option<Box<dyn Extension>>> = Mutex::new(None);

/// Sets the VR mod (one; a second replaces the first).
pub fn set_extension(extension: Box<dyn Extension>) {
    *EXTENSION.lock().unwrap_or_else(PoisonError::into_inner) = Some(extension);
}

/// A VR mod is set.
pub fn has_extension() -> bool {
    EXTENSION.lock().unwrap_or_else(PoisonError::into_inner).is_some()
}

/// Runs `f` on the mod, if one is set.
pub(crate) fn with<R>(f: impl FnOnce(&mut (dyn Extension + 'static)) -> R) -> Option<R> {
    let mut guard = EXTENSION.lock().unwrap_or_else(PoisonError::into_inner);
    let out = guard.as_deref_mut().map(f);
    drop(guard);
    out
}
