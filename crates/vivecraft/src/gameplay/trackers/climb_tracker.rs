//! `ClimbTracker`: grabbing ladders and vines with a hand and pulling the player along (and,
//! with Climb Claws on a server that allows them, any allowed block, with the grab button).

use std::collections::HashSet;

use glam::{IVec3, Vec3};

use super::teleport_tracker::{Aabb, Direction, VRData, block_pos, mc_normalize, room_to_world_pos, y_rot};
use crate::settings::VRSettings;

/// What a block is, as far as climbing goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClimbBlock {
    /// A `LadderBlock` and its `FACING`.
    Ladder(Direction),
    /// A `VineBlock` and its `NORTH`, `EAST`, `SOUTH`, `WEST` properties.
    Vine { north: bool, east: bool, south: bool, west: bool },
    Other,
}

impl ClimbBlock {
    fn is_ladder_or_vine(self) -> bool {
        matches!(self, Self::Ladder(_) | Self::Vine { .. })
    }
}

/// An `ItemStack`, as `isClaws` and `JumpTracker.isBoots` look at it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ItemInfo<'a> {
    /// `isEmpty()`.
    pub empty: bool,
    /// `hasCustomHoverName()`.
    pub has_custom_hover_name: bool,
    /// The item's id, such as `minecraft:shears`.
    pub item_id: &'a str,
    /// `hasTag() && getTag().getBoolean("Unbreakable")`.
    pub unbreakable: bool,
    /// The hover name's key when it is a `TranslatableComponent`.
    pub hover_name_key: Option<&'a str>,
    /// `getHoverName().getString()`.
    pub hover_name: &'a str,
}

/// `java.util.Random`'s generator, for `rand.nextInt(20)` to draw what Vivecraft's does from
/// the same seed.
#[derive(Clone, Debug)]
pub struct JavaRandom {
    seed: i64,
}

impl JavaRandom {
    const MULTIPLIER: i64 = 0x5DEECE66D;
    const MASK: i64 = (1 << 48) - 1;

    /// `new Random(seed)`.
    pub fn new(seed: i64) -> Self {
        Self { seed: (seed ^ Self::MULTIPLIER) & Self::MASK }
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(Self::MULTIPLIER).wrapping_add(0xB)) & Self::MASK;
        (self.seed >> (48 - bits)) as i32
    }

    /// `nextInt()`.
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    /// `nextInt(bound)`.
    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        if bound & -bound == bound {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }
}

