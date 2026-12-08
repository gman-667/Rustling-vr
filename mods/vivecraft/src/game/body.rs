//! Starling VR: Vivecraft's body trackers (`JumpTracker`, `RunTracker`, `SneakTracker`,
//! `SwimTracker`, `CrawlTracker`) on the local player, once a client tick, in the order
//! `VRPlayer.trackers` runs them (jump, run, sneak, swim, crawl), with the `MCVR` pose histories
//! they read (`hmdPivotHistory`, `controllerHistory`).
//!
//! Vivecraft runs its trackers at the end of `LocalPlayer.aiStep` (`VRPlayer.tick`), so what they
//! do reaches the next tick's input and travel. Here they run just before the player moves,
//! after this tick's keys were read, which leaves the same gap: the sneak this sets is read by
//! the next tick's keys, and a velocity it sets is the one the coming move starts from.
use super::*;

use std::sync::Mutex;
use std::time::Instant;

use mod_vivecraft::Quat;
use mod_vivecraft::Vec3 as RVec3;
use mod_vivecraft::gameplay::trackers::climb_tracker::ClimbTracker;
use mod_vivecraft::gameplay::trackers::crawl_tracker::{CrawlTracker, CrawlWorld};
use mod_vivecraft::gameplay::trackers::jump_tracker::{JumpTracker, JumpWorld};
use mod_vivecraft::gameplay::trackers::run_tracker::{RunTracker, RunWorld};
use mod_vivecraft::gameplay::trackers::sneak_tracker::{
    SneakTracker, SneakWorld, get_player_height,
};
use mod_vivecraft::gameplay::trackers::swim_tracker::{SwimTracker, SwimWorld};
use mod_vivecraft::gameplay::trackers::swing_tracker::Vec3History;
use mod_vivecraft::gameplay::trackers::teleport_tracker::VRData;
use mod_vivecraft::provider::mcvr;
use mod_vivecraft::settings::vr_settings::FreeMove;
use mod_vivecraft::utils::math::DevicePose;

/// `MCVR`'s histories these trackers read, in the room (metres, the floor at 0).
#[derive(Default)]
struct Histories {
    /// `hmdPivotHistory`: 10 cm behind and below the centre eye, turned with the head.
    hmd_pivot: Vec3History,
    /// `controllerHistory`: the aim sources, 0 right, 1 left.
    controller: [Vec3History; 2],
}

struct BodyState {
    jump: JumpTracker,
    run: RunTracker,
    sneak: SneakTracker,
    swim: SwimTracker,
    crawl: CrawlTracker,
    /// `mc.climbTracker`, which `JumpTracker.doProcess` sets `forceActivate` on with Jump Boots.
    /// Jump Boots need a Vivecraft server, which Starling never sees (`server_allows_climbey`),
    /// so nothing reads this one.
    climb: ClimbTracker,
    hist: Histories,
    /// The frame of poses last added to the histories.
    last_frame: Option<u64>,
    /// `Util.getMillis()`'s zero.
    start: Instant,
    /// Whether this file holds the sneak key (`sneakOverride`).
    holding_sneak: bool,
}

impl BodyState {
    fn new() -> Self {
        Self {
            jump: JumpTracker::default(),
            run: RunTracker::default(),
            sneak: SneakTracker::default(),
            swim: SwimTracker::default(),
            crawl: CrawlTracker::default(),
            climb: ClimbTracker::default(),
            hist: Histories::default(),
            last_frame: None,
            start: Instant::now(),
            holding_sneak: false,
        }
    }
}

static BODY: Mutex<Option<BodyState>> = Mutex::new(None);

/// The game as the body trackers see it.
struct BodyWorld<'a, 'g> {
    game: &'a mut Game<'g>,
    hist: &'a Histories,
    /// `Util.getMillis()` now.
    now: i64,
}

fn to_r(v: Vec3) -> RVec3 {
    RVec3::new(v.x as f32, v.y as f32, v.z as f32)
}

fn to_h(v: RVec3) -> Vec3 {
    Vec3::new(f64::from(v.x), f64::from(v.y), f64::from(v.z))
}

impl BodyWorld<'_, '_> {
    fn player(&self) -> Option<&PlayerMotion> {
        self.game.player.as_ref()
    }

    fn player_mut(&mut self) -> Option<&mut PlayerMotion> {
        self.game.player.as_mut()
    }

    fn alive(&self) -> bool {
        self.game.player.is_some() && self.game.screen != Screen::Dead
    }

    fn in_water(&self) -> bool {
        self.player().is_some_and(|p| p.fluids.was_touching_water)
    }

