//! Starling VR: the renderer's frames for a headset (horizon-xr) instead of the window.
//!
//! When a headset's runtime is installed (`install`), the renderer draws offscreen and hands each
//! finished frame here before the encoder that drew it is submitted: the headset records its own
//! copy of it into the same encoder, and finishes its frame once that encoder is on the queue. With
//! nothing installed (every phone) nothing here runs and the window shows the game as before.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// One eye of a stereo frame, in the game's world axes (Minecraft's: y up, yaw 0 facing +z).
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    /// The eye's orientation, a unit quaternion (x, y, z, w).
    pub rotation: [f32; 4],
    /// Where the eye is from the game's camera, in blocks (the player leaning, and half the
    /// distance between the eyes).
    pub offset: [f32; 3],
    /// The tangents of the lens's half angles: left (negative), right, up, down (negative).
    pub tangents: [f32; 4],
    /// How far right of the middle between the eyes this eye is, in metres along the head's
    /// own x axis (negative for the left eye): the HUD panel's disparity.
    pub side: f32,
    /// Vivecraft's GUI quad (the HUD, or the open screen), in the eye's own frame; None when
    /// none is drawn.
    pub gui: Option<GuiPanel>,
    /// Vivecraft's radial menu's quad (`RadialHandler`), in the eye's own frame, while it shows.
    pub radial: Option<GuiPanel>,
    /// The controllers (0 left, 1 right) as the eyes are given: each one's orientation and
    /// its place from the camera, in the game's axes. The held item and arm are drawn there
    /// (`hand_space`): this is Vivecraft's controller pose, OpenXR's aim pose.
    pub hands: [Option<([f32; 4], [f32; 3])>; 2],
}

/// Starling VR: where the game builds the `left` or right controller's first-person hand
/// (`Frame::hand`), in camera-relative blocks: each hand is laid out in its controller's own
/// frame (x right, y up, -z where it points, 1 m to the block) and moved here, one run of
/// `Frame::hand_items` or more per hand. The renderer tells the hands apart by the side each
/// run's middle is on, takes this back off and puts the controller's pose (`Eye::hands`) there.
/// A metre either side keeps a hand's runs (an arm, a trident: under a metre across) on its side.
pub fn hand_space(left: bool) -> [f32; 3] {
    [if left { -HAND_SPACE_SIDE } else { HAND_SPACE_SIDE }, 0.0, 0.0]
}

/// How far `hand_space` puts each hand from the camera.
pub const HAND_SPACE_SIDE: f32 = 1.0;

/// The quad the GUI (the HUD and any screen, drawn as on the flat window) is drawn on, as
/// Vivecraft draws its `guiFramebuffer` (`GameRenderer.renderGuiLayer`).
#[derive(Clone, Copy, Debug)]
pub struct GuiPanel {
    /// Its orientation in the eye's frame (x right, y up, the eye looking down -z), a unit
    /// quaternion (x, y, z, w): the picture faces the quad's +z.
    pub rotation: [f32; 4],
    /// Its middle in the eye's frame, in metres.
    pub centre: [f32; 3],
    /// Its width and height, in metres.
    pub size: [f32; 2],
    /// The colour's alpha it is drawn with (`hudOpacity`).
    pub alpha: f32,
    /// The controller's cursor on it, (0, 0) its top left to (1, 1) its bottom right
    /// (Vivecraft's `Gui.drawMouseMenuQuad`).
    pub cursor: Option<[f32; 2]>,
}

/// What takes the frames: horizon-xr's OpenXR session.
pub trait XrFrames: Send {
    /// Whether this frame is drawn once per eye (the player is in the world, no screen open):
    /// then begins the headset's frame and returns the eyes, and the renderer draws the world
    /// from each in turn (`set_eye` before each, `record` and `submitted` for each).
    fn stereo(&mut self) -> Option<[Eye; 2]> {
        None
    }
    /// The eye the next `record` draws.
    fn set_eye(&mut self, _eye: usize) {}
    /// The frame's finished `image` (the size of the game's window, its format the window's) and
    /// the encoder that drew it, still open. Records whatever puts it into the headset's view and
    /// returns whether it did: only then does `submitted` follow.
    fn record(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        image: &wgpu::Texture,
    ) -> bool;
    /// The encoder `record` wrote to went to the queue.
    fn submitted(&mut self);
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static FRAMES: Mutex<Option<Box<dyn XrFrames>>> = Mutex::new(None);

/// Sends the frames to `frames` from the next renderer made on: called before the game opens its
/// device.
pub fn install(frames: Box<dyn XrFrames>) {
    *FRAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some(frames);
    ACTIVE.store(true, Ordering::SeqCst);
}

/// Whether a headset takes the frames: the renderer then draws offscreen.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// `XrFrames::record` of the installed frames; false with none.
pub(crate) fn record(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    image: &wgpu::Texture,
) -> bool {
    if !active() {
        return false;
    }
    FRAMES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .is_some_and(|frames| frames.record(device, encoder, image))
}

/// `XrFrames::stereo` of the installed frames: None with none.
pub(crate) fn stereo() -> Option<[Eye; 2]> {
    if !active() {
        return None;
    }
    FRAMES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|frames| frames.stereo())
}

/// `XrFrames::set_eye` of the installed frames.
pub(crate) fn set_eye(eye: usize) {
    if let Some(frames) = FRAMES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        frames.set_eye(eye);
    }
}

/// `XrFrames::submitted` of the installed frames.
pub(crate) fn submitted() {
    if let Some(frames) = FRAMES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        frames.submitted();
    }
}