/// What `ClimbTracker` reads of the game and does to it. A controller index is 0 for the right
/// hand (`ControllerType.RIGHT`), 1 for the left.
pub trait ClimbWorld {
    /// `p != null && p.isAlive()`.
    fn player_alive(&self) -> bool;
    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    /// `vrPlayer.getFreeMove()`.
    fn free_move(&self) -> bool;
    fn is_passenger(&self) -> bool;
    /// `player.zza` (forward input).
    fn zza(&self) -> f32;
    /// `player.xxa` (strafe input).
    fn xxa(&self) -> f32;
    /// `NetworkHelper.serverAllowsClimbey`.
    fn server_allows_climbey(&self) -> bool;
    /// `player.isClimbeyClimbEquipped()`: Climb Claws (`ClimbTracker::is_claws`) in a hand.
    fn climbey_climb_equipped(&self) -> bool;
    /// `player.isClimbeyJumpEquipped()`: Jump Boots (`JumpTracker::is_boots`) worn.
    fn climbey_jump_equipped(&self) -> bool;
    fn on_ground(&self) -> bool;
    fn set_on_ground(&mut self, on_ground: bool);
    /// `getAbilities().flying`.
    fn flying(&self) -> bool;
    /// `mc.vr.getInputAction(keyClimbeyGrab).setEnabled(controller, enabled)`.
    fn set_climbey_grab_enabled(&mut self, controller: usize, enabled: bool);
    /// `keyClimbeyGrab.isDown(controller)`.
    fn climbey_grab_down(&self, controller: usize) -> bool;
    /// `keyClimbeyGrab.unpressKey(controller)`.
    fn unpress_climbey_grab(&mut self, controller: usize);
    /// `keyClimbeyJump.isDown()`.
    fn climbey_jump_down(&self) -> bool;
    /// `mc.vr.triggerHapticPulse(controller, micros)`.
    fn trigger_haptic_pulse(&mut self, controller: usize, micros: i32);
    fn set_no_gravity(&mut self, no_gravity: bool);
    /// The block at a position.
    fn climb_block(&self, pos: IVec3) -> ClimbBlock;
    /// `getCollisionShape(level, pos)`: `None` when empty, else `bounds()`, in the block's own
    /// coordinates (0..1).
    fn collision_bounds(&self, pos: IVec3) -> Option<Aabb>;
    /// `getBlockState(pos).canOcclude()`.
    fn can_occlude(&self, pos: IVec3) -> bool;
    /// The block's id, for the server's block list (`allowed`).
    fn block_id(&self, pos: IVec3) -> String;
    /// `player.position()`.
    fn position(&self) -> Vec3;
    /// `player.setPos(x, y, z)`: moves the bounding box too.
    fn set_pos(&mut self, pos: Vec3);
    /// `player.xOld`, `yOld`, `zOld` = pos.
    fn set_old_pos(&mut self, pos: Vec3);
    fn bounding_box(&self) -> Aabb;
    /// `level.noCollision(player, aabb)`.
    fn no_collision(&self, aabb: &Aabb) -> bool;
    fn delta_movement(&self) -> Vec3;
    fn set_delta_movement(&mut self, v: Vec3);
    /// `player.fallDistance = d`.
    fn set_fall_distance(&mut self, d: f32);
    fn cause_food_exhaustion(&mut self, amount: f32);
    /// `player.stepSound(blockPos, soundPos)`.
    fn step_sound(&mut self, block: IVec3, pos: Vec3);
    /// `vrPlayer.blockDust(x, y, z, count, blockPos, blockState(at blockPos), scale, velocity)`.
    fn block_dust(&mut self, pos: Vec3, count: i32, block: IVec3, scale: f32, velocity: f32);
    /// `mc.isLocalServer()`.
    fn is_local_server(&self) -> bool;
    /// The integrated server's `ServerPlayer` for this player: `fallDistance = 0`.
    fn reset_server_player_fall_distance(&mut self);
    /// Sends the `CLIMBING` Vivecraft packet (if connected).
    fn send_climbing_packet(&mut self);
    /// `mc.vr.controllerHistory[c].netMovement(seconds)`, in the room.
    fn controller_net_movement(&self, c: usize, seconds: f64) -> Vec3;
    /// `mc.vr.controllerHistory[c].averageSpeed(seconds)`.
    fn controller_average_speed(&self, c: usize, seconds: f64) -> f64;
    /// `player.getEffect(MobEffects.JUMP).getAmplifier()`, `None` without the effect.
    fn jump_effect_amplifier(&self) -> Option<i32>;
    /// `vrPlayer.snapRoomOriginToPlayerEntity(player, reset, instant)`.
    fn snap_room_origin_to_player_entity(&mut self, reset: bool, instant: bool);
}

/// Which of the tracker's face boxes (`northbb`, `southBB`...) a ladder or vine offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Face {
    North,
    South,
    West,
    East,
    Up,
}

impl Face {
    fn aabb(self) -> Aabb {
        let b = |a: [f32; 3], c: [f32; 3]| Aabb::new(Vec3::from(a), Vec3::from(c));
        match self {
            Self::North => b([0.1, 0.0, 0.9], [0.9, 1.0, 1.1]),
            Self::South => b([0.1, 0.0, -0.1], [0.9, 1.0, 0.1]),
            Self::West => b([0.9, 0.0, 0.1], [1.1, 1.0, 0.9]),
            Self::East => b([-0.1, 0.0, 0.1], [0.1, 1.0, 0.9]),
            Self::Up => b([0.0, 0.9, 0.0], [1.0, 1.1, 1.0]),
        }
    }
}

