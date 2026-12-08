//! `TeleportTracker`: the teleport arc (aimed with the main hand), where it lands, and the
//! teleport itself when the button is let go.
//!
//! This file also holds the few Minecraft/Vivecraft pieces the movement trackers share
//! (`VRData`, `AABB`, `BlockPos`, `Direction`, `Vec3.yRot`/`normalize`), as the other movement
//! trackers' files import them from here.

use glam::{IVec3, Quat, Vec3};

use crate::gameplay::vr_movement_style::VRMovementStyle;
use crate::settings::VRSettings;
use crate::utils::math::{DevicePose, rotation_y, rotation_z};

/// `VRData`: one frame's poses in one space (`vrdata_room_pre`, `vrdata_world_pre`,
/// `vrdata_world_render`...). In a world `VRData` the poses are in the world (scaled, turned by
/// `rotation_radians` and moved to `origin`); in the room one, `origin` is zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VRData {
    pub hmd: DevicePose,
    /// `c0`: the main (right) hand.
    pub c0: DevicePose,
    /// `c1`: the other hand.
    pub c1: DevicePose,
    pub origin: Vec3,
    pub rotation_radians: f32,
    pub world_scale: f32,
}

impl VRData {
    /// `getController(c)`: 0 or 1 (Vivecraft's 2, the camera, isn't used here).
    pub fn get_controller(&self, c: usize) -> DevicePose {
        if c == 0 { self.c0 } else { self.c1 }
    }

    /// `getHeadPivot()`: 10 cm behind and below the headset's eyes, turned with it.
    pub fn get_head_pivot(&self) -> Vec3 {
        self.hmd.position + self.hmd.custom_vector(Vec3::new(0.0, -0.1, 0.1))
    }
}

/// `VRPlayer.room_to_world_pos(pos, data)`.
pub fn room_to_world_pos(pos: Vec3, data: &VRData) -> Vec3 {
    let v = pos * data.world_scale;
    y_rot(v, data.rotation_radians) + data.origin
}

/// Minecraft's `Vec3.yRot(angle)`. Minecraft uses its sine table (`Mth.sin`); this uses the
/// exact sine.
pub fn y_rot(v: Vec3, angle: f32) -> Vec3 {
    let (s, c) = angle.sin_cos();
    Vec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s)
}

/// Minecraft's `Vec3.normalize()`: zero for a vector shorter than 1e-4.
pub fn mc_normalize(v: Vec3) -> Vec3 {
    let l = v.length();
    if l < 1.0e-4 { Vec3::ZERO } else { v / l }
}

/// `new BlockPos(vec3)`: the block a point is in.
pub fn block_pos(v: Vec3) -> IVec3 {
    v.floor().as_ivec3()
}

/// `Direction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

/// Minecraft's `AABB`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    /// `new AABB(x1, y1, z1, x2, y2, z2)` / `new AABB(a, b)`: the corners in either order.
    pub fn new(a: Vec3, b: Vec3) -> Self {
        Self { min: a.min(b), max: a.max(b) }
    }

    /// `move(x, y, z)` / `move(BlockPos)`.
    pub fn move_by(&self, d: Vec3) -> Self {
        Self { min: self.min + d, max: self.max + d }
    }

    /// `inflate(x, y, z)`.
    pub fn inflate(&self, d: Vec3) -> Self {
        Self::new(self.min - d, self.max + d)
    }

    /// `getCenter()`.
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// `intersects(other)`.
    pub fn intersects(&self, o: &Aabb) -> bool {
        self.min.x < o.max.x
            && self.max.x > o.min.x
            && self.min.y < o.max.y
            && self.max.y > o.min.y
            && self.min.z < o.max.z
            && self.max.z > o.min.z
    }

    /// `contains(vec)`: min inclusive, max exclusive.
    pub fn contains(&self, v: Vec3) -> bool {
        v.x >= self.min.x
            && v.x < self.max.x
            && v.y >= self.min.y
            && v.y < self.max.y
            && v.z >= self.min.z
            && v.z < self.max.z
    }
}

/// A `BlockHitResult` that isn't a miss.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockHit {
    /// `getLocation()`.
    pub location: Vec3,
    /// `getBlockPos()`.
    pub block_pos: IVec3,
    /// `getDirection()`: the face hit.
    pub direction: Direction,
}

