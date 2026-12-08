//! `SwingTracker`: swinging a hand fast enough hits the mobs and blocks its weapon (or fist)
//! meets: an attack, or mining the block with a few extra ticks of digging for a hard swing.
//!
//! This file also holds `org.vivecraft.api.Vec3History`, the controllers' recent positions,
//! with the clock passed in where Java reads `Util.getMillis()`.

use std::collections::VecDeque;

use glam::{IVec3, Vec3};

use crate::gameplay::trackers::interact_tracker::{
    BlockHitResult, Direction, InteractionHand, VRData, block_pos,
};
use crate::settings::VRSettings;
use crate::settings::vr_settings::{FreeMove, WeaponCollision};

/// `Vec3History`: positions with the time each was added, the last 450.
#[derive(Clone, Debug, Default)]
pub struct Vec3History {
    data: VecDeque<(i64, Vec3)>,
}

impl Vec3History {
    const CAPACITY: usize = 450;

    /// `add(in)`: `now` is `Util.getMillis()`.
    pub fn add(&mut self, v: Vec3, now: i64) {
        self.data.push_back((now, v));
        if self.data.len() > Self::CAPACITY {
            self.data.pop_front();
        }
    }

    /// `clear`.
    pub fn clear(&mut self) {
        self.data.clear();
    }

    /// `latest`.
    pub fn latest(&self) -> Option<Vec3> {
        self.data.back().map(|e| e.1)
    }

    /// The entries no older than `seconds`, newest first (each loop's `break`).
    fn recent(&self, seconds: f64, now: i64) -> impl Iterator<Item = &(i64, Vec3)> {
        self.data
            .iter()
            .rev()
            .take_while(move |e| !((now - e.0) as f64 > seconds * 1000.0))
    }

    /// `totalMovement(seconds)`. Vivecraft sums each entry's distance from the newest one,
    /// not from the entry after it; kept.
    pub fn total_movement(&self, seconds: f64, now: i64) -> f64 {
        let mut first: Option<Vec3> = None;
        let mut d0 = 0.0;
        for e in self.recent(seconds, now) {
            match first {
                None => first = Some(e.1),
                Some(f) => d0 += f64::from(f.distance(e.1)),
            }
        }
        d0
    }

    /// `netMovement(seconds)`: newest minus oldest.
    pub fn net_movement(&self, seconds: f64, now: i64) -> Vec3 {
        let mut first: Option<Vec3> = None;
        let mut last: Option<Vec3> = None;
        for e in self.recent(seconds, now) {
            if first.is_none() {
                first = Some(e.1);
            } else {
                last = Some(e.1);
            }
        }
        match (first, last) {
            (Some(f), Some(l)) => f - l,
            _ => Vec3::ZERO,
        }
    }

    /// `averageSpeed(seconds)`: each entry's distance from the newest over its age gap,
    /// averaged (as Vivecraft does; entries with the newest's time give infinity, kept).
    pub fn average_speed(&self, seconds: f64, now: i64) -> f64 {
        let mut d0 = 0.0;
        let mut first: Option<(i64, Vec3)> = None;
        let mut j = 0;
        for e in self.recent(seconds, now) {
            match first {
                None => first = Some(*e),
                Some(f) => {
                    j += 1;
                    let d1 = 0.001 * (f.0 - e.0) as f64;
                    let d2 = f64::from((f.1 - e.1).length());
                    d0 += d2 / d1;
                }
            }
        }
        if j == 0 { d0 } else { d0 / f64::from(j) }
    }

    /// `averagePosition(seconds)`.
    pub fn average_position(&self, seconds: f64, now: i64) -> Vec3 {
        let mut v = Vec3::ZERO;
        let mut j = 0;
        for e in self.recent(seconds, now) {
            j += 1;
            v += e.1;
        }
        if j == 0 { v } else { v * (1.0 / j as f32) }
    }
}

