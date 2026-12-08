//! `EatingTracker`: food (or a drink) held to the mouth is eaten.

use glam::Vec3;

use crate::gameplay::trackers::interact_tracker::{InteractionHand, VRData};
use crate::gameplay::trackers::swing_tracker::Vec3History;
use crate::settings::VRSettings;

/// `UseAnim`: how an item is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UseAnim {
    None,
    Eat,
    Drink,
    Block,
    Bow,
    Spear,
    Crossbow,
    Spyglass,
}

/// What `EatingTracker` reads of the player and does.
pub trait EatingGame {
    /// `mc.player != null`.
    fn has_player(&self) -> bool;
    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    /// `isAlive()`.
    fn is_alive(&self) -> bool;
    /// `isSleeping()`.
    fn is_sleeping(&self) -> bool;
    /// `getItemInHand(hand).getUseAnimation()`.
    fn use_animation(&self, hand: InteractionHand) -> UseAnim;
    /// `getItemInHand(hand) == ItemStack.EMPTY`. Vivecraft compares with the `EMPTY`
    /// instance; an empty stack is taken as that.
    fn is_empty(&self, hand: InteractionHand) -> bool;
    /// `gameMode.useItem(player, level, hand).consumesAction()`.
    fn use_item(&mut self, hand: InteractionHand) -> bool;
    /// `gameRenderer.itemInHandRenderer.itemUsed(hand)`.
    fn item_used(&mut self, hand: InteractionHand);
    /// `player.getUseItemRemainingTicks()`.
    fn use_item_remaining_ticks(&self) -> i32;
    /// `mc.vr.triggerHapticPulse(controller, duration)`, in microseconds.
    fn trigger_haptic_pulse(&mut self, controller: usize, duration: i32);
    /// `Util.getMillis()`.
    fn millis(&self) -> i64;
}

/// `EatingTracker`'s fields.
#[derive(Clone, Debug)]
pub struct EatingTracker {
    mouthto_eye_distance: f32,
    threshold: f32,
    pub eating: [bool; 2],
    eattime: i32,
    eat_start: i64,
}

impl Default for EatingTracker {
    fn default() -> Self {
        Self {
            mouthto_eye_distance: 0.0,
            threshold: 0.25,
            eating: [false; 2],
            eattime: 2100,
            eat_start: 0,
        }
    }
}

impl EatingTracker {
    /// `isEating`.
    pub fn is_eating(&self) -> bool {
        self.eating[0] || self.eating[1]
    }

    /// `isActive`: food or drink in either hand.
    pub fn is_active<G: EatingGame>(&self, game: &G, settings: &VRSettings) -> bool {
        if settings.seated {
            return false;
        } else if !game.has_player() {
            return false;
        } else if !game.has_game_mode() {
            return false;
        } else if !game.is_alive() {
            return false;
        } else if game.is_sleeping() {
            return false;
        }
        let useanim = game.use_animation(InteractionHand::MainHand);
        if useanim == UseAnim::Eat || useanim == UseAnim::Drink {
            return true;
        }
        let useanim1 = game.use_animation(InteractionHand::OffHand);
        if useanim1 == UseAnim::Eat || useanim1 == UseAnim::Drink {
            return true;
        }
        false
    }

    /// `reset(player)`.
    pub fn reset(&mut self) {
        self.eating[0] = false;
        self.eating[1] = false;
    }

    /// `doProcess`: `room_pre` is `vrPlayer.vrdata_room_pre`; `controller_history` is
    /// `mc.vr.controllerHistory` (the controllers' room positions).
    pub fn do_process<G: EatingGame>(
        &mut self,
        game: &mut G,
        room_pre: &VRData,
        controller_history: &[Vec3History; 2],
    ) {
        let vec3 = room_pre.hmd.position();
        let vec31 = room_pre
            .get_controller(0)
            .custom_vector(Vec3::new(0.0, -self.mouthto_eye_distance, 0.0))
            + vec3;
        let now = game.millis();
        for i in 0..2 {
            let mut vec32 = controller_history[i].average_position(0.333, now)
                + room_pre.get_controller(i).custom_vector(Vec3::new(0.0, 0.0, -0.1));
            vec32 += room_pre.get_controller(i).direction() * 0.1;
            if vec31.distance(vec32) < self.threshold {
                let hand = InteractionHand::of(i);
                if !game.is_empty(hand) {
                    let anim = game.use_animation(hand);
                    // This reads "not a drink held upright, and food": drinks are never
                    // taken here. Kept.
                    if (anim != UseAnim::Drink
                        || !(room_pre.get_controller(i).custom_vector(Vec3::Y).y > 0.0))
                        && anim == UseAnim::Eat
                    {
                        let j = 2;
                        if !self.eating[i] && game.use_item(hand) {
                            game.item_used(hand);
                            self.eating[i] = true;
                            self.eat_start = game.millis();
                        }
                        if self.eating[i] {
                            let k = i64::from(game.use_item_remaining_ticks());
                            if k > 0 && k % 5 <= j {
                                game.trigger_haptic_pulse(i, 700);
                            }
                        }
                        if game.millis() - self.eat_start > i64::from(self.eattime) {
                            self.eating[i] = false;
                        }
                    }
                }
            } else {
                self.eating[i] = false;
            }
        }
    }
}
