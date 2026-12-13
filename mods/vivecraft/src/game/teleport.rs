//! Starling VR: Vivecraft's `TeleportTracker` in the game. B (`keyTeleport`; Starling's
//! layout, the user's choice: Vivecraft's Oculus Touch default is the left trigger, which here
//! uses items) aims the arc from the left controller while it is held,
//! and letting go teleports to where the arc lands, as Vivecraft's "Arc" style does
//! (`teleportOnRelease`, `arcAiming`). Teleport is on while free move is not forced
//! (`VRPlayer.isTeleportEnabled`), as in Vivecraft.
//!
//! The tracker, the `VRPlayer` state it reads (`noTeleportClient`, `teleportOverride`,
//! `isFreeMoveCurrent`) and `LocalPlayer.movementTeleportTimer` live in statics here, as the
//! game keeps no Vivecraft fields of its own.
//!
//! The arc is drawn in the world as Vivecraft's `GameRenderer.renderTeleportArc` draws it (the
//! scrolling segmented beam, its colour saying whether it can land, and the destination's three
//! squares), through the world's own quads (`draw_vivecraft_teleport_arc`), for both eyes.
use super::*;

use glam::IVec3;
use horizon_core::geometry::{Axis, VoxelShape, traverse_blocks};
use horizon_world::collision_context::EntityContextKind;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use mod_vivecraft::gameplay::trackers::teleport_tracker::{
    self as tracker, Aabb as VrAabb, BlockHit as VrBlockHit, Direction as VrDirection,
    TeleportTracker, TeleportWorld, VRData,
};
use mod_vivecraft::provider::mcvr;
use mod_vivecraft::settings::VRSettings;
use mod_vivecraft::utils::math::{DevicePose, rotation_y};
use mod_vivecraft::{Quat, Vec3 as VrVec3};

/// What Vivecraft keeps across ticks for teleporting.
struct Teleport {
    tracker: TeleportTracker,
    /// `LocalPlayer.movementTeleportTimer`.
    movement_teleport_timer: i32,
    /// `VRPlayer.isFreeMoveCurrent`: true until the arc aims, again once the stick walks.
    free_move_current: bool,
}

impl Teleport {
    fn new() -> Self {
        Self {
            tracker: TeleportTracker::default(),
            movement_teleport_timer: 0,
            free_move_current: true,
        }
    }
}

static TELEPORT: Mutex<Option<Teleport>> = Mutex::new(None);

/// `VRPlayer.teleportOverride`: teleport turned on (by `/tp`) on a server that has no
/// Vivecraft (`keyToggleMovement` / `VRHotkeys` set it in Vivecraft).
static TELEPORT_OVERRIDE: AtomicBool = AtomicBool::new(false);

/// `mc.swingTracker.disableSwing`: ticks the swing tracker waits after a teleport.
static SWING_DISABLE: AtomicI32 = AtomicI32::new(0);

/// The arc as the last tick left it, for the renderer (`renderTeleportArc`).
static ARC: Mutex<Option<VivecraftTeleportArc>> = Mutex::new(None);

/// `teleportTracker.lastTeleportArcDisplayOffset` (an `f64`'s bits): where the beam's segments
/// stopped scrolling, kept while it can't land.
static ARC_DISPLAY_OFFSET: AtomicU64 = AtomicU64::new(0);

/// The teleport arc to draw: Vivecraft draws it while `isAiming()`, `movementTeleportArcSteps
/// > 1` and the style shows a beam.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::game) struct VivecraftTeleportArc {
    /// `movementTeleportArc[0..movementTeleportArcSteps]`, in the world: from the controller
    /// to where it lands (or where the teleport energy ran out).
    pub points: Vec<[f64; 3]>,
    /// `getDestination()`: where letting go teleports to; None when it can't land there
    /// (`Vec3.ZERO` in Vivecraft), which Vivecraft draws in another colour.
    pub destination: Option<[f64; 3]>,
    /// `movementTeleportProgress` (0 to 1), for `beamGrow`.
    pub progress: f64,
    /// `getTeleportEnergy()` and `movementTeleportDistance`, for the energy bar.
    #[allow(dead_code, reason = "for the energy bar on the hand, not drawn yet")]
    pub energy: f32,
    #[allow(dead_code, reason = "for the energy bar on the hand, not drawn yet")]
    pub distance: f64,
    /// `vrMovementStyle.showBeam`.
    pub show_beam: bool,
    /// `vrMovementStyle.beamGrow`, `beamHalfWidth` and `textureScrollSpeed`.
    pub beam_grow: bool,
    pub beam_half_width: f32,
    pub texture_scroll_speed: f32,
    /// `NetworkHelper.isLimitedSurvivalTeleport() && !player.getAbilities().mayfly`: the beam
    /// takes `tpLimitedColor` rather than `tpUnlimitedColor`.
    pub limited: bool,
}

