//! Vivecraft's `MCVR` and `GuiHandler` on Starling VR's mod hook (`horizon_xr::ext`): the
//! headset's poses and the controllers' buttons each frame go to `mcvr` for the trackers and the
//! radial menu, a screen goes on Vivecraft's quad (`GuiHandler.applyGUIModelView`, the HUD on the
//! wrist), and the main controller's ray on it is the mouse (`GuiHandler.processGui`).
use super::*;
use horizon_xr::ext::{self, Extension};
use mod_vivecraft::gameplay::screenhandlers::GuiHandler;
use mod_vivecraft::gameplay::trackers::sneak_tracker::get_player_height;
use mod_vivecraft::gameplay::screenhandlers::gui_handler::{GuiContext, GuiQuad, ScreenKind};
use mod_vivecraft::provider::mcvr;
use mod_vivecraft::settings::VRSettings;
use mod_vivecraft::utils::math::DevicePose;
use mod_vivecraft::{Quat, Vec3};

/// Where `GuiHandler` put the screen's quad last frame (`guiPos_room`, `guiRotation_room`) and
/// `GuiHandler.guiScale`, for the keyboard on the game's side (`KeyboardHandler.orientOverlay`
/// puts the flat keyboard under the screen, and hit-tests it at the GUI's scale).
static GUI_PLACE: std::sync::Mutex<(Option<Vec3>, Option<Quat>, f32)> =
    std::sync::Mutex::new((None, None, 1.0));

