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
    /// The eye's picture in pixels (width, height): the headset's eye size (Vivecraft's
    /// `framebufferEye0/1`, the runtime's recommended size times `renderScaleFactor`), which
    /// the world is drawn at in place of the window's (the GUI's picture stays the window's).
    pub size: [u32; 2],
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

/// Starling VR: a spyglass held up to an eye (Vivecraft's `TelescopeTracker.isViewing`, its
/// SCOPER / SCOPEL render passes). The renderer draws the world from its lens into a picture of
/// its own and shows that on the spyglass in the hand (`ItemInHandRenderer`'s Telescope type,
/// `GameRenderer.DrawScopeFB`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scope {
    /// Held in the left controller (else the right).
    pub left: bool,
    /// Held in the main hand (Vivecraft's `mainHand`: which side of the spyglass the lens is).
    pub main_hand: bool,
    /// The scope's camera (`VRData.t0` / `t1`): its orientation (x, y, z, w) and place, in any
    /// room frame, the one `controller` is in; it looks down its -z.
    pub lens: ([f32; 4], [f32; 3]),
    /// The holding controller's pose (its aim pose, as `Eye::hands`) in the same frame at the
    /// same moment: the lens is put where it is from the controller the eyes see.
    pub controller: ([f32; 4], [f32; 3]),
    /// `TelescopeTracker.viewPercent`: how bright the lens shows the picture, 0 to 1.
    pub view_percent: f32,
    /// The scope camera's vertical (and horizontal: the picture is square) field of view.
    pub fov_degrees: f32,
}

static SCOPES: Mutex<[Option<Scope>; 2]> = Mutex::new([None, None]);

/// The spyglasses held up to an eye now, at most one a hand (a VR mod sets them each tick;
/// `[None, None]`: none).
pub fn set_scopes(scopes: [Option<Scope>; 2]) {
    *SCOPES.lock().unwrap_or_else(|e| e.into_inner()) = scopes;
}

/// What `set_scopes` last set.
pub(crate) fn scopes() -> [Option<Scope>; 2] {
    *SCOPES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Starling VR: when a pointer element shows (Vivecraft's `VRSettings.RenderPointerElement`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerMode {
    #[default]
    Always,
    /// Only while the HUD is shown (not with F1).
    WithHud,
    Never,
}

/// Starling VR: a VR mod's choices for what the game draws in each eye around the aim ray and
/// the player (Vivecraft's VR Settings and the trackers' state, `GameRenderer`'s VR parts). Until
/// a mod sets them (`set_view_options`) the game uses `default()`: Vivecraft's defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewOptions {
    /// `renderInGameCrosshairMode`: the crosshair where the main controller's ray ends.
    pub crosshair: PointerMode,
    /// The mod hides the crosshair now (Vivecraft's `shouldRenderCrosshair`: the keyboard, the
    /// radial menu, a notched arrow, the teleport aiming, a hand on a ladder or an interactable,
    /// a world scale over 15).
    pub crosshair_hidden: bool,
    /// `crosshairScale`.
    pub crosshair_scale: f32,
    /// `crosshairScalesWithDistance`.
    pub crosshair_scales_with_distance: bool,
    /// `useCrosshairOcclusion`: the world hides the crosshair behind it.
    pub crosshair_occluded: bool,
    /// `renderBlockOutlineMode` and the teleport aiming (`shouldRenderBlockOutline`): false hides
    /// the block outline. `WithHud` is the game's own F1 rule.
    pub block_outline: bool,
    /// `vrShowBlueCircleBuddy`: the shadow under the player's feet (`renderVrShadow`).
    pub shadow: bool,
    /// `hudOcclusion`: the world hides the HUD and the shadow behind it (`shouldOccludeGui`).
    pub hud_occlusion: bool,
    /// The VR keyboard or the radial menu is up (`KeyboardHandler.Showing`,
    /// `RadialHandler.isShowing`).
    pub overlay_up: bool,
    /// Each hand (0 left, 1 right) shows the menu hand, a pointer box, instead of its arm and
    /// item for the mod's own reasons (the keyboard; the main hand on the hotbar with
    /// `vrTouchHotbar`). The game adds an open screen.
    pub menu_hands: [bool; 2],
    /// Each hand's (0 left, 1 right) weapon is in a block (`SwingTracker.lastWeaponSolid`).
    pub weapon_in_block: [bool; 2],
    /// `vrPlayer.worldScale`.
    pub world_scale: f32,
    /// `useFOVReduction` while free move is on: the comfort vignette.
    pub fov_reduction: Option<FovReduction>,
}

