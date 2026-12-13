//! Starling VR: Vivecraft's hand trackers (`BackpackTracker`, `EatingTracker`, `SwingTracker`,
//! `InteractTracker` with `MCVR.processHotbar` and its bindings, `BowTracker`), once a client
//! tick, as `VRPlayer.tick` runs its `LIVING_UPDATE` trackers (and `preRender` the
//! `SPECIAL_ITEMS` one, the bow: here once a tick, after them).
//!
//! The trackers live in `mod_vivecraft::gameplay::trackers`; each reaches the game through its own
//! trait, which `VrGame` (a `&mut Game`) implements below. Their state is kept in `HANDS`.
//!
//! The game acts through its crosshair (`pick`, `mob_hit`): an action a tracker aims at a block
//! or a mob of its own runs the game's own remote attack and use with the tick's hit result
//! (`tick_hit`, `tick_mob`) set to that target, so prediction, mod hooks and packets stay the
//! game's. Haptic pulses go to the controllers (`vivecraft_haptic_pulse`).
use super::*;

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use glam::IVec3;
use horizon_core::use_animation::UseAnimation;
use mod_vivecraft::gameplay::trackers::backpack_tracker::{BackpackGame, BackpackTracker};
use mod_vivecraft::gameplay::trackers::bow_tracker::{BowGame, BowItem, BowTracker};
use mod_vivecraft::gameplay::trackers::camera_tracker::CameraTracker;
use mod_vivecraft::gameplay::trackers::eating_tracker::{EatingGame, EatingTracker, UseAnim};
use mod_vivecraft::gameplay::trackers::interact_tracker::{
    BlockHitResult, Direction as VrDirection, EntityHitResult, InteractGame, InteractTracker,
    InteractionHand, Triggerer, VRData, VRFirstPersonArmSwing,
};
use mod_vivecraft::gameplay::trackers::swing_tracker::{
    ItemKind, SwingBlock, SwingEntity, SwingGame, SwingTracker, Vec3History,
};
use mod_vivecraft::provider::mcvr;
use mod_vivecraft::settings::VRSettings;
use mod_vivecraft::settings::vr_settings::HUDLock;
use mod_vivecraft::utils::math::DevicePose;

type V3 = mod_vivecraft::Vec3;
type Q = mod_vivecraft::Quat;

/// The hand trackers and what Vivecraft keeps beside them (`MCVR.controllerHistory`, the
/// interact binding's enabled state per controller).
#[derive(Default)]
struct Hands {
    swing: SwingTracker,
    /// Entities are mobs (players included), by id.
    interact: InteractTracker<u32>,
    bow: BowTracker,
    eating: EatingTracker,
    backpack: BackpackTracker,
    /// The handheld screenshot camera: never shown in Starling, so never touched.
    camera: CameraTracker,
    /// `MCVR.controllerHistory`: the controllers' room positions.
    history: [Vec3History; 2],
    /// `keyVRInteract`'s `setEnabled` per controller.
    interact_enabled: [bool; 2],
    /// `keyVRInteract.isDown` per controller last tick, for `consumeClick`.
    interact_was_down: [bool; 2],
    /// The use key is held for the bow or the food (`Minecraft.handleKeybinds`' patch: no
    /// release while the bow is active or eating): whether it was down before.
    forced_use: Option<bool>,
}

static HANDS: Mutex<Option<Hands>> = Mutex::new(None);

/// The bow's aim this tick, in the world (`BowTracker.getAimVector`, reversed: where the arrow
/// flies), while an arrow is notched.
static BOW_AIM: Mutex<Option<[f64; 3]>> = Mutex::new(None);

/// `swingTracker.disableSwing` asked for by others (the teleport and vehicle trackers).
static DISABLE_SWING: AtomicI32 = AtomicI32::new(0);

/// `Util.getMillis()`: a monotonic clock in milliseconds.
fn millis() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as i64
}

/// Whether Vivecraft's interact binding (`keyVRInteract`, priority 5 over the in-game set)
/// owns controller `c`'s trigger and grip this tick (0 right, 1 left): the in-game mappings
/// (attack, use, hotbar) should leave that controller's trigger and grip alone while it does.
/// Read by the headset each frame (`fnr_vivecraft_xr`'s `overlay_up`, which keeps the right
/// trigger and grip from the game's pad: `MCVR`'s check of `interactTracker.isInteractActive`).
pub(in crate::game) fn vivecraft_interact_owns(c: usize) -> bool {
    INTERACT_OWNS.get(c).is_some_and(|o| o.load(Ordering::Relaxed))
}

/// `keyVRInteract`'s enabled state per controller after the last tick, for other threads.
static INTERACT_OWNS: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

/// When interact last took each hand (for a log line at most once a second per hand).
static INTERACT_LOGGED: Mutex<[Option<Instant>; 2]> = Mutex::new([None, None]);

/// Publishes who owns each hand's trigger, logging a hand interact takes.
fn publish_interact_owns(enabled: [bool; 2], what: [Option<String>; 2]) {
    for c in 0..2 {
        let was = INTERACT_OWNS[c].swap(enabled[c], Ordering::Relaxed);
        if enabled[c] && !was {
            let mut logged = INTERACT_LOGGED.lock().unwrap_or_else(PoisonError::into_inner);
            if logged[c].is_none_or(|t| t.elapsed().as_secs_f32() >= 1.0) {
                logged[c] = Some(Instant::now());
                log::info!(
                    "Vivecraft: interact takes the {} hand ({}): its trigger uses, no attack",
                    if c == 0 { "main" } else { "off" },
                    what[c].as_deref().unwrap_or("?")
                );
            }
        }
    }
}

