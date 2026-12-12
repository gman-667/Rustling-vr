//! Vivecraft for Starling: Vivecraft 1.18 (github.com/jrbudda/Vivecraft_118) ported to Rust,
//! file by file, in Vivecraft's own package layout (`org.vivecraft.*` → this crate's modules).
//!
//! Vivecraft's code is Copyright Pete Tabram, Mark Browning and the Vivecraft contributors,
//! LGPL-3.0-or-later, and so is this port (see COPYING.md).
//!
//! It is a Starling native mod (`horizon-mod.toml`): this crate is Vivecraft's logic, and
//! `src/game/` its code on the game's side, put into the game module as support modules, which
//! Starling VR's mod hook (`horizon_xr::ext`) hands the headset's poses where Vivecraft's `MCVR`
//! had OpenVR's. `src/mixins/` are where the game calls in.
//!
//! Coordinates are Vivecraft's "room" space, which is OpenVR's standing space and OpenXR's
//! LOCAL/STAGE space alike: metres, y up, the player facing -z at rotation 0.

pub mod gameplay;
pub mod gui;
pub mod network;
pub mod provider;
pub mod settings;
pub mod utils;

pub use glam::{Mat4, Quat, Vec2, Vec3};

/// The mod, as Horizon's loader takes one. Vivecraft hooks nothing through it: the game calls its
/// modules from the places `horizon-mod.toml` names.
#[derive(Default)]
struct Vivecraft;

#[mod_api::horizon_mod]
impl mod_api::Hooks for Vivecraft {}
