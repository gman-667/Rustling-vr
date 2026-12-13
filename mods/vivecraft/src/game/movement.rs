//! Starling VR: Vivecraft's free move and look on the local player.
//!
//! - `VivecraftMovementInput.tick`: the free-move stick (`vivecraft.key.freeMoveStrafe`, the left
//!   stick, the right one with `reverseHands`) read raw, as analog or digital movement
//!   (`analogMovement`), with auto-sprint (`autoSprint`, `autoSprintThreshold`); with teleport
//!   off, the teleport button (B, Y reversed) walks forward (`keyTeleportFallback`). The `move` mixin
//!   (`mod_movement_keys`) puts it in the keys.
//! - `LocalPlayer.moveRelative`: the direction the stick walks (`vrFreeMoveMode`: the off-hand
//!   controller, the HMD, run-in-place (`body.rs`) or the room; the HMD while jumping), the
//!   vertical part while flying (x5) or swimming, and `inertiaFactor` (`doDrag`). Starling's
//!   travel walks along `PlayerMotion::yaw`, so the walk's yaw goes there just before the move
//!   (`vivecraft_movement_tick`, from the `tick` mixin) and the keys carry Vivecraft's own
//!   impulses, as the game's server-stick steering does (`steer`). `movementSpeedMultiplier` is
//!   read only for KatVR and Infinadeck treadmills in Vivecraft, so it does nothing here either.
//! - `LocalPlayer.move`'s `maxUpStep` (1.0 with `walkUpBlocks` while the block jump factor is 1,
//!   autoJump off), for free move and sneaking off edges: a `step_height` attribute modifier of
//!   the mod's own. Walking in the room has its own 0.1 steps (`doPlayerMoveInRoom`, body.rs).
//! - `VRPlayer.doPermanantLookOverride`: the player's yaw and pitch (what the server sees, and
//!   what a use and a placement act with) toward the crosshair point, a vehicle's steering, the
//!   raised shield's hand, or the walk's controller while sprint-jumping, gliding or swimming.
//!   The `face` mixin sets it each frame in place of the head's look (`pad_look`), the `look`
//!   mixin hands it to `interaction_rotation`.
//! - `reverseHands`: the main hand's ray is the crosshair (`aim` mixin on `xr_aim`), and the
//!   in-game pad roles follow `oculus_defaults_reversed.json` (`pad` mixin on `poll_pads`).
//!   Either way the off hand's trigger is the use key (Starling's layout: B/Y teleports).
use super::*;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use horizon_client::gamepad::{Button, PadState};
use mod_vivecraft::provider::mcvr;
use mod_vivecraft::settings::VRSettings;
use mod_vivecraft::settings::vr_settings::FreeMove;

/// `VivecraftMovementInput.autoSprintActive`.
static AUTO_SPRINT_ACTIVE: AtomicBool = AtomicBool::new(false);

/// The walk this tick's keys carry: the game yaw it goes along (`None`: along the player's own,
/// for run-in-place, whose turn `body.rs` makes) and the impulses `[leftImpulse,
/// forwardImpulse]`. None while the stick does not move the player.
static WALK: Mutex<Option<(Option<f32>, [f32; 2])>> = Mutex::new(None);

/// Guess: the Touch sticks read raw (Vivecraft's SteamVR binding has the runtime's own
/// deadzone, which OpenXR doesn't give); a small radial deadzone keeps a resting stick still,
/// as `VivecraftMovementInput`'s 0.05 does for its 1D axes.
const STICK_DEADZONE: f32 = 0.05;

/// A direction in the world as Minecraft's yaw and pitch (`Vec3` to `yRot`/`xRot`), degrees.
fn look_of(d: [f64; 3]) -> Option<(f32, f32)> {
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if !(length > 1e-9) {
        return None;
    }
    let yaw = (-d[0]).atan2(d[2]).to_degrees() as f32;
    let pitch = (-d[1] / length).clamp(-1.0, 1.0).asin().to_degrees() as f32;
    Some((yaw, pitch))
}