/// Where a notched arrow flies, in the world (`VRPlayer.getRightClickLookOverride` with
/// `bowTracker.getAimVector()`): the look the server should hear when the bow is let go.
pub(in crate::game) fn vivecraft_bow_aim() -> Option<[f64; 3]> {
    *BOW_AIM.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Game<'_> {
    /// `NetworkHelper.overrideLook(player, getRightClickLookOverride(...))`, which Vivecraft
    /// sends as the bow is let go (`PlayerControllerOF.releaseUsingItem`): the bow's aim as
    /// the look the game tells the server (`interaction_rotation`, the `look` mixin), the yaw
    /// turned the short way from the player's as `interaction_rotation` turns it. None while
    /// no arrow is notched.
    pub(in crate::game) fn vivecraft_bow_look(&self) -> Option<(f32, f32)> {
        // `overrideLook` is for a server without Vivecraft's data; one with it aims from the poses.
        if super::fnr_vivecraft_network::vivecraft_server_wants_data() {
            return None;
        }
        let [x, y, z] = vivecraft_bow_aim()?;
        let length = (x * x + y * y + z * z).sqrt();
        let yaw = (-x).atan2(z).to_degrees() as f32;
        let pitch = (-y / length).clamp(-1.0, 1.0).asin().to_degrees() as f32;
        let turn = (yaw - self.yaw).rem_euclid(360.0);
        let turn = if turn > 180.0 { turn - 360.0 } else { turn };
        Some((self.yaw + turn, pitch))
    }
}

/// `swingTracker.disableSwing = ticks` (`TeleportTracker` 3, `VehicleTracker` 10).
#[allow(dead_code)] // For the teleport and vehicle trackers, not wired yet.
pub(in crate::game) fn vivecraft_disable_swing(ticks: i32) {
    DISABLE_SWING.fetch_max(ticks, Ordering::Relaxed);
}

fn face_normal(d: VrDirection) -> [i32; 3] {
    match d {
        VrDirection::Down => [0, -1, 0],
        VrDirection::Up => [0, 1, 0],
        VrDirection::North => [0, 0, -1],
        VrDirection::South => [0, 0, 1],
        VrDirection::West => [-1, 0, 0],
        VrDirection::East => [1, 0, 0],
    }
}

fn face_direction(n: [i32; 3]) -> VrDirection {
    match n {
        [0, -1, 0] => VrDirection::Down,
        [0, 1, 0] => VrDirection::Up,
        [0, 0, -1] => VrDirection::North,
        [0, 0, 1] => VrDirection::South,
        [-1, 0, 0] => VrDirection::West,
        _ => VrDirection::East,
    }
}

fn to_f64(v: V3) -> [f64; 3] {
    [f64::from(v.x), f64::from(v.y), f64::from(v.z)]
}

fn to_core(v: V3) -> Vec3 {
    Vec3::new(f64::from(v.x), f64::from(v.y), f64::from(v.z))
}

fn block_hit(hit: &Hit) -> BlockHitResult {
    BlockHitResult {
        location: V3::new(hit.point[0] as f32, hit.point[1] as f32, hit.point[2] as f32),
        direction: face_direction(hit.face),
        block_pos: IVec3::from_array(hit.pos),
    }
}

fn game_hit(hit: &BlockHitResult) -> Hit {
    Hit {
        pos: hit.block_pos.to_array(),
        face: face_normal(hit.direction),
        point: to_f64(hit.location),
        inside: false,
    }
}

/// A hit on `pos`'s `face`, in the middle of the face.
fn face_hit(pos: IVec3, face: VrDirection) -> Hit {
    let n = face_normal(face);
    let p = pos.to_array();
    Hit {
        pos: p,
        face: n,
        point: std::array::from_fn(|i| f64::from(p[i]) + 0.5 + 0.5 * f64::from(n[i])),
        inside: false,
    }
}

/// `ItemKind` of an item id (`SwingTracker`'s `instanceof` and `==` checks).
// Guess: by id, the vanilla items of each class.
fn item_kind(id: Option<&str>) -> ItemKind {
    let Some(id) = id else {
        return ItemKind::Empty;
    };
    let name = id.trim_start_matches("minecraft:");
    match name {
        "trident" => ItemKind::Trident,
        "fishing_rod" => ItemKind::FishingRod,
        "carrot_on_a_stick" | "warped_fungus_on_a_stick" => ItemKind::FoodOnAStick,
        "shears" => ItemKind::Shears,
        "flint_and_steel" => ItemKind::FlintAndSteel,
        "bone" => ItemKind::Bone,
        "blaze_rod" => ItemKind::BlazeRod,
        "bamboo" => ItemKind::Bamboo,
        "torch" => ItemKind::Torch,
        "redstone_torch" => ItemKind::RedstoneTorch,
        "stick" => ItemKind::Stick,
        "debug_stick" => ItemKind::DebugStick,
        "shield" => ItemKind::Shield,
        "arrow" | "tipped_arrow" | "spectral_arrow" => ItemKind::Arrow,
        _ if name.ends_with("_sword") => ItemKind::Sword,
        _ if name.ends_with("_hoe") => ItemKind::Hoe,
        _ if name.ends_with("_pickaxe") || name.ends_with("_axe") || name.ends_with("_shovel") => {
            ItemKind::Digger
        }
        _ => ItemKind::Other,
    }
}

/// Whether a block's class overrides `BlockBehaviour.use` (Vivecraft's `rightClickable`,
/// found by reflection over the block registry).
// Guess: by name, the 1.18 blocks whose class (or superclass) overrides `use`.
fn right_clickable(name: &str) -> bool {
    let n = name.trim_start_matches("minecraft:");
    n.ends_with("_door")
        || n.ends_with("_trapdoor")
        || n.ends_with("_fence_gate")
        || n.ends_with("_button")
        || n.ends_with("_bed")
        || n.ends_with("_sign")
        || n.ends_with("shulker_box")
        || n.ends_with("cauldron")
        || n.ends_with("anvil")
        || n.ends_with("command_block")
        || n.ends_with("chest")
        || n.ends_with("cake")
        || n.starts_with("potted_")
        || matches!(
            n,
            "lever"
                | "barrel"
                | "furnace"
                | "blast_furnace"
                | "smoker"
                | "crafting_table"
                | "enchanting_table"
                | "brewing_stand"
                | "beacon"
                | "hopper"
                | "dispenser"
                | "dropper"
                | "loom"
                | "cartography_table"
                | "grindstone"
                | "smithing_table"
                | "stonecutter"
                | "lectern"
                | "bell"
                | "note_block"
                | "jukebox"
                | "repeater"
                | "comparator"
                | "daylight_detector"
                | "redstone_wire"
                | "redstone_ore"
                | "deepslate_redstone_ore"
                | "composter"
                | "beehive"
                | "bee_nest"
                | "respawn_anchor"
                | "campfire"
                | "soul_campfire"
                | "flower_pot"
                | "dragon_egg"
                | "structure_block"
                | "jigsaw"
                | "sweet_berry_bush"
                | "cave_vines"
                | "cave_vines_plant"
                | "pumpkin"
                | "tnt"
                | "lodestone"
        )
}