/// `ClimbTracker`.
#[derive(Clone, Debug)]
pub struct ClimbTracker {
    latched: [bool; 2],
    wasinblock: [bool; 2],
    wasbutton: [bool; 2],
    waslatched: [bool; 2],
    /// `blocklist`: the server's block ids.
    pub blocklist: HashSet<String>,
    /// 0 every block, 1 only `blocklist`'s, 2 all but `blocklist`'s.
    pub serverblockmode: i8,
    gravity_override: bool,
    pub force_activate: bool,
    pub latch_start: [Vec3; 2],
    pub latch_start_room: [Vec3; 2],
    pub latch_start_body: [Vec3; 2],
    pub latch_start_controller: i32,
    wantjump: bool,
    box_: [Option<Aabb>; 2],
    latchbox: [Option<Aabb>; 2],
    inblock: [bool; 2],
    meta: [i32; 2],
    rand: JavaRandom,
    unsetflag: bool,
}

impl Default for ClimbTracker {
    fn default() -> Self {
        // `new Random()` seeds from the clock.
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as i64);
        Self::new(seed)
    }
}

impl ClimbTracker {
    /// `ClimbTracker(mc)`, its `Random` seeded with `seed`.
    pub fn new(seed: i64) -> Self {
        Self {
            latched: [false; 2],
            wasinblock: [false; 2],
            wasbutton: [false; 2],
            waslatched: [false; 2],
            blocklist: HashSet::new(),
            serverblockmode: 0,
            gravity_override: false,
            force_activate: false,
            latch_start: [Vec3::ZERO; 2],
            latch_start_room: [Vec3::ZERO; 2],
            latch_start_body: [Vec3::ZERO; 2],
            latch_start_controller: -1,
            wantjump: false,
            box_: [None; 2],
            latchbox: [None; 2],
            inblock: [false; 2],
            meta: [0; 2],
            rand: JavaRandom::new(seed),
            unsetflag: false,
        }
    }

    /// `isGrabbingLadder()`.
    pub fn is_grabbing_ladder(&self) -> bool {
        self.latched[0] || self.latched[1]
    }

    /// `wasGrabbingLadder()`: Vivecraft reads `waslatched[0] || latched[1]`; kept.
    pub fn was_grabbing_ladder(&self) -> bool {
        self.waslatched[0] || self.latched[1]
    }

    /// `isGrabbingLadder(controller)`.
    pub fn is_grabbing_ladder_with(&self, controller: usize) -> bool {
        self.latched[controller]
    }

    /// `wasGrabbingLadder(controller)`.
    pub fn was_grabbing_ladder_with(&self, controller: usize) -> bool {
        self.waslatched[controller]
    }

    /// `isClaws(item)`: unbreakable shears named Climb Claws.
    pub fn is_claws(i: &ItemInfo) -> bool {
        if i.empty {
            false
        } else if !i.has_custom_hover_name {
            false
        } else if i.item_id != "minecraft:shears" {
            false
        } else if !i.unbreakable {
            false
        } else {
            i.hover_name_key == Some("vivecraft.item.climbclaws") || i.hover_name == "Climb Claws"
        }
    }

    /// `isActive(p)`.
    pub fn is_active(&self, w: &impl ClimbWorld, settings: &VRSettings) -> bool {
        if settings.seated {
            false
        } else if !w.free_move() && !settings.simulate_falling {
            false
        } else if !settings.realistic_climb_enabled {
            false
        } else if w.player_alive() {
            if !w.has_game_mode() {
                false
            } else if w.is_passenger() {
                false
            } else {
                self.is_climbey_climb_equipped(w) || w.zza() == 0.0 && w.xxa() == 0.0
            }
        } else {
            false
        }
    }

    /// `isClimbeyClimb()`.
    pub fn is_climbey_climb(&self, w: &impl ClimbWorld, settings: &VRSettings) -> bool {
        if !self.is_active(w, settings) { false } else { self.is_climbey_climb_equipped(w) }
    }