    fn in_lava(&self) -> bool {
        self.player().is_some_and(PlayerMotion::is_in_lava)
    }

    fn grounded(&self) -> bool {
        self.player().is_some_and(|p| p.ground.on_ground)
    }

    fn passenger(&self) -> bool {
        self.game.riding.is_some()
    }

    /// `mc.screen != null`: anything over the world (a screen, a dialog).
    fn screen_is_open(&self) -> bool {
        self.game.screen != Screen::Playing || self.game.dialog_open()
    }
}

// Guess: `vrPlayer.getFreeMove()` is `isFreeMoveCurrent || forceStandingFreeMove`; Starling has
// no switch between teleport and free move in this file's reach, and the player walks with the
// stick, so free move is taken as always on.
const FREE_MOVE: bool = true;

impl SneakWorld for BodyWorld<'_, '_> {
    fn free_move(&self) -> bool {
        FREE_MOVE
    }
    fn has_game_mode(&self) -> bool {
        self.game.player.is_some()
    }
    fn player_alive(&self) -> bool {
        self.alive()
    }
    fn on_ground(&self) -> bool {
        self.grounded()
    }
    fn is_passenger(&self) -> bool {
        self.passenger()
    }
    fn is_paused(&self) -> bool {
        self.game.pause
    }
    fn hmd_pivot_latest_y(&self) -> f64 {
        f64::from(self.hist.hmd_pivot.latest().unwrap_or_default().y)
    }
}

impl JumpWorld for BodyWorld<'_, '_> {
    fn free_move(&self) -> bool {
        FREE_MOVE
    }
    fn player_alive(&self) -> bool {
        self.alive()
    }
    fn has_game_mode(&self) -> bool {
        self.game.player.is_some()
    }
    fn is_in_water(&self) -> bool {
        self.in_water()
    }
    fn is_in_lava(&self) -> bool {
        self.in_lava()
    }
    fn on_ground(&self) -> bool {
        self.grounded()
    }
    fn set_on_ground(&mut self, on_ground: bool) {
        if let Some(p) = self.player_mut() {
            p.ground.on_ground = on_ground;
        }
    }
    fn is_shift_key_down(&self) -> bool {
        self.player().is_some_and(|p| p.shift_key_down)
    }
    fn is_passenger(&self) -> bool {
        self.passenger()
    }
    /// Guess: `NetworkHelper.serverAllowsClimbey` comes from a Vivecraft server's handshake;
    /// Starling speaks no Vivecraft channel, so no server allows Jump Boots.
    fn server_allows_climbey(&self) -> bool {
        false
    }
    /// Only asked once the server allows Jump Boots (never, above).
    fn climbey_jump_equipped(&self) -> bool {
        false
    }
    /// The Jump Boots binding (`keyClimbeyJump`) is not bound in Starling.
    fn set_climbey_jump_enabled(&mut self, _enabled: bool) {}
    fn climbey_jump_down(&self) -> bool {
        false
    }
    /// Starling's VR layer offers no haptics yet.
    fn trigger_haptic_pulse(&mut self, _controller: usize, _micros: i32) {}
    fn controller_net_movement(&self, c: usize, seconds: f64) -> RVec3 {
        self.hist.controller[c].net_movement(seconds, self.now)
    }
    fn controller_average_speed(&self, c: usize, seconds: f64) -> f64 {
        self.hist.controller[c].average_speed(seconds, self.now)
    }
    fn hmd_pivot_net_movement(&self, seconds: f64) -> RVec3 {
        self.hist.hmd_pivot.net_movement(seconds, self.now)
    }
    fn hmd_pivot_latest(&self) -> RVec3 {
        self.hist.hmd_pivot.latest().unwrap_or_default()
    }
    fn jump_effect_amplifier(&self) -> Option<i32> {
        self.player().and_then(|p| p.status.jump_boost)
    }
    fn position(&self) -> RVec3 {
        self.player().map_or(RVec3::ZERO, |p| to_r(p.position))
    }
    fn set_pos(&mut self, pos: RVec3) {
        if let Some(p) = self.player_mut() {
            p.position = to_h(pos);
        }
    }
    fn set_old_pos(&mut self, pos: RVec3) {
        if let Some(p) = self.player_mut() {
            p.old_position = to_h(pos);
        }
    }
    fn delta_movement(&self) -> RVec3 {
        self.player().map_or(RVec3::ZERO, |p| to_r(p.velocity))
    }
    fn set_delta_movement(&mut self, v: RVec3) {
        if let Some(p) = self.player_mut() {
            p.velocity = to_h(v);
        }
    }
    fn cause_food_exhaustion(&mut self, amount: f32) {
        if let Some(p) = self.player_mut() {
            p.cause_food_exhaustion(amount);
        }
    }
    /// `LocalPlayer.jumpFromGround()`, as the jump key's jump does it.
    fn jump_from_ground(&mut self) {
        let g = &mut *self.game;
        let Some(player) = g.player.as_mut() else {
            return;
        };
        let result = horizon_client::motion::MotionWorld {
            entities: &[],
            player,
            scene: &mut g.world,
            assets: &g.pack.assets,
            collision_binding: g.collision,
            resources: g.motion,
            health: &g.health_resources,
            loop_context: &g.loop_context,
            damage_hooks: &g.damage_hooks,
            tag_items: None,
            block_registries: None,
        }
        .jump_from_ground();
        if let Err(e) = result {
            log::warn!("Starling VR: roomscale jump: {e}");
        }
    }
    /// Guess: where the room meets the world is the VR layer's (`RoomPoses::anchor`), which
    /// follows the player by itself; only Jump Boots move it here, and they never run.
    fn snap_room_origin_to_player_entity(&mut self, _reset: bool, _instant: bool) {}
    fn set_room_origin(&mut self, _origin: RVec3, _reset: bool) {}
}