impl Game<'_> {
    /// Every hand tracker, in Vivecraft's order (`VRPlayer.trackers`: backpack, bow, ...
    /// autoFood, ..., swing, interact; the bow, a `SPECIAL_ITEMS` tracker, last here).
    pub(in crate::game) fn vivecraft_hands_tick(&mut self) {
        let mut guard = HANDS.lock().unwrap_or_else(PoisonError::into_inner);
        let hands = guard.get_or_insert_with(Hands::default);
        let mut settings = mod_vivecraft::settings::shared().clone();
        // Vivecraft's `Minecraft.continueAttack` patch: standing, letting go of the attack key
        // (or looking off the block) doesn't `stopDestroyBlock`; only seated it does.
        Game::set_keep_break_on_release(!settings.seated && horizon_xr::head_look().is_some());
        // Guess: Starling has no mixed-reality capture, so no third-person camera model to
        // grab (the interact tracker's `inCamera`).
        settings.mixed_reality_render_camera_model = false;
        // Vivecraft's controller order (0 the main hand: the left one with `reverseHands`).
        let poses = super::fnr_vivecraft_movement::vivecraft_room_poses(&settings);
        let buttons = mcvr::buttons();
        let disable = DISABLE_SWING.swap(0, Ordering::Relaxed);
        if disable > hands.swing.disable_swing {
            hands.swing.disable_swing = disable;
        }
        let Some((room, world)) = self.vr_hands_data(&poses) else {
            // Guess: with a device untracked the hands do nothing (Vivecraft has no such case).
            hands.interact_enabled = [false; 2];
            hands.interact_was_down = [false; 2];
            publish_interact_owns([false; 2], [None, None]);
            hands.bow.reset();
            hands.eating.reset();
            self.vr_hands_hold_use(hands, false);
            *BOW_AIM.lock().unwrap_or_else(PoisonError::into_inner) = None;
            return;
        };
        let now = millis();
        // MCVR adds them each frame; here each tick.
        for c in 0..2 {
            hands.history[c].add(room.get_controller(c).position(), now);
        }
        // `keyVRInteract`: either button of the controller (Vivecraft's Oculus bindings).
        // mcvr's buttons are [right, left]: controller `c`'s, swapped with `reverseHands`.
        let interact_down = [0, 1].map(|c| {
            let b = if settings.reverse_hands { 1 - c } else { c };
            buttons.ingame && (buttons.trigger[b] || buttons.grip[b])
        });
        // `mc.options.keyAttack.isDown()`.
        let attack_down = self.left;
        let mut g = VrGame {
            game: self,
            now,
            interact_enabled: hands.interact_enabled,
        };

        // BackpackTracker.
        if hands
            .backpack
            .is_active(&g, &settings, hands.bow.is_drawing)
        {
            hands.backpack.do_process(&mut g, &settings, &room);
        }

        // EatingTracker (`autoFood`).
        if hands.eating.is_active(&g, &settings) {
            hands.eating.do_process(&mut g, &room, &hands.history);
        } else {
            hands.eating.reset();
        }

        // SwingTracker, with the climb and jump trackers' state (`body.rs` ran them this tick).
        let (climb, jumping) = super::fnr_vivecraft_body::vivecraft_climb_state();
        if hands.swing.is_active(&g, &settings, jumping) {
            hands
                .swing
                .do_process(&mut g, &settings, &world, &room, &climb);
        }

        // MCVR.processHotbar (each frame in Vivecraft, while the HUD is up and not on the
        // head), then InteractTracker, then its bindings (`MCVR.processBindings`).
        hands.interact.hotbar = -1;
        let hud_up = g.game.screen == Screen::Playing && !g.game.screen_over_playing();
        let notched = hands.bow.is_notched();
        // `MCOpenVR.poll`: only with `vrTouchHotbar`, not seated; `processHotbar` returns while a
        // hand holds a ladder with Climb Claws in the main hand.
        let claw_climbing = (climb.grabbing_ladder[0] || climb.grabbing_ladder[1])
            && super::fnr_vivecraft_body::vivecraft_is_claws(g.game.stack_in(g.game.selected));
        if settings.vr_touch_hotbar
            && !settings.seated
            && !claw_climbing
            && hud_up
            && settings.vr_hud_lock_mode != HUDLock::Head
            && g.has_player()
            && hands.interact.is_active(&g, &settings, notched)
        {
            hands.interact.hotbar = hotbar_touch(&settings, &room);
        }
        super::fnr_vivecraft_events::vivecraft_set_touched_hotbar(hands.interact.hotbar);
        if hands.interact.is_active(&g, &settings, notched) {
            hands.interact.do_process(
                &mut g,
                &mut hands.camera,
                &settings,
                &world,
                interact_down,
            );
        } else {
            hands.interact.reset(&mut g, &mut hands.camera);
        }
        // `consumeClick`: a press while the action is enabled.
        let clicked = [0, 1].map(|c| {
            interact_down[c] && !hands.interact_was_down[c] && g.interact_enabled[c]
        });
        hands.interact_was_down = interact_down;
        hands
            .interact
            .process_bindings(&mut g, &mut hands.camera, &world, clicked);

        // BowTracker (`SPECIAL_ITEMS`: `VRPlayer.preRender`, each frame in Vivecraft).
        if hands.bow.is_active(&g, &settings) {
            hands.bow.do_process(&mut g, &settings, &world, attack_down);
        } else {
            hands.bow.reset();
        }
        hands.interact_enabled = g.interact_enabled;
        let what = [0, 1].map(|c| {
            hands
                .interact
                .in_block_pos(c)
                .map(|p| format!("block {} {} {}", p.x, p.y, p.z))
                .or_else(|| hands.interact.is_interact_active(c).then(|| "entity or item".into()))
        });
        publish_interact_owns(hands.interact_enabled, what);
        let aim = hands
            .bow
            .get_aim_vector()
            .filter(|a| hands.bow.is_notched() && a.length_squared() > 0.0)
            .map(|a| to_f64(-a));
        // Guess: Vivecraft lets the bow go at once, its look sent just before; the game lets it
        // go on its next tick, after this tick's move. The aim stays while the use goes on, so
        // the move the release follows still carries it.
        let mut bow_aim = BOW_AIM.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = bow_aim.filter(|_| self.using.is_some());
        *bow_aim = aim.or(kept);
        drop(bow_aim);

        // `Minecraft.handleKeybinds`' patch: a use goes on, the use key up, while the bow
        // draws or the food is eaten. Guess: only while drawing (Vivecraft: while a bow is held
        // at all), as holding the key here would start uses of its own.
        let hold = (hands.bow.is_drawing && !settings.seated) || hands.eating.is_eating();
        self.vivecraft_publish_view(super::fnr_vivecraft_view::HandsView {
            weapon_solid: [0, 1].map(|c| hands.swing.last_weapon_solid(c)),
            hotbar: hands.interact.hotbar,
            notched: hands.bow.is_notched(),
        });
        self.vr_hands_hold_use(hands, hold);
    }

    /// Holds the use key down for the game's input (so it doesn't release the use the bow or
    /// the food started), and lets it go as it was.
    fn vr_hands_hold_use(&mut self, hands: &mut Hands, hold: bool) {
        if hold {
            if hands.forced_use.is_none() {
                hands.forced_use = Some(self.right);
            }
            self.right = true;
            // A held use key starts a use of its own once nothing is in use; keep it from
            // doing so (the input counts this down once before it reads it).
            self.use_delay = self.use_delay.max(2);
        } else if let Some(was) = hands.forced_use.take() {
            self.right = was;
        }
    }

    /// `vrdata_room_pre` and `vrdata_world_pre`: the devices in the room, and in the world.
    /// A room point `p` is in the world at `eye + rotY(yaw)(p - anchor)`, as the VR layer
    /// draws the eyes and the hands and aims (`xr_aim`).
    fn vr_hands_data(&self, poses: &mcvr::RoomPoses) -> Option<(VRData, VRData)> {
        let hmd = poses.hmd?;
        let c0 = poses.controllers[0]?;
        let c1 = poses.controllers[1]?;
        let anchor = poses.anchor?;
        let eye = self.eye_position()?;
        let room = VRData {
            hmd,
            eye0: poses.eyes[0].unwrap_or(hmd),
            eye1: poses.eyes[1].unwrap_or(hmd),
            c0,
            c1,
            // No third-person camera, telescopes or handheld camera in Starling.
            c2: hmd,
            h0: poses.hands[0].unwrap_or(c0),
            h1: poses.hands[1].unwrap_or(c1),
            t0: hmd,
            t1: hmd,
            cam: hmd,
            // `vrdata_room_pre` is at scale 1 (`VRPlayer.java:98`).
            world_scale: 1.0,
        };
        let turn = Q::from_rotation_y(std::f32::consts::PI - poses.yaw.to_radians());
        let origin = V3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32);
        // `vrPlayer.worldScale`: a room metre is that many blocks, as the VR layer draws it.
        let scale = super::fnr_vivecraft_xr::vivecraft_world_scale();
        let w = |p: DevicePose| DevicePose {
            position: origin + turn * (p.position - anchor) * scale,
            rotation: turn * p.rotation,
        };
        let world = VRData {
            hmd: w(room.hmd),
            eye0: w(room.eye0),
            eye1: w(room.eye1),
            c0: w(room.c0),
            c1: w(room.c1),
            c2: w(room.c2),
            h0: w(room.h0),
            h1: w(room.h1),
            t0: w(room.t0),
            t1: w(room.t1),
            cam: w(room.cam),
            world_scale: super::fnr_vivecraft_xr::vivecraft_world_scale(),
        };
        Some((room, world))
    }

    /// Runs `f` with the tick's hit result (`Minecraft.hitResult`) set to `block` and `mob`
    /// (`None` inside: a miss), and the attack's miss time out of the way (the trackers act
    /// through `MultiPlayerGameMode` directly, which has none), then puts them back.
    fn vr_hands_targeted<R>(
        &mut self,
        block: Option<Hit>,
        mob: Option<(usize, f64, [f64; 3])>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let old_hit = self.tick_hit.replace(Some(block));
        let old_mob = std::mem::replace(&mut self.tick_mob, Some(mob));
        let miss_time = std::mem::take(&mut self.clicks.miss_time);
        let out = f(self);
        self.clicks.miss_time = miss_time;
        self.tick_mob = old_mob;
        self.tick_hit.set(old_hit);
        out
    }

    /// Whether the main hand's turn of `Minecraft.startUseItem` surely passes at a miss or on a
    /// block, so the off hand's use is what the click does.
    // Guess: empty, or an item with no use of its own that places nothing and changes no block.
    fn vr_hands_main_passes(&self) -> bool {
        let Some(stack) = self.stack_in(self.selected) else {
            return true;
        };
        let kind = item_kind(Some(&*stack.item));
        if matches!(
            kind,
            ItemKind::Digger | ItemKind::Hoe | ItemKind::FlintAndSteel
        ) {
            return false;
        }
        self.res
            .items()
            .get(&stack.item)
            .is_none_or(|info| info.block.is_none() && !super::remote::item_has_use(info))
    }

    /// `gameMode.useItemOn` / `interact` / `useItem` for `hand`, through the game's use
    /// (`Minecraft.startUseItem`: the main hand's turn, then the off hand's) aimed at `block`
    /// or `mob`, or at nothing. `strict`: an off-hand use only when the main hand surely
    /// passes. Whether it consumed the click (`consumesAction`).
    fn vr_hands_use(
        &mut self,
        hand: InteractionHand,
        block: Option<Hit>,
        mob: Option<(usize, f64, [f64; 3])>,
        strict: bool,
    ) -> bool {
        if self.spectator() {
            return false;
        }
        if hand == InteractionHand::OffHand && strict && !self.vr_hands_main_passes() {
            return false;
        }
        let before = (
            self.swings_started,
            self.stack_in(self.selected).cloned(),
            self.offhand.clone(),
        );
        let using = self.using.is_some();
        // Single player has no connection: the window's own `startUseItem` (the right click's
        // local path, `use_with_hand`), at the same target (it returned here before, so touch
        // interaction, the swing's use and the bow/food uses did nothing in single player).
        self.vr_hands_targeted(block, mob, |g| {
            if g.remote.is_some() {
                g.remote_use(mod_api::InteractionAttempt::Press);
            } else if let Err(e) = g.use_with_hand() {
                log::warn!("Starling VR: local use: {e}");
            }
        });
        // Guess: the click was consumed if a hand swung, a use started, or a hand changed.
        self.swings_started != before.0
            || (!using && self.using.is_some())
            || self.stack_in(self.selected) != before.1.as_ref()
            || self.offhand != before.2
    }

    /// The stack in a hand (`getItemInHand`).
    fn vr_hands_stack(&self, hand: InteractionHand) -> Option<&horizon_client::items::ItemStack> {
        match hand {
            InteractionHand::MainHand => self.stack_in(self.selected),
            InteractionHand::OffHand => self.offhand.as_ref(),
        }
    }

    /// `getItemInHand(hand).getUseAnimation()`.
    fn vr_hands_use_anim(&self, hand: InteractionHand) -> UseAnim {
        let Some(stack) = self.vr_hands_stack(hand) else {
            return UseAnim::None;
        };
        match self.item_use_state(stack).animation() {
            UseAnimation::Eat => UseAnim::Eat,
            UseAnimation::Drink => UseAnim::Drink,
            UseAnimation::Block => UseAnim::Block,
            UseAnimation::Bow => UseAnim::Bow,
            UseAnimation::Trident => UseAnim::Spear,
            UseAnimation::Crossbow => UseAnim::Crossbow,
            UseAnimation::Spyglass => UseAnim::Spyglass,
            _ => UseAnim::None,
        }
    }

    /// The mob with server id `id`: its index and the eye's distance to its box.
    fn vr_hands_mob(&self, id: u32) -> Option<(usize, f64)> {
        let index = self.mobs.iter().position(|m| m.id == id && !m.removed)?;
        let eye = self.eye_position()?;
        let distance = self.mobs[index]
            .bounds()
            .distance_squared_to_point(Vec3::new(eye[0], eye[1], eye[2]))
            .sqrt();
        Some((index, distance))
    }

    /// The mobs whose boxes meet the box with corners `a` and `b`, but the player's own and
    /// the camera's (`level.getEntities(player, aabb)`).
    fn vr_hands_mobs_in(&self, a: V3, b: V3) -> Vec<usize> {
        let area = Aabb::new(to_core(a.min(b)), to_core(a.max(b)));
        let own = self.own_entity_id() as u32;
        let camera = self.remote_camera_id();
        self.mobs
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                !m.removed && m.id != own && Some(m.id) != camera && m.bounds().intersects(area)
            })
            .map(|(i, _)| i)
            .collect()
    }
}