/// The arc this tick, while it aims.
pub(in crate::game) fn vivecraft_teleport_arc() -> Option<VivecraftTeleportArc> {
    ARC.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// A copy of the tracker (`mc.teleportTracker`), for `getInterpolatedArcPosition` and the rest.
#[allow(dead_code, reason = "read once the arc is drawn")]
pub(in crate::game) fn vivecraft_teleport_tracker() -> Option<TeleportTracker> {
    TELEPORT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|t| t.tracker.clone())
}

/// `VRPlayer.setTeleportOverride`.
pub(in crate::game) fn vivecraft_set_teleport_override(on: bool) {
    TELEPORT_OVERRIDE.store(on, Ordering::Relaxed);
}

/// `VRPlayer.isTeleportOverridden`.
pub(in crate::game) fn vivecraft_teleport_overridden() -> bool {
    TELEPORT_OVERRIDE.load(Ordering::Relaxed)
}

/// `VRPlayer.isTeleportEnabled()` from `isTeleportSupported()`: supported (or overridden), and
/// standing only while free move is not forced (`forceStandingFreeMove`).
fn teleport_enabled(supported: bool, settings: &VRSettings) -> bool {
    let allowed = supported || TELEPORT_OVERRIDE.load(Ordering::Relaxed);
    if settings.seated {
        allowed
    } else {
        allowed && !settings.force_standing_free_move
    }
}

/// Takes `swingTracker.disableSwing` as the teleport set it (0 when none), for the swing
/// tracker.
#[allow(dead_code, reason = "for the swing tracker")]
pub(in crate::game) fn vivecraft_take_swing_disable() -> i32 {
    SWING_DISABLE.swap(0, Ordering::Relaxed)
}

fn to_vr(v: Vec3) -> VrVec3 {
    VrVec3::new(v.x as f32, v.y as f32, v.z as f32)
}

fn from_vr(v: VrVec3) -> Vec3 {
    Vec3::new(f64::from(v.x), f64::from(v.y), f64::from(v.z))
}

fn block_of(p: IVec3) -> BlockPos {
    BlockPos::new(p.x, p.y, p.z)
}

fn vr_direction(d: Direction) -> VrDirection {
    match d {
        Direction::Down => VrDirection::Down,
        Direction::Up => VrDirection::Up,
        Direction::North => VrDirection::North,
        Direction::South => VrDirection::South,
        Direction::West => VrDirection::West,
        Direction::East => VrDirection::East,
    }
}

/// `VRPlayer`'s answers this tick, worked out before the tracker runs.
#[derive(Clone, Copy)]
struct VrPlayer {
    /// `isTeleportSupported()`.
    supported: bool,
    /// `isTeleportEnabled()`.
    enabled: bool,
    /// `getFreeMove()`.
    free_move: bool,
}

/// `TeleportWorld` over the game: the local player, its level and the controllers.
struct TeleportGame<'g, 'a> {
    game: &'g mut Game<'a>,
    timer: &'g mut i32,
    vr: VrPlayer,
    /// `mc.vr.keyTeleport.isDown()`.
    key_teleport: bool,
    /// `mc.vr.getAimRotation(c)`, in the room: 0 the main hand.
    aim: [Quat; 2],
    /// `vrdata_world_render`.
    world_render: Option<VRData>,
    seated: bool,
}

