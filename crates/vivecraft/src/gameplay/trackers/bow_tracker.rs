//! `BowTracker`: the bow drawn with both hands. The arrow hand brought to the bow notches the
//! arrow; holding attack and pulling back draws it, letting go shoots, as hard as it was
//! drawn (sent to the server as Vivecraft's `DRAW` packet).

use glam::Vec3;

use crate::gameplay::trackers::EntryPoint;
use crate::gameplay::trackers::eating_tracker::UseAnim;
use crate::gameplay::trackers::interact_tracker::{InteractionHand, VRData};
use crate::settings::VRSettings;
use crate::settings::vr_settings::BowMode;

/// What `isBow` reads of an `ItemStack`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BowItem {
    /// `itemStack == ItemStack.EMPTY`. Vivecraft compares with the `EMPTY` instance; an empty
    /// stack is taken as that.
    pub is_empty: bool,
    /// `getItem() == Items.BOW`.
    pub is_vanilla_bow: bool,
    /// `getItem().getUseAnimation(itemStack)`.
    pub use_animation: UseAnim,
}

/// `isBow(itemStack)`.
pub fn is_bow(item: &BowItem, settings: &VRSettings) -> bool {
    if item.is_empty {
        false
    } else if settings.bow_mode == BowMode::Off {
        false
    } else if settings.bow_mode == BowMode::Vanilla {
        item.is_vanilla_bow
    } else {
        item.use_animation == UseAnim::Bow
    }
}

/// `isHoldingBow(e, hand)`: `item` is `e.getItemInHand(hand)`.
pub fn is_holding_bow(item: &BowItem, settings: &VRSettings) -> bool {
    if settings.seated { false } else { is_bow(item, settings) }
}

/// `isHoldingBowEither(e)`.
pub fn is_holding_bow_either(main: &BowItem, off: &BowItem, settings: &VRSettings) -> bool {
    is_holding_bow(main, settings) || is_holding_bow(off, settings)
}

/// What `BowTracker` reads of the player and does.
pub trait BowGame {
    /// `mc.player != null`.
    fn has_player(&self) -> bool;
    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    /// `isAlive()`.
    fn is_alive(&self) -> bool;
    /// `isSleeping()`.
    fn is_sleeping(&self) -> bool;
    /// `getItemInHand(hand)`, as `isBow` reads it.
    fn bow_item(&self, hand: InteractionHand) -> BowItem;
    /// `player.getProjectile(mainHandItem) != ItemStack.EMPTY`: an arrow to shoot from the
    /// main-hand bow.
    fn has_projectile(&self) -> bool;
    /// `getMainHandItem().is(ItemTags.ARROWS)`.
    fn main_hand_is_arrow(&self) -> bool;
    /// `getItemInHand(hand).getUseDuration()`.
    fn use_duration(&self, hand: InteractionHand) -> i32;
    /// `player.getBbHeight()`.
    fn bb_height(&self) -> f32;
    /// `player.setItemInUseClient(hand's item, hand)`, or with `ItemStack.EMPTY` when
    /// `in_use` is false.
    fn set_item_in_use_client(&mut self, hand: InteractionHand, in_use: bool);
    /// `player.setItemInUseCountClient(count)`.
    fn set_item_in_use_count_client(&mut self, count: i32);
    /// `gameMode.useItem(player, level, hand)`.
    fn use_item(&mut self, hand: InteractionHand);
    /// `gameMode.releaseUsingItem(player)`.
    fn release_using_item(&mut self);
    /// Sends Vivecraft's `DRAW` packet with the draw (0 to 1).
    fn send_draw(&mut self, draw: f32);
    /// `mc.vr.triggerHapticPulse(controller, duration)`, in microseconds.
    fn trigger_haptic_pulse(&mut self, controller: usize, duration: i32);
    /// `Util.getMillis()`.
    fn millis(&self) -> i64;
}

/// `BowTracker`'s fields.
#[derive(Clone, Debug)]
pub struct BowTracker {
    lastcontrollers_dist: f64,
    lastcontrollers_dot: f64,
    controllers_dist: f64,
    controllers_dot: f64,
    current_draw: f64,
    last_draw: f64,
    pub is_drawing: bool,
    pressed: bool,
    lastpressed: bool,
    can_draw: bool,
    lastcan_draw: bool,
    pub start_draw_time: i64,
    max_draw: f64,
    max_draw_millis: i64,
    aim: Option<Vec3>,
    ts_notch: f32,
    hapcounter: i32,
    lasthap_step: i32,
}