impl RunWorld for BodyWorld<'_, '_> {
    fn free_move(&self) -> bool {
        FREE_MOVE
    }
    fn player_alive(&self) -> bool {
        self.alive()
    }
    fn has_game_mode(&self) -> bool {
        self.game.player.is_some()
    }
    fn on_ground(&self) -> bool {
        self.grounded()
    }
    fn is_in_water(&self) -> bool {
        self.in_water()
    }
    fn is_in_lava(&self) -> bool {
        self.in_lava()
    }
    fn on_climbable(&self) -> bool {
        self.player().is_some_and(|p| p.on_climbable)
    }
    /// Guess: `bowTracker.isNotched()` belongs to the hands' trackers (another file); an arrow
    /// nocked while running in place is taken as never.
    fn bow_notched(&self) -> bool {
        false
    }
    fn controller_average_speed(&self, c: usize, seconds: f64) -> f64 {
        self.hist.controller[c].average_speed(seconds, self.now)
    }
}

impl SwimWorld for BodyWorld<'_, '_> {
    fn screen_open(&self) -> bool {
        self.screen_is_open()
    }
    fn player_alive(&self) -> bool {
        self.alive()
    }
    fn has_game_mode(&self) -> bool {
        self.game.player.is_some()
    }
    fn is_in_water(&self) -> bool {
        self.in_water()
    }
    fn is_in_lava(&self) -> bool {
        self.in_lava()
    }
    /// `zza`: last tick's forward input after `modifyInput`.
    fn zza(&self) -> f32 {
        self.player().map_or(0.0, |p| p.applied_input[1])
    }
    /// `xxa`: last tick's strafe input (left positive).
    fn xxa(&self) -> f32 {
        self.player().map_or(0.0, |p| p.applied_input[0])
    }
    fn set_swimming(&mut self, swimming: bool) {
        if let Some(p) = self.player_mut() {
            p.swimming = swimming;
        }
    }
    fn set_sprinting(&mut self, sprinting: bool) {
        if let Some(p) = self.player_mut() {
            p.sprinting = sprinting;
        }
    }
    fn push(&mut self, v: RVec3) {
        if let Some(p) = self.player_mut() {
            p.velocity = p.velocity.add_vector(to_h(v));
        }
    }
}

impl CrawlWorld for BodyWorld<'_, '_> {
    /// Guess: `NetworkHelper.serverAllowsCrawling` comes from a Vivecraft server's handshake
    /// (its CRAWL packet has the server hold the swimming pose too); Starling speaks no
    /// Vivecraft channel, so no server allows it and the tracker stays off, as Vivecraft's does
    /// on a vanilla server.
    fn server_allows_crawling(&self) -> bool {
        false
    }
    fn is_alive(&self) -> bool {
        self.alive()
    }
    fn is_spectator(&self) -> bool {
        self.game.spectator()
    }
    fn is_sleeping(&self) -> bool {
        self.game.sleeping.is_some()
    }
    fn is_passenger(&self) -> bool {
        self.passenger()
    }
    fn pose_is_swimming(&self) -> bool {
        self.player()
            .is_some_and(|p| p.pose == horizon_client::pose::Pose::Swimming)
    }
    fn set_pose_swimming(&mut self) {
        if let Some(p) = self.player_mut()
            && let Err(e) = p.set_pose(horizon_client::pose::Pose::Swimming)
        {
            log::warn!("Starling VR: crawl pose: {e}");
        }
    }
    /// No Vivecraft channel to send it on.
    fn send_crawl_packet(&mut self, _crawling: bool) {}
    fn hmd_pivot_average_y(&self, seconds: f64) -> f64 {
        f64::from(self.hist.hmd_pivot.average_position(seconds, self.now).y)
    }
    /// Guess: Starling shows the world at 1:1 (no `worldScale`).
    fn world_scale(&self) -> f32 {
        1.0
    }
}

