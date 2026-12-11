//! Starling VR: Vivecraft's vehicle trackers on the local player, once a client tick, from the
//! body trackers' tick (`body.rs`, which has the pose histories and `vrdata_room_pre` /
//! `vrdata_world_pre`): `RowTracker` (rowing a boat with the arms, Vivecraft's "Roomscale
//! Rowing", on by default), `HorseTracker` (off in Vivecraft: its `isActive` is always false),
//! `VehicleTracker` (Vehicle Rotation, on by default: the world turns with the boat, minecart or
//! mount ridden) with `LocalPlayer.startRiding`/`removeVehicle`'s calls into it and
//! `VRPlayer.doPlayerMoveInRoom`'s roomscale dismount, and `TelescopeTracker`'s statics (the
//! spyglass held to an eye), which Vivecraft's renderer reads each frame.
//!
//! What Vivecraft does elsewhere with them, done here as far as the game's data reaches:
//! - `Boat.controlBoat` (Vivecraft's patch): while rowing, the oars turn and push the boat.
//! - `VRPlayer.tick`: a mount the rider steers takes the body's yaw (`getBodyYaw`).
//! - The world's turn (`vrSettings.worldRotation`) is the VR layer's (`horizon_xr`'s snap
//!   `turn`), which this file cannot reach: the turn the vehicle tracker makes is kept in
//!   `VEHICLE_TURN` for the VR layer to take (`vivecraft_take_vehicle_turn`).
//! - The scope views (`VRRenderer.getRenderPasses`' SCOPER/SCOPEL) are kept in `TELESCOPE` for a
//!   renderer to draw (`vivecraft_telescope_views`).
use super::*;

use std::sync::{Mutex, PoisonError};

use mod_vivecraft::gameplay::trackers::horse_tracker::{HorseTracker, HorseWorld};
use mod_vivecraft::gameplay::trackers::interact_tracker::VRData as EyeData;
use mod_vivecraft::gameplay::trackers::row_tracker::{RowTracker, RowWorld};
use mod_vivecraft::gameplay::trackers::sneak_tracker::SneakTracker;
use mod_vivecraft::gameplay::trackers::swing_tracker::Vec3History;
use mod_vivecraft::gameplay::trackers::telescope_tracker::{
    TelescopeItem, TelescopeTracker, is_telescope, view_percent,
};
use mod_vivecraft::gameplay::trackers::teleport_tracker::{VRData, y_rot};
use mod_vivecraft::gameplay::trackers::vehicle_tracker::{
    Vehicle, VehicleKind, VehicleTracker, VehicleWorld, rot_diff_degrees,
};
use mod_vivecraft::provider::mcvr::RoomPoses;
use mod_vivecraft::settings::VRSettings;
use mod_vivecraft::utils::math::DevicePose;
use mod_vivecraft::{Quat, Vec3 as RVec3};

/// The pose histories `body.rs` keeps (`MCVR`'s), as these trackers read them.
pub(in crate::game) struct VehicleHistories<'a> {
    /// `controllerHistory`: 0 right, 1 left.
    pub controller: &'a [Vec3History; 2],
    /// `controllerForwardHistory`: the aim vectors.
    pub forward: &'a [Vec3History; 2],
    /// `controllerUpHistory`: the controllers' up.
    pub up: &'a [Vec3History; 2],
    /// `Util.getMillis()` now.
    pub now: i64,
}

/// What the body trackers' tick hands over.
pub(in crate::game) struct VehicleFrame<'a> {
    pub settings: &'a VRSettings,
    pub poses: &'a RoomPoses,
    /// How far up the room's poses were raised (no STAGE space: the head started at the
    /// player's height).
    pub lift: f32,
    pub room_pre: &'a VRData,
    pub world_pre: &'a VRData,
    pub hist: VehicleHistories<'a>,
    /// `jumpTracker.isjumping()`.
    pub jumping: bool,
    /// `climbTracker.isGrabbingLadder()`.
    pub grabbing_ladder: bool,
}

