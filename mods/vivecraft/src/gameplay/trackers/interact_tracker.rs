//! `InteractTracker`: a hand held into something it can use (a door, a lever, a villager, the
//! mixed-reality or handheld camera, water with a bucket, the hotbar slot it touches) lights up
//! the interact binding on that hand; pressing it uses the thing.
//!
//! This file also holds the few pieces of Vivecraft's `api` and Minecraft the gameplay trackers
//! share (`VRData`, `RenderPass`, `InteractionHand`, `Direction`, `BlockHitResult`), until those
//! packages are ported on their own.

use glam::{IVec3, Vec3};

use crate::gameplay::trackers::camera_tracker::CameraTracker;
use crate::settings::VRSettings;
use crate::settings::vr_settings::MirrorMode;
use crate::utils::math::DevicePose;

/// `RenderPass`: which eye or camera `VRData.getEye` is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderPass {
    Left,
    Right,
    Center,
    Third,
    Gui,
    ScopeR,
    ScopeL,
    Camera,
}

impl RenderPass {
    /// `RenderPass.values()`, in Java's order.
    pub const VALUES: [RenderPass; 8] = [
        RenderPass::Left,
        RenderPass::Right,
        RenderPass::Center,
        RenderPass::Third,
        RenderPass::Gui,
        RenderPass::ScopeR,
        RenderPass::ScopeL,
        RenderPass::Camera,
    ];
}

/// `org.vivecraft.api.VRData`: the devices' poses in one space (`vrdata_room_pre`, or one of
/// the world ones, where each pose already has the world's origin, rotation and scale applied:
/// `VRDevicePose.getPosition` / `getCustomVector` are `DevicePose`'s own).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VRData {
    pub hmd: DevicePose,
    pub eye0: DevicePose,
    pub eye1: DevicePose,
    /// The controllers' aim poses.
    pub c0: DevicePose,
    pub c1: DevicePose,
    /// The third-person (mixed-reality) camera.
    pub c2: DevicePose,
    /// The controllers' hand (grip) poses.
    pub h0: DevicePose,
    pub h1: DevicePose,
    /// The telescopes' lenses.
    pub t0: DevicePose,
    pub t1: DevicePose,
    /// The handheld screenshot camera.
    pub cam: DevicePose,
    pub world_scale: f32,
}

impl VRData {
    /// `getController(c)`.
    pub fn get_controller(&self, c: usize) -> DevicePose {
        match c {
            1 => self.c1,
            2 => self.c2,
            _ => self.c0,
        }
    }

    /// `getHand(c)`.
    pub fn get_hand(&self, c: usize) -> DevicePose {
        if c == 0 { self.h0 } else { self.h1 }
    }

    /// `getHeadPivot`: 10 cm below and behind the headset's centre.
    pub fn get_head_pivot(&self) -> Vec3 {
        self.hmd.position() + self.hmd.custom_vector(Vec3::new(0.0, -0.1, 0.1))
    }

    /// `getHeadRear`: 20 cm below and behind it.
    pub fn get_head_rear(&self) -> Vec3 {
        self.hmd.position() + self.hmd.custom_vector(Vec3::new(0.0, -0.2, 0.2))
    }

    /// `getEye(pass)`.
    pub fn get_eye(&self, pass: RenderPass) -> DevicePose {
        match pass {
            RenderPass::Center => self.hmd,
            RenderPass::Left => self.eye0,
            RenderPass::Right => self.eye1,
            RenderPass::Third => self.c2,
            RenderPass::ScopeR => self.t0,
            RenderPass::ScopeL => self.t1,
            RenderPass::Camera => self.cam,
            RenderPass::Gui => self.hmd,
        }
    }
}

/// `InteractionHand`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionHand {
    MainHand,
    OffHand,
}

impl InteractionHand {
    /// `InteractionHand.values()[c]` / `c == 0 ? MAIN_HAND : OFF_HAND`.
    pub fn of(c: usize) -> Self {
        if c == 0 { Self::MainHand } else { Self::OffHand }
    }
}