impl Default for ViewOptions {
    fn default() -> Self {
        Self {
            crosshair: PointerMode::Always,
            crosshair_hidden: false,
            crosshair_scale: 1.0,
            crosshair_scales_with_distance: false,
            crosshair_occluded: true,
            block_outline: true,
            shadow: true,
            hud_occlusion: true,
            overlay_up: false,
            menu_hands: [false; 2],
            weapon_in_block: [false; 2],
            world_scale: 1.0,
            fov_reduction: None,
        }
    }
}

/// Starling VR: Vivecraft's comfort vignette (`Minecraft`'s FOV reduction, `fovreduction.fsh`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FovReduction {
    /// `fovReductionMin`: the smallest radius it closes to.
    pub min: f32,
    /// `fovRedutioncOffset`: how far each eye's circle sits toward the nose.
    pub offset: f32,
    /// The player is moving (`player.zza` or `xxa` not 0).
    pub moving: bool,
}

static VIEW_OPTIONS: Mutex<Option<ViewOptions>> = Mutex::new(None);

/// A VR mod's view options (None: the defaults again).
pub fn set_view_options(options: Option<ViewOptions>) {
    *VIEW_OPTIONS.lock().unwrap_or_else(|e| e.into_inner()) = options;
}

/// What `set_view_options` last set, or the defaults.
pub fn view_options() -> ViewOptions {
    VIEW_OPTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .unwrap_or_default()
}

/// Starling VR: a quad the eyes draw in the world, after it and before the hands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// Its corners in the world (blocks), in order around it.
    pub corners: [[f64; 3]; 4],
    /// Each corner's place in the GUI atlas, or None for a plain colour.
    pub uv: Option<[[f32; 2]; 4]>,
    /// Its colour, multiplying the texture (RGBA, 0 to 1).
    pub color: [f32; 4],
    /// Drawn as Vivecraft's crosshair: `ONE_MINUS_DST_COLOR, ZERO` (inverting what is behind),
    /// texels under alpha 0.1 cut out. Else blended by its alpha.
    pub invert: bool,
    /// Hidden behind the world where it is closer (else drawn over everything).
    pub occluded: bool,
}

/// Starling VR: what the game asks each eye to draw this frame, besides the world.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewMarks {
    /// The crosshair at the aim ray's end (`renderCrosshairAtDepth`).
    pub crosshair: Option<Mark>,
    /// The shadow under the feet (`renderVrShadow`).
    pub shadow: Option<Mark>,
    /// The view-blocking blocks around the camera, for the eyes' blackout (`renderFaceInBlock`).
    pub blockers: Option<Blockers>,
    /// The comfort vignette's options this frame.
    pub fov_reduction: Option<FovReduction>,
    /// The player's state behind Vivecraft's per-eye post pass (`fovreduction.fsh`).
    pub effects: EyeEffects,
}

/// Starling VR: what Vivecraft's per-eye post pass (`Minecraft.renderSingleView`'s
/// `postprocesseye`, `fovreduction.fsh`) shows of the player this frame. The renderer steps the
/// water wobble per eye, as Vivecraft does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EyeEffects {
    /// `player != null && level != null`: else the water wobble and the pumpkin are cleared.
    pub in_world: bool,
    /// `GameRenderer.inwater` (`isEyeInFluid(WATER)`, not a spectator, alive).
    pub in_water: bool,
    /// A carved pumpkin on the head without `CustomModelData` (`pumpkineffect`): the view shrinks
    /// to an orange-rimmed circle.
    pub pumpkin: bool,
    /// `redalpha`: the hurt flash and the low-health pulse (not above 0: none).
    pub red: f32,
    /// `bluealpha`: freezing (not above 0: none).
    pub blue: f32,
    /// `blackalpha`: sleeping.
    pub black: f32,
}

/// Which of the 5×5×5 blocks around `origin` (its middle) block the view
/// (`BlockState.isViewBlocking`), one bit each: `x + 5 * (y + 5 * z)`, from `origin - 2`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Blockers {
    pub origin: [i32; 3],
    pub bits: u128,
}

