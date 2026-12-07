//! `org.vivecraft.gameplay.trackers`: each tracker reads the VR poses and drives the player.
//! A tracker reaches the game through a small trait of its own (what it reads of the player
//! and the world, and what it does), which Starling implements.

pub mod backpack_tracker;
pub mod bow_tracker;
pub mod camera_tracker;
pub mod climb_tracker;
pub mod crawl_tracker;
pub mod eating_tracker;
pub mod horse_tracker;
pub mod interact_tracker;
pub mod jump_tracker;
pub mod row_tracker;
pub mod run_tracker;
pub mod sneak_tracker;
pub mod swim_tracker;
pub mod swing_tracker;
pub mod teleport_tracker;
pub mod telescope_tracker;
pub mod vehicle_tracker;

/// `Tracker.EntryPoint`: where the game runs a tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryPoint {
    LivingUpdate,
    SpecialItems,
}