/// The kinds of item `SwingTracker` (and `getItemFade`) tells apart (their `instanceof` and
/// `==` checks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    /// `ItemStack.isEmpty()`.
    Empty,
    Sword,
    Trident,
    /// `DiggerItem`: pickaxes, axes, shovels.
    Digger,
    /// `ArrowItem`.
    Arrow,
    Hoe,
    FishingRod,
    /// `FoodOnAStickItem`.
    FoodOnAStick,
    Shears,
    FlintAndSteel,
    Bone,
    BlazeRod,
    Bamboo,
    Torch,
    RedstoneTorch,
    Stick,
    DebugStick,
    Shield,
    /// Anything else.
    Other,
}

/// `isTool(item)`.
pub fn is_tool(item: ItemKind) -> bool {
    matches!(
        item,
        ItemKind::Digger
            | ItemKind::Arrow
            | ItemKind::Hoe
            | ItemKind::FishingRod
            | ItemKind::FoodOnAStick
            | ItemKind::Shears
            | ItemKind::Bone
            | ItemKind::BlazeRod
            | ItemKind::Bamboo
            | ItemKind::Torch
            | ItemKind::RedstoneTorch
            | ItemKind::Stick
            | ItemKind::DebugStick
            | ItemKind::FlintAndSteel
    )
}

/// What `SwingTracker` needs to know of an entity `level.getEntities` found.
#[derive(Clone, Debug, PartialEq)]
pub struct SwingEntity<E> {
    pub entity: E,
    /// `instanceof Player`.
    pub is_player: bool,
    /// `isPickable()`.
    pub is_pickable: bool,
    /// `== mc.getCameraEntity().getVehicle()`.
    pub is_camera_vehicle: bool,
}

/// What `SwingTracker` reads of a `BlockState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwingBlock {
    /// `isAir()`.
    pub is_air: bool,
    /// `getBlock() instanceof LadderBlock || instanceof VineBlock`.
    pub is_ladder_or_vine: bool,
    /// `getBlock() instanceof NoteBlock`.
    pub is_note_block: bool,
}

/// What `SwingTracker` reads of the player and the world, and what it does.
pub trait SwingGame {
    type Entity: Clone;

    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    /// `mc.player != null`.
    fn has_player(&self) -> bool;
    /// `isAlive()`.
    fn is_alive(&self) -> bool;
    /// `isSleeping()`.
    fn is_sleeping(&self) -> bool;
    /// `mc.screen != null`.
    fn has_screen(&self) -> bool;
    /// `isCreative()`.
    fn is_creative(&self) -> bool;
    /// `player.zza`: forward input.
    fn zza(&self) -> f32;
    /// `isBlocking()`.
    fn is_blocking(&self) -> bool;

    /// `player.getItemInHand(hand).getItem()`'s kind.
    fn item_kind(&self, hand: InteractionHand) -> ItemKind;
    /// `level.clip(new ClipContext(from, to, OUTLINE, NONE, player))`: `None` a miss.
    fn clip(&self, from: Vec3, to: Vec3) -> Option<BlockHitResult>;
    /// `level.getEntities(player, aabb)` (corners `a`, `b`).
    fn get_entities(&self, a: Vec3, b: Vec3) -> Vec<SwingEntity<Self::Entity>>;
    /// `level.getBlockState(pos)`.
    fn block_state(&self, pos: IVec3) -> SwingBlock;

