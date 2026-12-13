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
    /// How far each trigger is pulled (0 to 1), in a world only, as `trigger`.
    pub trigger_pull: [f32; 2],
    /// A and X.
    pub primary: [bool; 2],
    /// B and Y.
    pub secondary: [bool; 2],
    pub stick_click: [bool; 2],
    /// The sticks, y up.
    pub stick: [[f32; 2]; 2],
    /// The menu button (left).
    pub menu: bool,
    /// With `Layout::pause_long_press`: the pause button (Y, or B with `Layout::reverse_hands`)
    /// has been held past a long press (from then until it is let go); its pause comes only
    /// on a shorter press, when it is let go. Menus too.
    pub pause_long: bool,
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
    /// The turns so far: the game's yaw the room's -z faces, in degrees.
    pub yaw: f32,
    /// The last layout's `Layout::world_scale` (1 without a mod): a room metre in blocks.
    pub world_scale: f32,
    /// Counts the frames, so a reader can tell a new one.
    pub frame: u64,
    /// A screen is open over the world (or there is no world).
    pub screen_open: bool,
    /// The GUI's picture, in pixels, and its height / width.
    pub pixels: [u32; 2],
    pub aspect: f32,
    /// The body crouches (the headset is low). Always false with a mod set: Starling VR's own
    /// jump/sneak detector (`body.rs`) is off then, as the mod has its own trackers.
    pub sneaking: bool,
    /// No world is up: the title screens, shown on the menus' window in the room (Vivecraft's
    /// `isInMenuRoom`). The poses are the same room's.
    pub in_menu_room: bool,
    /// The kind of screen open, as the game last said ([`set_screen`]).
    pub screen: ScreenKind,
    /// With a screen open over a block's container: the block's bottom middle in the room
    /// (from the game's [`set_screen`], in the room's metres).
    pub target_block: Option<[f32; 3]>,
    /// The play area's width (x) and depth (z) in metres, where the runtime knows it (STAGE's
    /// bounds rectangle).
    pub play_area: Option<[f32; 2]>,
}

/// What kind of screen the game has open, for a mod that places screens by their kind
/// (Vivecraft's `GuiHandler.onScreenChanged`). The game says it with [`set_screen`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScreenKind {
    /// Any other screen (or none known).
    #[default]
    Other,
    /// The chat.
    Chat,
    /// A book or a sign being written.
    TextEdit,
    /// The end credits.
    Credits,
    /// A block's container or workstation (chest, furnace, crafting table, anvil, ...) whose
    /// block is under the crosshair.
    Container,
}

/// The screen open and, for a `Container`, its block: its bottom middle from the game's
/// camera, in the game's axes and blocks.
static SCREEN: Mutex<(ScreenKind, Option<[f32; 3]>)> = Mutex::new((ScreenKind::Other, None));

/// The game says which kind of screen is open (call it each frame, or on each screen change):
/// `block` is a `Container`'s block, its bottom middle (`x + 0.5, y, z + 0.5`) less the game's
/// camera position, in blocks.
pub fn set_screen(kind: ScreenKind, block: Option<[f32; 3]>) {
    *SCREEN.lock().unwrap_or_else(PoisonError::into_inner) = (kind, block);
}

/// The last [`set_screen`].
pub(crate) fn screen() -> (ScreenKind, Option<[f32; 3]>) {
    *SCREEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Which way the left stick walks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Steer {
    /// Where the left controller points (Starling VR's own, Vivecraft's `CONTROLLER` move).
    #[default]
    LeftHand,
    RightHand,
    /// Where the head looks.
    Head,
}

/// The room around the title screens: a box of `size` (x, z) by `height` metres, its floor at
/// room y `floor`, centred on the room's middle and tiled with dirt (Vivecraft's
/// `renderJrbuddasAwesomeMainMenuRoomNew`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuRoom {
    pub size: [f32; 2],
    pub height: f32,
    pub floor: f32,
    /// Texture tiles a metre.
    pub tiles_per_metre: f32,
    /// The colour the dirt is multiplied by (and over black).
    pub shade: f32,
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
    /// does: Vivecraft's `VehicleTracker` turning the view with a boat or minecart, or its
    /// `rotateLeft`/`rotateRight` key actions (the radial menu's).
    pub turn: f32,
    /// How the right stick turns in a world (Vivecraft's `vivecraft.key.rotateAxis` and its
    /// `worldRotationIncrement`): `Some(degrees)` snaps by that much each time the stick tips
    /// past half way, `Some(0.0)` turns smoothly (10° a game tick at full tilt). None: Starling
    /// VR's own 45° snap.
    pub turn_increment: Option<f32>,
    /// The game's blocks to a room metre (Vivecraft's `worldScale`); 0 (or less) reads as 1.
    pub world_scale: f32,
    /// The height in the room (y, in the space of `Frame`'s poses) that the game's camera stands
    /// for: with Vivecraft, the player's feet are the room's floor (`VRPlayer.roomOrigin` at
    /// `player.getY() + getRoomYOffsetFromPose()`), so this is the camera's height over the feet
    /// over `world_scale`. None: Starling VR keeps the camera near the head's own height.
    pub camera_y: Option<f32>,
    /// The room is a seated one (Vivecraft's `seated`): the LOCAL space, the head where it was
    /// re-centred at 1.62 m (`MCVR.resetPosition`'s `originOffset`), instead of STAGE.
    pub seated: bool,
    /// Which way the left stick walks.
    pub steer: Steer,
    /// Around the title screens' window: a room (Vivecraft's), else Starling VR's panorama.
    pub menu_room: Option<MenuRoom>,
    /// The mod's main hand is the left (Vivecraft's `reverseHands`): the left stick turns
    /// (the right one walks, on the mod's side) and B is the pause button instead of Y.
    pub reverse_hands: bool,
    /// The pause button has a long press of the mod's (`Buttons::pause_long`; Vivecraft's
    /// `toggleKeyboard`), so the pause comes on a short press's release instead of at once.
    pub pause_long_press: bool,
    /// The mod does the pause button's click itself (Vivecraft's `keyMenuButton`: it closes the
    /// mod's radial menu or keyboard first, else pauses), so the VR layer's pad sends no Start
    /// for it. The left menu button still pauses.
    pub pause_button_mod: bool,
    /// Vivecraft's `renderScaleFactor`: each eye's pixel count over its base size (the larger
    /// of the runtime's recommended size and the headset's panel), `sqrt` of it each way. 0 (or
    /// less) reads as 1. A change makes the eyes' targets again, so it should change rarely.
    pub render_scale: f32,
}

impl Layout {
    /// `world_scale`, 1 when unset.
    pub fn scale(&self) -> f32 {
        if self.world_scale.is_finite() && self.world_scale > 0.0 {
            self.world_scale
        } else {
            1.0
        }
    }

    /// `render_scale`, 1 when unset.
    pub fn render_scale(&self) -> f32 {
        if self.render_scale.is_finite() && self.render_scale > 0.0 {
            self.render_scale
        } else {
            1.0
        }
    }
}

/// A VR mod. Every method runs on the render thread, once a frame, in this order: `begin`,
/// `buttons`, `gui_cursor` (only with a screen open), `overlay_up`, `layout`. On the title
/// screens (`Frame::in_menu_room`, no world drawn in stereo) it is `begin`, `layout`, then
/// `buttons` and `overlay_up`: the layout's `gui` is the menus' window there (the controllers'
/// laser points at it, no `gui_cursor`).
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