/// `Direction`: a block face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

/// A `BlockHitResult` that hit (`getType() == BLOCK`); a miss is `None`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockHitResult {
    /// `getLocation()`.
    pub location: Vec3,
    /// `getDirection()`: the face hit.
    pub direction: Direction,
    /// `getBlockPos()`.
    pub block_pos: IVec3,
}

/// `new BlockPos(vec3)`: the block a point is in.
pub fn block_pos(v: Vec3) -> IVec3 {
    v.floor().as_ivec3()
}

/// `VRHotkeys.Triggerer`: what started moving the third-person camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Triggerer {
    Binding,
    MenuButton,
    Interaction,
}

/// `VRFirstPersonArmSwing`: the arm swing animation the hand plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VRFirstPersonArmSwing {
    Attack,
    Use,
    Interact,
}

/// An `EntityHitResult`: the entity and where the hand's line met it.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityHitResult<E> {
    pub entity: E,
    pub location: Vec3,
}

/// What `InteractTracker` reads of the player and the world, and what it does.
pub trait InteractGame {
    /// An entity (`Entity`), as the game names it.
    type Entity: Clone;

    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    /// `mc.player != null`.
    fn has_player(&self) -> bool;
    /// `isAlive()`.
    fn is_alive(&self) -> bool;
    /// `isSleeping()`.
    fn is_sleeping(&self) -> bool;
    /// `isBlocking()`: holding a shield up.
    fn is_blocking(&self) -> bool;

    /// `VRHotkeys.isMovingThirdPersonCam()`.
    fn is_moving_third_person_cam(&self) -> bool;
    /// `VRHotkeys.getMovingThirdPersonCamTriggerer()`.
    fn moving_third_person_cam_triggerer(&self) -> Triggerer;
    /// `VRHotkeys.getMovingThirdPersonCamController()`.
    fn moving_third_person_cam_controller(&self) -> usize;
    /// `VRHotkeys.stopMovingThirdPersonCam()`.
    fn stop_moving_third_person_cam(&mut self);
    /// `VRHotkeys.startMovingThirdPersonCam(controller, triggerer)`.
    fn start_moving_third_person_cam(&mut self, controller: usize, triggerer: Triggerer);

    /// `mc.vr.getInputAction(keyVRInteract).setEnabled(controller, enabled)`.
    fn set_interact_enabled(&mut self, controller: usize, enabled: bool);
    /// `mc.vr.triggerHapticPulse(controller, duration)`, the duration in microseconds.
    fn trigger_haptic_pulse(&mut self, controller: usize, duration: i32);

    /// `ProjectileUtil.getEntityHitResult(mc.getCameraEntity(), start, end, aabb, filter, 0.0)`
    /// with the filter `!e.isSpectator() && e.isPickable() && e != cameraEntity.getVehicle()`:
    /// the entity in `aabb` (corners `aabb_a`, `aabb_b`) whose box the line `start`→`end` meets.
    fn get_entity_hit_result(
        &self,
        start: Vec3,
        end: Vec3,
        aabb_a: Vec3,
        aabb_b: Vec3,
    ) -> Option<EntityHitResult<Self::Entity>>;
    /// `level.getBlockState(pos).getOcclusionShape(level, pos).clip(start, end, pos)`.
    fn clip_occlusion_shape(&self, pos: IVec3, start: Vec3, end: Vec3) -> Option<BlockHitResult>;
    /// Whether the block at `pos`'s class (or its superclass) overrides `BlockBehaviour.use`
    /// (Vivecraft's `rightClickable` set, built by reflection over `Registry.BLOCK` without
    /// `Block`, `BlockBehaviour` and `BlockStateBase` themselves).
    fn is_right_clickable(&self, pos: IVec3) -> bool;
    /// `blockstate.getMaterial().isLiquid()`.
    fn is_liquid(&self, pos: IVec3) -> bool;
    /// `player.getItemInHand(hand).getItem() == Items.BUCKET`.
    fn is_bucket(&self, hand: InteractionHand) -> bool;