    /// `gameMode.attack(player, entity)`.
    fn attack(&mut self, entity: &Self::Entity);
    /// `gameMode.useItemOn(player, level, hand, hit)`.
    fn use_item_on(&mut self, hand: InteractionHand, hit: &BlockHitResult);
    /// `gameMode.startDestroyBlock(pos, face)`.
    fn start_destroy_block(&mut self, pos: IVec3, face: Direction);
    /// `gameMode.continueDestroyBlock(pos, face)`.
    fn continue_destroy_block(&mut self, pos: IVec3, face: Direction) -> bool;
    /// `gameMode.isDestroying` (`MCReflection.PlayerController_isHittingBlock`, `f_105196_`).
    fn is_hitting_block(&self) -> bool;
    /// `gameMode.destroyDelay = 0` (`PlayerController_blockHitDelay`, `f_105195_`).
    fn set_block_hit_delay(&mut self, delay: i32);
    /// `PlayerController_blocknoise` (`f_105194_`) set to `value`.
    // Guess: f_105194_ is `destroyTicks` in 1.18's MultiPlayerGameMode (the dig sound timer).
    fn set_block_noise(&mut self, value: f32);
    /// `particleEngine.crack(pos, face)`.
    fn crack(&mut self, pos: IVec3, face: Direction);
    /// `vrPlayer.blockDust(x, y, z, count, pos, state, scale, velscale)`. Vivecraft 1.18's
    /// `blockDust` builds the particles but never adds them (a TODO there), so it may do
    /// nothing.
    fn block_dust(&mut self, at: Vec3, count: i32, pos: IVec3, scale: f32, velscale: f32);
    /// `mc.vr.triggerHapticPulse(controller, duration)`, in microseconds.
    fn trigger_haptic_pulse(&mut self, controller: usize, duration: i32);
    /// `Util.getMillis()`.
    fn millis(&self) -> i64;
}

/// What `doProcess` reads of the climb tracker and its grab binding.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClimbState {
    /// `climbTracker.isGrabbingLadder(c)` per controller.
    pub grabbing_ladder: [bool; 2],
    /// `climbTracker.isClimbeyClimb()`.
    pub climbey_climb: bool,
    /// `keyClimbeyGrab.isDown(RIGHT)`, `isDown(LEFT)`.
    pub climbey_grab_down: [bool; 2],
}

/// `SwingTracker`'s fields.
#[derive(Clone, Debug)]
pub struct SwingTracker {
    last_weapon_end_air: [Vec3; 2],
    last_weapon_solid: [bool; 2],
    pub mining_point: [Vec3; 2],
    pub attacking_point: [Vec3; 2],
    pub tip_history: [Vec3History; 2],
    pub canact: [bool; 2],
    /// Ticks left that swinging stays off.
    pub disable_swing: i32,
    forward: Vec3,
    speedthresh: f64,
}

impl Default for SwingTracker {
    fn default() -> Self {
        Self {
            last_weapon_end_air: [Vec3::ZERO; 2],
            last_weapon_solid: [false; 2],
            mining_point: [Vec3::ZERO; 2],
            attacking_point: [Vec3::ZERO; 2],
            tip_history: [Vec3History::default(), Vec3History::default()],
            canact: [false; 2],
            disable_swing: 3,
            forward: Vec3::new(0.0, 0.0, -1.0),
            speedthresh: 3.0,
        }
    }
}

impl SwingTracker {
    /// `isActive`: `jumping` is `jumpTracker.isjumping()`. Counts `disableSwing` down.
    pub fn is_active<G: SwingGame>(&mut self, game: &G, settings: &VRSettings, jumping: bool) -> bool {
        if self.disable_swing > 0 {
            self.disable_swing -= 1;
            false
        } else if !game.has_game_mode() {
            false
        } else if !game.has_player() {
            false
        } else if !game.is_alive() {
            false
        } else if game.is_sleeping() {
            false
        } else if game.has_screen() {
            false
        } else if settings.weapon_collision == WeaponCollision::Off {
            false
        } else if settings.weapon_collision == WeaponCollision::Auto {
            // AUTO answers before the seated, run-in-place, blocking and jumping checks; kept.
            !game.is_creative()
        } else if settings.seated {
            false
        } else if settings.vr_free_move_mode == FreeMove::RunInPlace && game.zza() > 0.0 {
            false
        } else if game.is_blocking() {
            false
        } else {
            !jumping
        }
    }