#[derive(Default)]
struct VehicleState {
    row: RowTracker,
    horse: HorseTracker,
    vehicle: VehicleTracker,
    telescope: TelescopeTracker,
    /// The vehicle ridden last tick, to see `startRiding` / `removeVehicle`.
    riding: Option<u32>,
    /// Guess: a seat that is no boat, minecart or mob (a cushion, a plugin's display) has no
    /// yaw here; the player's yaw when it sat down stands in for it.
    seat_yaw: f32,
}

static STATE: Mutex<Option<VehicleState>> = Mutex::new(None);

/// The world's turn the vehicle tracker made (degrees of `vrSettings.worldRotation`) that the
/// VR layer has not taken yet.
static VEHICLE_TURN: Mutex<f32> = Mutex::new(0.0);

/// Takes the turn the vehicle tracker asked for since the last call, as degrees to add to the
/// VR layer's `turn` (the game yaw the room's -z faces). Vivecraft's `worldRotation` turns the
/// room by `yRot(worldRotation)`, which lowers the yaw a direction in it has, so a turn of
/// `worldRotation` by `d` is a turn of the VR layer's yaw by `-d`.
///
/// Taken each frame by xr.rs's `layout` (`ext::Layout::turn`).
pub(crate) fn vivecraft_take_vehicle_turn() -> f32 {
    -std::mem::take(&mut *VEHICLE_TURN.lock().unwrap_or_else(PoisonError::into_inner))
}

/// A spyglass held to an eye (`RenderPass.SCOPER` for the main hand, `SCOPEL` for the other).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScopeView {
    /// The lens (`VRData.t0` / `t1`): where the scope's camera is, in the room as the VR layer
    /// gives it (OpenXR's STAGE or LOCAL space, not raised), looking down its -z.
    pub lens: DevicePose,
    /// `TelescopeTracker.viewPercent(c)`: how bright the lens shows the scope's picture, 0 to 1.
    pub view_percent: f32,
    /// The scope camera's vertical field of view in degrees (`Matrix4f.perspective(70f/8f, 1,
    /// 0.05, clipDistance)`), on a square 720 x 720 picture.
    pub fov_degrees: f32,
}

static TELESCOPE: Mutex<[Option<ScopeView>; 2]> = Mutex::new([None, None]);