    /// `player.getInventory().selected`.
    fn selected_slot(&self) -> i32;
    /// `player.getInventory().selected = slot`.
    fn set_selected_slot(&mut self, slot: i32);
    /// Sends `ServerboundPlayerActionPacket(SWAP_ITEM_WITH_OFFHAND, BlockPos.ZERO, DOWN)`.
    fn swap_item_with_offhand(&mut self);
    /// `gameMode.interactAt(player, entity, hit, hand).consumesAction()`.
    fn interact_at(&mut self, hit: &EntityHitResult<Self::Entity>, hand: InteractionHand) -> bool;
    /// `gameMode.interact(player, entity, hand).consumesAction()`.
    fn interact(&mut self, entity: &Self::Entity, hand: InteractionHand) -> bool;
    /// `gameMode.useItemOn(player, level, hand, hit).consumesAction()`.
    fn use_item_on(&mut self, hand: InteractionHand, hit: &BlockHitResult) -> bool;
    /// `gameMode.useItem(player, level, hand).consumesAction()`.
    fn use_item(&mut self, hand: InteractionHand) -> bool;
    /// `player.swingArm(hand, swing)`.
    fn swing_arm(&mut self, hand: InteractionHand, swing: VRFirstPersonArmSwing);
}

/// `InteractTracker`'s fields.
#[derive(Clone, Debug)]
pub struct InteractTracker<E> {
    pub bukkit: [bool; 2],
    /// The hotbar slot the main hand touches (9 the offhand slot), or -1; set by the hotbar
    /// touch code.
    pub hotbar: i32,
    pub in_block_hit: [Option<BlockHitResult>; 2],
    in_block_pos: [Option<IVec3>; 2],
    in_entity: [Option<E>; 2],
    in_entity_hit: [Option<EntityHitResult<E>>; 2],
    in_camera: [bool; 2],
    in_handheld_camera: [bool; 2],
    active: [bool; 2],
    wasactive: [bool; 2],
}

impl<E> Default for InteractTracker<E> {
    fn default() -> Self {
        Self {
            bukkit: [false; 2],
            hotbar: -1,
            in_block_hit: [None, None],
            in_block_pos: [None, None],
            in_entity: [None, None],
            in_entity_hit: [None, None],
            in_camera: [false; 2],
            in_handheld_camera: [false; 2],
            active: [false; 2],
            wasactive: [false; 2],
        }
    }
}

impl<E: Clone> InteractTracker<E> {
    /// `isActive`: `bow_notched` is `bowTracker.isNotched()`.
    pub fn is_active<G: InteractGame<Entity = E>>(
        &self,
        game: &G,
        settings: &VRSettings,
        bow_notched: bool,
    ) -> bool {
        if !game.has_game_mode() {
            false
        } else if !game.has_player() {
            false
        } else if !game.is_alive() {
            false
        } else if game.is_sleeping() {
            false
        } else if settings.seated {
            false
        } else if game.is_blocking() && self.hotbar < 0 {
            false
        } else {
            !bow_notched
        }
    }

    /// `reset(player)`: both hands.
    pub fn reset<G: InteractGame<Entity = E>>(&mut self, game: &mut G, camera: &mut CameraTracker) {
        for i in 0..2 {
            self.reset_controller(game, camera, i);
        }
    }

    /// `reset(player, c)`.
    fn reset_controller<G: InteractGame<Entity = E>>(
        &mut self,
        game: &mut G,
        camera: &mut CameraTracker,
        c: usize,
    ) {
        if self.in_camera[c]
            && game.is_moving_third_person_cam()
            && game.moving_third_person_cam_triggerer() == Triggerer::Interaction
            && game.moving_third_person_cam_controller() == c
        {
            game.stop_moving_third_person_cam();
        }
        if self.in_handheld_camera[c]
            && camera.is_moving()
            && camera.get_moving_controller() == c
            && !camera.is_quick_mode()
        {
            camera.stop_moving();
        }
        self.in_block_pos[c] = None;
        self.in_block_hit[c] = None;
        self.in_entity[c] = None;
        self.in_entity_hit[c] = None;
        self.in_camera[c] = false;
        self.in_handheld_camera[c] = false;
        self.active[c] = false;
        game.set_interact_enabled(c, false);
    }