    /// `doProcess`: `world_pre`, `room_pre` are `vrPlayer.vrdata_world_pre` and
    /// `vrdata_room_pre`.
    pub fn do_process<G: SwingGame>(
        &mut self,
        game: &mut G,
        settings: &VRSettings,
        world_pre: &VRData,
        room_pre: &VRData,
        climb: &ClimbState,
    ) {
        self.speedthresh = 3.0;
        if game.is_creative() {
            self.speedthresh *= 1.5;
        }
        let now = game.millis();
        for i in 0..2 {
            if climb.grabbing_ladder[i] {
                continue;
            }
            let vec3 = world_pre.get_controller(i).position();
            let vec31 = world_pre.get_hand(i).custom_vector(self.forward);
            let hand = InteractionHand::of(i);
            let item = game.item_kind(hand);
            let mut flag = false;
            let mut flag1 = false;
            if item != ItemKind::Sword && item != ItemKind::Trident {
                if is_tool(item) {
                    flag = true;
                }
            } else {
                flag1 = true;
                flag = true;
            }
            let mut f: f32;
            let f1: f32;
            if flag1 {
                f1 = 1.9;
                f = 0.6;
                flag = true;
            } else if flag {
                f1 = 1.2;
                f = 0.35;
                flag = true;
            } else if item != ItemKind::Empty {
                f = 0.1;
                f1 = 0.3;
            } else {
                f = 0.0;
                f1 = 0.3;
            }
            f *= world_pre.world_scale;
            self.mining_point[i] = vec3 + vec31 * f;
            let vec32 = room_pre.get_controller(i).position()
                + room_pre.get_hand(i).custom_vector(self.forward) * 0.3;
            self.tip_history[i].add(vec32, now);
            let f2 = self.tip_history[i].average_speed(0.33, now) as f32;
            let mut flag2 = false;
            self.canact[i] = f64::from(f2) > self.speedthresh && !self.last_weapon_solid[i];
            let mut flag3 = self.canact[i];
            if flag3 && game.clip(world_pre.hmd.position(), vec3).is_some() {
                flag3 = false;
            }
            self.attacking_point[i] = self.constrain(game, vec3, self.mining_point[i]);
            let mut vec33 = vec3 + vec31 * (f + f1);
            vec33 = self.constrain(game, vec3, vec33);
            let mut list = game.get_entities(vec3, vec33);
            list.retain(|e| !e.is_player);
            let mut list1 = game.get_entities(vec3, self.attacking_point[i]);
            list1.retain(|e| e.is_player);
            list.extend(list1);
            for entity in &list {
                if entity.is_pickable && !entity.is_camera_vehicle {
                    if flag3 {
                        game.attack(&entity.entity);
                        game.trigger_haptic_pulse(i, 1000);
                        self.last_weapon_solid[i] = true;
                    }
                    flag2 = true;
                }
            }
            self.canact[i] = self.canact[i] && !flag1 && !flag2;

            if !climb.climbey_climb
                || (i != 0 || !climb.climbey_grab_down[0])
                    && flag
                    && (i != 1 || !climb.climbey_grab_down[1])
                    && flag
            {
                let blockpos = block_pos(self.mining_point[i]);
                let blockstate = game.block_state(blockpos);
                let blockhitresult1 = game.clip(self.last_weapon_end_air[i], self.mining_point[i]);
                if let Some(hit) = blockhitresult1
                    && !blockstate.is_air
                    && self.last_weapon_end_air[i].length() != 0.0
                {
                    self.last_weapon_solid[i] = true;
                    let flag4 = hit.block_pos == blockpos;
                    let flag5 = settings.realistic_climb_enabled && blockstate.is_ladder_or_vine;
                    if flag4 && self.canact[i] && !flag5 {
                        let mut j: i32 = 3;
                        if item == ItemKind::Hoe {
                            game.use_item_on(hand, &hit);
                        } else if blockstate.is_note_block {
                            game.continue_destroy_block(hit.block_pos, hit.direction);
                        } else {
                            j = (f64::from(j) + f64::min(f64::from(f2) - self.speedthresh, 4.0)) as i32;
                            game.start_destroy_block(hit.block_pos, hit.direction);
                            if game.is_hitting_block() {
                                for _ in 0..j {
                                    if game.continue_destroy_block(hit.block_pos, hit.direction) {
                                        game.crack(hit.block_pos, hit.direction);
                                    }
                                    Self::clear_block_hit_delay(game);
                                    if !game.is_hitting_block() {
                                        break;
                                    }
                                }
                                game.set_block_noise(0.0);
                            }
                            game.block_dust(hit.location, 3 * j, blockpos, 0.6, 1.0);
                        }
                        game.trigger_haptic_pulse(i, 250 * j);
                    }
                } else {
                    self.last_weapon_end_air[i] = self.mining_point[i];
                    self.last_weapon_solid[i] = false;
                }
            }
        }
    }