/// A pose turned about y as `Vec3.yRot(angle)` turns a point.
fn turn_pose(pose: DevicePose, angle: f32) -> DevicePose {
    let turn = Quat::from_rotation_y(angle);
    DevicePose {
        position: turn * pose.position,
        rotation: turn * pose.rotation,
    }
}

/// Minecraft's `Entity.getInputVector(input, amount, yaw)` on x and z; `input` is `[xxa, zza]`.
fn input_vector(input: [f32; 2], amount: f32, yaw_degrees: f32) -> [f64; 2] {
    let [x, z] = input.map(f64::from);
    let length_squared = x * x + z * z;
    if length_squared < 1.0e-7 {
        return [0.0, 0.0];
    }
    let scale = f64::from(amount) / length_squared.sqrt().max(1.0);
    let (x, z) = (x * scale, z * scale);
    let (sin, cos) = yaw_degrees.to_radians().sin_cos();
    let (sin, cos) = (f64::from(sin), f64::from(cos));
    [x * cos - z * sin, z * cos + x * sin]
}

impl Game<'_> {
    pub(in crate::game) fn vivecraft_body_tick(&mut self) {
        let mut guard = BODY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let state = guard.get_or_insert_with(BodyState::new);
        let settings = mod_vivecraft::settings::shared().clone();
        let poses = mcvr::room_poses();
        let now = state.start.elapsed().as_millis() as i64;

        // Not in VR, or no world: nothing to track, and the sneak this file held lets go.
        let Some(hmd) = poses.hmd.filter(|_| self.player.is_some()) else {
            self.vivecraft_hold_sneak(state, false);
            return;
        };

        // Guess: without a STAGE space y 0 is where the head started, not the floor; the head
        // is taken to have started at the player's height (`AutoCalibration.getPlayerHeight`).
        let lift = if poses.standing {
            0.0
        } else {
            get_player_height(&settings)
        };
        let up = |pose: DevicePose| DevicePose {
            position: pose.position + RVec3::Y * lift,
            ..pose
        };
        // `MCVR.getCenterEyePosition`.
        let center = match poses.eyes {
            [Some(l), Some(r)] => (l.position + r.position) * 0.5,
            _ => hmd.position,
        };
        let hmd = up(DevicePose {
            position: center,
            rotation: hmd.rotation,
        });
        // `MCVR.updatePose`: seated, both controllers are the headset.
        let controllers = poses.controllers.map(|c| match c {
            Some(c) if !settings.seated => up(c),
            _ => hmd,
        });

        // `MCVR.updatePose` adds to the histories each frame; here each tick a new frame came.
        // Guess: 20 samples a second, where Vivecraft takes the headset's frame rate.
        if state.last_frame != Some(poses.frame) {
            state.last_frame = Some(poses.frame);
            let pivot = hmd.position + hmd.custom_vector(RVec3::new(0.0, -0.1, 0.1));
            state.hist.hmd_pivot.add(pivot, now);
            for (history, pose) in state.hist.controller.iter_mut().zip(controllers) {
                history.add(pose.position, now);
            }
        }

        // `vrdata_room_pre`, and `vrdata_world_pre` turned as the room meets the world: the
        // room's -z faces the game yaw `poses.yaw` (`yRot(pi - yaw)` takes -z there).
        // Guess: `vrdata_world_pre` is left at the world's origin (not moved to the player) and
        // unscaled: the trackers given it (run, swim) read only directions and differences, and
        // f32 world positions far out would lose the centimetres a breaststroke is made of.
        let room_pre = VRData {
            hmd,
            c0: controllers[0],
            c1: controllers[1],
            origin: RVec3::ZERO,
            rotation_radians: 0.0,
            world_scale: 1.0,
        };
        let rotation = std::f32::consts::PI - poses.yaw.to_radians();
        let world_pre = VRData {
            hmd: turn_pose(hmd, rotation),
            c0: turn_pose(controllers[0], rotation),
            c1: turn_pose(controllers[1], rotation),
            rotation_radians: rotation,
            ..room_pre
        };

        let BodyState {
            jump,
            run,
            sneak,
            swim,
            crawl,
            climb,
            hist,
            ..
        } = state;
        let mut w = BodyWorld {
            game: self,
            hist,
            now,
        };

        // `VRPlayer.tick`: each tracker's idleTick, then doProcess when active, else reset.
        // Guess: `climbTracker.isClimbeyClimbEquipped() && isGrabbingLadder()` is false (Climb
        // Claws need a Vivecraft server too).
        jump.idle_tick(&mut w, &settings, false);
        if jump.is_active(&w, &settings) {
            jump.do_process(&mut w, &settings, &room_pre, &world_pre, climb);
        } else {
            jump.reset();
        }
        if run.is_active(&w, &settings) {
            run.do_process(&w, &world_pre);
        } else {
            run.reset();
        }
        if sneak.is_active(&w, &settings) {
            sneak.do_process(&w, &settings);
        } else {
            sneak.reset();
        }
        // `SwimTracker.reset` is `Tracker`'s, which does nothing.
        if swim.is_active(&w, &settings) {
            swim.do_process(&mut w, &world_pre);
        }
        if crawl.is_active(&w, &settings) {
            crawl.do_process(&mut w, &settings);
        } else {
            crawl.reset(&mut w);
        }
        let screen_open = w.screen_is_open();

        // `VivecraftMovementInput.tick`: shiftKeyDown = (sneakCounter > 0 || sneakOverride ||
        // keyShift.isDown()) && screen == null. The sneak key is held as a mod holds it (the
        // keyboard's own sneak and a toggle are untouched), for the next tick's keys.
        let want = (state.sneak.sneak_counter > 0 || state.sneak.sneak_override) && !screen_open;
        self.vivecraft_hold_sneak(state, want);

        // `LocalPlayer.moveRelative`, free move RUN_IN_PLACE (not while jumping with Jump
        // Boots): the input turns to where the arms pump (`runTracker.getYaw()`) and scales by
        // `getSpeed()`, which is 0 while they don't pump.
        if FREE_MOVE
            && !settings.seated
            && settings.vr_free_move_mode == FreeMove::RunInPlace
            && !state.jump.isjumping()
        {
            self.vivecraft_run_in_place(state.run.get_yaw() as f32, state.run.get_speed());
        }
    }

    /// Holds the sneak key for `sneakOverride`, or lets go of the hold this file made.
    fn vivecraft_hold_sneak(&mut self, state: &mut BodyState, want: bool) {
        let key = KeyCode::ShiftLeft;
        if want {
            // Pressed again each tick: a toggle syncing the key (`sync_toggle`) may drop it.
            self.keys.press(key, Source::Mod);
            state.holding_sneak = true;
        } else if state.holding_sneak {
            self.keys.release(&key, Source::Mod);
            state.holding_sneak = false;
        }
    }

    /// Turns the walk Starling's travel is about to add (`moveRelative` toward the player's
    /// yaw) to `yaw` and scales it by `speed`, as a change of velocity before the move.
    fn vivecraft_run_in_place(&mut self, yaw: f32, speed: f64) {
        if self.riding.is_some() {
            return;
        }
        let Some(p) = self.player.as_mut() else {
            return;
        };
        // Guess: the input is last tick's (`xxa`, `zza` after `modifyInput`), this tick's not
        // being stored yet; and the amount is `getFrictionInfluencedSpeed` on a block of
        // ordinary friction (not ice), `getFlyingSpeed` in the air, and 0.02 in water or lava.
        let amount = if p.fluids.was_touching_water || p.is_in_lava() {
            0.02
        } else if p.ground.on_ground {
            p.speed
        } else if p.flying {
            if p.sprinting {
                p.flying_speed * 2.0
            } else {
                p.flying_speed
            }
        } else if p.sprinting {
            0.025_999_999
        } else {
            0.02
        };
        // Guess: Vivecraft's RUN_IN_PLACE case falls through into ROOM's half turn
        // (`yRot(180 + worldRotation)`), which would run backwards; that turn is left out.
        let vanilla = input_vector(p.applied_input, amount, p.yaw);
        let run = input_vector(p.applied_input, amount, yaw);
        p.velocity = p.velocity.add_vector(Vec3::new(
            run[0] * speed - vanilla[0],
            0.0,
            run[1] * speed - vanilla[1],
        ));
    }
}