    /// `doProcess`: `world_pre` is `vrPlayer.vrdata_world_pre`; `interact_down` is
    /// `keyVRInteract.isDown(controller)` per controller.
    pub fn do_process<G: InteractGame<Entity = E>>(
        &mut self,
        game: &mut G,
        camera: &mut CameraTracker,
        settings: &VRSettings,
        world_pre: &VRData,
        interact_down: [bool; 2],
    ) {
        // The `rightClickable` set Vivecraft builds by reflection on the first call is the
        // game's `is_right_clickable`.
        let vec34 = Vec3::new(0.0, 0.0, -1.0);
        for j in 0..2 {
            if !self.in_camera[j] && !self.in_handheld_camera[j] || !interact_down[j] {
                self.reset_controller(game, camera, j);
                if j == 0 && self.hotbar >= 0 {
                    self.active[j] = true;
                }
                let vec35 = world_pre.get_head_pivot();
                let vec3 = world_pre.get_controller(j).position();
                let vec31 = world_pre.get_hand(j).custom_vector(vec34);
                let hand = InteractionHand::of(j);

                if !self.active[j]
                    && (settings.display_mirror_mode == MirrorMode::MixedReality
                        || settings.display_mirror_mode == MirrorMode::ThirdPerson)
                    && settings.mixed_reality_render_camera_model
                {
                    let pose = world_pre.get_eye(RenderPass::Third);
                    let mut vec32 = pose.position();
                    vec32 -= pose.custom_vector(Vec3::new(0.0, 0.0, -1.0)) * 0.15;
                    vec32 -= pose.custom_vector(Vec3::new(0.0, -1.0, 0.0)) * 0.05;
                    if vec3.distance(vec32) < 0.15 {
                        self.in_camera[j] = true;
                        self.active[j] = true;
                    }
                }

                if !self.active[j] && camera.is_visible() && !camera.is_quick_mode() {
                    let pose = world_pre.get_eye(RenderPass::Camera);
                    let mut vec36 = pose.position();
                    vec36 -= pose.custom_vector(Vec3::new(0.0, 0.0, -1.0)) * 0.08;
                    if vec3.distance(vec36) < 0.11 {
                        self.in_handheld_camera[j] = true;
                        self.active[j] = true;
                    }
                }

                if !self.active[j] {
                    let vec33 = vec3 + vec31 * -0.1;
                    self.in_entity_hit[j] = game.get_entity_hit_result(vec35, vec3, vec3, vec33);
                    if let Some(hit) = &self.in_entity_hit[j] {
                        self.in_entity[j] = Some(hit.entity.clone());
                        self.active[j] = true;
                    }
                }

                if !self.active[j] {
                    let blockpos = block_pos(vec3);
                    let blockhitresult = game.clip_occlusion_shape(blockpos, vec35, vec3);
                    self.in_block_pos[j] = Some(blockpos);
                    self.in_block_hit[j] = blockhitresult;
                    self.active[j] = blockhitresult.is_some() && game.is_right_clickable(blockpos);
                    self.bukkit[j] = false;
                    if !self.active[j] && game.is_bucket(hand) && game.is_liquid(blockpos) {
                        self.active[j] = true;
                        self.bukkit[j] = true;
                    }
                }

                if !self.wasactive[j] && self.active[j] {
                    game.trigger_haptic_pulse(j, 250);
                }
                game.set_interact_enabled(j, self.active[j]);
                self.wasactive[j] = self.active[j];
            }
        }
    }