/// `MCVR.processHotbar`: the hotbar slot the main hand touches on the HUD where it is locked
/// (the wrist or the hand), 9 for the offhand slot, else -1.
fn hotbar_touch(settings: &VRSettings, room: &VRData) -> i32 {
    let main = room.c0.position();
    let off = room.c1.position();
    let rot = room.c1.rotation;
    let i = if settings.reverse_hands { -1.0 } else { 1.0 };
    let (start, end) = match settings.vr_hud_lock_mode {
        HUDLock::Wrist => (
            rot * V3::new(i * 0.02, 0.05, 0.26),
            rot * V3::new(i * 0.02, 0.05, 0.01),
        ),
        HUDLock::Hand => (
            rot * V3::new(i * -0.18, 0.08, -0.01),
            rot * V3::new(i * 0.19, 0.04, -0.08),
        ),
        HUDLock::Head => return -1,
    };
    let bar_start = off + start;
    let bar_end = off + end;
    let u = bar_start - bar_end;
    let pq = bar_start - main;
    let dist = pq.cross(u).length() / u.length();
    if dist > 0.06 {
        return -1;
    }
    let fact = pq.dot(u) / u.length_squared();
    if fact < -1.0 {
        return -1;
    }
    let w2 = u * fact - pq;
    let point = main - w2;
    let linelen = u.length();
    let mut ilen = (bar_start - point).length();
    if fact < 0.0 {
        ilen = -ilen;
    }
    let mut pos = ilen / linelen * 9.0;
    if settings.reverse_hands {
        pos = 9.0 - pos;
    }
    let slot = pos.floor() as i32;
    if slot > 8 {
        return -1;
    }
    if slot < 0 {
        // Vivecraft: "TODO fix reversed hands situation".
        return if (-1.5..=-0.5).contains(&pos) { 9 } else { -1 };
    }
    slot
}