impl Blockers {
    /// Half the size of the blocks it holds.
    pub const RADIUS: i32 = 2;

    /// The bit of block `pos`, if it is among them.
    pub fn bit(&self, pos: [i32; 3]) -> Option<u32> {
        let side = 2 * Self::RADIUS + 1;
        let d: [i32; 3] = std::array::from_fn(|i| pos[i] - self.origin[i] + Self::RADIUS);
        d.iter()
            .all(|&v| (0..side).contains(&v))
            .then(|| (d[0] + side * (d[1] + side * d[2])) as u32)
    }

    /// Whether a view-blocking block is within `margin` of `point` (world blocks), as
    /// `ItemInHandRenderer.getNearOpaqueBlock(point, margin)`. Blocks outside the grid count as
    /// clear.
    pub fn near(&self, point: [f64; 3], margin: f64) -> bool {
        let lo: [i32; 3] = std::array::from_fn(|i| (point[i] - margin).floor() as i32);
        let hi: [i32; 3] = std::array::from_fn(|i| (point[i] + margin).floor() as i32);
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    if self.bit([x, y, z]).is_some_and(|b| self.bits >> b & 1 == 1) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

static VIEW_MARKS: Mutex<ViewMarks> = Mutex::new(ViewMarks {
    crosshair: None,
    shadow: None,
    blockers: None,
    fov_reduction: None,
    effects: EyeEffects {
        in_world: false,
        in_water: false,
        pumpkin: false,
        red: 0.0,
        blue: 0.0,
        black: 0.0,
    },
});

/// The game's marks for the eyes of the frame it is building.
pub fn set_view_marks(marks: ViewMarks) {
    *VIEW_MARKS.lock().unwrap_or_else(|e| e.into_inner()) = marks;
}

/// What `set_view_marks` last set.
pub(crate) fn view_marks() -> ViewMarks {
    *VIEW_MARKS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Starling VR: a vertex of the triangles a VR mod has the eyes draw in the world this frame
/// (Vivecraft's physical keyboard, `PhysicalKeyboard.render`): over the world and under the
/// hands, alpha blended, no depth test.
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct WorldVertex {
    /// From the game's camera, in blocks (the eyes' and hands' frame).
    pub pos: [f32; 3],
    /// Its place in the GUI atlas, when `textured` is 1.
    pub uv: [f32; 2],
    /// RGBA, 0 to 1, multiplying the texture.
    pub color: [f32; 4],
    /// 1: sampled from the GUI atlas (a label's glyph); 0: a plain colour.
    pub textured: f32,
}

static WORLD_TRIANGLES: Mutex<Option<std::sync::Arc<Vec<WorldVertex>>>> = Mutex::new(None);

/// The triangles (three vertices each) the eyes draw in the world, None or empty for none.
pub fn set_world_triangles(triangles: Option<std::sync::Arc<Vec<WorldVertex>>>) {
    *WORLD_TRIANGLES.lock().unwrap_or_else(|e| e.into_inner()) = triangles;
}

/// What `set_world_triangles` last set.
pub(crate) fn world_triangles() -> Option<std::sync::Arc<Vec<WorldVertex>>> {
    WORLD_TRIANGLES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// What takes the frames: horizon-xr's OpenXR session.
pub trait XrFrames: Send {
    /// Whether this frame is drawn once per eye (the player is in the world, no screen open):
    /// then begins the headset's frame and returns the eyes, and the renderer draws the world
    /// from each in turn (`set_eye` before each, `record` and `submitted` for each), each at
    /// `Eye::size`. `window`: the game's window (the GUI's picture), in pixels.
    fn stereo(&mut self, _window: [u32; 2]) -> Option<[Eye; 2]> {
        None
    }
    /// The eye the next `record` draws.
    fn set_eye(&mut self, _eye: usize) {}
    /// The frame's finished `image` (the size of the game's window, or of the eye in a stereo
    /// frame (`Eye::size`), its format the window's) and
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
pub(crate) fn stereo(window: [u32; 2]) -> Option<[Eye; 2]> {
    if !active() {
        return None;
    }
    FRAMES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|frames| frames.stereo(window))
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