impl Game<'_> {
    /// `ClipContext.of(player)` / `CollisionContext.of(player)`: the player's feet, sneak and
    /// main hand.
    fn teleport_collision_context(&self) -> CollisionContext<'_> {
        let main_hand = self.inventory.get(self.selected).and_then(Option::as_ref);
        let (y, descending) = self
            .player
            .as_ref()
            .map_or((0.0, false), |p| (p.position.y, p.shift_key_down));
        CollisionContext::for_entity(
            CollisionEntity {
                identity: EntityIdentity(0),
                kind: EntityContextKind::Player,
                y,
                descending,
                main_hand: Some(CollisionItem {
                    item: main_hand.map_or("minecraft:air", |s| &*s.item),
                    count: main_hand.map_or(0, |s| s.count as i32),
                }),
            },
            false,
        )
    }

    fn teleport_scene(&self) -> collisions::SceneCollisions<'_, '_> {
        collisions::SceneCollisions {
            world: &self.world,
            binding: self.collision,
            subject: self
                .player
                .as_ref()
                .map(|p| horizon_client::collisions::PowderSnowSubject {
                    fall_distance: p.fall_distance,
                    leather_boots: p.leather_boots,
                    ..Default::default()
                }),
        }
    }

    /// `level.getFluidState(pos)`'s shape (`FluidState.getShape`): up to its height, or None
    /// for no fluid.
    fn teleport_fluid_height(&self, p: BlockPos) -> Option<f32> {
        self.fluid_height_of(p.x, p.y, p.z, None).map(|(h, _)| h)
    }

    /// `level.clip(new ClipContext(from, to, COLLIDER, ANY, player))`: each block's collision
    /// shape and its fluid's shape, the nearer hit of the two.
    fn teleport_clip(&self, from: Vec3, to: Vec3) -> Option<horizon_core::geometry::BlockHit> {
        let context = self.teleport_collision_context();
        let mut scene = self.teleport_scene();
        let hit = traverse_blocks(from, to, 1024, |p: BlockPos| {
            let state = self.world.block(p.x, p.y, p.z);
            // Guess: the plain collision shape's hit; `clipWithInteractionOverride`'s
            // interaction shape (which only changes the face of a few blocks) is left out.
            let block = self
                .collision
                .collision_shape_with_context(&mut scene, state, p, &context)
                .ok()
                .and_then(|shape| shape.clip(from, to, p));
            let fluid = self.teleport_fluid_height(p).and_then(|h| {
                let shape = Aabb::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, f64::from(h), 1.0));
                VoxelShape::clip_boxes(std::iter::once(shape), from, to, p)
            });
            let d = |h: &Option<horizon_core::geometry::BlockHit>| {
                h.as_ref().map_or(f64::MAX, |h| from.distance_squared(h.location))
            };
            if d(&block) <= d(&fluid) { block } else { fluid }
        });
        hit.ok().flatten()
    }

    /// `Entity.getBlockJumpFactor` / `getBlockSpeedFactor` (Vivecraft's `getMuhJumpFactor`
    /// and `getMuhSpeedFactor`).
    fn teleport_block_factors(&self) -> (f32, f32) {
        let Some(p) = self.player.as_ref() else {
            return (1.0, 1.0);
        };
        let support = p.ground.supporting_block;
        let jump = horizon_client::motion::block_jump_factor_at(
            &self.world,
            &self.motion.blocks,
            &self.loop_context,
            p.position,
            support,
        );
        let speed = horizon_client::motion::block_speed_factor_at(
            &self.world,
            &self.motion.blocks,
            &self.loop_context,
            p.position,
            support,
        );
        (jump, speed)
    }

    fn teleport_block_name(&self, p: IVec3) -> &str {
        &self.res.facts().get(self.world.block(p.x, p.y, p.z)).name
    }

    /// `vrPlayer.vrdata_world_render`: the room's poses where the game draws them. A room
    /// point `p` is at `eyes + rotY(yaw)((p - anchor) * scale)`, as the VR layer places the
    /// eyes and hands from the camera (and `xr_aim` the right hand's ray).
    fn teleport_world_data(
        &self,
        poses: &mcvr::RoomPoses,
        settings: &VRSettings,
        hands: [usize; 2],
    ) -> Option<VRData> {
        let eye = self.eye_position()?;
        let eye = VrVec3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32);
        let hmd = poses.hmd?;
        // Guess: before the VR layer has an anchor, the head is on it (as the VR layer does).
        let anchor = poses.anchor.unwrap_or(hmd.position);
        // The room's -z faces the game's yaw: Vivecraft's world rotation is pi - yaw.
        let rotation_radians = std::f32::consts::PI - poses.yaw.to_radians();
        // `vrPlayer.worldScale`, as the VR layer draws the room (xr.rs).
        let world_scale = super::fnr_vivecraft_xr::world_scale(settings);
        let origin = eye - tracker::y_rot(anchor * world_scale, rotation_radians);
        let mut data = VRData {
            hmd,
            c0: hmd,
            c1: hmd,
            origin,
            rotation_radians,
            world_scale,
        };
        let turn = rotation_y(rotation_radians);
        let to_world = |p: DevicePose| DevicePose {
            position: tracker::room_to_world_pos(p.position, &data),
            rotation: turn * p.rotation,
        };
        let world_hmd = to_world(hmd);
        // Guess: a controller that isn't tracked stands at the head.
        let c0 = poses.controllers[hands[0]].map_or(world_hmd, to_world);
        let c1 = poses.controllers[hands[1]].map_or(world_hmd, to_world);
        data.hmd = world_hmd;
        data.c0 = c0;
        data.c1 = c1;
        Some(data)
    }

    /// Whether this level's server takes Vivecraft's teleport (`!noTeleportClient`): it
    /// answered the `vivecraft:data` VERSION (network.rs), as single player's integrated server
    /// does.
    fn teleport_server_supported(&self) -> bool {
        super::fnr_vivecraft_network::vivecraft_teleport_supported()
    }

    /// `VRPlayer.isTeleportEnabled()`: while it is not, the teleport button (B) is
    /// `keyTeleportFallback` (`updateTeleportKeys`), which walks forward (movement.rs).
    pub(in crate::game) fn vivecraft_teleport_enabled(&self) -> bool {
        teleport_enabled(self.teleport_server_supported(), &mod_vivecraft::settings::shared())
    }

    /// `vivecraft.key.toggleMovement` clicked (`MCVR.processBindings`; the radial menu can bind
    /// it): seated, `seatedFreeMove` flips; else with teleport supported
    /// `forceStandingFreeMove` flips; else the teleport override flips. Each says so in the
    /// chat. Not saved (Vivecraft doesn't save here either). Guess: holding pick-block for 80
    /// ticks, the other way in, is left out (no pick-block key in VR).
    pub(in crate::game) fn vivecraft_toggle_movement(&mut self) {
        use super::fnr_vivecraft_settings_page::{lang, lang_format};
        let supported = self.teleport_server_supported();
        let line = {
            let mut settings = mod_vivecraft::settings::shared();
            if settings.seated {
                settings.seated_free_move = !settings.seated_free_move;
            } else if supported {
                settings.force_standing_free_move = !settings.force_standing_free_move;
            }
            if settings.seated || supported {
                // Vivecraft names the mode by `seatedFreeMove` standing too.
                let mode = if settings.seated_free_move {
                    lang("vivecraft.options.freemove")
                } else {
                    lang("vivecraft.options.teleport")
                };
                lang_format("vivecraft.messages.movementmodeswitch", &[&mode])
            } else if vivecraft_teleport_overridden() {
                vivecraft_set_teleport_override(false);
                lang("vivecraft.messages.teleportdisabled")
            } else {
                vivecraft_set_teleport_override(true);
                lang("vivecraft.messages.teleportenabled")
            }
        };
        log::info!("Vivecraft: toggle movement: {line}");
        self.chat_line(horizon_client::text::Text::literal(line));
    }

    /// Vivecraft's `TeleportTracker`, once a client tick before the player moves
    /// (`VRPlayer.doTrackers`), then `updateTeleportDestinations`, which Vivecraft runs each
    /// frame (`GameRenderer`) while no screen is open.
    pub(in crate::game) fn vivecraft_teleport_tick(&mut self) {
        // `NetworkHelper.isLimitedSurvivalTeleport()` and the limits: the server's overrides.
        let settings =
            super::fnr_vivecraft_network::vivecraft_overridden(mod_vivecraft::settings::shared().clone());
        let poses = mcvr::room_poses();
        let buttons = mcvr::buttons();
        let mut guard = TELEPORT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let state = guard.get_or_insert_with(Teleport::new);
        let Some(player) = self.player.as_ref() else {
            state.tracker.reset();
            state.movement_teleport_timer = 0;
            *ARC.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            return;
        };
        // `player.input.forwardImpulse` and `leftImpulse` (the move vector is [left, forward]).
        // Guess: the last tick's move vector, as the trackers run before this tick's input.
        let [left, forward] = player.move_vector;
        let may_fly = player.may_fly;

        // VRPlayer.updateFreeMove (Minecraft.tick, before the level ticks the player).
        if state.tracker.is_aiming() {
            state.free_move_current = false;
        }
        if forward != 0.0 || left != 0.0 {
            state.free_move_current = true;
        }
        let supported = self.teleport_server_supported();
        let enabled = teleport_enabled(supported, &settings);
        let free_move = if settings.seated {
            settings.seated_free_move || !enabled
        } else {
            state.free_move_current || settings.force_standing_free_move
        };

        // MCVR's controllers: 0 is the main hand, the right unless the hands are reversed.
        let hands = if settings.reverse_hands { [1, 0] } else { [0, 1] };
        let world_render = self.teleport_world_data(&poses, &settings, hands);
        // The hand the arc comes from (`updateTeleportArc`): the off hand, the main one seated.
        let arc_hand = hands[usize::from(!settings.seated)];
        let tracked = poses.controllers[arc_hand].is_some();
        let aim = hands.map(|h| poses.controllers[h].map_or(Quat::IDENTITY, |p| p.rotation));
        // keyTeleport: the main hand's B (Y with the hands reversed), Starling's layout at the
        // user's request (Oculus Touch's default is the left trigger, now the use key). The arc
        // still comes from the off hand, as Vivecraft's does whatever button it is bound to.
        // (The Climb Claws grab is on the triggers and grips, so it no longer competes.)
        let key_teleport = buttons.ingame && buttons.secondary[hands[0]];
        let screen_open = self.screen != Screen::Playing;

        let Teleport {
            tracker: t,
            movement_teleport_timer,
            ..
        } = state;
        let mut w = TeleportGame {
            game: self,
            timer: movement_teleport_timer,
            vr: VrPlayer {
                supported,
                enabled,
                free_move,
            },
            key_teleport,
            aim,
            world_render,
            seated: settings.seated,
        };
        // Tracker.idleTick does nothing for the teleport tracker.
        if t.is_active(&w) {
            t.do_process(&mut w, &settings);
        } else {
            t.reset();
        }
        if !screen_open {
            match world_render.filter(|_| tracked) {
                Some(data) => t.update_teleport_destinations(&w, &settings, &data),
                // Guess: no arc without the controller it comes from: nothing to land on.
                None => t.reset(),
            }
        }

        let arc = (t.is_aiming() && t.movement_teleport_arc_steps > 1).then(|| {
            let steps = t.movement_teleport_arc_steps;
            let points = (0..steps)
                .map(|i| {
                    let progress = i as f32 / (steps - 1) as f32;
                    let p = t.get_interpolated_arc_position(progress);
                    [f64::from(p.x), f64::from(p.y), f64::from(p.z)]
                })
                .collect();
            let d = t.get_destination();
            VivecraftTeleportArc {
                points,
                destination: (d != VrVec3::ZERO)
                    .then(|| [f64::from(d.x), f64::from(d.y), f64::from(d.z)]),
                progress: t.movement_teleport_progress,
                energy: t.get_teleport_energy(),
                distance: t.movement_teleport_distance,
                show_beam: t.vr_movement_style.show_beam,
                beam_grow: t.vr_movement_style.beam_grow,
                beam_half_width: t.vr_movement_style.beam_half_width,
                texture_scroll_speed: t.vr_movement_style.texture_scroll_speed,
                // `isLimitedSurvivalTeleport`, with the server's override (`settings` above).
                limited: settings.vr_limited_survival_teleport && !may_fly,
            }
        });
        *ARC.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = arc;
    }
}