/// The game as the trackers see it.
struct VrGame<'g, 'a> {
    game: &'g mut Game<'a>,
    now: i64,
    /// `keyVRInteract`'s enabled state per controller.
    interact_enabled: [bool; 2],
}

impl VrGame<'_, '_> {
    fn has_player(&self) -> bool {
        self.game.player.is_some()
    }
    fn has_game_mode(&self) -> bool {
        self.game.remote.is_some()
    }
    fn is_alive(&self) -> bool {
        self.game.screen != Screen::Dead
    }
    fn is_sleeping(&self) -> bool {
        self.game.sleeping.is_some()
    }
    /// `isBlocking()`: a raised shield past its delay.
    fn is_blocking(&self) -> bool {
        self.game
            .player_blocking(None, "minecraft:player_attack", false)
            .is_some()
    }
    /// `level.clip(from, to, OUTLINE, NONE)`.
    fn clip(&self, from: V3, to: V3) -> Option<Hit> {
        let d = to - from;
        let len = d.length();
        if len.is_nan() || len <= 1e-6 {
            return None;
        }
        self.game
            .clip_ray(to_f64(from), to_f64(d / len), f64::from(len))
    }
    fn bow_item_of(&self, hand: InteractionHand) -> BowItem {
        let stack = self.game.vr_hands_stack(hand);
        BowItem {
            is_empty: stack.is_none(),
            is_vanilla_bow: stack.is_some_and(|s| &*s.item == "minecraft:bow"),
            use_animation: self.game.vr_hands_use_anim(hand),
        }
    }
}