    /// `isClimbeyClimbEquipped()`.
    pub fn is_climbey_climb_equipped(&self, w: &impl ClimbWorld) -> bool {
        w.server_allows_climbey() && w.climbey_climb_equipped()
    }

    /// `canstand(bp, p)`: never called in Vivecraft. Java's `bounds()` throws on an empty shape;
    /// here an empty shape counts as no box.
    pub fn canstand(&self, w: &impl ClimbWorld, bp: IVec3) -> bool {
        match w.collision_bounds(bp) {
            Some(aabb) if aabb.max.y != 0.0 => {
                let blockpos = bp + IVec3::Y;
                if let Some(aabb1) = w.collision_bounds(blockpos)
                    && aabb1.max.y > 0.0
                {
                    false
                } else {
                    let blockpos1 = blockpos + IVec3::Y;
                    w.collision_bounds(blockpos1).is_none_or(|aabb2| !(aabb2.max.y > 0.0))
                }
            }
            _ => false,
        }
    }

    /// `idleTick(player)`.
    pub fn idle_tick(&mut self, w: &mut impl ClimbWorld, settings: &VRSettings) {
        if !self.is_active(w, settings) {
            self.waslatched[0] = false;
            self.waslatched[1] = false;
        }
        if self.was_grabbing_ladder() && !self.is_grabbing_ladder() {
            self.force_activate = true;
        } else if w.on_ground() || w.flying() {
            self.force_activate = false;
        }
        let climbey = self.is_climbey_climb(w, settings);
        let right = climbey && (self.is_grabbing_ladder() || self.inblock[0] || self.force_activate);
        w.set_climbey_grab_enabled(0, right);
        let left = climbey && (self.is_grabbing_ladder() || self.inblock[1] || self.force_activate);
        w.set_climbey_grab_enabled(1, left);
    }

    /// `reset(player)`.
    pub fn reset(&mut self, w: &mut impl ClimbWorld) {
        self.latch_start_controller = -1;
        self.latched[0] = false;
        self.latched[1] = false;
        w.set_no_gravity(false);
    }