/// `angle` turned the short way from `from`, so the yaw doesn't jump by 360.
fn near(from: f32, angle: f32) -> f32 {
    let turn = (angle - from).rem_euclid(360.0);
    from + if turn > 180.0 { turn - 360.0 } else { turn }
}

/// `MCVR`'s poses with Vivecraft's controller order: 0 the main hand, 1 the other (the
/// controllers swapped with `reverseHands`, as `MCOpenVR.updatePose` swaps them). The VR layer
/// publishes them as right, left (`xr.rs`); teleport.rs swaps them the same way itself.
pub(in crate::game) fn vivecraft_room_poses(settings: &VRSettings) -> mcvr::RoomPoses {
    let mut poses = mcvr::room_poses();
    if settings.reverse_hands {
        poses.controllers.swap(0, 1);
        poses.hands.swap(0, 1);
    }
    poses
}

/// The VR layer's hand (0 left, 1 right, as `horizon_xr::hand_aim`) of Vivecraft's
/// controller `c` (0 main, 1 other).
fn xr_hand(settings: &VRSettings, c: usize) -> usize {
    usize::from((c == 0) != settings.reverse_hands)
}

/// Vivecraft's mcvr buttons are `[right, left]`; the index of controller `c`'s.
fn button_hand(settings: &VRSettings, c: usize) -> usize {
    1 - xr_hand(settings, c)
}

/// `MovementInput`'s digital step (`axisToDigitalMovement`).
fn digital(value: f32) -> f32 {
    if value > 0.5 {
        1.0
    } else if value < -0.5 {
        -1.0
    } else {
        0.0
    }
}

/// `Utils.applyDeadzone(axis, deadzone)`.
fn apply_deadzone(axis: f32, deadzone: f32) -> f32 {
    if axis.abs() > deadzone {
        (axis.abs() - deadzone) / (1.0 - deadzone) * axis.signum()
    } else {
        0.0
    }
}