impl SwingGame for VrGame<'_, '_> {
    type Entity = u32;

    fn has_game_mode(&self) -> bool {
        VrGame::has_game_mode(self)
    }
    fn has_player(&self) -> bool {
        VrGame::has_player(self)
    }
    fn is_alive(&self) -> bool {
        VrGame::is_alive(self)
    }
    fn is_sleeping(&self) -> bool {
        VrGame::is_sleeping(self)
    }
    fn has_screen(&self) -> bool {
        self.game.screen != Screen::Playing || self.game.screen_over_playing()
    }
    fn is_creative(&self) -> bool {
        self.game.creative
    }
    fn zza(&self) -> f32 {
        // Guess: run-in-place is not offered, so the forward input never matters here.
        0.0
    }
    fn is_blocking(&self) -> bool {
        VrGame::is_blocking(self)
    }
    fn item_kind(&self, hand: InteractionHand) -> ItemKind {
        item_kind(self.game.vr_hands_stack(hand).map(|s| &*s.item))
    }
    fn clip(&self, from: V3, to: V3) -> Option<BlockHitResult> {
        VrGame::clip(self, from, to).map(|h| block_hit(&h))
    }
    fn get_entities(&self, a: V3, b: V3) -> Vec<SwingEntity<u32>> {
        let riding = self.game.riding;
        self.game
            .vr_hands_mobs_in(a, b)
            .into_iter()
            .map(|i| {
                let m = &self.game.mobs[i];
                SwingEntity {
                    entity: m.id,
                    is_player: m.kind.id == "minecraft:player",
                    // LivingEntity.isPickable: not removed.
                    is_pickable: !m.removed,
                    is_camera_vehicle: Some(m.id) == riding,
                }
            })
            .collect()
    }
    fn block_state(&self, pos: IVec3) -> SwingBlock {
        let state = self.game.world.block(pos.x, pos.y, pos.z);
        let facts = self.game.res.facts();
        let name = &*facts.get(state).name;
        SwingBlock {
            is_air: facts.is_air(state),
            is_ladder_or_vine: matches!(name, "minecraft:ladder" | "minecraft:vine"),
            is_note_block: name == "minecraft:note_block",
        }
    }
    fn attack(&mut self, entity: &u32) {
        // MultiPlayerGameMode.attack: the packet, Player.attack and the strength reset.
        if let Some((index, distance)) = self.game.vr_hands_mob(*entity) {
            if self.game.remote.is_some() {
                let id = self.game.mobs[index].id as i32;
                self.game.remote_attack_entity(id, distance);
            } else if !self.game.spectator() {
                // Single player (no connection): `Player.attack` on the local player, which
                // also resets the attack strength (`resetAttackStrengthTicker`).
                self.game.attack_mob(index);
            }
        }
    }
    fn use_item_on(&mut self, hand: InteractionHand, hit: &BlockHitResult) {
        self.game
            .vr_hands_use(hand, Some(game_hit(hit)), None, true);
    }
    fn start_destroy_block(&mut self, pos: IVec3, face: VrDirection) {
        let hit = face_hit(pos, face);
        // `MultiPlayerGameMode.startDestroyBlock` itself (not `Minecraft.startAttack`): a break
        // already running on that block goes on, else it starts; no swing packet.
        // Single player (no server connection) breaks on the local player's `Clicks`.
        self.game.vr_hands_targeted(Some(hit), None, |g| {
            if g.remote.is_some() {
                g.remote_start_destroy_block();
            } else {
                g.local_start_destroy_block();
            }
        });
    }
    fn continue_destroy_block(&mut self, pos: IVec3, face: VrDirection) -> bool {
        let hit = face_hit(pos, face);
        self.game.vr_hands_targeted(Some(hit), None, |g| {
            if g.remote.is_some() {
                g.remote_continue_attack(true);
            } else {
                g.local_continue_attack(true);
            }
        });
        // Guess: true while a break is running.
        self.game.mining.is_some()
    }
    fn is_hitting_block(&self) -> bool {
        // `isDestroying`: the game's running break.
        self.game.remote_is_destroying()
    }
    fn set_block_hit_delay(&mut self, delay: i32) {
        if self.game.remote.is_some() {
            self.game.remote_set_destroy_delay(delay);
        } else {
            self.game.local_set_destroy_delay(delay);
        }
    }
    fn set_block_noise(&mut self, _value: f32) {
        // No-op: the game keeps no dig sound timer to reset.
    }
    fn crack(&mut self, pos: IVec3, face: VrDirection) {
        let p = pos.to_array();
        let state = self.game.world.block(p[0], p[1], p[2]);
        self.game.crack_particle(p, face_normal(face), state);
    }
    fn block_dust(&mut self, _at: V3, _count: i32, _pos: IVec3, _scale: f32, _velscale: f32) {
        // No-op, as in Vivecraft 1.18 (its particles are never added).
    }
    fn trigger_haptic_pulse(&mut self, controller: usize, duration: i32) {
        super::fnr_vivecraft_trackers::vivecraft_haptic_pulse(controller, duration);
    }
    fn millis(&self) -> i64 {
        self.now
    }
}

