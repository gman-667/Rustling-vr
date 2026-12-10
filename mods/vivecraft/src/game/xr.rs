//! Vivecraft's `MCVR` and `GuiHandler` on Starling VR's mod hook (`horizon_xr::ext`): the
//! headset's poses and the controllers' buttons each frame go to `mcvr` for the trackers and the
//! radial menu, a screen goes on Vivecraft's quad (`GuiHandler.applyGUIModelView`, the HUD on the
//! wrist), and the main controller's ray on it is the mouse (`GuiHandler.processGui`).
use horizon_xr::ext::{self, Extension};
use mod_vivecraft::gameplay::screenhandlers::GuiHandler;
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
        play_area: None,
        in_menu_room: false,
        has_level: true,
        hit_block: None,
        slim: false,
        sneaking: frame.sneaking,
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
}

impl Extension for Vivecraft {
    fn begin(&mut self, frame: &ext::Frame) {
        // ClientDataHolder.vrSettings: the menus change them, so read them each frame.
        self.settings = mod_vivecraft::settings::shared().clone();
        if std::mem::take(&mut self.reset) && frame.screen_open && self.screen_open {
            // The room moved under the screen (`reset_origin`, applied before this frame's
            // poses): it opens again in front of the head, as GuiHandler.onScreenChanged places it.
            let ctx = context(frame, &self.settings);
            let mut shared = mod_vivecraft::settings::shared();
            self.gui.on_screen_changed(&mut shared, &ctx, None, Some(ScreenKind::Other), false);
            self.settings = shared.clone();
        }
        if frame.screen_open != self.screen_open {
            let ctx = context(frame, &self.settings);
            let (previous, new) = if frame.screen_open {
                (None, Some(ScreenKind::Other))
            } else {
                (Some(ScreenKind::Other), None)
            };
            let mut shared = mod_vivecraft::settings::shared();
            self.gui.on_screen_changed(&mut shared, &ctx, previous, new, true);
            self.settings = shared.clone();
            self.screen_open = frame.screen_open;
        }
    }

    fn buttons(&mut self, b: &ext::Buttons) {
        // MCVR.resetPosition (VR Settings' Reset Origin): the headset re-centres the room on the
        // head from the next frame. Read here, as the buttons come on the menus too.
        if mcvr::take_reset_position() {
            horizon_xr::reset_origin();
            self.reset = true;
            log::info!("Vivecraft: origin reset");
        }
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
    }

    fn gui_cursor(&mut self, frame: &ext::Frame) -> Option<[f64; 2]> {
        let mut ctx = context(frame, &self.settings);
        ctx.sneaking = false;
        self.gui.process_gui(&self.settings, &ctx, true, frame.pixels, frame.aspect)
    }

    fn overlay_up(&self) -> bool {
        // The radial menu or the keyboard (both on the overlay quad) takes the triggers and
        // grips; so does InteractTracker while the main hand is in something it can use
        // (`keyVRInteract`, priority 5 over the in-game set: no attack while it owns the
        // trigger). The right trigger and grip are the only ones the in-game pad maps there.
        mcvr::radial_quad().is_some() || super::fnr_vivecraft_hands::vivecraft_interact_owns(0)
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
        Some(ext::Layout {
            gui: gui.map(|q| quad(q, frame.aspect)),
            cursor_valid: self.gui.controller_mouse_valid,
            overlay: overlay.map(|q| quad(q, frame.aspect)),
            // VehicleTracker's turn with a boat or minecart (`worldRotation`).
            turn: super::fnr_vivecraft_vehicles::vivecraft_take_vehicle_turn(),
        })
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