/// `Vec3.yRot(yaw)` of the impulses `[left, forward]` to the frame of the player's `player_yaw`:
/// the same walk in Minecraft's `getInputVector`.
fn turn_input([left, forward]: [f32; 2], by_degrees: f32) -> [f32; 2] {
    let (s, c) = by_degrees.to_radians().sin_cos();
    [left * c - forward * s, forward * c + left * s]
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
    /// In a world on the headset, with no screen: Vivecraft's input and look apply.
    fn vivecraft_in_world(&self) -> bool {
        self.player.is_some()
            && horizon_xr::head_look().is_some()
            && self.screen == Screen::Playing
            && !self.screen_over_playing()
            && !self.dialog_open()
    }

    /// Where Vivecraft's controller `c` is and points in the world, as `xr_aim` gives the
    /// main one: from the eyes plus its offset.
    fn vivecraft_controller(&self, settings: &VRSettings, c: usize) -> Option<([f64; 3], [f64; 3])> {
        let aim = horizon_xr::hand_aim(xr_hand(settings, c))?;
        let eye = self.eye_position()?;
        let from = std::array::from_fn(|i| eye[i] + f64::from(aim.offset[i]));
        Some((from, aim.dir.map(f64::from)))
    }

    /// The `aim` mixin (`xr_aim`): with `reverseHands`, the left controller's ray is the
    /// crosshair (`MCVR.updateAim` aims with controller 0, the main hand). None: the game's own
    /// (the right controller).
    pub(in crate::game) fn vivecraft_main_aim(&self) -> Option<Option<([f64; 3], [f64; 3])>> {
        let settings = mod_vivecraft::settings::shared().clone();
        settings
            .reverse_hands
            .then(|| self.vivecraft_controller(&settings, 0))
    }

    /// `GameRenderer.crossVec`: what the main controller's ray hits (a block or a mob), else
    /// the point at the pick range along it (`AimedPointAtDistance(.., 0, pickRange)`).
    fn vivecraft_cross_vec(&self) -> Option<[f64; 3]> {
        let (origin, dir) = self.xr_aim()?;
        let distance = |p: [f64; 3]| {
            ((p[0] - origin[0]).powi(2) + (p[1] - origin[1]).powi(2) + (p[2] - origin[2]).powi(2))
                .sqrt()
        };
        let block = self.pick().map(|hit| hit.point);
        let mob = self
            .mob_hit()
            .map(|(_, d, _)| std::array::from_fn(|i| origin[i] + dir[i] * d));
        let hit = match (block, mob) {
            (Some(b), Some(m)) => Some(if distance(m) < distance(b) { m } else { b }),
            (b, m) => b.or(m),
        };
        Some(hit.unwrap_or_else(|| {
            std::array::from_fn(|i| origin[i] + dir[i] * self.block_reach)
        }))
    }

    /// `VehicleTracker.getSteeringDirection(player)`, in the world.
    fn vivecraft_steering(&self, settings: &VRSettings) -> Option<[f64; 3]> {
        let id = self.riding?;
        let p = self.player.as_ref()?;
        let boat = self.boats.iter().any(|b| b.id == id);
        let mob = self.mobs.iter().find(|m| m.id == id);
        let horse = mob.is_some_and(|m| horizon_client::mobs::equine::is_equine(m.species()));
        if boat || horse {
            if p.applied_input[1] <= 0.0 {
                return None;
            }
            if settings.vr_free_move_mode == FreeMove::Hmd {
                let (yaw, pitch) = horizon_xr::head_look()?;
                return Some(pick_view_vector(yaw, pitch));
            }
            return Some(self.vivecraft_controller(settings, 0)?.1);
        }
        // A mob the rider steers (a pig or strider with its stick: Starling's driven mount),
        // toward 0.3 m ahead of the controller holding the stick (the other one if the main
        // hand doesn't).
        let mob = mob.filter(|_| self.driven_mount().is_some_and(|d| d.id == id))?;
        let stick_in_main = self
            .inventory
            .get(self.selected)
            .and_then(Option::as_ref)
            .is_some_and(|s| {
                matches!(
                    &*s.item,
                    "minecraft:carrot_on_a_stick" | "minecraft:warped_fungus_on_a_stick"
                )
            });
        let (from, dir) = self.vivecraft_controller(settings, if stick_in_main { 0 } else { 1 })?;
        let d = [
            from[0] + dir[0] * 0.3 - mob.position.x,
            from[1] + dir[1] * 0.3 - mob.position.y,
            from[2] + dir[2] * 0.3 - mob.position.z,
        ];
        Some(d)
    }

    /// `VRPlayer.doPermanantLookOverride(player, vrdata_world_pre)`: the player's yaw and pitch,
    /// turned the short way from the game's. None off the headset's world view, or while
    /// riding with no steering (Vivecraft leaves the look as it was).
    pub(in crate::game) fn vivecraft_permanent_look(&self) -> Option<(f32, f32)> {
        if !self.vivecraft_in_world() {
            return None;
        }
        let settings = mod_vivecraft::settings::shared().clone();
        let p = self.player.as_ref()?;
        let controller_look = |c: usize| {
            self.vivecraft_controller(&settings, c)
                .and_then(|(_, dir)| look_of(dir))
        };
        let look = if self.riding.is_some() {
            self.vivecraft_steering(&settings).and_then(look_of)
        } else if self
            .player_blocking(None, "minecraft:player_attack", false)
            .is_some()
        {
            // The shield's hand points the block.
            let off = self.using.is_some_and(|(slot, _)| slot == shield::OFFHAND_SLOT);
            controller_look(usize::from(off))
        } else if (p.sprinting && self.keys.held(Mapping::Jump))
            || p.fall_flying
            || (p.swimming && p.applied_input[1] > 0.0)
        {
            if settings.vr_free_move_mode == FreeMove::Controller {
                controller_look(1)
            } else {
                horizon_xr::head_look()
            }
        } else {
            // Look at the crosshair, "most compatible with mods"; the HMD only if none.
            let eye = self.eye_position();
            match (eye, self.vivecraft_cross_vec()) {
                (Some(eye), Some(cross)) => {
                    look_of(std::array::from_fn(|i| cross[i] - eye[i]))
                }
                _ => horizon_xr::head_look(),
            }
        }?;
        Some((near(self.yaw, look.0), look.1))
    }

    /// The `look` mixin (`interaction_rotation`, the look the server hears and a placement
    /// acts with): the bow's aim while an arrow is notched, else the permanent look override.
    pub(in crate::game) fn vivecraft_look(&self) -> Option<(f32, f32)> {
        self.vivecraft_aim_fix_look()
            .or_else(|| self.vivecraft_bow_look())
            .or_else(|| self.vivecraft_permanent_look())
            .or_else(|| {
                // Riding with no steering: the look stays as it was.
                (self.vivecraft_in_world() && self.riding.is_some()).then_some((self.yaw, self.pitch))
            })
    }

    /// `AimFixHandler` on single player's integrated server (a Vivecraft server, network.rs's
    /// loopback): while it handles a VR player's use, placement or dig (`UseItem`, `UseItemOn`,
    /// `PlayerAction`), the player looks along controller 0's direction
    /// (`getControllerDir(0)`: `xRot = asin(-y)`, `yRot = atan2(-x, z)`). In single player the
    /// use acts in the window's game, which reads `interaction_rotation` for a placement's
    /// facing; so that look is controller 0's there. Guess: the position and eye height it also
    /// moves to the controller (0) are left: the game's pick is already the controller's ray.
    fn vivecraft_aim_fix_look(&self) -> Option<(f32, f32)> {
        if self.remote.is_some()
            || !self.vivecraft_in_world()
            || !super::fnr_vivecraft_network::vivecraft_local_host_vive()
        {
            return None;
        }
        let settings = mod_vivecraft::settings::shared().clone();
        let (_, dir) = self.vivecraft_controller(&settings, 0)?;
        let (yaw, pitch) = look_of(dir)?;
        Some((near(self.yaw, yaw), pitch))
    }

    /// The `face` mixin (`pad_look`'s start): in a world on the headset the player faces
    /// Vivecraft's permanent look override each frame instead of where the head looks. True
    /// when it did (the rest of `pad_look` is skipped).
    pub(in crate::game) fn vivecraft_face_look(&mut self) -> bool {
        if self.pad_in_menu() || !self.vivecraft_in_world() {
            return false;
        }
        if let Some((yaw, pitch)) = self.vivecraft_permanent_look() {
            let turn = yaw - self.yaw;
            if turn != 0.0 || pitch != self.pitch {
                self.turn_player(f64::from(turn / 0.15), f64::from((pitch - self.pitch) / 0.15));
            }
        }
        true
    }

    /// The `move` mixin (`mod_movement_keys`' value): `VivecraftMovementInput.tick` on the
    /// free-move stick, and where `moveRelative` walks it.
    pub(in crate::game) fn vivecraft_movement_keys(
        &self,
        mut keys: horizon_client::sprint::Keys,
    ) -> horizon_client::sprint::Keys {
        let mut walk = WALK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *walk = None;
        // `shiftKeyDown = (sneakTracker.sneakCounter > 0 || sneakTracker.sneakOverride ||
        // keyShift.isDown()) && mc.screen == null`: the physical crouch (last tick's trackers,
        // as Vivecraft's input reads them) sneaks whatever the sneak key's state, so walking
        // crouched stays crouched. (body.rs also holds the key, for code reading the mapping.)
        if super::fnr_vivecraft_body::vivecraft_tracker_sneak()
            && self.screen == Screen::Playing
            && !self.dialog_open()
            && self.player.is_some()
        {
            keys.shift = true;
        }
        let settings = mod_vivecraft::settings::shared().clone();
        // Seated play walks with the keys only (`!vrSettings.seated`).
        if settings.seated || !self.vivecraft_in_world() {
            if AUTO_SPRINT_ACTIVE.swap(false, Ordering::Relaxed) {
                keys.sprint = false;
                keys.sprint_suppressed = true;
            }
            return keys;
        }
        let buttons = mcvr::buttons();
        // `keyFreeMoveStrafe`: the off hand's stick (Vivecraft controller 1).
        let raw = buttons.stick[button_hand(&settings, 1)];
        let [x, y] = horizon_client::gamepad::radial(raw, STICK_DEADZONE);
        let moving = buttons.ingame && (x != 0.0 || y != 0.0);
        // `keyTeleportFallback`: on the teleport button, the main hand's B (Y reversed), as
        // the user asked (oculus_defaults.json has it as the left trigger's `pull`, which is
        // the use key here), its action enabled only while teleport is not
        // (`VRPlayer.updateTeleportKeys`). Guess: a button's analog value is 1 while held (so
        // with `analogMovement` and `autoSprint` it walks at full speed and sprints).
        let fallback = if buttons.ingame
            && !moving
            && buttons.secondary[button_hand(&settings, 0)]
            && !self.vivecraft_teleport_enabled()
        {
            1.0
        } else {
            0.0
        };
        // `[forwardImpulse, leftImpulse]`, the value auto-sprint reads and whether it does
        // (`flag1`): the stick; else analog, the button's value past a 0.05 deadzone
        // (`Utils.applyDeadzone`); else digital, `keyTeleportFallback.isDown()` (past 0.5)
        // as the forward key, with no auto-sprint.
        let input = if moving {
            Some(if settings.analog_movement {
                (y, -x, y, true)
            } else {
                (digital(y), digital(-x), y, true)
            })
        } else if fallback > 0.0 {
            if settings.analog_movement {
                let forward = apply_deadzone(fallback, 0.05);
                (forward != 0.0).then_some((forward, 0.0, fallback, true))
            } else {
                (fallback > 0.5).then_some((1.0, 0.0, 0.0, false))
            }
        } else {
            None
        };
        let mut f = 0.0;
        if let Some((mut forward, left, value, sprints)) = input {
            f = value;
            if settings.auto_sprint && sprints {
                if f >= settings.auto_sprint_threshold {
                    // `player.setSprinting(true)`: the sprint key, which the game's own
                    // sprint checks then start.
                    keys.sprint = true;
                    keys.sprint_suppressed = false;
                    AUTO_SPRINT_ACTIVE.store(true, Ordering::Relaxed);
                    forward = 1.0;
                } else if forward > 0.0 && settings.analog_movement {
                    forward /= settings.auto_sprint_threshold;
                }
            }
            // `moveRelative`: the yaw the walk goes along (none: the player's, run-in-place).
            let jumping = super::fnr_vivecraft_body::vivecraft_climb_state().1;
            let yaw = if jumping {
                horizon_xr::head_look().map(|l| l.0)
            } else {
                match settings.vr_free_move_mode {
                    FreeMove::Controller => self
                        .vivecraft_controller(&settings, 1)
                        .and_then(|(_, dir)| look_of(dir))
                        .map(|l| l.0)
                        .or_else(|| horizon_xr::head_look().map(|l| l.0)),
                    FreeMove::Hmd => horizon_xr::head_look().map(|l| l.0),
                    FreeMove::RunInPlace => None,
                    // `yRot(180 + worldRotation)`: along the room's -z, the VR layer's yaw.
                    FreeMove::Room => Some(mcvr::room_poses().yaw),
                }
            };
            let impulses = [left, forward];
            // A passenger's keys steer the vehicle as they are (the look override turns it).
            let yaw = yaw.filter(|_| self.riding.is_none());
            // The keys the game and the server read: `up = forwardImpulse > 0` and so on,
            // in the frame of the player's yaw now (the walk's yaw goes on the body later).
            let seen = yaw.map_or(impulses, |yaw| turn_input(impulses, yaw - self.yaw));
            let server_keys_only = keys.analog.is_none()
                && (keys.forward || keys.backward || keys.left || keys.right);
            let mut out = horizon_client::sprint::Keys {
                forward: false,
                backward: false,
                left: false,
                right: false,
                analog: None,
                ..keys
            };
            if server_keys_only {
                // A server's anticheat that takes keys only (`update_stick_mode`): the eight
                // directions, as the game's own stick there.
                out = out.with_stick(Some(seen));
                out.analog = None;
            } else {
                out.forward = impulses[1] > 0.0;
                out.backward = impulses[1] < 0.0;
                out.left = impulses[0] > 0.0;
                out.right = impulses[0] < 0.0;
                out.analog = Some(impulses);
                *walk = Some((yaw, impulses));
            }
            keys = out;
        }
        if AUTO_SPRINT_ACTIVE.load(Ordering::Relaxed) && f < settings.auto_sprint_threshold {
            // `player.setSprinting(false)`.
            AUTO_SPRINT_ACTIVE.store(false, Ordering::Relaxed);
            keys.sprint = false;
            keys.sprint_suppressed = true;
        }
        keys
    }

    /// From the `tick` mixin, after the trackers and just before the player moves:
    /// `moveRelative`'s yaw, flying/swimming pitch and `doDrag`, and `walkUpBlocks`.
    pub(in crate::game) fn vivecraft_movement_tick(&mut self) {
        let settings = mod_vivecraft::settings::shared().clone();
        let in_world = self.player.is_some() && horizon_xr::head_look().is_some();
        let walk_up = in_world && settings.walk_up_blocks;
        self.vivecraft_walk_up_blocks(walk_up);
        let walk = WALK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .filter(|_| in_world && !settings.seated);
        let pitch = walk.and_then(|_| {
            // The pitch the walk tilts by while flying or swimming: the walk's controller's,
            // or the HMD's (`xRot(getPitch())`), degrees up.
            if settings.vr_free_move_mode == FreeMove::Controller {
                self.vivecraft_controller(&settings, 1)
                    .and_then(|(_, d)| look_of(d))
                    .map(|l| -l.1)
            } else {
                horizon_xr::head_look().map(|l| -l.1)
            }
        });
        let riding = self.riding.is_some();
        let Some(p) = self.player.as_mut() else {
            return;
        };
        // `if (walkUpBlocks) options.autoJump = false`.
        if walk_up {
            p.auto_jump_enabled = false;
        }
        if riding || !in_world {
            return;
        }
        if let Some((Some(yaw), _)) = walk {
            p.yaw = yaw;
        }
        let amount = walk_amount(p);
        // `moveRelative` while flying or swimming: the walk tilts by the pitch, and flying it
        // goes up 5 times as fast. Guess: added as a change of the velocity the travel then
        // adds the flat walk to, with last tick's input (as body.rs's run-in-place).
        if let (Some(_), Some(pitch)) = (walk, pitch)
            && (p.flying || p.swimming)
        {
            let [l, f] = p.applied_input;
            let length = l.hypot(f);
            if length >= 1e-4 {
                let scale = amount / length.max(1.0);
                let (s, c) = pitch.to_radians().sin_cos();
                let flat = input_vector(p.applied_input, amount, p.yaw);
                // Already scaled to the amount (well under 1 long): only turned here.
                let tilted = input_vector([l * scale, f * scale * c], 1.0, p.yaw);
                let up = f64::from(f * scale * s) * if p.flying { 5.0 } else { 1.0 };
                p.velocity = p.velocity.add_vector(Vec3::new(
                    tilted[0] - flat[0],
                    up,
                    tilted[1] - flat[1],
                ));
            }
        }
        // `doDrag` with `inertiaFactor` (NORMAL leaves the walk as vanilla's): what `moveRelative`
        // adds is scaled by the factor, and the velocity on x and z by `1 / (f + factor (1 - f))`.
        // Guess: the friction is an ordinary block's on the ground (0.6 * 0.91), the input last
        // tick's.
        let factor = f64::from(settings.inertia_factor.factor());
        if factor != 1.0 && !p.flying && !p.fall_flying && !p.fluids.was_touching_water {
            let f = if p.ground.on_ground { 0.6 * 0.91 } else { 0.91 };
            let drag = 1.0 / (f + factor * (1.0 - f));
            let add = input_vector(p.applied_input, amount, p.yaw);
            p.velocity = Vec3::new(
                drag * p.velocity.x + (drag * factor - 1.0) * add[0],
                p.velocity.y,
                drag * p.velocity.z + (drag * factor - 1.0) * add[1],
            );
        }
    }

    /// `maxUpStep = getMuhJumpFactor() == 1.0F ? 1.0F : 0.6F` with `walkUpBlocks`, else 0.6:
    /// Starling's collision steps by the player's `step_height` attribute, so a modifier of the
    /// mod's own lifts it to 1 while on. Set again each tick (the server's attribute updates
    /// replace the modifiers). Guess: +0.4 on the attribute's 0.6; the stuck multiplier part
    /// (`moveMulIn`, cobwebs and the like) of the jump factor is left out.
    fn vivecraft_walk_up_blocks(&mut self, on: bool) {
        let jump_factor = self.player.as_ref().map_or(1.0, |p| {
            horizon_client::motion::block_jump_factor_at(
                &self.world,
                &self.motion.blocks,
                &self.loop_context,
                p.position,
                p.ground.supporting_block,
            )
        });
        let Some(p) = self.player.as_mut() else {
            return;
        };
        let present = on && jump_factor == 1.0;
        if let Err(e) = p.set_modifier(
            "minecraft:step_height",
            "vivecraft:walk_up_blocks",
            0.4,
            "add_value",
            present,
        ) {
            log::warn!("Starling VR: walk up blocks: {e}");
        }
    }

    /// The `pad` mixin (`poll_pads`' controller state), in a world on the headset.
    ///
    /// Starling's layout (the user's): the off hand's trigger is the use key (`key.use`, held it
    /// repeats as vanilla's) instead of Vivecraft's teleport, which moves to B (teleport.rs);
    /// the radial menu moves from B to A (radial.rs). The VR layer already puts the left
    /// trigger on the pad's use trigger with a VR mod; here it is let go while the off hand's
    /// trigger is someone else's: Vivecraft's radial menu or keyboard, InteractTracker's
    /// `keyVRInteract` on that hand (priority over the in-game set) or the Climb Claws grab.
    ///
    /// With `reverseHands` (`oculus_defaults_reversed.json`, mirrored the same way): the right
    /// stick walks and its click jumps, the left stick's click sneaks, the left trigger attacks,
    /// the right trigger uses, A opens the inventory, X the radial menu and Y teleports. The
    /// grips stay (left back, right on). The pause (`ingameMenuButton`) is on B: the VR layer
    /// puts its pause there itself (`ext::Layout::reverse_hands`, from xr.rs), as it turns with
    /// the left stick, so the state's Start is kept. Guess: the menu button pauses too.
    pub(in crate::game) fn vivecraft_reversed_pad(&self, state: PadState) -> PadState {
        let settings = mod_vivecraft::settings::shared().clone();
        let buttons = mcvr::buttons();
        if !buttons.ingame || horizon_xr::head_look().is_none() {
            return state;
        }
        // Vivecraft controller `c`'s trigger is someone else's (radial menu, interact, claws).
        let taken = |c: usize| {
            mcvr::radial_quad().is_some()
                || super::fnr_vivecraft_view::vivecraft_physical_keyboard_shown()
                || super::fnr_vivecraft_hands::vivecraft_interact_owns(c)
                || super::fnr_vivecraft_body::vivecraft_climbey_grab_owns(c)
        };
        // mcvr's buttons: [right, left]; the off hand's (controller 1) trigger is the use key.
        let use_trigger = buttons.trigger[button_hand(&settings, 1)] && !taken(1);
        let mut out = state;
        if !settings.reverse_hands {
            // triggers: [use, attack]; the attack (the right trigger) as the VR layer has it.
            out.triggers[0] = if use_trigger { 1.0 } else { 0.0 };
            return out;
        }
        out.left = buttons.stick[0];
        out.right = [0.0, 0.0];
        out.triggers = [
            if use_trigger { 1.0 } else { 0.0 },
            if buttons.trigger[1] && !taken(0) { 1.0 } else { 0.0 },
        ];
        out.set(Button::South, buttons.stick_click[0]);
        out.set(Button::RightStick, buttons.stick_click[1]);
        out.set(Button::North, buttons.primary[0]);
        // Start: B (or the menu button), from the VR layer, as it is.
        out
    }

    /// `VRPlayer.getRightClickLookOverride(player, c)` for the item in `hand` (`NetworkHelper
    /// .overrideLook` before `MultiPlayerGameMode.useItem` and `releaseUsingItem`): a snowball,
    /// an egg, a spawn egg, a potion (any: `PotionItem` takes in the splash and lingering ones),
    /// a bow or a charged crossbow goes along the hand's controller (`vrdata_world_pre
    /// .getController(c).getDirection()`), or the bow's aim while an arrow is notched. None for
    /// any other item: Vivecraft's look is then the crosshair's (`crossVec`), the permanent look
    /// the player already faces. Ender pearls and tridents are not on Vivecraft's list, so they
    /// go that way too. Guess: the bucket's case (`interactTracker.bukkit[c]`: toward the
    /// controller held in water) is left out, as Starling's bucket aims its own ray.
    pub(in crate::game) fn vivecraft_right_click_look(&self, offhand: bool) -> Option<(f32, f32)> {
        if !self.vivecraft_in_world() {
            return None;
        }
        let settings = mod_vivecraft::settings::shared().clone();
        let stack = if offhand {
            self.offhand.as_ref()
        } else {
            self.inventory.get(self.selected).and_then(Option::as_ref)
        }?;
        let id = &*stack.item;
        let listed = matches!(
            id,
            "minecraft:snowball"
                | "minecraft:egg"
                | "minecraft:blue_egg"
                | "minecraft:brown_egg"
                | "minecraft:potion"
                | "minecraft:splash_potion"
                | "minecraft:lingering_potion"
                | "minecraft:bow"
        ) || id.ends_with("_spawn_egg")
            || (id == "minecraft:crossbow" && stack.data().is_some_and(|d| !d.charged.is_empty()));
        if !listed {
            return None;
        }
        // `bowTracker.isNotched()`: the aim vector, reversed.
        if let Some(look) = self.vivecraft_bow_look() {
            return Some(look);
        }
        let (_, dir) = self.vivecraft_controller(&settings, usize::from(offhand))?;
        let (yaw, pitch) = look_of(dir)?;
        Some((near(self.yaw, yaw), pitch))
    }
}

/// What `moveRelative` is given (`getFrictionInfluencedSpeed`, `getFlyingSpeed`, or 0.02 in a
/// fluid), as body.rs's run-in-place guesses it.
fn walk_amount(p: &PlayerMotion) -> f32 {
    if p.fluids.was_touching_water || p.is_in_lava() {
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
    }
}