impl InteractGame for VrGame<'_, '_> {
    type Entity = u32;

    fn has_game_mode(&self) -> bool {
        VrGame::has_game_mode(self)
    }
    fn has_player(&self) -> bool {
        VrGame::has_player(self)
    }
    fn is_alive(&self) -> bool {
        VrGame::is_alive(self)
    }
    fn is_sleeping(&self) -> bool {
        VrGame::is_sleeping(self)
    }
    fn is_blocking(&self) -> bool {
        VrGame::is_blocking(self)
    }
    fn is_moving_third_person_cam(&self) -> bool {
        // No third-person camera in Starling.
        false
    }
    fn moving_third_person_cam_triggerer(&self) -> Triggerer {
        Triggerer::Binding
    }
    fn moving_third_person_cam_controller(&self) -> usize {
        0
    }
    fn stop_moving_third_person_cam(&mut self) {}
    fn start_moving_third_person_cam(&mut self, _controller: usize, _triggerer: Triggerer) {}
    fn set_interact_enabled(&mut self, controller: usize, enabled: bool) {
        if let Some(e) = self.interact_enabled.get_mut(controller) {
            *e = enabled;
        }
    }
    fn trigger_haptic_pulse(&mut self, controller: usize, duration: i32) {
        super::fnr_vivecraft_trackers::vivecraft_haptic_pulse(controller, duration);
    }
    fn get_entity_hit_result(
        &self,
        start: V3,
        end: V3,
        aabb_a: V3,
        aabb_b: V3,
    ) -> Option<EntityHitResult<u32>> {
        // ProjectileUtil.getEntityHitResult: the mob whose box the line meets nearest its
        // start (one holding the start at once), but the camera's vehicle.
        let d = end - start;
        let len = d.length();
        let dir = if len > 1e-6 { to_f64(d / len) } else { [0.0; 3] };
        let from = to_f64(start);
        let mut best: Option<(f64, u32, [f64; 3])> = None;
        for i in self.game.vr_hands_mobs_in(aabb_a, aabb_b) {
            let m = &self.game.mobs[i];
            if Some(m.id) == self.game.riding {
                continue;
            }
            let b = m.bounds();
            let hit = if b.contains(to_core(start)) {
                Some((0.0, from))
            } else {
                ray_box(from, dir, f64::from(len), b)
                    .map(|t| (t, std::array::from_fn(|k| from[k] + dir[k] * t)))
            };
            if let Some((t, at)) = hit
                && best.is_none_or(|(bt, _, _)| t < bt)
            {
                best = Some((t, m.id, at));
            }
        }
        best.map(|(_, id, at)| EntityHitResult {
            entity: id,
            location: V3::new(at[0] as f32, at[1] as f32, at[2] as f32),
        })
    }
    fn clip_occlusion_shape(&self, pos: IVec3, start: V3, end: V3) -> Option<BlockHitResult> {
        // Guess: the block's outline (not its occlusion shape), met by the line from `start`
        // to `end`, from wherever the line enters the block's cell.
        let state = self.game.world.block(pos.x, pos.y, pos.z);
        if self.game.res.facts().is_air(state) {
            return None;
        }
        let ours = |h: &Hit| h.pos == pos.to_array();
        if let Some(h) = VrGame::clip(self, start, end).filter(ours) {
            return Some(block_hit(&h));
        }
        // Something else stood in the way: start again just outside the cell.
        let d = end - start;
        let back = d.normalize_or_zero() * d.length().min(1.8);
        VrGame::clip(self, end - back, end)
            .filter(ours)
            .map(|h| block_hit(&h))
    }
    fn is_right_clickable(&self, pos: IVec3) -> bool {
        let state = self.game.world.block(pos.x, pos.y, pos.z);
        right_clickable(&self.game.res.facts().get(state).name)
    }
    fn is_liquid(&self, pos: IVec3) -> bool {
        let state = self.game.world.block(pos.x, pos.y, pos.z);
        matches!(
            &*self.game.res.facts().get(state).name,
            "minecraft:water" | "minecraft:lava"
        )
    }
    fn is_bucket(&self, hand: InteractionHand) -> bool {
        self.game
            .vr_hands_stack(hand)
            .is_some_and(|s| &*s.item == "minecraft:bucket")
    }
    fn selected_slot(&self) -> i32 {
        self.game.selected as i32
    }
    fn set_selected_slot(&mut self, slot: i32) {
        // The game tells the server at its next tick (`ensureHasSentCarriedItem`).
        if (0..9).contains(&slot) {
            self.game.selected = slot as usize;
        }
    }
    fn swap_item_with_offhand(&mut self) {
        // key.swapOffhand's path: the packet goes out with the next tick's input; single
        // player (no connection) swaps as the F key does there.
        if self.game.remote.is_some() {
            self.game.remote_swap_pressed();
        } else {
            self.game.own_swap_hands();
        }
    }
    fn interact_at(&mut self, hit: &EntityHitResult<u32>, hand: InteractionHand) -> bool {
        // Guess: interactAt and interact both, as the game's use on an entity does.
        let Some((index, _)) = self.game.vr_hands_mob(hit.entity) else {
            return false;
        };
        let feet = self.game.mobs[index].position;
        let location = super::hand::interact_location(to_core(hit.location), feet);
        // Distance 0: the hand is at the entity, nearer than any block.
        self.game
            .vr_hands_use(hand, None, Some((index, 0.0, location)), false)
    }
    fn interact(&mut self, _entity: &u32, _hand: InteractionHand) -> bool {
        // `interact_at` ran the whole of the game's entity use.
        false
    }
    fn use_item_on(&mut self, hand: InteractionHand, hit: &BlockHitResult) -> bool {
        // Guess: the block reacts to either hand's click, so the main hand's turn coming first
        // is let be.
        self.game
            .vr_hands_use(hand, Some(game_hit(hit)), None, false)
    }
    fn use_item(&mut self, hand: InteractionHand) -> bool {
        // The bucket in a liquid. Guess: the server fills it along the player's look, not the
        // hand's (Vivecraft's `getAimVector` bucket override is not wired).
        self.game.vr_hands_use(hand, None, None, true)
    }
    fn swing_arm(&mut self, _hand: InteractionHand, _swing: VRFirstPersonArmSwing) {
        // No-op: the game's use already swung the hand that acted.
    }
}

