//! The body's own motions, as Vivecraft reads them from the headset: a real jump jumps
//! (`JumpTracker`: the head rising fast above standing height) and a real crouch sneaks
//! (`SneakTracker`: the head below standing height by `sneakThreshold`).
//!
//! Only without a VR mod (`ext`): with one set (Vivecraft, which runs its own ported trackers
//! on the game's side) lib.rs leaves this off and `body_motion` stays at rest, so only one
//! detector is live.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How far the head rises within `JUMP_WINDOW` for a jump (Vivecraft: 0.1 m in 0.25 s), and how
/// far above standing height it has to be (its `jumpThreshold`, 0.05 m).
const JUMP_RISE: f32 = 0.1;
const JUMP_WINDOW: Duration = Duration::from_millis(250);
const JUMP_ABOVE: f32 = 0.05;
/// How long a jump holds the jump key, for the game to see it.
const JUMP_HOLD: Duration = Duration::from_millis(150);
/// How far below standing height the head is for sneaking (Vivecraft's `sneakThreshold`).
const SNEAK_BELOW: f32 = 0.4;
/// Standing taller for this long raises the standing height (the player stood up straighter
/// than when the world opened); Vivecraft calibrates it instead.
const TALLER_FOR: Duration = Duration::from_secs(2);

/// What the body does now, for the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BodyMotion {
    /// Hold jump (a real jump just happened).
    pub jump: bool,
    /// Hold sneak (the player crouches).
    pub sneak: bool,
    /// The hands (0 left, 1 right) swing fast, as a hit (Vivecraft's SwingTracker: the
    /// controller's tip faster than 3 m/s on average over a third of a second).
    pub swing: [bool; 2],
}

static MOTION: Mutex<BodyMotion> = Mutex::new(BodyMotion {
    jump: false,
    sneak: false,
    swing: [false, false],
});

/// The tip of a swung controller: this far ahead of its aim pose (Vivecraft's 0.3 m).
pub(crate) const TIP: f32 = 0.3;
const SWING_WINDOW: Duration = Duration::from_millis(330);
const SWING_SPEED: f32 = 3.0;

/// What the body does, off the world view nothing.
pub fn body_motion() -> BodyMotion {
    *MOTION.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
pub(crate) struct Body {
    /// The head's height standing, in the LOCAL space: where it was when the world opened.
    standing: Option<f32>,
    /// Since when the head has stood above `standing`.
    taller_since: Option<Instant>,
    /// The head's heights of the last `JUMP_WINDOW`.
    history: Vec<(Instant, f32)>,
    jumped: Option<Instant>,
    /// Each hand's tip, over the last `SWING_WINDOW` (LOCAL, metres).
    tips: [Vec<(Instant, [f32; 3])>; 2],
}

impl Body {
    /// The head is at `y` and the controllers' tips at `tips` (LOCAL, metres) now.
    pub(crate) fn update(&mut self, y: f32, tips: [Option<[f32; 3]>; 2]) {
        let now = Instant::now();
        let standing = *self.standing.get_or_insert(y);
        self.history.retain(|(at, _)| now.duration_since(*at) <= JUMP_WINDOW);
        self.history.push((now, y));
        let lowest = self.history.iter().map(|(_, y)| *y).fold(f32::INFINITY, f32::min);
        let rising = y - lowest > JUMP_RISE;
        if rising && y - standing > JUMP_ABOVE && self.jumped.is_none() {
            self.jumped = Some(now);
        }
        // A jump is over once the head is back down.
        if self.jumped.is_some_and(|at| now.duration_since(at) > JUMP_HOLD) && y - standing < JUMP_ABOVE {
            self.jumped = None;
        }
        // Standing up taller, not jumping: that is the new standing height.
        if y > standing && !rising && self.jumped.is_none() {
            let since = *self.taller_since.get_or_insert(now);
            if now.duration_since(since) > TALLER_FOR {
                self.standing = Some(y);
                self.taller_since = None;
            }
        } else {
            self.taller_since = None;
        }
        let mut swing = [false; 2];
        for (hand, tip) in tips.into_iter().enumerate() {
            let history = &mut self.tips[hand];
            history.retain(|(at, _)| now.duration_since(*at) <= SWING_WINDOW);
            let Some(tip) = tip else {
                history.clear();
                continue;
            };
            history.push((now, tip));
            // The average speed: the path's length over its time.
            let length: f32 = history
                .windows(2)
                .map(|w| {
                    let (a, b) = (w[0].1, w[1].1);
                    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
                })
                .sum();
            let time = history
                .first()
                .map_or(0.0, |(at, _)| now.duration_since(*at).as_secs_f32());
            swing[hand] = time > 0.05 && length / time > SWING_SPEED;
        }
        *MOTION.lock().unwrap_or_else(|e| e.into_inner()) = BodyMotion {
            jump: self.jumped.is_some_and(|at| now.duration_since(at) <= JUMP_HOLD),
            sneak: standing - y > SNEAK_BELOW,
            swing,
        };
    }
}

impl Drop for Body {
    fn drop(&mut self) {
        *MOTION.lock().unwrap_or_else(|e| e.into_inner()) = BodyMotion::default();
    }
}
