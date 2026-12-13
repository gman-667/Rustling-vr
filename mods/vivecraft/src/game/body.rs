//! Starling VR: Vivecraft's body trackers (`ClimbTracker`, `JumpTracker`, `RunTracker`,
//! `SneakTracker`, `SwimTracker`, `CrawlTracker`) on the local player, once a client tick, in the
//! order `VRPlayer.trackers` runs them (climb, jump, run, sneak, swim, crawl), with the `MCVR`
//! pose histories they read (`hmdPivotHistory`, `controllerHistory`).
//!
//! Climbing (`ClimbTracker`, Vivecraft's "Roomscale Climbing", on by default): a hand that
//! reaches into a ladder or a vine on a wall grabs it (no button: a hand in the block latches,
//! as Vivecraft's does without Climb Claws), and while it holds on the player hangs there and
//! moves against the hand's moves in the room, so pulling the hand down climbs up. The tracker
//! works in f32 world coordinates; here they are counted from a block near the player
//! (`climb_base`), so that far from the world's origin a hand's centimetres are not lost.
//!
//! Vivecraft runs its trackers at the end of `LocalPlayer.aiStep` (`VRPlayer.tick`), so what they
//! do reaches the next tick's input and travel. Here they run just before the player moves,
//! after this tick's keys were read, which leaves the same gap: the sneak this sets is read by
//! the next tick's keys, and a velocity it sets is the one the coming move starts from.
use super::*;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use mod_vivecraft::Quat;
use mod_vivecraft::Vec3 as RVec3;
use glam::IVec3;
use horizon_core::geometry::Axis;
use horizon_world::collision_context::EntityContextKind;
use mod_vivecraft::gameplay::trackers::climb_tracker::{ClimbBlock, ClimbTracker, ClimbWorld};
use mod_vivecraft::gameplay::trackers::crawl_tracker::{CrawlTracker, CrawlWorld};
use mod_vivecraft::gameplay::trackers::jump_tracker::{JumpTracker, JumpWorld};
use mod_vivecraft::gameplay::trackers::run_tracker::{RunTracker, RunWorld};
use mod_vivecraft::gameplay::trackers::sneak_tracker::{
    SneakTracker, SneakWorld, get_player_height,
};
use mod_vivecraft::gameplay::trackers::swim_tracker::{SwimTracker, SwimWorld};
use mod_vivecraft::gameplay::trackers::swing_tracker::{ClimbState, Vec3History};
use mod_vivecraft::gameplay::trackers::teleport_tracker::{
    Aabb as VrAabb, Direction as VrDirection, VRData,
};
use mod_vivecraft::settings::vr_settings::FreeMove;
use mod_vivecraft::utils::math::DevicePose;

/// `MCVR`'s histories these trackers read, in the room (metres, the floor at 0).
#[derive(Default)]
struct Histories {
    /// `hmdPivotHistory`: 10 cm behind and below the centre eye, turned with the head.
    hmd_pivot: Vec3History,
    /// `controllerHistory`: the aim sources, 0 right, 1 left.
    controller: [Vec3History; 2],
    /// `controllerForwardHistory`: the aim vectors (`getAimVector`), for the spyglass's lens.
    controller_forward: [Vec3History; 2],
    /// `controllerUpHistory`: the controllers' up (`controllerRotation * up`).
    controller_up: [Vec3History; 2],
}

struct BodyState {
    jump: JumpTracker,
    run: RunTracker,
    sneak: SneakTracker,
    swim: SwimTracker,
    crawl: CrawlTracker,
    /// `mc.climbTracker` (`JumpTracker.doProcess` also sets its `forceActivate`, with Jump
    /// Boots, which need a Vivecraft server Starling never sees).
    climb: ClimbTracker,
    /// The block the climb tracker's coordinates count from (its world positions are f32).
    climb_base: Option<IVec3>,
    /// The climb tracker holds the player's gravity off (`setNoGravity(true)`).
    no_gravity: bool,
    hist: Histories,
    /// The frame of poses last added to the histories.
    last_frame: Option<u64>,
    /// `Util.getMillis()`'s zero.
    start: Instant,
    /// Whether this file holds the sneak key (`sneakOverride`).
    holding_sneak: bool,
    /// Temporary: the "Starling VR: sneak: ..." trace (remove once sneaking while walking is
    /// confirmed).
    sneak_trace: SneakTrace,
}

/// Temporary: what the sneak looked like last tick, and the changes since the last log line.
#[derive(Default)]
struct SneakTrace {
    last: Option<(bool, bool, bool, bool, bool, bool)>,
    changes: u32,
    /// Ticks the sneak key this file held was found let go by someone else.
    dropped: u32,
    logged: Option<Instant>,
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
            climb_base: None,
            no_gravity: false,
            hist: Histories::default(),
            last_frame: None,
            start: Instant::now(),
            holding_sneak: false,
            sneak_trace: SneakTrace::default(),
        }
    }
}

static BODY: Mutex<Option<BodyState>> = Mutex::new(None);

/// What the hands' trackers read of this tick's climb and jump trackers: `isGrabbingLadder(c)`,
/// `isClimbeyClimb()`, `keyClimbeyGrab.isDown(c)` and `jumpTracker.isjumping()`.
static CLIMB_STATE: Mutex<(ClimbState, bool)> = Mutex::new((
    ClimbState {
        grabbing_ladder: [false; 2],
        climbey_climb: false,
        climbey_grab_down: [false; 2],
    },
    false,
));