impl EatingGame for VrGame<'_, '_> {
    fn has_player(&self) -> bool {
        VrGame::has_player(self)
    }
    fn has_game_mode(&self) -> bool {
        VrGame::has_game_mode(self)
    }
    fn is_alive(&self) -> bool {
        VrGame::is_alive(self)
    }
    fn is_sleeping(&self) -> bool {
        VrGame::is_sleeping(self)
    }
    fn use_animation(&self, hand: InteractionHand) -> UseAnim {
        self.game.vr_hands_use_anim(hand)
    }
    fn is_empty(&self, hand: InteractionHand) -> bool {
        self.game.vr_hands_stack(hand).is_none()
    }
    fn use_item(&mut self, hand: InteractionHand) -> bool {
        self.game.vr_hands_use(hand, None, None, true)
    }
    fn item_used(&mut self, _hand: InteractionHand) {
        // No-op: the game's use already dropped the hand (`LocalPlayer.itemUsed`).
    }
    fn use_item_remaining_ticks(&self) -> i32 {
        let Some((slot, ticks)) = self.game.using else {
            return 0;
        };
        let Some(stack) = self.game.stack_in(slot) else {
            return 0;
        };
        (self.game.use_duration(stack) - ticks as i32).max(0)
    }
    fn trigger_haptic_pulse(&mut self, controller: usize, duration: i32) {
        super::fnr_vivecraft_trackers::vivecraft_haptic_pulse(controller, duration);
    }
    fn millis(&self) -> i64 {
        self.now
    }
}

impl BowGame for VrGame<'_, '_> {
    fn has_player(&self) -> bool {
        VrGame::has_player(self)
    }
    fn has_game_mode(&self) -> bool {
        VrGame::has_game_mode(self)
    }
    fn is_alive(&self) -> bool {
        VrGame::is_alive(self)
    }
    fn is_sleeping(&self) -> bool {
        VrGame::is_sleeping(self)
    }
    fn bow_item(&self, hand: InteractionHand) -> BowItem {
        self.bow_item_of(hand)
    }
    fn has_projectile(&self) -> bool {
        let Some(weapon) = self.game.stack_in(self.game.selected) else {
            return false;
        };
        self.game.creative || self.game.projectile_slot(&weapon.item).is_some()
    }
    fn main_hand_is_arrow(&self) -> bool {
        // `ItemTags.ARROWS`.
        self.game
            .stack_in(self.game.selected)
            .is_some_and(|s| item_kind(Some(&*s.item)) == ItemKind::Arrow)
    }
    fn use_duration(&self, hand: InteractionHand) -> i32 {
        self.game
            .vr_hands_stack(hand)
            .map_or(0, |s| self.game.use_duration(s))
    }
    fn bb_height(&self) -> f32 {
        self.game
            .player
            .as_ref()
            .map_or(1.8, |p| p.dimensions.height)
    }
    fn set_item_in_use_client(&mut self, _hand: InteractionHand, _in_use: bool) {
        // No-op: the client-only pull pose has no hook here.
    }
    fn set_item_in_use_count_client(&mut self, _count: i32) {
        // No-op: as above.
    }
    fn use_item(&mut self, hand: InteractionHand) {
        self.game.vr_hands_use(hand, None, None, true);
    }
    fn release_using_item(&mut self) {
        // The use key goes up with the draw (`vr_hands_hold_use`), and the game's input
        // releases the bow (`MultiPlayerGameMode.releaseUsingItem`) on its next tick.
    }
    fn send_draw(&mut self, draw: f32) {
        // NetworkHelper.sendDraw (only to a Vivecraft server, `vivecraft_send_draw` checks).
        self.game.vivecraft_send_draw(draw);
    }
    fn trigger_haptic_pulse(&mut self, controller: usize, duration: i32) {
        super::fnr_vivecraft_trackers::vivecraft_haptic_pulse(controller, duration);
    }
    fn millis(&self) -> i64 {
        self.now
    }
}

impl BackpackGame for VrGame<'_, '_> {
    fn has_player(&self) -> bool {
        VrGame::has_player(self)
    }
    fn has_game_mode(&self) -> bool {
        VrGame::has_game_mode(self)
    }
    fn is_alive(&self) -> bool {
        VrGame::is_alive(self)
    }
    fn is_sleeping(&self) -> bool {
        VrGame::is_sleeping(self)
    }
    fn is_grabbing_ladder(&self) -> bool {
        let (climb, _) = super::fnr_vivecraft_body::vivecraft_climb_state();
        climb.grabbing_ladder[0] || climb.grabbing_ladder[1]
    }
    /// `climbTracker.isClaws(player.getMainHandItem())`.
    fn main_hand_is_claws(&self) -> bool {
        super::fnr_vivecraft_body::vivecraft_is_claws(self.game.stack_in(self.game.selected))
    }
    /// `climbTracker.isClaws(player.getOffhandItem())`.
    fn offhand_is_claws(&self) -> bool {
        super::fnr_vivecraft_body::vivecraft_is_claws(self.game.offhand.as_ref())
    }
    fn selected_slot(&self) -> i32 {
        self.game.selected as i32
    }
    fn set_selected_slot(&mut self, slot: i32) {
        if (0..9).contains(&slot) {
            self.game.selected = slot as usize;
        }
    }
    fn swap_item_with_offhand(&mut self) {
        // Single player has no connection (`remote_swap_pressed` would do nothing): the
        // integrated server's SWAP_ITEM_WITH_OFFHAND, as the F key's.
        if self.game.remote.is_some() {
            self.game.remote_swap_pressed();
        } else {
            self.game.own_swap_hands();
        }
    }
    fn trigger_haptic_pulse(&mut self, controller: usize, duration: i32) {
        super::fnr_vivecraft_trackers::vivecraft_haptic_pulse(controller, duration);
    }
}