/// What `TeleportTracker` reads of the game and does to it.
pub trait TeleportWorld {
    /// `mc.player != null`.
    fn has_player(&self) -> bool;
    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    fn is_alive(&self) -> bool;
    fn is_sleeping(&self) -> bool;
    /// `mc.vr.keyTeleport.isDown()`.
    fn key_teleport_down(&self) -> bool;
    /// `vrPlayer.isTeleportEnabled()`.
    fn teleport_enabled(&self) -> bool;
    /// `vrPlayer.isTeleportSupported()`: false when the server needs `/tp`.
    fn teleport_supported(&self) -> bool;
    /// `vrPlayer.getFreeMove()`.
    fn free_move(&self) -> bool;
    /// `player.input.forwardImpulse`, `player.input.leftImpulse`.
    fn input_impulse(&self) -> (f32, f32);
    fn is_passenger(&self) -> bool;
    /// `player.movementTeleportTimer` (a field Vivecraft adds to `LocalPlayer`).
    fn movement_teleport_timer(&self) -> i32;
    fn set_movement_teleport_timer(&mut self, timer: i32);
    /// `player.position()`.
    fn position(&self) -> Vec3;
    /// `player.getBoundingBox()`.
    fn bounding_box(&self) -> Aabb;
    /// `isShiftKeyDown()`.
    fn is_shift_key_down(&self) -> bool;
    /// `getAbilities().mayfly`.
    fn may_fly(&self) -> bool;
    /// `getMuhJumpFactor()`.
    fn muh_jump_factor(&self) -> f32;
    /// `getMuhSpeedFactor()`.
    fn muh_speed_factor(&self) -> f32;
    /// `NetworkHelper.serverSupportsDirectTeleport`.
    fn server_supports_direct_teleport(&self) -> bool;
    /// `mc.player.chat(message)`.
    fn chat(&mut self, message: &str);
    /// `player.teleported = true`.
    fn set_teleported(&mut self);
    /// `player.moveTo(x, y, z)`.
    fn move_to(&mut self, pos: Vec3);
    /// `player.stepSound(blockPos, soundPos)`.
    fn step_sound(&mut self, block: IVec3, pos: Vec3);
    /// `mc.swingTracker.disableSwing = ticks`.
    fn set_swing_disable(&mut self, ticks: i32);
    fn cause_food_exhaustion(&mut self, amount: f32);
    /// `mc.gameMode.hasMissTime()`.
    fn has_miss_time(&self) -> bool;
    /// `player.fallDistance = d`.
    fn set_fall_distance(&mut self, d: f32);
    /// `mc.vr.getAimRotation(c)`: the controller's aim, in the room.
    fn aim_rotation(&self, c: usize) -> Quat;
    /// `gameRenderer.getControllerRenderPos(c)`.
    fn controller_render_pos(&self, c: usize) -> Vec3;
    /// `gameRenderer.inwater`.
    fn renderer_in_water(&self) -> bool;
    /// `level.getFluidState(pos).isEmpty()`.
    fn fluid_is_empty(&self, pos: IVec3) -> bool;
    /// `level.clip(new ClipContext(from, to, COLLIDER, ANY, player))`, `None` for a miss.
    fn clip(&self, from: Vec3, to: Vec3) -> Option<BlockHit>;
    /// `level.noCollision(player, aabb)`.
    fn no_collision(&self, aabb: &Aabb) -> bool;
    /// `getBlock() instanceof LadderBlock || instanceof VineBlock`.
    fn is_ladder_or_vine(&self, pos: IVec3) -> bool;
    /// The two positions hold the same `Block`.
    fn same_block(&self, a: IVec3, b: IVec3) -> bool;
    /// `getCollisionShape(level, pos)`: `None` when empty, else `max(Direction.Axis.Y)`.
    fn collision_shape_max_y(&self, pos: IVec3) -> Option<f32>;
    /// `getBlock() == Blocks.SOUL_SAND || == Blocks.HONEY_BLOCK`.
    fn is_soul_sand_or_honey(&self, pos: IVec3) -> bool;
}