    /// `clearBlockHitDelay`.
    fn clear_block_hit_delay<G: SwingGame>(game: &mut G) {
        game.set_block_hit_delay(0);
        game.set_block_noise(1.0);
    }

    /// `constrain(start, end)`: `end`, or where the line first meets a block.
    pub fn constrain<G: SwingGame>(&self, game: &G, start: Vec3, end: Vec3) -> Vec3 {
        match game.clip(start, end) {
            Some(hit) => hit.location,
            None => end,
        }
    }

    /// `lastWeaponSolid[c]`: the hand's weapon is in a block.
    pub fn last_weapon_solid(&self, c: usize) -> bool {
        self.last_weapon_solid[c]
    }

    /// `getItemFade(p, is)`: how opaque the held item draws. `main_hand` is
    /// `ItemRenderer.ismainhand`; `item_present` is `is != ItemStack.EMPTY`; `is_use_item` is
    /// `p.getUseItem() == is`; `is_shield` is `is.getItem() == Items.SHIELD`.
    #[allow(clippy::too_many_arguments)]
    pub fn get_item_fade(
        &self,
        attack_strength_scale: f32,
        shift_key_down: bool,
        blocking: bool,
        main_hand: bool,
        item_present: bool,
        is_use_item: bool,
        is_shield: bool,
    ) -> f32 {
        let mut f = attack_strength_scale * 0.75 + 0.25;
        if shift_key_down {
            f = 0.75;
        }
        if self.last_weapon_solid[if main_hand { 0 } else { 1 }] {
            f -= 0.25;
        }
        if item_present {
            if blocking && !is_use_item {
                f -= 0.25;
            }
            if is_shield && !blocking {
                f -= 0.25;
            }
        }
        if f64::from(f) < 0.1 {
            f = 0.1;
        }
        if f > 1.0 {
            f = 1.0;
        }
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_speed_and_average() {
        let mut h = Vec3History::default();
        h.add(Vec3::ZERO, 0);
        h.add(Vec3::new(0.0, 0.0, 1.0), 100);
        h.add(Vec3::new(0.0, 0.0, 2.0), 200);
        // From the newest: 1 m in 0.1 s and 2 m in 0.2 s, both 10 m/s.
        assert!((h.average_speed(0.33, 200) - 10.0).abs() < 1e-9);
        assert!((h.average_position(0.33, 200) - Vec3::new(0.0, 0.0, 1.0)).length() < 1e-6);
        // Only the last two are within 0.15 s.
        assert!((h.average_position(0.15, 200) - Vec3::new(0.0, 0.0, 1.5)).length() < 1e-6);
        assert_eq!(h.net_movement(1.0, 200), Vec3::new(0.0, 0.0, 2.0));
        // Distances from the newest: 1 + 2.
        assert!((h.total_movement(1.0, 200) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn history_keeps_450() {
        let mut h = Vec3History::default();
        for i in 0..500 {
            h.add(Vec3::splat(i as f32), i);
        }
        assert_eq!(h.data.len(), 450);
        assert_eq!(h.latest(), Some(Vec3::splat(499.0)));
    }

    #[test]
    fn tools_and_item_fade() {
        assert!(is_tool(ItemKind::Digger));
        assert!(!is_tool(ItemKind::Sword));
        let s = SwingTracker::default();
        assert_eq!(s.get_item_fade(1.0, false, false, true, true, false, false), 1.0);
        assert_eq!(s.get_item_fade(1.0, false, false, true, true, false, true), 0.75);
        assert_eq!(s.get_item_fade(0.0, false, true, true, true, false, true), 0.1);
    }
}