impl TeleportGame<'_, '_> {
    fn player(&self) -> Option<&PlayerMotion> {
        self.game.player.as_ref()
    }
}

impl TeleportWorld for TeleportGame<'_, '_> {
    fn has_player(&self) -> bool {
        self.game.player.is_some()
    }
    /// Guess: the game mode (`mc.gameMode`) is there whenever a level is.
    fn has_game_mode(&self) -> bool {
        true
    }
    fn is_alive(&self) -> bool {
        self.game.screen != Screen::Dead
    }
    fn is_sleeping(&self) -> bool {
        self.game.sleeping.is_some()
    }
    fn key_teleport_down(&self) -> bool {
        self.key_teleport
    }
    fn teleport_enabled(&self) -> bool {
        self.vr.enabled
    }
    fn teleport_supported(&self) -> bool {
        self.vr.supported
    }
    fn free_move(&self) -> bool {
        self.vr.free_move
    }
    fn input_impulse(&self) -> (f32, f32) {
        self.player().map_or((0.0, 0.0), |p| (p.move_vector[1], p.move_vector[0]))
    }
    fn is_passenger(&self) -> bool {
        self.game.riding.is_some()
    }
    fn movement_teleport_timer(&self) -> i32 {
        *self.timer
    }
    fn set_movement_teleport_timer(&mut self, timer: i32) {
        *self.timer = timer;
    }
    fn position(&self) -> VrVec3 {
        self.player().map_or(VrVec3::ZERO, |p| to_vr(p.position))
    }
    fn bounding_box(&self) -> VrAabb {
        self.player().map_or(VrAabb::new(VrVec3::ZERO, VrVec3::ZERO), |p| {
            let b = p.bounds();
            VrAabb::new(to_vr(b.min_position()), to_vr(b.max_position()))
        })
    }
    fn is_shift_key_down(&self) -> bool {
        self.player().is_some_and(|p| p.shift_key_down)
    }
    fn may_fly(&self) -> bool {
        self.player().is_some_and(|p| p.may_fly)
    }
    fn muh_jump_factor(&self) -> f32 {
        self.game.teleport_block_factors().0
    }
    fn muh_speed_factor(&self) -> f32 {
        self.game.teleport_block_factors().1
    }
    /// `NetworkHelper.serverSupportsDirectTeleport` (network.rs).
    fn server_supports_direct_teleport(&self) -> bool {
        super::fnr_vivecraft_network::vivecraft_server_supports_direct_teleport()
    }
    /// `LocalPlayer.chat`: a `/tp` while the server has no Vivecraft.
    fn chat(&mut self, message: &str) {
        self.game.send_signed_chat_input(message);
    }
    /// `player.teleported = true`: the next position also goes as TELEPORT (network.rs).
    fn set_teleported(&mut self) {
        super::fnr_vivecraft_network::vivecraft_set_teleported();
    }
    /// `Entity.moveTo`: the position, and where it was last tick with it (no lerp across).
    /// The movement packet sends it to the server.
    fn move_to(&mut self, pos: VrVec3) {
        let at = from_vr(pos);
        if let Some(p) = self.game.player.as_mut() {
            p.position = at;
            p.old_position = at;
            self.game.previous_position = at;
        }
    }
    /// `LocalPlayer.stepSound`: the block's step sound (snow on it wins), not for a liquid.
    fn step_sound(&mut self, block: IVec3, _pos: VrVec3) {
        let above = block + IVec3::Y;
        let at = if self.game.teleport_block_name(above) == "minecraft:snow" {
            above
        } else {
            block
        };
        if matches!(
            self.game.teleport_block_name(block),
            "minecraft:water" | "minecraft:lava"
        ) {
            return;
        }
        let state = self.game.world.block(at.x, at.y, at.z);
        let sounds = self
            .game
            .own_sound_type([at.x, at.y, at.z], state, mod_api::BlockSoundCause::Step);
        // At the player, who is at `_pos` now.
        self.game
            .play_client_player_sound(&sounds.step, sounds.volume, sounds.pitch);
    }
    fn set_swing_disable(&mut self, ticks: i32) {
        SWING_DISABLE.store(ticks, Ordering::Relaxed);
    }
    fn cause_food_exhaustion(&mut self, amount: f32) {
        if let Some(p) = self.game.player.as_mut() {
            p.cause_food_exhaustion(amount);
        }
    }
    /// `MultiPlayerGameMode.hasMissTime()`: not in creative.
    fn has_miss_time(&self) -> bool {
        !matches!(
            self.game.mode,
            horizon_client::command::args::GameMode::Creative
        )
    }
    fn set_fall_distance(&mut self, d: f32) {
        if let Some(p) = self.game.player.as_mut() {
            p.fall_distance = f64::from(d);
        }
    }
    fn aim_rotation(&self, c: usize) -> Quat {
        self.aim[c.min(1)]
    }
    /// `GameRenderer.getControllerRenderPos(c)`.
    fn controller_render_pos(&self, c: usize) -> VrVec3 {
        let Some(data) = self.world_render.as_ref() else {
            return self.position();
        };
        if !self.seated {
            return data.get_controller(c).position();
        }
        // Seated: 30 cm out and 40 cm down from the eyes, 35 degrees to the hand's side.
        let d = tracker::y_rot(
            data.hmd.direction(),
            (if c == 0 { -35.0f32 } else { 35.0 }).to_radians(),
        );
        let d = tracker::mc_normalize(VrVec3::new(d.x, 0.0, d.z));
        // Guess: the centre eye is the headset's position.
        let s = data.world_scale;
        data.hmd.position + VrVec3::new(d.x * 0.3 * s, -0.4 * s, d.z * 0.3 * s)
    }
    /// `gameRenderer.inwater`: the eyes in a fluid (Vivecraft reads it, then ignores it).
    fn renderer_in_water(&self) -> bool {
        self.world_render
            .is_some_and(|d| !self.fluid_is_empty(tracker::block_pos(d.hmd.position)))
    }
    fn fluid_is_empty(&self, pos: IVec3) -> bool {
        self.game.teleport_fluid_height(block_of(pos)).is_none()
    }
    fn clip(&self, from: VrVec3, to: VrVec3) -> Option<VrBlockHit> {
        let hit = self.game.teleport_clip(from_vr(from), from_vr(to))?;
        Some(VrBlockHit {
            location: to_vr(hit.location),
            block_pos: IVec3::new(hit.block.x, hit.block.y, hit.block.z),
            direction: vr_direction(hit.direction),
        })
    }
    /// `level.noCollision(player, aabb)`: the blocks, as the player collides with them.
    /// Guess: entity collisions (boats, shulkers) and the world border are left out.
    fn no_collision(&self, aabb: &VrAabb) -> bool {
        let bounds = Aabb::new(from_vr(aabb.min), from_vr(aabb.max));
        let mut scene = self.game.teleport_scene();
        collisions::no_collision_with_context(
            &mut scene,
            bounds,
            self.game.teleport_collision_context(),
        )
    }
    fn is_ladder_or_vine(&self, pos: IVec3) -> bool {
        matches!(
            self.game.teleport_block_name(pos),
            "minecraft:ladder" | "minecraft:vine"
        )
    }
    fn same_block(&self, a: IVec3, b: IVec3) -> bool {
        self.game.teleport_block_name(a) == self.game.teleport_block_name(b)
    }
    fn collision_shape_max_y(&self, pos: IVec3) -> Option<f32> {
        let shape = self.game.block_collision_shape([pos.x, pos.y, pos.z]);
        (!shape.is_empty()).then(|| shape.max(Axis::Y) as f32)
    }
    fn is_soul_sand_or_honey(&self, pos: IVec3) -> bool {
        matches!(
            self.game.teleport_block_name(pos),
            "minecraft:soul_sand" | "minecraft:honey_block"
        )
    }
}