/// `TeleportTracker`.
#[derive(Clone, Debug)]
pub struct TeleportTracker {
    teleport_energy: f32,
    movement_teleport_destination: Vec3,
    /// `movementTeleportDestinationSideHit`: set, never read in Vivecraft.
    pub movement_teleport_destination_side_hit: Option<Direction>,
    pub movement_teleport_progress: f64,
    pub movement_teleport_distance: f64,
    /// `movementTeleportArc`: Java's slots start null; these start at zero.
    movement_teleport_arc: [Vec3; 50],
    pub movement_teleport_arc_steps: i32,
    pub last_teleport_arc_display_offset: f64,
    pub vr_movement_style: VRMovementStyle,
}

impl Default for TeleportTracker {
    fn default() -> Self {
        Self {
            teleport_energy: 0.0,
            movement_teleport_destination: Vec3::ZERO,
            movement_teleport_destination_side_hit: None,
            movement_teleport_progress: 0.0,
            movement_teleport_distance: 0.0,
            movement_teleport_arc: [Vec3::ZERO; 50],
            movement_teleport_arc_steps: 0,
            last_teleport_arc_display_offset: 0.0,
            vr_movement_style: VRMovementStyle::new(),
        }
    }
}

/// Java's `"" + double`: `1.0`, `12.5`, `1.0E-4`. The port's coordinates are `f32`, so this
/// writes the `f32`'s shortest form where Vivecraft writes a `double`'s.
fn java_number(v: f32) -> String {
    if v == 0.0 {
        return if v.is_sign_negative() { "-0.0".into() } else { "0.0".into() };
    }
    let a = v.abs();
    if (1.0e-3..1.0e7).contains(&a) {
        let s = format!("{v}");
        if s.contains('.') { s } else { format!("{s}.0") }
    } else {
        let s = format!("{v:e}");
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let m = if m.contains('.') { m.to_owned() } else { format!("{m}.0") };
        format!("{m}E{e}")
    }
}

/// `Quaternion.toEuler().getRoll()`, in degrees.
fn euler_roll(q: Quat) -> f32 {
    (2.0 * (q.x * q.y + q.w * q.z))
        .atan2(q.w * q.w - q.x * q.x + q.y * q.y - q.z * q.z)
        .to_degrees()
}

impl TeleportTracker {
    /// `getTeleportEnergy()`.
    pub fn get_teleport_energy(&self) -> f32 {
        self.teleport_energy
    }

    /// `isAiming()`.
    pub fn is_aiming(&self) -> bool {
        self.movement_teleport_progress > 0.0
    }

    /// `getDestination()`.
    pub fn get_destination(&self) -> Vec3 {
        self.movement_teleport_destination
    }

    /// `isActive(p)`.
    pub fn is_active(&self, w: &impl TeleportWorld) -> bool {
        if !w.has_player() {
            false
        } else if !w.has_game_mode() {
            false
        } else if !w.is_alive() {
            false
        } else {
            !w.is_sleeping()
        }
    }

    /// `reset(player)`.
    pub fn reset(&mut self) {
        self.movement_teleport_destination = Vec3::ZERO;
        self.movement_teleport_arc_steps = 0;
        self.movement_teleport_progress = 0.0;
    }