impl Default for BowTracker {
    fn default() -> Self {
        Self {
            lastcontrollers_dist: 0.0,
            lastcontrollers_dot: 0.0,
            controllers_dist: 0.0,
            controllers_dot: 0.0,
            current_draw: 0.0,
            last_draw: 0.0,
            is_drawing: false,
            pressed: false,
            lastpressed: false,
            can_draw: false,
            lastcan_draw: false,
            start_draw_time: 0,
            max_draw: 0.0,
            max_draw_millis: 1100,
            aim: None,
            ts_notch: 0.0,
            hapcounter: 0,
            lasthap_step: 0,
        }
    }
}

impl BowTracker {
    /// `notchDotThreshold`: the most degrees the arrow may be off the bow to notch.
    const NOTCH_DOT_THRESHOLD: f64 = 20.0;

    /// `getAimVector`: `None` until the first `doProcess` (Java's `null`).
    pub fn get_aim_vector(&self) -> Option<Vec3> {
        self.aim
    }

    /// `getDrawPercent`.
    pub fn get_draw_percent(&self) -> f32 {
        (self.current_draw / self.max_draw) as f32
    }

    /// `isNotched`.
    pub fn is_notched(&self) -> bool {
        self.can_draw || self.is_drawing
    }

    /// `isActive`.
    pub fn is_active<G: BowGame>(&self, game: &G, settings: &VRSettings) -> bool {
        if !game.has_player() {
            false
        } else if !game.has_game_mode() {
            false
        } else if !game.is_alive() {
            false
        } else if game.is_sleeping() {
            false
        } else {
            is_holding_bow(&game.bow_item(InteractionHand::MainHand), settings)
                || is_holding_bow(&game.bow_item(InteractionHand::OffHand), settings)
        }
    }

    /// `isCharged`: drawn long enough.
    pub fn is_charged(&self, now: i64) -> bool {
        now - self.start_draw_time >= self.max_draw_millis
    }

    /// `reset(player)`.
    pub fn reset(&mut self) {
        self.is_drawing = false;
    }

    /// `getEntryPoint`.
    pub fn get_entry_point(&self) -> EntryPoint {
        EntryPoint::SpecialItems
    }

    /// The last frame's distance, angle, press, draw and notch (`last*` fields), which
    /// Vivecraft keeps but never reads.
    pub fn last_state(&self) -> (f64, f64, bool, f64, bool) {
        (
            self.lastcontrollers_dist,
            self.lastcontrollers_dot,
            self.lastpressed,
            self.last_draw,
            self.lastcan_draw,
        )
    }