    /// `doProcess(player)`: `room_pre` and `world_pre` are `vrPlayer.vrdata_room_pre` and
    /// `vrdata_world_pre`.
    pub fn do_process(
        &mut self,
        w: &mut impl ClimbWorld,
        settings: &VRSettings,
        room_pre: &VRData,
        world_pre: &VRData,
    ) {
        let mut aboolean = [false; 2];
        let mut aboolean1 = [false; 2];
        let mut avec3 = [Vec3::ZERO; 2];
        let mut flag = false;
        let mut flag1 = false;
        let mut flag2 = false;
        let mut flag3 = false;

        for i in 0..2 {
            avec3[i] = world_pre.get_controller(i).position();
            let vec3 = world_pre.get_controller(i).direction();
            self.inblock[i] = false;
            let mut blockpos = block_pos(avec3[i]);
            let mut blockstate = w.climb_block(blockpos);
            self.box_[i] = w.collision_bounds(blockpos);

            if !self.is_climbey_climb(w, settings) {
                let vec31 = world_pre.get_controller(i).position() - vec3 * 0.2;
                let aabb = Aabb::new(avec3[i], vec31);
                flag3 = true;
                let mut flag4 = blockstate.is_ladder_or_vine();

                if !flag4 {
                    let blockpos1 = block_pos(vec31);
                    let blockstate1 = w.climb_block(blockpos1);
                    if blockstate1.is_ladder_or_vine() {
                        blockpos = blockpos1;
                        blockstate = blockstate1;
                        avec3[i] = vec31;
                        match w.collision_bounds(blockpos1) {
                            None => {
                                self.box_[i] = None;
                                flag4 = false;
                            }
                            Some(b) => {
                                flag4 = true;
                                self.box_[i] = Some(b);
                            }
                        }
                    }
                }

                if flag4 {
                    let mut list: Vec<Face> = Vec::new();
                    if let ClimbBlock::Ladder(facing) = blockstate {
                        match facing {
                            Direction::Down => flag4 = false,
                            Direction::East => list.push(Face::East),
                            Direction::North => list.push(Face::North),
                            Direction::South => list.push(Face::South),
                            Direction::Up => list.push(Face::Up),
                            Direction::West => list.push(Face::West),
                        }
                    }
                    if let ClimbBlock::Vine { north, east, south, west } = blockstate {
                        flag4 = true;
                        self.box_[i] = Some(Aabb::new(Vec3::ZERO, Vec3::ONE));
                        if north && w.can_occlude(blockpos + IVec3::NEG_Z) {
                            list.push(Face::South);
                        }
                        if east && w.can_occlude(blockpos + IVec3::X) {
                            list.push(Face::West);
                        }
                        if south && w.can_occlude(blockpos + IVec3::Z) {
                            list.push(Face::North);
                        }
                        if west && w.can_occlude(blockpos + IVec3::NEG_X) {
                            list.push(Face::East);
                        }
                    }
                    self.inblock[i] = false;
                    if flag4 {
                        for face in list {
                            if aabb.intersects(&face.aabb().move_by(blockpos.as_vec3())) {
                                self.inblock[i] = true;
                                match face {
                                    Face::North => self.meta[i] = 2,
                                    Face::South => self.meta[i] = 3,
                                    Face::East => self.meta[i] = 5,
                                    Face::West => self.meta[i] = 4,
                                    Face::Up => {}
                                }
                                break;
                            }
                        }
                    }
                } else {
                    let d9 = (self.latch_start[i] - avec3[i]).length();
                    if d9 > 0.5 {
                        self.inblock[i] = false;
                    } else {
                        let blockstate2 = w.climb_block(block_pos(self.latch_start[i]));
                        // `wasinblock && ladder || vine`: Java's precedence, kept.
                        self.inblock[i] = self.wasinblock[i] && matches!(blockstate2, ClimbBlock::Ladder(_))
                            || matches!(blockstate2, ClimbBlock::Vine { .. });
                    }
                }
                aboolean[i] = self.inblock[i];
                aboolean1[i] = self.inblock[i];
            } else {
                if w.on_ground() {
                    w.set_on_ground(!self.latched[0] && !self.latched[1]);
                }
                aboolean[i] = w.climbey_grab_down(i);
                self.inblock[i] = self.box_[i].is_some_and(|b| b.move_by(blockpos.as_vec3()).contains(avec3[i]));
                if !self.inblock[i] {
                    let d7 = (self.latch_start[i] - avec3[i]).length();
                    if d7 > 0.5 {
                        aboolean[i] = false;
                    }
                }
                aboolean1[i] = self.allowed(&w.block_id(blockpos));
            }

            self.waslatched[i] = self.latched[i];

            if !aboolean[i] && self.latched[i] {
                self.latched[i] = false;
                w.unpress_climbey_grab(i);
                flag2 = true;
            }

            if !self.latched[i] && !flag && aboolean1[i] {
                if !self.wasinblock[i] && self.inblock[i] {
                    w.trigger_haptic_pulse(i, 750);
                }
                if !self.wasinblock[i] && self.inblock[i] && aboolean[i]
                    || !self.wasbutton[i] && aboolean[i] && self.inblock[i]
                {
                    flag1 = true;
                    self.wantjump = false;
                    self.latch_start[i] = avec3[i];
                    self.latch_start_room[i] = room_pre.get_controller(i).position();
                    self.latch_start_body[i] = w.position();
                    self.latch_start_controller = i as i32;
                    self.latchbox[i] = self.box_[i];
                    self.latched[i] = true;
                    if i == 0 {
                        self.latched[1] = false;
                        flag = true;
                    } else {
                        self.latched[0] = false;
                    }
                    w.trigger_haptic_pulse(i, 2000);
                    w.step_sound(blockpos, self.latch_start[i]);
                    if !flag3 {
                        w.block_dust(self.latch_start[i], 5, blockpos, 0.1, 0.2);
                    }
                }
            }

            self.wasbutton[i] = aboolean[i];
            self.wasinblock[i] = self.inblock[i];
        }

        if !self.latched[0] && !self.latched[1] {
            for k in 0..2 {
                if self.inblock[k] && aboolean[k] && aboolean1[k] {
                    flag1 = true;
                    self.latch_start[k] = avec3[k];
                    self.latch_start_room[k] = room_pre.get_controller(k).position();
                    self.latch_start_body[k] = w.position();
                    self.latch_start_controller = k as i32;
                    self.latched[k] = true;
                    self.latchbox[k] = self.box_[k];
                    self.wantjump = false;
                    w.trigger_haptic_pulse(k, 2000);
                    let blockpos4 = block_pos(self.latch_start[k]);
                    if !flag3 {
                        w.block_dust(self.latch_start[k], 5, blockpos4, 0.1, 0.2);
                    }
                }
            }
        }

        if !self.wantjump && !flag3 {
            // `jumpTracker.isClimbeyJumpEquipped()`.
            self.wantjump = w.climbey_jump_down() && w.server_allows_climbey() && w.climbey_jump_equipped();
        }

        flag2 &= self.wantjump;

        if (self.latched[0] || self.latched[1]) && !self.gravity_override {
            self.unsetflag = true;
            w.set_no_gravity(true);
            self.gravity_override = true;
        }

        if !self.latched[0] && !self.latched[1] && self.gravity_override {
            w.set_no_gravity(false);
            self.gravity_override = false;
        }

        if !self.latched[0] && !self.latched[1] && !flag2 {
            if w.on_ground() && self.unsetflag {
                self.unsetflag = false;
                w.unpress_climbey_grab(0);
                w.unpress_climbey_grab(1);
            }
            self.latch_start_controller = -1;
            return;
        }

        // Java would throw on `latchStart[-1]` here; this stops instead.
        let Ok(c) = usize::try_from(self.latch_start_controller) else { return };

        if (self.latched[0] || self.latched[1]) && self.rand.next_int_bounded(20) == 10 {
            w.cause_food_exhaustion(0.1);
            let blockpos3 = block_pos(self.latch_start[c]);
            if !flag3 {
                w.block_dust(self.latch_start[c], 1, blockpos3, 0.1, 0.2);
            }
        }

        let vec34 = world_pre.get_controller(c).position();
        let vec35 = room_to_world_pos(self.latch_start_room[c], world_pre);
        let vec36 = vec34 - vec35;
        self.latch_start_room[c] = room_pre.get_controller(c).position();

        if self.wantjump {
            w.trigger_haptic_pulse(c, 200);
        }

        if !flag2 {
            let vec37 = self.latch_start[c];
            if flag1 {
                w.set_delta_movement(Vec3::ZERO);
            } else {
                let d = w.delta_movement();
                w.set_delta_movement(Vec3::new(d.x, 0.0, d.z));
            }
            w.set_fall_distance(0.0);
            let p = w.position();
            let (d4, d6, d8) = (p.x, p.y, p.z);
            let mut d10 = d4;
            let mut d0 = d8;
            let mut d11 = d6 - vec36.y;
            let blockpos2 = block_pos(vec37);

            if !flag3 {
                d10 = d4 - vec36.x;
                d0 = d8 - vec36.z;
            } else {
                let j = self.meta[c];
                if j != 2 && j != 3 {
                    if j == 4 || j == 5 {
                        d0 = d8 - vec36.z;
                        d10 = blockpos2.x as f32 + 0.5;
                    }
                } else {
                    d10 = d4 - vec36.x;
                    d0 = blockpos2.z as f32 + 0.5;
                }
            }

            let d12 = room_pre.get_head_pivot().y;
            let d1 = room_pre.get_controller(c).position().y;

            if !self.wantjump
                && let Some(latchbox) = self.latchbox[c]
                && d1 <= d12 / 2.0
                && self.latch_start[c].y > latchbox.max.y * 0.8 + blockpos2.y as f32
            {
                let vec32 = world_pre.hmd.direction() * 0.1f32;
                let vec33 = mc_normalize(Vec3::new(vec32.x, 0.0, vec32.z)) * 0.1;
                let top = latchbox.max.y + blockpos2.y as f32;
                let flag5 = w.no_collision(&w.bounding_box().move_by(Vec3::new(vec33.x, top - p.y, vec33.z)));
                if flag5 {
                    d10 = p.x + vec33.x;
                    d11 = top;
                    d0 = p.z + vec33.z;
                    self.latch_start_controller = -1;
                    self.latched[0] = false;
                    self.latched[1] = false;
                    self.wasinblock[0] = false;
                    self.wasinblock[1] = false;
                    w.set_no_gravity(false);
                }
            }

            let mut flag6 = false;
            for l in 0..8 {
                let mut d13 = d10;
                let mut d2 = d11;
                let mut d3 = d0;
                match l {
                    2 => d2 = d6,
                    3 => d3 = d8,
                    4 => d13 = d4,
                    5 => {
                        d13 = d4;
                        d3 = d8;
                    }
                    6 => {
                        d13 = d4;
                        d2 = d6;
                    }
                    7 => {
                        d2 = d6;
                        d3 = d8;
                    }
                    _ => {}
                }
                w.set_pos(Vec3::new(d13, d2, d3));
                let aabb1 = w.bounding_box();
                flag6 = w.no_collision(&aabb1);
                if flag6 {
                    if l > 1 {
                        w.trigger_haptic_pulse(0, 100);
                        w.trigger_haptic_pulse(1, 100);
                    }
                    break;
                }
            }

            if !flag6 {
                w.set_pos(Vec3::new(d4, d6, d8));
                w.trigger_haptic_pulse(0, 100);
                w.trigger_haptic_pulse(1, 100);
            }

            if w.is_local_server() {
                w.reset_server_player_fall_distance();
            } else {
                w.send_climbing_packet();
            }
        } else {
            self.wantjump = false;
            let mut vec38 = w.position() - vec36;
            let mut vec39 = w.controller_net_movement(c, 0.3);
            let d5 = w.controller_average_speed(c, f64::from(0.3f32));
            vec39 *= (0.66 * d5) as f32;
            let f = 0.66f32;
            if vec39.length() > f {
                vec39 *= f / vec39.length();
            }
            if let Some(amplifier) = w.jump_effect_amplifier() {
                vec39 *= (f64::from(amplifier) + 1.5) as f32;
            }
            vec39 = y_rot(vec39, world_pre.rotation_radians);
            w.set_delta_movement(vec39 * -1.0);
            w.set_old_pos(vec38);
            vec38 += w.delta_movement();
            w.set_pos(vec38);
            w.snap_room_origin_to_player_entity(false, false);
            w.cause_food_exhaustion(0.3);
        }
    }