/// `GameRenderer.tpUnlimitedColor` and `tpLimitedColor`: Java bytes, as `BufferBuilder.color`
/// takes them (-83 is 173).
const TP_UNLIMITED_COLOR: [i32; 3] = [-83, -40, -26];
const TP_LIMITED_COLOR: [i32; 3] = [-51, -87, -51];
/// The beam's colour when it can't land (`new Vec3i(83, 75, 83)`, alpha `(byte) -128`).
const TP_INVALID_COLOR: [i32; 3] = [83, 75, 83];

/// `vrRenderer.getCurrentTimeSecs()`: `System.nanoTime()` in seconds. Guess: seconds since the
/// first call, as only its fraction moves the beam's segments.
fn current_time_secs() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// ARGB from Java's `color(r, g, b, a)` ints, each taken as a byte.
fn argb([r, g, b]: [i32; 3], a: i32) -> u32 {
    let byte = |c: i32| (c & 255) as u32;
    byte(a) << 24 | byte(r) << 16 | byte(g) << 8 | byte(b)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    // `Vec3.normalize`: zero under 1e-4.
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1.0e-4 {
        [0.0; 3]
    } else {
        v.map(|c| c / l)
    }
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(v: [f64; 3], s: f64) -> [f64; 3] {
    v.map(|c| c * s)
}

impl VivecraftTeleportArc {
    /// `teleportTracker.getInterpolatedArcPosition(progress)` over the arc's points.
    fn interpolated(&self, progress: f32) -> [f64; 3] {
        let arc = &self.points;
        let steps = arc.len();
        if steps == 1 || progress <= 0.0 {
            return arc[0];
        }
        if progress >= 1.0 {
            return arc[steps - 1];
        }
        let f = progress * (steps - 1) as f32;
        let i = f.floor() as usize;
        let f1 = f64::from(f - i as f32);
        std::array::from_fn(|c| arc[i][c] + (arc[i + 1][c] - arc[i][c]) * f1)
    }
}

/// `GameRenderer.renderBox`: a box from `start` to `end`, `min_x..max_x` across and
/// `min_y..max_y` up from the line (`up` squared to it), its six faces in Vivecraft's order.
fn render_box(
    quads: &mut Vec<mod_api::WorldQuad>,
    start: [f64; 3],
    end: [f64; 3],
    [min_x, max_x, min_y, max_y]: [f32; 4],
    up: [f64; 3],
    color: u32,
) {
    let dir = normalize([start[0] - end[0], start[1] - end[1], start[2] - end[2]]);
    let side = cross(dir, up);
    let up = cross(side, dir);
    let side_min = scale(side, f64::from(min_x));
    let side_max = scale(side, f64::from(max_x));
    let up_min = scale(up, f64::from(min_y));
    let up_max = scale(up, f64::from(max_y));
    let v34 = add(start, add(side_max, up_min));
    let v35 = add(start, add(side_max, up_max));
    let v36 = add(start, add(side_min, up_min));
    let v37 = add(start, add(side_min, up_max));
    let v38 = add(end, add(side_max, up_min));
    let v39 = add(end, add(side_max, up_max));
    let v310 = add(end, add(side_min, up_min));
    let v311 = add(end, add(side_min, up_max));
    for corners in [
        [v34, v36, v37, v35],
        [v310, v38, v39, v311],
        [v38, v34, v35, v39],
        [v36, v310, v311, v37],
        [v37, v311, v39, v35],
        [v310, v36, v34, v38],
    ] {
        quads.push(mod_api::WorldQuad::new(
            corners,
            color,
            mod_api::WorldDepth::Tested,
        ));
    }
}

/// `GameRenderer.renderFlatQuad(pos, width, height, 0, r, g, b, a)`: a level square of
/// `width` by `height` centred on `pos` (yaw 0).
fn render_flat_quad(
    quads: &mut Vec<mod_api::WorldQuad>,
    pos: [f64; 3],
    width: f32,
    height: f32,
    color: u32,
) {
    let (w, h) = (f64::from(width / 2.0), f64::from(height / 2.0));
    let corners =
        [[-w, h], [-w, -h], [w, -h], [w, h]].map(|[x, z]| [pos[0] + x, pos[1], pos[2] + z]);
    quads.push(mod_api::WorldQuad::new(
        corners,
        color,
        mod_api::WorldDepth::Tested,
    ));
}

impl Game<'_> {
    /// `GameRenderer.renderTeleportArc`, at the end of the world (after the entities, as
    /// `renderVRFabulous`/`renderVrFast` call it with the depth test on): the beam, in
    /// segments of 40% of a step that scroll along it while it can land, light blue (pink
    /// with limited teleport) or grey and half seen-through when it can't; and once the arc
    /// has grown to the end, three squares on the destination. Nothing on a title view.
    pub(in crate::game) fn draw_vivecraft_teleport_arc(
        &self,
        draw: &mut horizon_client::world_geometry::WorldGeometry,
        title: bool,
    ) {
        if title || self.player.is_none() {
            return;
        }
        let Some(arc) = vivecraft_teleport_arc() else {
            return;
        };
        if !arc.show_beam || arc.points.len() < 2 {
            return;
        }
        let valid = arc.destination.is_some();
        let (color, alpha) = if !valid {
            (TP_INVALID_COLOR, -128)
        } else if arc.limited {
            (TP_LIMITED_COLOR, -1)
        } else {
            (TP_UNLIMITED_COLOR, -1)
        };
        let d0 = if valid {
            let d0 = current_time_secs() * f64::from(arc.texture_scroll_speed) * 0.6;
            ARC_DISPLAY_OFFSET.store(d0.to_bits(), Ordering::Relaxed);
            d0
        } else {
            f64::from_bits(ARC_DISPLAY_OFFSET.load(Ordering::Relaxed))
        };
        let f = arc.beam_half_width * 0.15;
        let mut i = arc.points.len() as i32 - 1;
        if arc.beam_grow {
            i = (f64::from(i) * arc.progress) as i32;
        }
        let mut quads = Vec::with_capacity(i.max(0) as usize * 6 + 3);
        let beam = argb(color, alpha);
        let d1 = 1.0 / f64::from(i);
        for j in 0..i {
            let mut d2 = f64::from(j) / f64::from(i) + d0 * d1;
            let k = d2.floor();
            d2 -= f64::from(k as f32);
            let start = arc.interpolated((d2 - d1 * f64::from(0.4f32)) as f32);
            let end = arc.interpolated(d2 as f32);
            let f2 = d2 as f32 * 2.0;
            render_box(
                &mut quads,
                start,
                end,
                [-f, f, (-1.0 + f2) * f, (1.0 + f2) * f],
                [0.0, 1.0, 0.0],
                beam,
            );
        }
        if let Some(dest) = arc.destination.filter(|_| arc.progress >= 1.0) {
            // `vec34.add(d4, d5, d3)` with side 1: each square 0.01 above the last.
            let squares = [(0.6f32, 1.03), (0.4, 1.04), (0.2, 1.05)];
            for (n, (size, tint)) in squares.into_iter().enumerate() {
                let tinted = color.map(|c| (f64::from(c) * tint) as i32);
                let at = [dest[0], dest[1] + 0.01 * (n + 1) as f64, dest[2]];
                render_flat_quad(&mut quads, at, size, size, argb(tinted, 64));
            }
        }
        // A batch over the view's room is dropped whole, as the world's other mod geometry.
        let _ = draw.quads(&quads);
    }
}