    /// `doProcess`: `vrdata` is `vrPlayer.vrdata_world_render`, or `vrdata_world_pre` when
    /// there is none yet; `attack_down` is `mc.options.keyAttack.isDown()`.
    pub fn do_process<G: BowGame>(
        &mut self,
        game: &mut G,
        settings: &VRSettings,
        vrdata: &VRData,
        attack_down: bool,
    ) {
        if settings.seated {
            self.aim = Some(vrdata.get_controller(0).custom_vector(Vec3::new(0.0, 0.0, 1.0)));
            return;
        }
        self.lastcontrollers_dist = self.controllers_dist;
        self.lastcontrollers_dot = self.controllers_dot;
        self.lastpressed = self.pressed;
        self.last_draw = self.current_draw;
        self.lastcan_draw = self.can_draw;
        self.max_draw = f64::from(game.bb_height()) * 0.22;
        let vec3 = vrdata.get_controller(0).position();
        let vec31 = vrdata.get_controller(1).position();
        self.controllers_dist = f64::from(vec31.distance(vec3));
        let vec32 = Vec3::new(0.0, 1.0, 0.0);
        let vec33 = vrdata.get_hand(1).custom_vector(vec32) * (self.max_draw * 0.5) as f32 + vec31;
        let d0 = f64::from(vec3.distance(vec33));
        self.aim = Some((vec3 - vec31).normalize());
        let vector3 = vrdata.get_controller(0).custom_vector(Vec3::new(0.0, 0.0, -1.0));
        let vector31 = vrdata.get_hand(1).custom_vector(Vec3::new(0.0, -1.0, 0.0));
        // A dot a hair over 1 makes acos NaN, which never notches; kept.
        self.controllers_dot = f64::from(vector31.dot(vector3)).acos().to_degrees();
        self.pressed = attack_down;
        let f = (0.15 * f64::from(vrdata.world_scale)) as f32;
        let flag = is_holding_bow(&game.bow_item(InteractionHand::MainHand), settings);
        let interactionhand = if flag { InteractionHand::MainHand } else { InteractionHand::OffHand };
        // `itemstack` (the arrow) != EMPTY; `itemstack1` is the bow, in `interactionhand`.
        let has_arrow = if flag { game.has_projectile() } else { game.main_hand_is_arrow() };
        let i = game.use_duration(interactionhand);
        let j = game.use_duration(interactionhand) - 15;
        let k = 0;

        if has_arrow && d0 <= f64::from(f) && self.controllers_dot <= Self::NOTCH_DOT_THRESHOLD {
            if !self.can_draw {
                self.start_draw_time = game.millis();
            }
            self.can_draw = true;
            // Vivecraft keeps the notch time in a float, losing milliseconds as the clock
            // grows; kept.
            self.ts_notch = game.millis() as f32;
            if !self.is_drawing {
                game.set_item_in_use_client(interactionhand, true);
                game.set_item_in_use_count_client(i);
            }
        } else if game.millis() as f32 - self.ts_notch > 500.0 {
            self.can_draw = false;
            game.set_item_in_use_client(interactionhand, false);
        }

        if !self.is_drawing && self.can_draw && self.pressed && !self.lastpressed {
            self.is_drawing = true;
            game.use_item(interactionhand);
        }

        if self.is_drawing && !self.pressed && self.lastpressed && f64::from(self.get_draw_percent()) > 0.0 {
            game.trigger_haptic_pulse(0, 500);
            game.trigger_haptic_pulse(1, 3000);
            game.send_draw(self.get_draw_percent());
            game.release_using_item();
            game.send_draw(0.0);
            self.is_drawing = false;
        }

        if !self.pressed {
            self.is_drawing = false;
        }

        if !self.is_drawing && self.can_draw && !self.lastcan_draw {
            game.trigger_haptic_pulse(1, 800);
            game.trigger_haptic_pulse(0, 800);
        }

        if self.is_drawing {
            self.current_draw = self.controllers_dist - f64::from(f);
            if self.current_draw > self.max_draw {
                self.current_draw = self.max_draw;
            }
            let mut j1 = 0;
            if self.get_draw_percent() > 0.0 {
                j1 = (self.get_draw_percent() * 500.0) as i32 + 700;
            }
            game.set_item_in_use_client(interactionhand, true);
            let d1 = f64::from(self.get_draw_percent());
            if d1 >= 1.0 {
                game.set_item_in_use_count_client(k);
            } else if d1 > 0.4 {
                game.set_item_in_use_count_client(j);
            } else {
                game.set_item_in_use_count_client(i);
            }
            let i1 = (d1 * 4.0 * 4.0 * 3.0) as i32;
            if i1 % 2 == 0 && self.lasthap_step != i1 {
                game.trigger_haptic_pulse(0, j1);
                if d1 == 1.0 {
                    game.trigger_haptic_pulse(1, j1);
                }
            }
            if self.is_charged(game.millis()) && self.hapcounter % 4 == 0 {
                game.trigger_haptic_pulse(1, 200);
            }
            self.lasthap_step = i1;
            self.hapcounter += 1;
        } else {
            self.hapcounter = 0;
            self.lasthap_step = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bow_modes() {
        let mut settings = VRSettings::default();
        let crossbow = BowItem { is_empty: false, is_vanilla_bow: false, use_animation: UseAnim::Bow };
        settings.bow_mode = BowMode::On;
        assert!(is_bow(&crossbow, &settings));
        settings.bow_mode = BowMode::Vanilla;
        assert!(!is_bow(&crossbow, &settings));
        settings.bow_mode = BowMode::Off;
        assert!(!is_bow(&crossbow, &settings));
        settings.bow_mode = BowMode::On;
        settings.seated = true;
        assert!(!is_holding_bow(&crossbow, &settings));
    }

    #[test]
    fn draw_percent_is_the_draw_over_max() {
        let b = BowTracker { current_draw: 0.198, max_draw: 1.8 * 0.22, ..BowTracker::default() };
        assert!((b.get_draw_percent() - 0.5).abs() < 1e-6);
        assert!(!b.is_notched());
    }
}