    /// `allowed(bs)`.
    fn allowed(&self, block_id: &str) -> bool {
        match self.serverblockmode {
            0 => true,
            1 => self.blocklist.contains(block_id),
            2 => !self.blocklist.contains(block_id),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches_java() {
        // `new Random(42).nextInt()` is -1170105035 in Java.
        assert_eq!(JavaRandom::new(42).next_int(), -1170105035);
        let mut r = JavaRandom::new(7);
        for _ in 0..100 {
            assert!((0..20).contains(&r.next_int_bounded(20)));
        }
    }

    #[test]
    fn claws_need_every_mark() {
        let mut item = ItemInfo {
            has_custom_hover_name: true,
            item_id: "minecraft:shears",
            unbreakable: true,
            hover_name: "Climb Claws",
            ..ItemInfo::default()
        };
        assert!(ClimbTracker::is_claws(&item));
        item.unbreakable = false;
        assert!(!ClimbTracker::is_claws(&item));
    }

    #[test]
    fn block_list_modes() {
        let mut t = ClimbTracker::new(0);
        t.blocklist.insert("minecraft:stone".into());
        assert!(t.allowed("minecraft:dirt"));
        t.serverblockmode = 1;
        assert!(t.allowed("minecraft:stone") && !t.allowed("minecraft:dirt"));
        t.serverblockmode = 2;
        assert!(!t.allowed("minecraft:stone") && t.allowed("minecraft:dirt"));
    }
}