    /// `doProcess(player)`. Vivecraft's air and destination sparkles compute particle positions
    /// and spawn nothing (and its sound flags go unused): left out.
    pub fn do_process(&mut self, w: &mut impl TeleportWorld, settings: &VRSettings) {
        if self.teleport_energy < 100.0 {
            self.teleport_energy += 1.0;
        }
        let mut flag = false;
        let mut vec3: Option<Vec3> = None;
        let flag1 = w.key_teleport_down() && w.teleport_enabled();
        let (forward, left) = w.input_impulse();
        let flag2 = settings.seated && !w.free_move() && (forward != 0.0 || left != 0.0);

        if (flag1 || flag2) && !w.is_passenger() {
            let v = self.movement_teleport_destination;
            vec3 = Some(v);
            if self.vr_movement_style.teleport_on_release {
                // `if (timer == 0) { String s = startTeleportingSound; }`: does nothing; kept out.
                let timer = w.movement_teleport_timer() + 1;
                w.set_movement_teleport_timer(timer);
                if timer > 0 {
                    self.movement_teleport_progress = f64::from(timer as f32 / 1.0);
                    if self.movement_teleport_progress >= 1.0 {
                        self.movement_teleport_progress = 1.0;
                    }
                    // The air sparkles (when `v` isn't zero): nothing spawns.
                }
            } else if w.movement_teleport_timer() >= 0 && v != Vec3::ZERO {
                let timer = w.movement_teleport_timer() + 1;
                w.set_movement_teleport_timer(timer);
                let vec39 = w.position();
                let d6 = f64::from(v.distance(vec39));
                let d7 = f64::from(timer) * 1.0 / (d6 + 3.0);
                if timer > 0 {
                    self.movement_teleport_progress = d7;
                    // The destination and air sparkles: nothing spawns.
                } else {
                    self.movement_teleport_progress = 0.0;
                }
                if d7 >= 1.0 {
                    flag = true;
                }
            }
        } else {
            if self.vr_movement_style.teleport_on_release && self.movement_teleport_progress >= 1.0 {
                vec3 = Some(self.movement_teleport_destination);
                flag = true;
            }
            w.set_movement_teleport_timer(0);
            self.movement_teleport_progress = 0.0;
        }

        if let Some(v) = vec3
            && flag
            && v != Vec3::ZERO
        {
            self.movement_teleport_distance = f64::from(v.distance(w.position()));
            if !w.teleport_supported() {
                let s1 = format!("/tp {} {} {}", java_number(v.x), java_number(v.y), java_number(v.z));
                w.chat(&s1);
            } else {
                if w.server_supports_direct_teleport() {
                    w.set_teleported();
                }
                w.move_to(v);
            }
            self.do_teleport_callback(w, settings);
            w.step_sound(block_pos(v), v);
        }
    }

    /// `updateTeleportDestinations(renderer, mc, player)`: `world_render` is
    /// `vrPlayer.vrdata_world_render`.
    pub fn update_teleport_destinations(
        &mut self,
        w: &impl TeleportWorld,
        settings: &VRSettings,
        world_render: &VRData,
    ) {
        if self.vr_movement_style.arc_aiming {
            self.movement_teleport_destination = Vec3::ZERO;
            if self.movement_teleport_progress > 0.0 {
                self.update_teleport_arc(w, settings, world_render);
            }
        }
    }

    /// `updateTeleportArc(mc, player)`.
    fn update_teleport_arc(&mut self, w: &impl TeleportWorld, settings: &VRSettings, world_render: &VRData) {
        let mut vec3 = world_render.get_controller(1).position();
        let mut vec31 = world_render.get_controller(1).direction();
        let mut matrix4f = w.aim_rotation(1);
        if settings.seated {
            vec3 = w.controller_render_pos(0);
            vec31 = world_render.get_controller(0).direction();
            matrix4f = w.aim_rotation(0);
        }
        let matrix4f1 = rotation_y(world_render.rotation_radians);
        let matrix4f = matrix4f1 * matrix4f;
        let roll = euler_roll(matrix4f);
        let i = 50;
        self.movement_teleport_arc[0] = vec3;
        self.movement_teleport_arc_steps = 1;
        let f = 0.098f32;
        let matrix4f2 = rotation_z((-roll).to_radians());
        // `matrix4f3 = Utils.rotationXMatrix(-2.5132742F)`: made, never used; kept out.
        let matrix4f4 = matrix4f * matrix4f2;
        let vector31 = matrix4f4 * Vec3::Y;
        let vec32 = -vector31 * f;
        let f1 = 0.5f32;
        let mut vec33 = vec31 * f1;
        let mut vec34 = vec3;

        let mut j = self.movement_teleport_arc_steps;
        while j < i && !((j * 4) as f32 > self.teleport_energy) {
            let vec35 = vec34 + vec33;
            // Vivecraft works this out and then clips with `Fluid.ANY` either way; kept.
            let _flag = if settings.seated {
                w.renderer_in_water()
            } else {
                !w.fluid_is_empty(block_pos(vec3))
            };
            if let Some(hit) = w.clip(vec34, vec35) {
                self.movement_teleport_arc[j as usize] = hit.location;
                self.movement_teleport_arc_steps = j + 1;
                let vec36 = mc_normalize(vec34 - vec35);
                let vec37 = -vec36 * 0.02;
                self.check_and_set_teleport_destination(w, settings, vec3, &hit, vec37);
                let vec38 = w.position() - self.movement_teleport_destination;
                let d0 = f64::from(vec38.y);
                self.movement_teleport_distance = f64::from(vec38.length());
                let d1 = f64::from((vec38.x * vec38.x + vec38.z * vec38.z).sqrt());
                let mut flag1 = true;
                if w.is_shift_key_down() && d0 > 0.2 {
                    flag1 = false;
                }
                // Guess: no server overrides in this port: NetworkHelper reads
                // vrSettings.overrides, which hold these settings unless a server sets them.
                if !w.may_fly() && settings.vr_limited_survival_teleport {
                    let down = settings.vr_teleport_down_limit;
                    let up = settings.vr_teleport_up_limit;
                    let horiz = settings.vr_teleport_horiz_limit;
                    if down > 0 && d0 > f64::from(down) + 0.2 {
                        flag1 = false;
                    } else if up > 0 && -d0 > f64::from(up) * f64::from(w.muh_jump_factor()) + 0.2 {
                        flag1 = false;
                    } else if horiz > 0 && d1 > f64::from(horiz) * f64::from(w.muh_speed_factor()) + 0.2 {
                        flag1 = false;
                    }
                }
                if !flag1 {
                    self.movement_teleport_destination = Vec3::ZERO;
                    self.movement_teleport_distance = 0.0;
                }
                break;
            }
            vec34 = vec35;
            self.movement_teleport_arc[j as usize] = vec35;
            self.movement_teleport_arc_steps = j + 1;
            vec33 += vec32;
            j += 1;
        }
    }