/// The scope views to draw this frame: `[main hand (SCOPER), other hand (SCOPEL)]`.
#[allow(dead_code)]
pub(crate) fn vivecraft_telescope_views() -> [Option<ScopeView>; 2] {
    *TELESCOPE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn to_r(v: Vec3) -> RVec3 {
    RVec3::new(v.x as f32, v.y as f32, v.z as f32)
}

/// The game as the vehicle trackers see it.
struct VehicleGame<'a, 'g> {
    game: &'a mut Game<'g>,
    hist: &'a VehicleHistories<'a>,
    seat_yaw: f32,
}

impl VehicleGame<'_, '_> {
    fn main_hand(&self) -> Option<&ItemStack> {
        self.game.inventory.get(self.game.selected).and_then(Option::as_ref)
    }

    fn boat_index(&self) -> Option<usize> {
        let id = self.game.riding?;
        self.game.boats.iter().position(|b| b.id == id)
    }

    /// `player.getVehicle()`. Guess: positions are given from the vehicle's old position (its
    /// `xOld` at 0), the tracker's f32 losing the millimetres a minecart's turn needs far from
    /// the world's origin; only their difference is read.
    fn vehicle_now(&self) -> Option<Vehicle> {
        let g = &*self.game;
        let id = g.riding?;
        let rel = |position: Vec3, previous: Vec3| {
            to_r(Vec3::new(
                position.x - previous.x,
                position.y - previous.y,
                position.z - previous.z,
            ))
        };
        if let Some(b) = g.boats.iter().find(|b| b.id == id) {
            return Some(Vehicle {
                kind: VehicleKind::Boat,
                y_rot: b.yaw,
                y_body_rot: b.yaw,
                position: rel(b.position, b.previous),
                old_position: RVec3::ZERO,
                delta_movement: to_r(b.velocity),
                on_ground: b.on_ground,
                can_be_controlled_by_rider: false,
                saddled: false,
            });
        }
        if let Some(c) = g.carts.iter().find(|c| c.id == id) {
            return Some(Vehicle {
                kind: VehicleKind::Minecart,
                y_rot: c.yaw,
                y_body_rot: c.yaw,
                position: rel(c.position, c.previous),
                old_position: RVec3::ZERO,
                delta_movement: to_r(c.velocity),
                on_ground: c.on_ground,
                can_be_controlled_by_rider: false,
                saddled: false,
            });
        }
        if let Some(m) = g.mobs.iter().find(|m| m.id == id) {
            let horse = horizon_client::mobs::equine::is_equine(m.species());
            // `AbstractHorse.canBeControlledByRider`: its first passenger is a living entity;
            // a pig's or strider's needs its stick in hand (Starling's driven mount).
            let can_be_controlled_by_rider = if horse {
                g.remote.as_ref().is_none_or(|r| r.first_passenger)
            } else {
                g.driven_mount().is_some_and(|d| d.id == id)
            };
            return Some(Vehicle {
                kind: if horse {
                    VehicleKind::AbstractHorse
                } else {
                    VehicleKind::Mob
                },
                y_rot: m.yaw,
                y_body_rot: m.body_yaw,
                position: rel(m.position, m.previous),
                old_position: RVec3::ZERO,
                delta_movement: to_r(m.velocity),
                on_ground: m.on_ground,
                can_be_controlled_by_rider,
                saddled: m.extra.saddled(),
            });
        }
        Some(Vehicle {
            kind: VehicleKind::Other,
            y_rot: self.seat_yaw,
            y_body_rot: self.seat_yaw,
            position: RVec3::ZERO,
            old_position: RVec3::ZERO,
            delta_movement: RVec3::ZERO,
            on_ground: true,
            can_be_controlled_by_rider: false,
            saddled: false,
        })
    }
}

impl VehicleWorld for VehicleGame<'_, '_> {
    fn has_player(&self) -> bool {
        self.game.player.is_some()
    }
    fn has_game_mode(&self) -> bool {
        self.game.player.is_some()
    }
    fn is_alive(&self) -> bool {
        self.game.player.is_some() && self.game.screen != Screen::Dead
    }
    fn is_paused(&self) -> bool {
        self.game.pause
    }
    fn vehicle(&self) -> Option<Vehicle> {
        self.vehicle_now()
    }
    fn zza(&self) -> f32 {
        self.game.player.as_ref().map_or(0.0, |p| p.applied_input[1])
    }
    fn xxa(&self) -> f32 {
        self.game.player.as_ref().map_or(0.0, |p| p.applied_input[0])
    }
    fn main_hand_food_on_a_stick(&self) -> bool {
        self.main_hand().is_some_and(|s| {
            matches!(
                &*s.item,
                "minecraft:carrot_on_a_stick" | "minecraft:warped_fungus_on_a_stick"
            )
        })
    }
    fn set_swing_disable(&mut self, ticks: i32) {
        super::fnr_vivecraft_hands::vivecraft_disable_swing(ticks);
    }
    /// `mc.vr.seatedRot`: only the seated mode reads it, and Starling's VR layer keeps its own
    /// turn.
    fn set_seated_rot(&mut self, _degrees: f32) {}
}

impl RowWorld for VehicleGame<'_, '_> {
    fn player_alive(&self) -> bool {
        self.is_alive()
    }
    fn has_game_mode(&self) -> bool {
        self.game.player.is_some()
    }
    /// `options.keyUp.isDown()`: the forward key (the stick pushes the boat's own forward input,
    /// as Vivecraft's analog move does, not this key).
    fn key_up_down(&self) -> bool {
        self.game.keys.held(horizon_client::actions::Action::Forward)
    }
    fn vehicle_is_boat(&self) -> bool {
        self.boat_index().is_some()
    }
    /// `bowTracker.isNotched()`, as the hands' trackers left it last tick.
    fn bow_notched(&self) -> bool {
        super::fnr_vivecraft_hands::vivecraft_bow_aim().is_some()
    }
    fn controller_average_speed(&self, c: usize, seconds: f64) -> f64 {
        self.hist.controller[c].average_speed(seconds, self.hist.now)
    }
    fn controller_average_position(&self, c: usize, seconds: f64) -> RVec3 {
        self.hist.controller[c].average_position(seconds, self.hist.now)
    }
    // The rest is read only by `doProcessFinaltransmithastofixthis`, which Vivecraft never
    // calls.
    /// Guess: the room's origin is the VR layer's; never read.
    fn room_origin(&self) -> RVec3 {
        RVec3::ZERO
    }
    fn boat_rot(&self) -> (f32, f32) {
        self.boat_index()
            .map_or((0.0, 0.0), |i| (self.game.boats[i].pitch, self.game.boats[i].yaw))
    }
    fn boat_position(&self) -> RVec3 {
        self.boat_index()
            .map_or(RVec3::ZERO, |i| to_r(self.game.boats[i].position))
    }
    fn boat_delta_movement(&self) -> RVec3 {
        self.boat_index()
            .map_or(RVec3::ZERO, |i| to_r(self.game.boats[i].velocity))
    }
    /// Guess: water and lava by name (`Material.isLiquid`).
    fn is_liquid(&self, pos: glam::IVec3) -> bool {
        let state = self.game.world.block(pos.x, pos.y, pos.z);
        matches!(
            &*self.game.res.facts().get(state).name,
            "minecraft:water" | "minecraft:lava" | "minecraft:bubble_column"
        )
    }
}

/// `HorseTracker`'s horse: the mob ridden. Vivecraft never runs its `doProcess` (`isActive` is
/// false), so only `reset` reaches this, which touches the horse only after a `doProcess`.
impl HorseWorld for VehicleGame<'_, '_> {
    fn horse_y_rot(&self) -> f32 {
        self.vehicle_now().map_or(0.0, |v| v.y_rot)
    }
    fn set_horse_y_rot(&mut self, y_rot: f32) {
        self.with_mount(|m| m.yaw = y_rot);
    }
    fn horse_y_body_rot(&self) -> f32 {
        self.vehicle_now().map_or(0.0, |v| v.y_body_rot)
    }
    fn set_horse_y_body_rot(&mut self, y_body_rot: f32) {
        self.with_mount(|m| m.body_yaw = y_body_rot);
    }
    fn set_horse_y_head_rot(&mut self, y_head_rot: f32) {
        self.with_mount(|m| m.head_yaw = y_head_rot);
    }
    fn horse_delta_movement(&self) -> RVec3 {
        self.vehicle_now().map_or(RVec3::ZERO, |v| v.delta_movement)
    }
    fn set_horse_delta_movement(&mut self, v: RVec3) {
        self.with_mount(|m| {
            m.velocity = Vec3::new(f64::from(v.x), f64::from(v.y), f64::from(v.z));
        });
    }
    /// Guess: Starling's mobs have no `NoAI` switch in this file's reach; never asked (above).
    fn set_horse_no_ai(&mut self, _no_ai: bool) {}
    fn controller_net_movement(&self, c: usize, seconds: f64) -> RVec3 {
        self.hist.controller[c].net_movement(seconds, self.hist.now)
    }
    fn controller_latest(&self, c: usize) -> RVec3 {
        self.hist.controller[c].latest().unwrap_or_default()
    }
    fn room_origin(&self) -> RVec3 {
        RVec3::ZERO
    }
}

impl VehicleGame<'_, '_> {
    fn with_mount(&mut self, edit: impl FnOnce(&mut horizon_client::mobs::Mob)) {
        let Some(id) = self.game.riding else { return };
        if let Some(i) = self.game.mobs.iter().position(|m| m.id == id) {
            edit(&mut self.game.mobs[i]);
        }
    }
}

/// `VRData.getBodyYaw()` (standing): between the head's look and the line across the hands.
fn body_yaw(data: &VRData, settings: &VRSettings) -> f32 {
    let hmd = data.hmd.direction();
    if settings.seated {
        return (-hmd.x).atan2(hmd.z).to_degrees();
    }
    let across = data.c1.position - data.c0.position;
    let mut v = y_rot(
        mod_vivecraft::gameplay::trackers::teleport_tracker::mc_normalize(across),
        -std::f32::consts::FRAC_PI_2,
    );
    if v.dot(hmd) < 0.0 {
        v = -v;
    }
    // `Utils.vecLerp(hmd, v, 0.7)`.
    let v = hmd + (v - hmd) * 0.7;
    (-v.x).atan2(v.z).to_degrees()
}

/// `VRData.getSmoothedRotation(c, 0.2)`: the controller's turn averaged over 0.2 s, as the
/// lens (`t0`, `t1`) turns: its x across, y the aim, z the controller's up.
/// Guess: Vivecraft uses the averaged vectors as a matrix as they are; here they are made
/// square to each other first (a quaternion needs it).
fn smoothed_rotation(hist: &VehicleHistories<'_>, c: usize) -> Quat {
    let forward = hist.forward[c].average_position(0.2, hist.now).normalize_or_zero();
    let up = hist.up[c].average_position(0.2, hist.now);
    let up = (up - forward * up.dot(forward)).normalize_or_zero();
    let across = forward.cross(up);
    if forward == RVec3::ZERO || up == RVec3::ZERO {
        return Quat::IDENTITY;
    }
    Quat::from_mat3(&glam::Mat3::from_cols(across, forward, up)).normalize()
}

/// What `TelescopeTracker.isTelescope` reads of a stack. Guess: the old Eye of the Farseer (a
/// renamed, unbreakable eye of ender) needs its custom name and tags, not read here.
fn telescope_item(stack: Option<&ItemStack>) -> TelescopeItem {
    TelescopeItem {
        is_spyglass: stack.is_some_and(|s| &*s.item == "minecraft:spyglass"),
        is_empty: stack.is_none(),
        is_ender_eye: stack.is_some_and(|s| &*s.item == "minecraft:ender_eye"),
        ..TelescopeItem::default()
    }
}

impl Game<'_> {
    /// The vehicle trackers' part of `VRPlayer.tick` (row after jump, horse and vehicle after
    /// teleport, as `VRPlayer.trackers`), with `sneak` the body's sneak tracker.
    pub(in crate::game) fn vivecraft_vehicles_tick(
        &mut self,
        frame: &VehicleFrame<'_>,
        sneak: &mut SneakTracker,
    ) {
        let mut guard = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        let state = guard.get_or_insert_with(VehicleState::default);
        let settings = frame.settings;

        // `LocalPlayer.startRiding` / `removeVehicle`: onStartRiding and onStopRiding. A switch
        // from one vehicle to another stops riding the first (`startRiding` calls
        // `removeVehicle`).
        let riding = self.riding.filter(|_| self.player.is_some());
        let changed = riding != state.riding;
        if changed && riding.is_some() {
            state.seat_yaw = self.yaw;
        }
        // `worldRotation` as the VR layer has it, with the turn it has not taken yet.
        let pending = *VEHICLE_TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let mut vs = settings.clone();
        vs.world_rotation = (frame.world_pre.rotation_radians.to_degrees() + pending) % 360.0;
        let before = vs.world_rotation;

        let mut w = VehicleGame {
            game: self,
            hist: &frame.hist,
            seat_yaw: state.seat_yaw,
        };
        if changed {
            if state.riding.is_some() {
                state.vehicle.on_stop_riding(&mut w, sneak);
            }
            if let Some(vehicle) = riding.and_then(|_| w.vehicle_now()) {
                state
                    .vehicle
                    .on_start_riding(&mut w, &mut vs, &vehicle, frame.room_pre, frame.world_pre);
            }
            state.riding = riding;
        }

        // `RowTracker` (after the jump tracker).
        if state.row.is_active(&w, settings) {
            state.row.do_process(&w);
        } else {
            state.row.reset();
        }

        // `HorseTracker`: never active in Vivecraft.
        if state.horse.is_active() {
            state.horse.do_process(&mut w, settings, 0);
        } else {
            state.horse.reset(&mut w);
        }

        // `VehicleTracker`.
        if state.vehicle.is_active(&w) {
            state.vehicle.do_process(&mut w, &mut vs, &state.horse);
        } else {
            state.vehicle.reset();
        }

        // `TelescopeTracker`: never active (its work is the renderer's).
        if state.telescope.is_active() {
            state.telescope.do_process();
        }

        // `VRPlayer.tick`, after the trackers: a mount the rider steers faces the body.
        if riding.is_some()
            && let Some(v) = w.vehicle_now()
        {
            let steered = match v.kind {
                VehicleKind::AbstractHorse => {
                    v.can_be_controlled_by_rider && v.saddled && !state.horse.is_active()
                }
                VehicleKind::Mob => v.can_be_controlled_by_rider,
                _ => false,
            };
            if steered {
                let yaw = body_yaw(frame.world_pre, settings);
                w.with_mount(|m| m.body_yaw = yaw);
                state.vehicle.rotation_cooldown = 10;
            }
        }

        // `VRPlayer.doPlayerMoveInRoom`: a rider who walks a metre from the seat in the room
        // gets off (`sneakCounter = 5` holds the sneak). Guess: the distance is taken in the
        // room, from where the head was at mounting (`Premount_Pos_Room`, which Vivecraft's
        // `LocalPlayer.setPos` puts on the vehicle), at walk multiplier and world scale 1.
        let shift = w.game.player.as_ref().is_some_and(|p| p.shift_key_down);
        if riding.is_some()
            && !shift
            && w.game.sleeping.is_none()
            && !frame.jumping
            && !frame.grabbing_ladder
            && w.is_alive()
            && state.vehicle.can_roomscale_dismount(&w)
        {
            let pivot = frame.room_pre.get_head_pivot();
            let mount = state.vehicle.premount_pos_room;
            if (pivot.x - mount.x).hypot(pivot.z - mount.z) > 1.0 {
                sneak.sneak_counter = 5;
            }
        }

        // `Boat.controlBoat` (Vivecraft's patch), rowing: each oar turns the boat (`deltaRotation
        // += LOar / 1.5`, `-= ROar / 1.5`) and both push it (`0.06 * Foar` along its yaw), in
        // place of the keys' push, while the forward input is not held.
        // Guess: Starling's boat has already ticked this tick (`remote_ride`, before the
        // trackers), so the turn and push go into its next tick: the turn as Vivecraft's does
        // (it adds to `deltaRotation` after the yaw took it), the push after the next tick's
        // friction instead of before. The keys' small push while turning is not taken back.
        if let Some(id) = riding
            && !settings.seated
            && state.row.is_rowing()
            && w.game.controls_boat(id)
            && let Some(i) = w.boat_index()
            && !w.game.boats[i].input[2]
        {
            let row = state.row.clone();
            w.game.boats.update(i, |b| {
                b.delta_rotation += row.l_oar / 1.5;
                b.delta_rotation -= row.r_oar / 1.5;
                let [mut left, mut right, mut up, _] = b.input;
                left |= b.delta_rotation < 0.0;
                right |= b.delta_rotation > 0.0;
                let f = 0.06 * row.f_oar;
                up |= f > 0.0;
                let r = b.yaw.to_radians();
                b.velocity.x += f64::from((-r).sin() * f);
                b.velocity.z += f64::from(r.cos() * f);
                // `setPaddleState`: the oars the server and others see.
                b.paddling = [right && !left || up, left && !right || up];
            });
        }

        // The turn the vehicle tracker made, for the VR layer.
        let turned = rot_diff_degrees(before, vs.world_rotation);
        if turned != 0.0 {
            let mut t = VEHICLE_TURN.lock().unwrap_or_else(PoisonError::into_inner);
            *t = rot_diff_degrees(0.0, *t + turned);
        }

        // `VRRenderer.getRenderPasses`: a spyglass in a hand held to an eye (`isViewing`) adds
        // that hand's scope pass. Guess: the use item (seated only) is not read: none.
        let main = telescope_item(w.main_hand());
        let off = telescope_item(w.game.offhand.as_ref());
        let lift = RVec3::Y * frame.lift;
        let eye = |i: usize| {
            frame.poses.eyes[i].map_or(frame.room_pre.hmd, |e| DevicePose {
                position: e.position + lift,
                ..e
            })
        };
        let lens = |c: usize| {
            if settings.seated {
                eye(c)
            } else {
                DevicePose {
                    position: frame.room_pre.get_controller(c).position,
                    rotation: smoothed_rotation(&frame.hist, c),
                }
            }
        };
        let hands = |c: usize| {
            frame.poses.hands[c].map_or(frame.room_pre.get_controller(c), |h| DevicePose {
                position: h.position + lift,
                ..h
            })
        };
        let data = EyeData {
            hmd: frame.room_pre.hmd,
            eye0: eye(0),
            eye1: eye(1),
            c0: frame.room_pre.c0,
            c1: frame.room_pre.c1,
            c2: frame.room_pre.hmd,
            h0: hands(0),
            h1: hands(1),
            t0: lens(0),
            t1: lens(1),
            cam: frame.room_pre.hmd,
            world_scale: super::fnr_vivecraft_xr::vivecraft_world_scale(),
        };
        let alive = w.is_alive();
        let views = [(0, main), (1, off)].map(|(c, item)| {
            if !alive || !is_telescope(&item) {
                return None;
            }
            let percent = view_percent(&data, settings, None, c);
            (percent > 0.0).then(|| {
                let t = if c == 0 { data.t0 } else { data.t1 };
                ScopeView {
                    lens: DevicePose {
                        position: t.position - lift,
                        rotation: t.rotation,
                    },
                    view_percent: percent,
                    fov_degrees: 70.0 / 8.0,
                }
            })
        });
        *TELESCOPE.lock().unwrap_or_else(PoisonError::into_inner) = views;
        // The renderer's copy (its SCOPER / SCOPEL views): each lens with its controller's pose
        // in the same room, so it follows the controller the eyes see.
        horizon_client_render::xr_bridge::set_scopes([0, 1].map(|c| {
            let view = views[c]?;
            let controller = frame.room_pre.get_controller(c);
            Some(horizon_client_render::xr_bridge::Scope {
                left: (c == 1) != settings.reverse_hands,
                main_hand: c == 0,
                lens: (view.lens.rotation.to_array(), view.lens.position.to_array()),
                controller: (
                    controller.rotation.to_array(),
                    (controller.position - lift).to_array(),
                ),
                view_percent: view.view_percent,
                fov_degrees: view.fov_degrees,
            })
        }));
    }

    /// Not in VR or no world: nothing ridden is tracked, no scope shows.
    pub(in crate::game) fn vivecraft_vehicles_idle(&mut self) {
        if let Some(state) = STATE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            state.riding = None;
            state.row.reset();
        }
        *TELESCOPE.lock().unwrap_or_else(PoisonError::into_inner) = [None, None];
        horizon_client_render::xr_bridge::set_scopes([None, None]);
    }
}