/// `GuiHandler.guiPos_room`, `guiRotation_room` and `guiScale`, as the headset last placed them.
pub(in crate::game) fn vivecraft_gui_place() -> (Option<Vec3>, Option<Quat>, f32) {
    *GUI_PLACE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The local player's body as the VR layer places the room on it, from the game's tick
/// (`vivecraft_publish_body`): its eye height over the feet (the game's camera), `LocalPlayer
/// .getRoomYOffsetFromPose` and `isShiftKeyDown`. None without a player.
static BODY: std::sync::Mutex<Option<(f32, f32, bool)>> = std::sync::Mutex::new(None);

/// The `rotateLeft`/`rotateRight` presses not yet turned (right positive), taken by the next
/// `layout`.
static ROTATE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// What the buttons give beyond `mcvr::Buttons`, from the last frame: how far each trigger is
/// pulled (`[right, left]`, in a world only; `keyTeleportFallback`'s analog value) and whether
/// the pause button is held past its long press (`vivecraft.key.toggleKeyboard`, Y's `long`).
static TRIGGER_PULL: std::sync::Mutex<[f32; 2]> = std::sync::Mutex::new([0.0; 2]);
static PAUSE_LONG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How far the triggers are pulled, `[right, left]` (0 off a world).
pub(in crate::game) fn vivecraft_trigger_pull() -> [f32; 2] {
    *TRIGGER_PULL.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The pause button (Y, B with `reverseHands`) is held past its long press.
pub(in crate::game) fn vivecraft_pause_long() -> bool {
    PAUSE_LONG.load(std::sync::atomic::Ordering::Relaxed)
}

/// The local player, each client tick (body.rs): the room's floor goes on its feet.
pub(in crate::game) fn vivecraft_publish_body(
    player: Option<&horizon_client::motion::PlayerMotion>,
    crawlsteresis: bool,
) {
    use horizon_client::pose::Pose;
    let body = player.map(|p| {
        // `LocalPlayer.getRoomYOffsetFromPose`: lying (elytra, riptide, swimming but not
        // crawling) the room goes 1.2 m down, so the head is by the body.
        let lying = matches!(p.pose, Pose::FallFlying | Pose::SpinAttack)
            || (p.pose == Pose::Swimming && !crawlsteresis);
        (p.dimensions.eye_height, if lying { -1.2 } else { 0.0 }, p.shift_key_down)
    });
    *BODY.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = body;
}

/// Vivecraft's `vivecraft.key.rotateLeft` (`left`) or `rotateRight` pressed (`MCVR
/// .processBindings`): the world turns by `worldRotationIncrement`, or 10° with smooth turning
/// (`10 * getMovementAxisValue`, a pressed key's value being 1). The radial menu's
/// `rotateLeft`/`rotateRight` call this.
/// Safe from any thread, with the settings locked or not.
pub(in crate::game) fn vivecraft_rotate(left: bool) {
    // `worldRotation += d` turns the view left: the VR layer's yaw goes down.
    ROTATE.fetch_add(if left { -1 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
}

/// `VRPlayer.worldScale`: `VRSettings.worldScale` (1 in the menu room, which Starling has not).
/// The VR layer draws the room at this scale, and body.rs and teleport.rs read it from here.
pub(in crate::game) fn world_scale(settings: &VRSettings) -> f32 {
    // A Vivecraft server's SETTING_OVERRIDE (worldScale and its range) applies first.
    let scale = super::fnr_vivecraft_network::vivecraft_world_scale_overridden(settings);
    if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }
}

/// `vrPlayer.worldScale` now, for the trackers.
pub(in crate::game) fn vivecraft_world_scale() -> f32 {
    world_scale(&mod_vivecraft::settings::shared())
}

fn pose(p: ext::Pose) -> DevicePose {
    DevicePose {
        position: Vec3::from_array(p.position),
        rotation: Quat::from_array(p.rotation).normalize(),
    }
}

fn quad(q: GuiQuad, aspect: f32) -> ext::Quad {
    let size = q.size(aspect);
    ext::Quad {
        position: q.position.to_array(),
        rotation: q.rotation.to_array(),
        size: [size.x, size.y],
        alpha: q.alpha,
    }
}

/// What Vivecraft's GUI reads of the headset: the head and the controllers (controller 0 is the
/// main hand, the right one unless `reverseHands`).
fn context(frame: &ext::Frame, settings: &VRSettings) -> GuiContext {
    let [right, left] = frame.controllers.map(|c| c.map(pose));
    let controllers = if settings.reverse_hands { [left, right] } else { [right, left] };
    GuiContext {
        hmd: pose(frame.hmd),
        controllers,
        play_area: frame.play_area,
        // `isInMenuRoom`: the title screens, no world drawn (`mc.level == null` there).
        in_menu_room: frame.in_menu_room,
        has_level: !frame.in_menu_room,
        // `mc.hitResult`'s block, for a container screen (`vivecraft_publish_screen`).
        hit_block: frame.target_block.map(Vec3::from_array),
        slim: false,
        // `mc.player.isShiftKeyDown()`.
        sneaking: BODY
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some_and(|b| b.2),
        keyboard_showing: false,
    }
}

/// Vivecraft on the headset.
#[derive(Default)]
pub struct Vivecraft {
    settings: VRSettings,
    gui: GuiHandler,
    /// A screen was open over the world last frame.
    screen_open: bool,
    /// The origin was reset: an open screen goes in front of the head again.
    reset: bool,
    /// The kind of screen open last frame (`onScreenChanged`'s `previousGuiScreen`).
    kind: Option<ScreenKind>,
    /// The title screens showed last frame (`isInMenuRoom`).
    in_menu_room: bool,
    /// Frames the screen has been open.
    open_frames: u32,
    /// When the seated keyhole turn was last read, for its rate.
    turned_at: Option<std::time::Instant>,
    /// The last buttons were in a world with no screen (`ext::Buttons::ingame`).
    ingame: bool,
}

/// The game's screen kind as `GuiHandler.onScreenChanged`'s `instanceof` checks see it.
fn screen_kind(kind: ext::ScreenKind) -> ScreenKind {
    match kind {
        ext::ScreenKind::Other => ScreenKind::Other,
        ext::ScreenKind::Chat => ScreenKind::Chat,
        ext::ScreenKind::TextEdit => ScreenKind::BookOrSign,
        ext::ScreenKind::Credits => ScreenKind::Win,
        ext::ScreenKind::Container => ScreenKind::BlockContainer,
    }
}

impl Vivecraft {
    /// `ClientDataHolder.vrSettings`, read again: the menus change them. In the menu room
    /// `VRPlayer.worldScale` is 1.
    fn read_settings(&mut self, frame: &ext::Frame) {
        self.settings = mod_vivecraft::settings::shared().clone();
        if frame.in_menu_room {
            self.settings.world_scale = 1.0;
        }
    }

    /// `GuiHandler.onScreenChanged(previous, new, unpressKeys)` (it may cache or restore
    /// `worldRotation` in the shared settings).
    fn screen_changed(
        &mut self,
        frame: &ext::Frame,
        previous: Option<ScreenKind>,
        new: Option<ScreenKind>,
        unpress: bool,
    ) {
        let ctx = context(frame, &self.settings);
        let mut shared = mod_vivecraft::settings::shared();
        self.gui.on_screen_changed(&mut shared, &ctx, previous, new, unpress);
        drop(shared);
        self.read_settings(frame);
    }
}

impl Extension for Vivecraft {
    fn begin(&mut self, frame: &ext::Frame) {
        self.read_settings(frame);
        let kind = frame.screen_open.then(|| screen_kind(frame.screen));
        // Into or out of the menu room: the screen is placed afresh (Vivecraft's world loads
        // and unloads through `setScreen(null)`).
        let room_changed = frame.in_menu_room != self.in_menu_room;
        self.in_menu_room = frame.in_menu_room;
        if std::mem::take(&mut self.reset) && frame.screen_open && self.screen_open {
            // The room moved under the screen (`reset_origin`, applied before this frame's
            // poses): it opens again in front of the head, as GuiHandler.onScreenChanged places it.
            self.screen_changed(frame, None, kind, false);
        }
        if frame.screen_open != self.screen_open || room_changed {
            let previous = if room_changed { None } else { self.kind };
            self.screen_changed(frame, previous, kind, true);
            self.open_frames = 0;
        } else if frame.screen_open && kind != self.kind {
            // Another screen; or the game named this one a frame or two after it opened (it
            // says so from its HUD frame): then it is placed as if it opened as that kind.
            let previous = if self.open_frames < 5 { None } else { self.kind };
            self.screen_changed(frame, previous, kind, false);
        }
        self.kind = kind;
        self.screen_open = frame.screen_open;
        self.open_frames = self.open_frames.saturating_add(1);
    }

    fn buttons(&mut self, b: &ext::Buttons) {
        // MCVR.resetPosition (VR Settings' Reset Origin): the headset re-centres the room on the
        // head from the next frame. Read here, as the buttons come on the menus too.
        if mcvr::take_reset_position() {
            horizon_xr::reset_origin();
            self.reset = true;
            log::info!("Vivecraft: origin reset");
        }
        self.ingame = b.ingame;
        mcvr::publish_buttons(mcvr::Buttons {
            // A menu's trigger is the pointer's, except over Vivecraft's own overlay (the
            // keyboard, drawn on the radial's quad), which only the mod hit-tests.
            trigger: if !b.ingame && mcvr::radial_quad().is_some() {
                b.pointer_trigger
            } else {
                b.trigger
            },
            grip: b.grip,
            primary: b.primary,
            secondary: b.secondary,
            stick_click: b.stick_click,
            stick: b.stick,
            ingame: b.ingame,
        });
        *TRIGGER_PULL.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = b.trigger_pull;
        PAUSE_LONG.store(b.pause_long, std::sync::atomic::Ordering::Relaxed);
    }

    fn gui_cursor(&mut self, frame: &ext::Frame) -> Option<[f64; 2]> {
        let mut ctx = context(frame, &self.settings);
        ctx.sneaking = false;
        // Guess: seated, Vivecraft's mouse is the pointer (`processGui` does nothing); a Quest
        // has no mouse, so the main controller's ray points there too.
        let mut settings = self.settings.clone();
        settings.seated = false;
        self.gui.process_gui(&settings, &ctx, true, frame.pixels, frame.aspect)
    }

    fn overlay_up(&self) -> bool {
        // The radial menu or the keyboard (both on the overlay quad) takes the triggers and
        // grips; so does InteractTracker while the main hand is in something it can use
        // (`keyVRInteract`, priority 5 over the in-game set: no attack while it owns the
        // trigger). The right trigger and grip are the only ones the in-game pad maps there.
        // So does the Climb Claws grab (`keyClimbeyGrab`, the contextual set) while enabled.
        // On a screen only the overlay counts (the trackers' last tick may be stale there, and
        // the VR layer keeps the menu's left click off while it is up).
        mcvr::radial_quad().is_some()
            || (self.ingame
                && (super::fnr_vivecraft_hands::vivecraft_interact_owns(0)
                    || super::fnr_vivecraft_body::vivecraft_climbey_grab_owns(0)))
    }

    fn layout(&mut self, frame: &ext::Frame) -> Option<ext::Layout> {
        // MCVR's poses, in the room, for the trackers on the game's side.
        let [right, left] = frame.controllers.map(|c| c.map(pose));
        mcvr::publish(mcvr::RoomPoses {
            hmd: Some(pose(frame.hmd)),
            eyes: frame.eyes.map(|e| Some(pose(e))),
            controllers: [right, left],
            // Guess: the aim poses stand in for the grips until grip spaces are bound.
            hands: [right, left],
            frame: frame.frame,
            standing: frame.standing,
            anchor: frame.anchor.map(Vec3::from_array),
            yaw: frame.yaw,
        });
        // GuiHandler.applyGUIModelView: the screen where it opened, else the HUD on the left
        // wrist (`HUDLock.WRIST`, Vivecraft's default).
        let ctx = context(frame, &self.settings);
        let gui = self.gui.apply_gui_model_view(
            &mut self.settings,
            &ctx,
            frame.screen_open.then_some(ScreenKind::Other),
        );
        *GUI_PLACE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
            (self.gui.gui_pos_room, self.gui.gui_rotation_room, self.gui.gui_scale);
        // RadialHandler's or KeyboardHandler's quad, while one shows (the game sets it, the
        // keyboard over the menu): GuiHandler.guiScale wide.
        let overlay = mcvr::radial_quad().map(|(position, rotation)| GuiQuad {
            position,
            rotation,
            scale: self.gui.gui_scale,
            alpha: 1.0,
        });
        // `read_settings` made it 1 in the menu room.
        let world_scale = world_scale(&self.settings);
        publish_pivot(frame, &self.settings);
        // `VRPlayer.roomOrigin` at `player.getY() + getRoomYOffsetFromPose()`: the room's floor
        // on the feet, so the game's camera (its eye height over the feet) is the room point
        // `(eye height - offset) / worldScale` over the floor. Without a STAGE space the room's
        // y 0 is taken to be the head at the player's height, as body.rs does
        // (`AutoCalibration.getPlayerHeight`).
        let lift = if frame.standing {
            0.0
        } else {
            get_player_height(&self.settings)
        };
        let camera_y = BODY
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .map(|(eye, offset, _)| (eye - offset) / world_scale - lift);
        let increment = self.settings.world_rotation_increment.max(0.0);
        let rotate = ROTATE.swap(0, std::sync::atomic::Ordering::Relaxed) as f32
            * if increment == 0.0 { 10.0 } else { increment };
        let keyhole = self.keyhole_turn(frame, &ctx);
        // `renderJrbuddasAwesomeMainMenuRoomNew`: the play area (2 x 2 m without one) and 1.3 m
        // more, 2.5 m high, its floor the room's (Guess: without STAGE the head is taken to be
        // at the player's height, as for the camera above), 4 tiles a metre, its vertex colour
        // 0.8 with alpha 0.8 blended (Guess: over black, so 0.64).
        let menu_room = frame.in_menu_room.then(|| {
            let [w, d] = frame.play_area.unwrap_or([2.0, 2.0]);
            ext::MenuRoom {
                size: [w + 1.3, d + 1.3],
                height: 2.5,
                floor: -lift,
                tiles_per_metre: 4.0,
                shade: 0.8 * 0.8,
            }
        });
        // The left stick's way (`LocalPlayer.travel`'s patch): seated, the main controller's aim
        // (Vivecraft's mouse aim; Guess: the right controller stands in for the mouse) or the
        // head with `seatedhmd`; standing, the off hand with `vrFreeMoveMode` CONTROLLER, else
        // the head (Guess: RUN_IN_PLACE and ROOM steer by the head as HMD does).
        let main_right = !self.settings.reverse_hands;
        let steer = if self.settings.seated {
            if self.settings.seated_use_hmd {
                ext::Steer::Head
            } else if main_right {
                ext::Steer::RightHand
            } else {
                ext::Steer::LeftHand
            }
        } else if self.settings.vr_free_move_mode == mod_vivecraft::settings::vr_settings::FreeMove::Controller {
            if main_right { ext::Steer::LeftHand } else { ext::Steer::RightHand }
        } else {
            ext::Steer::Head
        };
        Some(ext::Layout {
            gui: gui.map(|q| quad(q, frame.aspect)),
            cursor_valid: self.gui.controller_mouse_valid,
            overlay: overlay.map(|q| quad(q, frame.aspect)),
            // VehicleTracker's turn with a boat or minecart (`worldRotation`), and the
            // rotateLeft/Right key actions'.
            turn: super::fnr_vivecraft_vehicles::vivecraft_take_vehicle_turn() + rotate + keyhole,
            // `vivecraft.key.rotateAxis` on the right stick: `worldRotationIncrement` (0 smooth).
            turn_increment: Some(increment),
            world_scale,
            camera_y,
            seated: self.settings.seated,
            steer,
            menu_room,
            // `reverseHands`: oculus_defaults_reversed.json turns with the left stick and pauses
            // on B.
            reverse_hands: self.settings.reverse_hands,
            // oculus_defaults.json: the pause button's `long` is `vivecraft.key.toggleKeyboard`
            // (the global set: menus too), which radial.rs reads.
            pause_long_press: true,
            // `keyMenuButton` is MCVR.processBindings' (radial.rs): it closes the radial menu or
            // the keyboard first, and only else pauses (Escape).
            pause_button_mod: true,
            // `renderScaleFactor` (VRRenderer: the eye framebuffers at `sqrt` of it each way).
            render_scale: self.settings.render_scale_factor,
        })
    }
}

impl Vivecraft {
    /// Seated, `MCVR.updatePose`'s keyhole: past `keyholeX` degrees of the 110° the mouse spans,
    /// `seatedRot` turns by `20 * xSensitivity` times how far past (0 at the keyhole, 1 at the
    /// window's edge), the view following the mouse. Guess: a Quest has no mouse, so the main
    /// controller's aim from the head's heading is the mouse's angle, and the turn is that much
    /// each game tick (Vivecraft's mouse snaps back to the keyhole's edge each frame), not each
    /// frame. In degrees to add to the view's turn (right positive), with no screen open.
    fn keyhole_turn(&mut self, frame: &ext::Frame, ctx: &GuiContext) -> f32 {
        const SPAN: f32 = 110.0;
        let now = std::time::Instant::now();
        let dt = self
            .turned_at
            .map_or(0.0, |at| now.duration_since(at).as_secs_f32().min(0.1));
        self.turned_at = Some(now);
        if !self.settings.seated || frame.screen_open || frame.in_menu_room {
            return 0.0;
        }
        let Some(main) = ctx.controllers[0] else { return 0.0 };
        // Headings, left positive (`atan2(-x, -z)` of the forward -z).
        let heading = |d: Vec3| (-d.x).atan2(-d.z).to_degrees();
        let forward = |q: Quat| q * Vec3::NEG_Z;
        let d0 = (heading(forward(ctx.hmd.rotation)) - heading(forward(main.rotation)) + 180.0)
            .rem_euclid(360.0)
            - 180.0;
        let d0 = d0.clamp(-SPAN / 2.0, SPAN / 2.0);
        let f2 = self.settings.keyhole_x.clamp(0.0, SPAN / 2.0 - 1.0);
        if d0.abs() <= f2 {
            return 0.0;
        }
        let f3 = 20.0 * self.settings.x_sensitivity;
        let f4 = (d0.abs() - f2) / (SPAN / 2.0 - f2);
        // Mouse right (`d0 > keyholeX`): `seatedRot -= f3 * f4`, the view turning right.
        f3 * f4 * 20.0 * dt * d0.signum()
    }
}

/// `MCVR.hmdPivotHistory`: the point 0.1 m below and behind the eyes (`hmdRotation` of
/// `(0, -0.1, 0.1)` from the centre eye), with when, the last second; and whether the room has
/// a real floor (standing on STAGE).
static PIVOT: std::sync::Mutex<(std::collections::VecDeque<(std::time::Instant, f32)>, bool)> =
    std::sync::Mutex::new((std::collections::VecDeque::new(), false));

fn publish_pivot(frame: &ext::Frame, settings: &VRSettings) {
    let hmd = pose(frame.hmd);
    let pivot = hmd.position + hmd.rotation * Vec3::new(0.0, -0.1, 0.1);
    let now = std::time::Instant::now();
    let mut guard = PIVOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.1 = frame.standing && !settings.seated;
    guard.0.push_back((now, pivot.y));
    while guard
        .0
        .front()
        .is_some_and(|(at, _)| now.duration_since(*at).as_secs_f32() > 1.0)
    {
        guard.0.pop_front();
    }
}

/// `AutoCalibration.calibrateManual` (the pause menu's Calibrate Height): `manualCalibration`
/// is the head pivot's height averaged over the last 0.5 s (`hmdPivotHistory.averagePosition
/// (0.5)`). Returns `round(100 * getPlayerHeight() / 1.52)`, the percent the caller shows as
/// `vivecraft.messages.heightset`; None (nothing set) with no headset frames, or seated / with
/// no floor (Vivecraft offers it standing only). Saved with the settings' next save.
pub(in crate::game) fn vivecraft_calibrate_height() -> Option<i32> {
    let now = std::time::Instant::now();
    let height = {
        let guard = PIVOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !guard.1 {
            return None;
        }
        let recent: Vec<f32> = guard
            .0
            .iter()
            .filter(|(at, _)| now.duration_since(*at).as_secs_f32() <= 0.5)
            .map(|(_, y)| *y)
            .collect();
        if recent.is_empty() {
            return None;
        }
        recent.iter().sum::<f32>() / recent.len() as f32
    };
    let mut settings = mod_vivecraft::settings::shared();
    settings.manual_calibration = height;
    let percent = (100.0 * get_player_height(&settings) / 1.52).round() as i32;
    log::info!("Vivecraft: height calibrated to {height:.2} m ({percent}%)");
    Some(percent)
}

impl Game<'_> {
    /// Tells the VR layer which kind of screen is open (`GuiHandler.onScreenChanged`'s
    /// `instanceof` checks) and, for a block's container, `mc.hitResult`'s block: chat, a book
    /// or sign being written, the credits, or a container whose block is under the crosshair
    /// (Vivecraft's CraftingScreen, ContainerScreen (chests, barrels, ender chests),
    /// ShulkerBoxScreen, HopperScreen, FurnaceScreen, BrewingStandScreen, BeaconScreen,
    /// DispenserScreen, EnchantmentScreen and AnvilScreen, told here by that block's name).
    /// Call it each frame (the HUD's).
    pub(in crate::game) fn vivecraft_publish_screen(&mut self) {
        let context = self.text_context();
        let kind = if self.screen == Screen::Win {
            ext::ScreenKind::Credits
        } else if self.screen == Screen::Chat {
            ext::ScreenKind::Chat
        } else if self.sign_edit.is_some() || context == Some("book") {
            ext::ScreenKind::TextEdit
        } else {
            ext::ScreenKind::Other
        };
        let mut block = None;
        let mut kind = kind;
        if kind == ext::ScreenKind::Other
            && self.screen == Screen::Inventory
            && (self.container.is_some() || self.station.is_some() || self.craft_table.is_some())
            && let Some(hit) = self.pick()
            && let Some(eye) = self.eye_position()
        {
            let [x, y, z] = hit.pos;
            let name = &*self.res.facts().get(self.world.block(x, y, z)).name;
            let container = matches!(
                name,
                "minecraft:crafting_table"
                    | "minecraft:chest"
                    | "minecraft:trapped_chest"
                    | "minecraft:ender_chest"
                    | "minecraft:barrel"
                    | "minecraft:hopper"
                    | "minecraft:furnace"
                    | "minecraft:brewing_stand"
                    | "minecraft:beacon"
                    | "minecraft:dispenser"
                    | "minecraft:dropper"
                    | "minecraft:enchanting_table"
                    | "minecraft:anvil"
                    | "minecraft:chipped_anvil"
                    | "minecraft:damaged_anvil"
            ) || name.ends_with("shulker_box");
            if container {
                kind = ext::ScreenKind::Container;
                block = Some([
                    (f64::from(x) + 0.5 - eye[0]) as f32,
                    (f64::from(y) - eye[1]) as f32,
                    (f64::from(z) + 0.5 - eye[2]) as f32,
                ]);
            }
        }
        ext::set_screen(kind, block);
    }
}

/// The mod starts: Vivecraft takes the headset, its VR Settings go on the Options screen, and
/// its settings are kept in `optionsvr.txt`.
pub fn register() {
    horizon_xr::ext::set_extension(Box::new(Vivecraft::default()));
    horizon_client_render::mod_page::register(
        super::fnr_vivecraft_settings_page::lang("vivecraft.options.screen.main.button"),
        Box::leak(
            super::fnr_vivecraft_settings_page::lang("vivecraft.options.screen.main")
                .into_boxed_str(),
        ),
        Box::new(super::fnr_vivecraft_settings_page::VivecraftScreen::default()),
    );
    if let Err(e) =
        horizon_hooks::settings::register(&super::fnr_vivecraft_settings_page::STORE)
    {
        log::error!("Vivecraft: its settings came too late: {e}");
    }
    log::info!("Vivecraft: loaded");
}