/// The climb tracker's state for the swing and backpack trackers, and whether the jump
/// tracker has the player jumping, as this tick's body trackers left them.
pub(in crate::game) fn vivecraft_climb_state() -> (ClimbState, bool) {
    *CLIMB_STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `sneakTracker.sneakCounter > 0 || sneakTracker.sneakOverride` (with no screen), as this
/// tick's trackers left it: the `move` mixin (`vivecraft_movement_keys`) puts it in the next
/// tick's sneak input as `VivecraftMovementInput.tick` does.
static TRACKER_SNEAK: AtomicBool = AtomicBool::new(false);

/// `VivecraftMovementInput.tick`'s `sneakCounter > 0 || sneakOverride` part of `shiftKeyDown`.
pub(in crate::game) fn vivecraft_tracker_sneak() -> bool {
    TRACKER_SNEAK.load(Ordering::Relaxed)
}

/// `keyClimbeyGrab`'s enabled state per Vivecraft controller (`ClimbTracker.idleTick`'s
/// `setEnabled`): its contextual action set outranks the in-game one, so while it is enabled
/// the hand's trigger and grip grab instead of attacking (xr.rs's `overlay_up`).
static CLIMBEY_GRAB_ENABLED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
/// `keyClimbeyGrab.unpressKey(c)`: the grab counts as up until the hand lets go of it.
static CLIMBEY_GRAB_UNPRESSED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
/// `keyClimbeyJump`'s enabled state (`JumpTracker.idleTick`).
static CLIMBEY_JUMP_ENABLED: AtomicBool = AtomicBool::new(false);

/// Whether Vivecraft controller `c`'s Climb Claws grab (`keyClimbeyGrab`) is enabled, so its
/// trigger and grip are the grab's and not the in-game set's.
pub(in crate::game) fn vivecraft_climbey_grab_owns(c: usize) -> bool {
    CLIMBEY_GRAB_ENABLED.get(c).is_some_and(|e| e.load(Ordering::Relaxed))
}

/// `player.setNoGravity(off)`. Guess: Starling's player has no `noGravity` flag, so the
/// gravity attribute is cancelled with a modifier of its own instead (the same fall speed: 0).
fn set_player_no_gravity(p: &mut PlayerMotion, off: bool) {
    if let Err(e) = p.set_modifier(
        "minecraft:gravity",
        "vivecraft:climbing",
        -1.0,
        "add_multiplied_total",
        off,
    ) {
        log::warn!("Starling VR: climbing gravity: {e}");
    }
}

/// A stack as `ClimbTracker.isClaws` and `JumpTracker.isBoots` read it. 1.18 reads the
/// `display.Name` (`hasCustomHoverName`, `getHoverName`) and the `Unbreakable` tag; 1.21's stack
/// keeps them as the `minecraft:custom_name` and `minecraft:unbreakable` components (as
/// Vivecraft's 1.21 `isClaws` reads `DataComponents.CUSTOM_NAME`/`UNBREAKABLE`). Guess: the
/// translatable name's key is the custom name's `translate`, and the hover string its plain text.
fn vivecraft_item_check(
    stack: Option<&horizon_client::items::ItemStack>,
    check: impl FnOnce(&mod_vivecraft::gameplay::trackers::climb_tracker::ItemInfo<'_>) -> bool,
) -> bool {
    use horizon_core::nbt::Tag;
    let Some(stack) = stack else {
        return false;
    };
    let data = stack.data();
    let custom = data.and_then(|d| d.custom_name.as_ref());
    let key = custom
        .and_then(|name| name.get("translate"))
        .and_then(|key| match key {
            Tag::String(s) => Some(s.to_string_lossy()),
            _ => None,
        });
    let name = stack.custom_name().unwrap_or_default();
    let info = mod_vivecraft::gameplay::trackers::climb_tracker::ItemInfo {
        empty: stack.count == 0 || &*stack.item == "minecraft:air",
        has_custom_hover_name: custom.is_some(),
        item_id: &stack.item,
        unbreakable: data.is_some_and(|d| d.other("minecraft:unbreakable").is_some()),
        hover_name_key: key.as_deref(),
        hover_name: &name,
    };
    check(&info)
}

/// `ClimbTracker.isClaws`: unbreakable shears named Climb Claws (`vivecraft.item.climbclaws`).
pub(in crate::game) fn vivecraft_is_claws(stack: Option<&horizon_client::items::ItemStack>) -> bool {
    vivecraft_item_check(stack, ClimbTracker::is_claws)
}

/// `JumpTracker.isBoots`: unbreakable leather boots named Jump Boots (`vivecraft.item.jumpboots`).
pub(in crate::game) fn vivecraft_is_boots(stack: Option<&horizon_client::items::ItemStack>) -> bool {
    vivecraft_item_check(stack, JumpTracker::is_boots)
}

/// The game as the body trackers see it.
struct BodyWorld<'a, 'g> {
    game: &'a mut Game<'g>,
    hist: &'a Histories,
    /// `Util.getMillis()` now.
    now: i64,
    /// The block the climb tracker's world coordinates count from.
    base: IVec3,
    /// Vivecraft controller `c`'s trigger or grip held in the world (`keyClimbeyGrab`'s
    /// Oculus bindings: `/actions/contextual`, trigger and grip click on each hand).
    climbey_grab_raw: [bool; 2],
    /// Both grips held (`keyClimbeyJump`: the contextual set's left grip + right grip chord).
    climbey_jump_raw: bool,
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

    /// A world position in the climb tracker's coordinates (from `base`).
    fn local(&self, v: Vec3) -> RVec3 {
        let b = self.base.as_dvec3();
        RVec3::new((v.x - b.x) as f32, (v.y - b.y) as f32, (v.z - b.z) as f32)
    }

    /// A climb tracker position in the world.
    fn global(&self, v: RVec3) -> Vec3 {
        let b = self.base.as_dvec3();
        Vec3::new(
            f64::from(v.x) + b.x,
            f64::from(v.y) + b.y,
            f64::from(v.z) + b.z,
        )
    }

    /// A climb tracker block in the world, as the game's `[x, y, z]`.
    fn block_at(&self, pos: IVec3) -> [i32; 3] {
        (pos + self.base).to_array()
    }

    fn block_name(&self, pos: IVec3) -> &str {
        let [x, y, z] = self.block_at(pos);
        &self.game.res.facts().get(self.game.world.block(x, y, z)).name
    }

    /// `CollisionContext.of(player)`: the player's feet, sneak and main hand.
    fn collision_context(&self) -> CollisionContext<'_> {
        player_collision_context(self.game)
    }
}

/// `CollisionContext.of(player)`: the player's feet, sneak and main hand.
fn player_collision_context<'a>(g: &'a Game<'_>) -> CollisionContext<'a> {
    let main_hand = g.inventory.get(g.selected).and_then(Option::as_ref);
    let (y, descending) = g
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

/// `level.noCollision(player, aabb)` on world coordinates: the blocks, as the player collides
/// with them. Guess: entity collisions (boats, shulkers) and the world border are left out, as
/// `BodyWorld::no_collision`.
fn player_no_collision(g: &Game<'_>, bounds: Aabb) -> bool {
    let mut scene = collisions::SceneCollisions {
        world: &g.world,
        binding: g.collision,
        subject: g
            .player
            .as_ref()
            .map(|p| horizon_client::collisions::PowderSnowSubject {
                fall_distance: p.fall_distance,
                leather_boots: p.leather_boots,
                ..Default::default()
            }),
    };
    collisions::no_collision_with_context(&mut scene, bounds, player_collision_context(g))
}

impl Game<'_> {
    /// From the `room` mixin: the game's own roomscale move does nothing with Vivecraft in;
    /// `vivecraft_move_in_room` (from the `tick` mixin, just before) moves the player instead.
    /// The game's was a collision move with no vertical part, which put `on_ground` to false
    /// each tick the head moved more than a millimetre (`Entity.move` sets it from a downward
    /// collision), so standing players mined 5 times slower, here and on the server, which
    /// takes `onGround` from the movement packet.
    pub(in crate::game) fn vivecraft_game_room_move(&self, _value: Option<[f32; 2]>) -> Option<[f32; 2]> {
        None
    }

    /// `VRPlayer.doPlayerMoveInRoom`: the player follows the head as it walks in the room
    /// (`horizon_xr::room_offset`, the head from the player's spot), set straight there
    /// (`setPosRaw`, which leaves `onGround`, the velocity and the fall checks alone) where the
    /// player's box fits, else, with `walkUpBlocks` (or holding a ladder with realistic
    /// climbing) and no fall, lifted in 0.1 steps (up to 1 block, 1.6 on a climbable) onto what
    /// the estimated torso is against. A wall that stops it leaves the head past the player,
    /// as in Vivecraft. The `room` mixin keeps the game's own room move (a collision move with
    /// no vertical part, which cleared `on_ground` each tick the head moved) out.
    ///
    /// Vivecraft runs it at the start of `VRPlayer.tick`, at the end of `LocalPlayer.aiStep`
    /// (after the player moved); here at the start of the trackers, just before the move,
    /// which leaves the same order between two moves.
    /// Guess: `roomScaleMovementDelay` (2 ticks after a world scale change) is left out; the
    /// head's spot is the VR layer's (the headset, not `getHeadPivot`'s 10 cm behind the eyes);
    /// a rider is left to `vehicles.rs` (`canRoomscaleDismount`), as the game's move was.
    fn vivecraft_move_in_room(&mut self, settings: &mod_vivecraft::settings::VRSettings, jumping: bool, grabbing_ladder: bool) {
        let Some([ox, oz]) = horizon_xr::room_offset() else {
            return;
        };
        if ox * ox + oz * oz <= 0.0
            || self.sleeping.is_some()
            || self.riding.is_some()
            || self.screen == Screen::Dead
            || jumping
            || grabbing_ladder
        {
            return;
        }
        let jump_factor = self.player.as_ref().map_or(1.0, |p| {
            horizon_client::motion::block_jump_factor_at(
                &self.world,
                &self.motion.blocks,
                &self.loop_context,
                p.position,
                p.ground.supporting_block,
            )
        });
        let Some(p) = self.player.as_ref() else {
            return;
        };
        if p.shift_key_down {
            return;
        }
        let f = f64::from(p.dimensions.width / 2.0);
        let f1 = f64::from(p.dimensions.height);
        let (mut d0, mut d1, mut d2) = (
            p.position.x + f64::from(ox),
            p.position.y,
            p.position.z + f64::from(oz),
        );
        let box_at = |x: f64, y: f64, z: f64, half: f64| {
            Aabb::new(Vec3::new(x - half, y, z - half), Vec3::new(x + half, y + f1, z + half))
        };
        let aabb = box_at(d0, d1, d2, f);
        if player_no_collision(self, aabb) {
            if let Some(p) = self.player.as_mut() {
                p.position = Vec3::new(d0, d1, d2);
                p.fall_distance = 0.0;
            }
            horizon_xr::room_moved([ox, oz]);
            return;
        }
        let climbing = grabbing_ladder && settings.realistic_climb_enabled;
        if !((settings.walk_up_blocks && jump_factor == 1.0 || climbing) && p.fall_distance == 0.0) {
            return;
        }
        // `getEstimatedTorsoPosition`: along the look's flat direction by a quarter of its y.
        let (sy, cy) = p.yaw.to_radians().sin_cos();
        let (sp, cp) = p.pitch.to_radians().sin_cos();
        let look = Vec3::new(f64::from(-sy * cp), f64::from(-sp), f64::from(cy * cp));
        let flat = look.x.hypot(look.z);
        let (fx, fz) = if flat > 0.0 { (look.x / flat, look.z / flat) } else { (0.0, 0.0) };
        let k = f64::from(look.y as f32 * 0.25);
        let torso = (d0 + fx * k, d2 + fz * k);
        let f3 = f64::from(p.dimensions.width * 0.45);
        let d3 = f - f3;
        if player_no_collision(self, box_at(torso.0, d1, torso.1, d3)) {
            return;
        }
        let (d4, d5) = (torso.0 - d0, torso.1 - d2);
        let mut lifted = aabb.move_by(Vec3::new(d4, 0.0, d5));
        let extra = if p.on_climbable && settings.realistic_climb_enabled { 6 } else { 0 };
        for j in 0..=10 + extra {
            lifted = lifted.move_by(Vec3::new(0.0, 0.1, 0.0));
            if player_no_collision(self, lifted) {
                d0 += d4;
                d2 += d5;
                // Guess: Vivecraft sets the position `0.1 * j` up but the box (which the next
                // move collides from) `0.1 * (j + 1)`; Starling's box follows the position, so
                // the position goes where the box was found free.
                d1 +=f64::from(0.1f32 * (j + 1) as f32);
                if let Some(p) = self.player.as_mut() {
                    p.position = Vec3::new(d0, d1, d2);
                    p.fall_distance = 0.0;
                }
                // `setRoomOrigin(roomOrigin + (d4, 0.1 j, d5))`: the room moves with the torso's
                // step, so the head is over the player again.
                horizon_xr::room_moved([ox, oz]);
                // `stepSound(new BlockPos(player.position()), player.position())`.
                let at = [d0.floor() as i32, d1.floor() as i32, d2.floor() as i32];
                let state = self.world.block(at[0], at[1], at[2]);
                let name = &*self.res.facts().get(state).name;
                if !matches!(name, "minecraft:water" | "minecraft:lava") {
                    let above = self.world.block(at[0], at[1] + 1, at[2]);
                    let (at, state) = if &*self.res.facts().get(above).name == "minecraft:snow" {
                        ([at[0], at[1] + 1, at[2]], above)
                    } else {
                        (at, state)
                    };
                    let sounds = self.own_sound_type(at, state, mod_api::BlockSoundCause::Step);
                    self.play_client_player_sound(&sounds.step, sounds.volume, sounds.pitch);
                }
                break;
            }
        }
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
    /// `NetworkHelper.serverAllowsClimbey`, from the server's CLIMBING (network.rs).
    fn server_allows_climbey(&self) -> bool {
        super::fnr_vivecraft_network::vivecraft_server_allows_climbey()
    }
    /// `LocalPlayer.isClimbeyJumpEquipped`: Jump Boots on the feet (`JumpTracker.isBoots`).
    fn climbey_jump_equipped(&self) -> bool {
        vivecraft_is_boots(self.game.armor[3].as_ref())
    }
    /// `getInputAction(keyClimbeyJump).setEnabled(enabled)`.
    fn set_climbey_jump_enabled(&mut self, enabled: bool) {
        CLIMBEY_JUMP_ENABLED.store(enabled, Ordering::Relaxed);
    }
    /// `keyClimbeyJump.isDown()`: both grips, while enabled.
    fn climbey_jump_down(&self) -> bool {
        CLIMBEY_JUMP_ENABLED.load(Ordering::Relaxed) && self.climbey_jump_raw
    }
    fn trigger_haptic_pulse(&mut self, controller: usize, micros: i32) {
        super::fnr_vivecraft_trackers::vivecraft_haptic_pulse(controller, micros);
    }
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

impl ClimbWorld for BodyWorld<'_, '_> {
    fn player_alive(&self) -> bool {
        self.alive()
    }
    fn has_game_mode(&self) -> bool {
        self.game.player.is_some()
    }
    fn free_move(&self) -> bool {
        FREE_MOVE
    }
    fn is_passenger(&self) -> bool {
        self.passenger()
    }
    /// `zza`: last tick's forward input after `modifyInput`.
    fn zza(&self) -> f32 {
        self.player().map_or(0.0, |p| p.applied_input[1])
    }
    /// `xxa`: last tick's strafe input.
    fn xxa(&self) -> f32 {
        self.player().map_or(0.0, |p| p.applied_input[0])
    }
    /// `NetworkHelper.serverAllowsClimbey`, from the server's CLIMBING (network.rs).
    fn server_allows_climbey(&self) -> bool {
        super::fnr_vivecraft_network::vivecraft_server_allows_climbey()
    }
    /// `LocalPlayer.isClimbeyClimbEquipped`: Climb Claws in the main hand or the offhand
    /// (`ClimbTracker.isClaws`).
    fn climbey_climb_equipped(&self) -> bool {
        vivecraft_is_claws(self.game.stack_in(self.game.selected))
            || vivecraft_is_claws(self.game.offhand.as_ref())
    }
    /// `LocalPlayer.isClimbeyJumpEquipped`: Jump Boots on the feet (`JumpTracker.isBoots`).
    fn climbey_jump_equipped(&self) -> bool {
        vivecraft_is_boots(self.game.armor[3].as_ref())
    }
    fn on_ground(&self) -> bool {
        self.grounded()
    }
    fn set_on_ground(&mut self, on_ground: bool) {
        if let Some(p) = self.player_mut() {
            p.ground.on_ground = on_ground;
        }
    }
    fn flying(&self) -> bool {
        self.player().is_some_and(|p| p.flying)
    }
    /// `getInputAction(keyClimbeyGrab).setEnabled(controller, enabled)`.
    fn set_climbey_grab_enabled(&mut self, controller: usize, enabled: bool) {
        if let Some(e) = CLIMBEY_GRAB_ENABLED.get(controller) {
            e.store(enabled, Ordering::Relaxed);
        }
    }
    /// `keyClimbeyGrab.isDown(controller)`: the hand's trigger or grip, while the action is
    /// enabled and not unpressed.
    fn climbey_grab_down(&self, controller: usize) -> bool {
        controller < 2
            && vivecraft_climbey_grab_owns(controller)
            && self.climbey_grab_raw[controller]
            && !CLIMBEY_GRAB_UNPRESSED[controller].load(Ordering::Relaxed)
    }
    /// `keyClimbeyGrab.unpressKey(controller)`.
    fn unpress_climbey_grab(&mut self, controller: usize) {
        if let Some(u) = CLIMBEY_GRAB_UNPRESSED.get(controller) {
            u.store(true, Ordering::Relaxed);
        }
    }
    /// `keyClimbeyJump.isDown()`: both grips, while enabled.
    fn climbey_jump_down(&self) -> bool {
        CLIMBEY_JUMP_ENABLED.load(Ordering::Relaxed) && self.climbey_jump_raw
    }
    fn trigger_haptic_pulse(&mut self, controller: usize, micros: i32) {
        super::fnr_vivecraft_trackers::vivecraft_haptic_pulse(controller, micros);
    }
    fn set_no_gravity(&mut self, no_gravity: bool) {
        if let Some(p) = self.player_mut() {
            set_player_no_gravity(p, no_gravity);
        }
    }
    fn climb_block(&self, pos: IVec3) -> ClimbBlock {
        let [x, y, z] = self.block_at(pos);
        let state = self.game.world.block(x, y, z);
        let name = &*self.game.res.facts().get(state).name;
        let properties = self
            .game
            .pack
            .assets
            .registry
            .state(state)
            .map(|s| &s.properties);
        let property = |key: &str| {
            properties
                .and_then(|p| p.get(key))
                .map_or("", String::as_str)
        };
        match name {
            "minecraft:ladder" => ClimbBlock::Ladder(match property("facing") {
                "south" => VrDirection::South,
                "west" => VrDirection::West,
                "east" => VrDirection::East,
                // A ladder's `FACING` is horizontal; north is its default.
                _ => VrDirection::North,
            }),
            "minecraft:vine" => ClimbBlock::Vine {
                north: property("north") == "true",
                east: property("east") == "true",
                south: property("south") == "true",
                west: property("west") == "true",
            },
            _ => ClimbBlock::Other,
        }
    }
    /// `getCollisionShape(level, pos)`'s bounds, under the empty collision context.
    fn collision_bounds(&self, pos: IVec3) -> Option<VrAabb> {
        let bounds = self.game.block_collision_shape(self.block_at(pos)).bounds()?;
        let corner = |f: fn(Aabb, Axis) -> f64| {
            RVec3::new(
                f(bounds, Axis::X) as f32,
                f(bounds, Axis::Y) as f32,
                f(bounds, Axis::Z) as f32,
            )
        };
        Some(VrAabb::new(corner(Aabb::min), corner(Aabb::max)))
    }
    fn can_occlude(&self, pos: IVec3) -> bool {
        let [x, y, z] = self.block_at(pos);
        self.game.res.facts().get(self.game.world.block(x, y, z)).can_occlude
    }
    fn block_id(&self, pos: IVec3) -> String {
        self.block_name(pos).to_owned()
    }
    fn position(&self) -> RVec3 {
        self.player().map_or(RVec3::ZERO, |p| self.local(p.position))
    }
    fn set_pos(&mut self, pos: RVec3) {
        let at = self.global(pos);
        if let Some(p) = self.player_mut() {
            p.position = at;
        }
    }
    fn set_old_pos(&mut self, pos: RVec3) {
        let at = self.global(pos);
        if let Some(p) = self.player_mut() {
            p.old_position = at;
        }
    }
    fn bounding_box(&self) -> VrAabb {
        let Some(p) = self.player() else {
            return VrAabb::new(RVec3::ZERO, RVec3::ZERO);
        };
        let b = p.bounds();
        let at = |axis_of: fn(Aabb, Axis) -> f64| {
            self.local(Vec3::new(
                axis_of(b, Axis::X),
                axis_of(b, Axis::Y),
                axis_of(b, Axis::Z),
            ))
        };
        VrAabb::new(at(Aabb::min), at(Aabb::max))
    }
    /// `level.noCollision(player, aabb)`: the blocks, as the player collides with them.
    /// Guess: entity collisions (boats, shulkers) and the world border are left out.
    fn no_collision(&self, aabb: &VrAabb) -> bool {
        let bounds = Aabb::new(self.global(aabb.min), self.global(aabb.max));
        let g = &*self.game;
        let mut scene = collisions::SceneCollisions {
            world: &g.world,
            binding: g.collision,
            subject: g
                .player
                .as_ref()
                .map(|p| horizon_client::collisions::PowderSnowSubject {
                    fall_distance: p.fall_distance,
                    leather_boots: p.leather_boots,
                    ..Default::default()
                }),
        };
        collisions::no_collision_with_context(&mut scene, bounds, self.collision_context())
    }
    fn delta_movement(&self) -> RVec3 {
        self.player().map_or(RVec3::ZERO, |p| to_r(p.velocity))
    }
    fn set_delta_movement(&mut self, v: RVec3) {
        if let Some(p) = self.player_mut() {
            p.velocity = to_h(v);
        }
    }
    fn set_fall_distance(&mut self, d: f32) {
        if let Some(p) = self.player_mut() {
            p.fall_distance = f64::from(d);
        }
    }
    fn cause_food_exhaustion(&mut self, amount: f32) {
        if let Some(p) = self.player_mut() {
            p.cause_food_exhaustion(amount);
        }
    }
    /// `LocalPlayer.stepSound`: the block's step sound (snow on it wins), not for a liquid.
    fn step_sound(&mut self, block: IVec3, _pos: RVec3) {
        if matches!(self.block_name(block), "minecraft:water" | "minecraft:lava") {
            return;
        }
        let above = block + IVec3::Y;
        let at = if self.block_name(above) == "minecraft:snow" {
            above
        } else {
            block
        };
        let at = self.block_at(at);
        let state = self.game.world.block(at[0], at[1], at[2]);
        let sounds = self
            .game
            .own_sound_type(at, state, mod_api::BlockSoundCause::Step);
        // At the player (Vivecraft plays it where the hand grabbed).
        self.game
            .play_client_player_sound(&sounds.step, sounds.volume, sounds.pitch);
    }
    /// No-op, as in Vivecraft 1.18 (its particles are never added).
    fn block_dust(&mut self, _pos: RVec3, _count: i32, _block: IVec3, _scale: f32, _velocity: f32) {}
    /// Guess: single player (Starling's integrated server, "local") is Vivecraft's
    /// `isLocalServer`.
    fn is_local_server(&self) -> bool {
        self.game
            .remote
            .as_ref()
            .is_none_or(|r| r.session.address == "local")
    }
    /// Guess: the integrated server runs on its own thread here, so its player's fall distance
    /// is reset by the CLIMBING packet, which it takes as a Vivecraft server (network.rs).
    fn reset_server_player_fall_distance(&mut self) {
        self.game.vivecraft_send_climbing();
    }
    /// CLIMBING (network.rs).
    fn send_climbing_packet(&mut self) {
        self.game.vivecraft_send_climbing();
    }
    fn controller_net_movement(&self, c: usize, seconds: f64) -> RVec3 {
        self.hist.controller[c].net_movement(seconds, self.now)
    }
    fn controller_average_speed(&self, c: usize, seconds: f64) -> f64 {
        self.hist.controller[c].average_speed(seconds, self.now)
    }
    fn jump_effect_amplifier(&self) -> Option<i32> {
        self.player().and_then(|p| p.status.jump_boost)
    }
    /// Guess: the room meets the world at the player's eyes (`RoomPoses::anchor`), which
    /// follow the player by themselves, as they do after Vivecraft's snap.
    fn snap_room_origin_to_player_entity(&mut self, _reset: bool, _instant: bool) {}
}

impl CrawlWorld for BodyWorld<'_, '_> {
    /// `NetworkHelper.serverAllowsCrawling`, from the server's CRAWL (network.rs); off on a
    /// server without Vivecraft, as in Vivecraft.
    fn server_allows_crawling(&self) -> bool {
        super::fnr_vivecraft_network::vivecraft_server_allows_crawling()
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
    fn send_crawl_packet(&mut self, crawling: bool) {
        self.game.vivecraft_send_crawl(crawling);
    }
    fn hmd_pivot_average_y(&self, seconds: f64) -> f64 {
        f64::from(self.hist.hmd_pivot.average_position(seconds, self.now).y)
    }
    /// `vrPlayer.worldScale`, as the VR layer draws the room (xr.rs).
    fn world_scale(&self) -> f32 {
        super::fnr_vivecraft_xr::vivecraft_world_scale()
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
        super::fnr_vivecraft_xr::vivecraft_publish_body(self.player.as_ref(), state.crawl.crawlsteresis);
        let settings = mod_vivecraft::settings::shared().clone();
        // Vivecraft's controller order (0 the main hand: the left one with `reverseHands`).
        let poses = super::fnr_vivecraft_movement::vivecraft_room_poses(&settings);
        let now = state.start.elapsed().as_millis() as i64;

        // Not in VR, or no world: nothing to track, and the sneak this file held lets go.
        // Temporary trace: the sneak key this file held last tick, let go of by someone else
        // since (a toggle's `sync_toggle` lets go of the key whoever holds it).
        if state.holding_sneak && !self.keys.held_by(&KeyCode::ShiftLeft, Source::Mod) {
            state.sneak_trace.dropped += 1;
        }
        let Some(hmd) = poses.hmd.filter(|_| self.player.is_some()) else {
            TRACKER_SNEAK.store(false, Ordering::Relaxed);
            self.vivecraft_hold_sneak(state, false);
            if std::mem::take(&mut state.no_gravity)
                && let Some(p) = self.player.as_mut()
            {
                set_player_no_gravity(p, false);
            }
            self.vivecraft_vehicles_idle();
            *CLIMB_STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                Default::default();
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
            for (c, pose) in controllers.into_iter().enumerate() {
                state.hist.controller[c].add(pose.position, now);
                state.hist.controller_forward[c].add(pose.direction(), now);
                state.hist.controller_up[c].add(pose.custom_vector(RVec3::Y), now);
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

        // The climb tracker's coordinates: from a block near the player, moved (with the
        // tracker's world positions) once the player is 64 blocks from it.
        let feet = self.player.as_ref().map_or(Vec3::new(0.0, 0.0, 0.0), |p| p.position);
        let here = IVec3::new(
            feet.x.floor() as i32,
            feet.y.floor() as i32,
            feet.z.floor() as i32,
        );
        let base = match state.climb_base {
            Some(b) if (here - b).abs().max_element() <= 64 => b,
            old => {
                if let Some(old) = old {
                    let shift = (here - old).as_vec3();
                    for i in 0..2 {
                        state.climb.latch_start[i] -= shift;
                        state.climb.latch_start_body[i] -= shift;
                    }
                }
                state.climb_base = Some(here);
                here
            }
        };
        // `vrdata_world_pre` for the climb tracker, which looks up blocks with it: in the world
        // (from `base`), as the VR layer draws the hands, `eye + rotY(yaw)(p - anchor)`.
        // At `worldScale`, as the VR layer draws it.
        // `VRPlayer.tick`: `doPlayerMoveInRoom`, then the trackers.
        self.vivecraft_move_in_room(&settings, state.jump.isjumping(), state.climb.is_grabbing_ladder());

        let climb_world_pre = self.eye_position().map(|eye| {
            let b = base.as_dvec3();
            let eye = RVec3::new(
                (eye[0] - b.x) as f32,
                (eye[1] - b.y) as f32,
                (eye[2] - b.z) as f32,
            );
            // The room point at the eyes, raised as `room_pre` is. Guess: before the VR layer
            // has an anchor, the head is on it (as the VR layer does).
            let anchor = poses.anchor.map_or(hmd.position, |a| a + RVec3::Y * lift);
            let ws = super::fnr_vivecraft_xr::vivecraft_world_scale();
            let origin = eye - turn_pose(DevicePose { position: anchor, ..hmd }, rotation).position * ws;
            let at = |pose: DevicePose| {
                let turned = turn_pose(pose, rotation);
                DevicePose {
                    position: turned.position * ws + origin,
                    ..turned
                }
            };
            VRData {
                hmd: at(hmd),
                c0: at(controllers[0]),
                c1: at(controllers[1]),
                origin,
                rotation_radians: rotation,
                world_scale: ws,
            }
        });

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
        // `keyClimbeyGrab`/`keyClimbeyJump` (oculus_defaults.json's `/actions/contextual`):
        // mcvr's buttons are [right, left], Vivecraft controller `c` swapped with `reverseHands`.
        let buttons = mod_vivecraft::provider::mcvr::buttons();
        let climbey_grab_raw = [0, 1].map(|c| {
            let b = if settings.reverse_hands { 1 - c } else { c };
            buttons.ingame && (buttons.trigger[b] || buttons.grip[b])
        });
        let climbey_jump_raw = buttons.ingame && buttons.grip[0] && buttons.grip[1];
        for c in 0..2 {
            if !climbey_grab_raw[c] {
                CLIMBEY_GRAB_UNPRESSED[c].store(false, Ordering::Relaxed);
            }
        }
        let mut w = BodyWorld {
            game: self,
            hist,
            now,
            base,
            climbey_grab_raw,
            climbey_jump_raw,
        };

        // `VRPlayer.tick`'s climb tracker (before the jump tracker, as `VRPlayer.trackers`),
        // with the server's CLIMBING block list (network.rs).
        (climb.serverblockmode, climb.blocklist) =
            super::fnr_vivecraft_network::vivecraft_climb_blocks();
        climb.idle_tick(&mut w, &settings);
        match climb_world_pre.as_ref() {
            Some(climb_world_pre) if climb.is_active(&w, &settings) => {
                climb.do_process(&mut w, &settings, &room_pre, climb_world_pre);
            }
            _ => climb.reset(&mut w),
        }

        // `VRPlayer.tick`: each tracker's idleTick, then doProcess when active, else reset.
        let climbey_grabbing = climb.is_climbey_climb_equipped(&w) && climb.is_grabbing_ladder();
        jump.idle_tick(&mut w, &settings, climbey_grabbing);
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
        let climbey_climb = climb.is_climbey_climb(&w, &settings);
        let climbey_grab_down = [w.climbey_grab_down(0), w.climbey_grab_down(1)];

        // The vehicle trackers (`RowTracker`, `HorseTracker`, `VehicleTracker`) and the
        // spyglass's lenses (`vehicles.rs`).
        let jumping = jump.isjumping();
        let grabbing_ladder = climb.is_grabbing_ladder();
        let vehicle_frame = super::fnr_vivecraft_vehicles::VehicleFrame {
            settings: &settings,
            poses: &poses,
            lift,
            room_pre: &room_pre,
            world_pre: &world_pre,
            hist: super::fnr_vivecraft_vehicles::VehicleHistories {
                controller: &hist.controller,
                forward: &hist.controller_forward,
                up: &hist.controller_up,
                now,
            },
            jumping,
            grabbing_ladder,
        };
        self.vivecraft_vehicles_tick(&vehicle_frame, sneak);
        // The climb's no-gravity, again each tick it holds on (the server's attribute updates
        // replace the player's modifiers), and the hands' view of the climb.
        let grabbing = [climb.is_grabbing_ladder_with(0), climb.is_grabbing_ladder_with(1)];
        let holding = grabbing[0] || grabbing[1];
        if (holding || state.no_gravity)
            && let Some(p) = self.player.as_mut()
        {
            set_player_no_gravity(p, holding);
        }
        state.no_gravity = holding;
        *CLIMB_STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = (
            ClimbState {
                grabbing_ladder: grabbing,
                climbey_climb,
                climbey_grab_down,
            },
            state.jump.isjumping(),
        );

        // `VivecraftMovementInput.tick`: shiftKeyDown = (sneakCounter > 0 || sneakOverride ||
        // keyShift.isDown()) && screen == null. The sneak key is held as a mod holds it (the
        // keyboard's own sneak and a toggle are untouched), for the next tick's keys.
        // The sneak goes straight into the next tick's input too (`vivecraft_movement_keys`),
        // as Vivecraft's does: the held key alone could be let go of between ticks by
        // Starling's toggle sync (`sync_toggle` drops a key whoever holds it), which made the
        // player stand up for a tick now and then. The held key stays for the code that reads
        // the sneak mapping itself (mounts, leads, boats, interactions).
        let want = (state.sneak.sneak_counter > 0 || state.sneak.sneak_override) && !screen_open;
        TRACKER_SNEAK.store(want, Ordering::Relaxed);
        self.vivecraft_hold_sneak(state, want);
        let pivot_y = f64::from(state.hist.hmd_pivot.latest().unwrap_or_default().y);
        self.vivecraft_sneak_trace(state, pivot_y);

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

    /// Temporary: "Starling VR: sneak: ..." every 500 ms at most while the sneak changes (or the
    /// held key was let go of by someone else): the tracker's sneak, the player's
    /// `isShiftKeyDown`, its pose and eye height, on the ground, walking (the input), the crawl,
    /// and the head's pivot height in the room.
    fn vivecraft_sneak_trace(&mut self, state: &mut BodyState, pivot_y: f64) {
        let Some(p) = self.player.as_ref() else {
            return;
        };
        let walking = p.applied_input[0] != 0.0 || p.applied_input[1] != 0.0;
        let now = (
            state.sneak.sneak_override,
            p.shift_key_down,
            p.pose == horizon_client::pose::Pose::Crouching,
            p.ground.on_ground,
            walking,
            state.crawl.crawling,
        );
        let t = &mut state.sneak_trace;
        if t.last != Some(now) {
            t.changes += 1;
            t.last = Some(now);
        }
        if (t.changes == 0 && t.dropped == 0) || t.logged.is_some_and(|at| at.elapsed().as_millis() < 500) {
            return;
        }
        log::info!(
            "Starling VR: sneak: override {} counter {} shift_key_down {} crouching {} eye {:.2} on ground {} walking {} crawling {} pivot y {:.2} sneak key {} key let go {}x, {} changes",
            now.0,
            state.sneak.sneak_counter,
            now.1,
            now.2,
            p.dimensions.eye_height,
            now.3,
            now.4,
            now.5,
            pivot_y,
            self.keys.held(horizon_client::actions::Action::Sneak),
            t.dropped,
            t.changes,
        );
        t.changes = 0;
        t.dropped = 0;
        t.logged = Some(Instant::now());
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