    /// `doTeleportCallback()`.
    fn do_teleport_callback(&mut self, w: &mut impl TeleportWorld, settings: &VRSettings) {
        w.set_swing_disable(3);
        // Guess: NetworkHelper.isLimitedSurvivalTeleport(), as above.
        if settings.vr_limited_survival_teleport {
            w.cause_food_exhaustion((self.movement_teleport_distance / 16.0 * f64::from(1.2f32)) as f32);
            if w.has_miss_time() && self.vr_movement_style.arc_aiming {
                self.teleport_energy = (f64::from(self.teleport_energy) - self.movement_teleport_distance * 4.0) as f32;
            }
        }
        w.set_fall_distance(0.0);
        w.set_movement_teleport_timer(-1);
    }

    /// `checkAndSetTeleportDestination(mc, player, start, collision, reverseEpsilon)`: `start`
    /// and `reverseEpsilon` go unused, as in Vivecraft.
    fn check_and_set_teleport_destination(
        &mut self,
        w: &impl TeleportWorld,
        settings: &VRSettings,
        _start: Vec3,
        collision: &BlockHit,
        _reverse_epsilon: Vec3,
    ) -> bool {
        let blockpos = collision.block_pos;
        let player = w.position();
        let bb = w.bounding_box();
        let from_feet = |v: Vec3| v - Vec3::new(player.x, bb.min.y, player.z);

        if !w.fluid_is_empty(blockpos) {
            let vec3 = Vec3::new(collision.location.x, blockpos.y as f32, collision.location.z);
            let mut vec31 = from_feet(vec3);
            let mut aabb = bb.move_by(vec31);
            let mut flag = w.no_collision(&aabb);
            if !flag {
                // `Vec3.atBottomCenterOf(blockpos)`.
                let vec32 = blockpos.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
                vec31 = from_feet(vec32);
                aabb = bb.move_by(vec31);
                flag = w.no_collision(&aabb);
            }
            let mut f = 0.0f32;
            if settings.seated {
                f = 0.5;
            }
            if flag {
                let c = aabb.center();
                self.movement_teleport_destination = Vec3::new(c.x, aabb.min.y + f, c.z);
                self.movement_teleport_destination_side_hit = Some(collision.direction);
                return true;
            }
        } else if collision.direction != Direction::Up {
            if w.is_ladder_or_vine(blockpos) {
                let mut vec36 = blockpos.as_vec3() + Vec3::splat(0.5);
                if w.same_block(blockpos - IVec3::Y, blockpos) {
                    vec36 += Vec3::new(0.0, -1.0, 0.0);
                }
                self.movement_teleport_destination = vec36 * 1.0;
                self.movement_teleport_destination_side_hit = Some(collision.direction);
                return true;
            }
            // Guess: NetworkHelper.isLimitedSurvivalTeleport(), as above.
            if !w.may_fly() && settings.vr_limited_survival_teleport {
                return false;
            }
        }

        let mut blockpos1 = collision.block_pos - IVec3::Y;
        for _ in 0..2 {
            match w.collision_shape_max_y(blockpos1) {
                None => blockpos1 += IVec3::Y,
                Some(d2) => {
                    let vec33 = Vec3::new(collision.location.x, blockpos1.y as f32 + d2, collision.location.z);
                    let mut vec34 = from_feet(vec33);
                    let mut aabb1 = bb.move_by(vec34);
                    let mut d0 = 0.0f32;
                    if w.is_soul_sand_or_honey(blockpos1) {
                        d0 = 0.05;
                    }
                    let grow = Vec3::new(0.0, 0.125 + d0, 0.0);
                    let mut flag1 = w.no_collision(&aabb1) && !w.no_collision(&aabb1.inflate(grow));
                    if !flag1 {
                        // `Vec3.upFromBottomCenterOf(blockpos1, d2)`.
                        let vec35 = blockpos1.as_vec3() + Vec3::new(0.5, d2, 0.5);
                        vec34 = from_feet(vec35);
                        aabb1 = bb.move_by(vec34);
                        flag1 = w.no_collision(&aabb1) && !w.no_collision(&aabb1.inflate(grow));
                    }
                    if flag1 {
                        let c = aabb1.center();
                        let vec37 = Vec3::new(c.x, blockpos1.y as f32 + d2, c.z);
                        self.movement_teleport_destination = vec37 * 1.0;
                        return true;
                    }
                    blockpos1 += IVec3::Y;
                }
            }
        }
        false
    }