    /// `isInteractActive(controller)`.
    pub fn is_interact_active(&self, controller: usize) -> bool {
        self.active[controller]
    }

    /// `isInCamera`.
    pub fn is_in_camera(&self) -> bool {
        self.in_camera[0] || self.in_camera[1]
    }

    /// `isInHandheldCamera`.
    pub fn is_in_handheld_camera(&self) -> bool {
        self.in_handheld_camera[0] || self.in_handheld_camera[1]
    }

    /// The block the hand was last in (`inBlockPos`).
    pub fn in_block_pos(&self, controller: usize) -> Option<IVec3> {
        self.in_block_pos[controller]
    }

    /// `processBindings`: `interact_clicked` is `keyVRInteract.consumeClick(controller)` per
    /// controller; `world_pre` is what `cameraTracker.startMoving` reads.
    pub fn process_bindings<G: InteractGame<Entity = E>>(
        &mut self,
        game: &mut G,
        camera: &mut CameraTracker,
        world_pre: &VRData,
        interact_clicked: [bool; 2],
    ) {
        for i in 0..2 {
            if interact_clicked[i] && self.active[i] {
                let hand = InteractionHand::of(i);
                let mut flag = false;
                if self.hotbar >= 0
                    && self.hotbar < 9
                    && game.selected_slot() != self.hotbar
                    && hand == InteractionHand::MainHand
                {
                    game.set_selected_slot(self.hotbar);
                    flag = true;
                } else if self.hotbar == 9 && hand == InteractionHand::MainHand {
                    game.swap_item_with_offhand();
                    flag = true;
                } else if self.in_camera[i] {
                    game.start_moving_third_person_cam(i, Triggerer::Interaction);
                    flag = true;
                } else if self.in_handheld_camera[i] {
                    camera.start_moving(i, world_pre);
                    flag = true;
                } else if let Some(hit) = &self.in_entity_hit[i] {
                    flag = true;
                    let entity = self.in_entity[i].clone().unwrap_or_else(|| hit.entity.clone());
                    if !game.interact_at(hit, hand) && !game.interact(&entity, hand) {
                        flag = false;
                    }
                } else if let Some(hit) = &self.in_block_hit[i] {
                    flag = game.use_item_on(hand, hit);
                } else if self.bukkit[i] {
                    flag = game.use_item(hand);
                }
                if flag {
                    game.swing_arm(hand, VRFirstPersonArmSwing::Interact);
                    game.trigger_haptic_pulse(i, 750);
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use glam::Quat;

    pub(crate) fn pose(position: Vec3, rotation: Quat) -> DevicePose {
        DevicePose { position, rotation }
    }

    /// Every device at `p`, unturned.
    pub(crate) fn data_at(p: Vec3) -> VRData {
        let id = pose(p, Quat::IDENTITY);
        VRData {
            hmd: id,
            eye0: id,
            eye1: id,
            c0: id,
            c1: id,
            c2: id,
            h0: id,
            h1: id,
            t0: id,
            t1: id,
            cam: id,
            world_scale: 1.0,
        }
    }

    #[test]
    fn head_pivot_and_rear_sit_below_and_behind_the_head() {
        let data = data_at(Vec3::new(0.0, 1.6, 0.0));
        assert!((data.get_head_pivot() - Vec3::new(0.0, 1.5, 0.1)).length() < 1e-6);
        assert!((data.get_head_rear() - Vec3::new(0.0, 1.4, 0.2)).length() < 1e-6);
        // Turned 90° left, behind is +x.
        let turned = VRData {
            hmd: pose(
                Vec3::new(0.0, 1.6, 0.0),
                Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            ),
            ..data
        };
        assert!((turned.get_head_rear() - Vec3::new(0.2, 1.4, 0.0)).length() < 1e-6);
    }

    #[test]
    fn block_pos_floors() {
        assert_eq!(block_pos(Vec3::new(-0.5, 1.2, 3.9)), IVec3::new(-1, 1, 3));
    }
}