    /// `getInterpolatedArcPosition(progress)`.
    pub fn get_interpolated_arc_position(&self, progress: f32) -> Vec3 {
        let arc = &self.movement_teleport_arc;
        if self.movement_teleport_arc_steps != 1 && !(progress <= 0.0) {
            if progress >= 1.0 {
                arc[(self.movement_teleport_arc_steps - 1) as usize]
            } else {
                let f = progress * (self.movement_teleport_arc_steps - 1) as f32;
                let i = f.floor() as usize;
                let d = arc[i + 1] - arc[i];
                let f1 = f - i as f32;
                arc[i] + d * f1
            }
        } else {
            arc[0]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_numbers() {
        assert_eq!(java_number(12.0), "12.0");
        assert_eq!(java_number(-3.5), "-3.5");
        assert_eq!(java_number(0.0001), "1.0E-4");
        assert_eq!(java_number(0.0), "0.0");
    }

    #[test]
    fn y_rot_turns_like_minecraft() {
        // Minecraft's yRot(pi/2) takes +z to +x.
        let v = y_rot(Vec3::Z, std::f32::consts::FRAC_PI_2);
        assert!((v - Vec3::X).length() < 1e-6);
        // And matches glam's rotation about +y.
        let q = Quat::from_rotation_y(0.7) * Vec3::new(1.0, 2.0, 3.0);
        assert!((y_rot(Vec3::new(1.0, 2.0, 3.0), 0.7) - q).length() < 1e-5);
    }

    #[test]
    fn interpolated_arc_position() {
        let mut t = TeleportTracker::default();
        t.movement_teleport_arc[0] = Vec3::ZERO;
        t.movement_teleport_arc[1] = Vec3::new(2.0, 0.0, 0.0);
        t.movement_teleport_arc[2] = Vec3::new(2.0, 2.0, 0.0);
        t.movement_teleport_arc_steps = 3;
        assert_eq!(t.get_interpolated_arc_position(0.25), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(t.get_interpolated_arc_position(0.75), Vec3::new(2.0, 1.0, 0.0));
        assert_eq!(t.get_interpolated_arc_position(1.0), Vec3::new(2.0, 2.0, 0.0));
        assert_eq!(t.get_interpolated_arc_position(0.0), Vec3::ZERO);
    }

    #[test]
    fn aabb_contains_is_half_open() {
        let b = Aabb::new(Vec3::ONE, Vec3::ZERO);
        assert!(b.contains(Vec3::ZERO));
        assert!(!b.contains(Vec3::new(1.0, 0.5, 0.5)));
        assert!(b.intersects(&b.move_by(Vec3::splat(0.5))));
        assert!(!b.intersects(&b.move_by(Vec3::X)));
    }

    #[test]
    fn euler_roll_of_a_z_turn() {
        let q = Quat::from_rotation_z(30f32.to_radians());
        assert!((euler_roll(q) - 30.0).abs() < 1e-3);
    }
}
