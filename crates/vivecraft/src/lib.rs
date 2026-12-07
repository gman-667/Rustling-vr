//! Vivecraft for Starling: Vivecraft 1.18 (github.com/jrbudda/Vivecraft_118) ported to Rust,
//! file by file, in Vivecraft's own package layout (`org.vivecraft.*` → this crate's modules).
//!
//! Vivecraft's code is Copyright Pete Tabram, Mark Browning and the Vivecraft contributors,
//! LGPL-3.0-or-later, and so is this port (see COPYING.md). Starling's VR layer
//! (crates/horizon-xr) calls it with the headset's poses where Vivecraft's `MCVR` had OpenVR's.
//!
//! Coordinates are Vivecraft's "room" space, which is OpenVR's standing space and OpenXR's
//! LOCAL/STAGE space alike: metres, y up, the player facing -z at rotation 0.

pub mod gameplay;
pub mod gui;
pub mod provider;
pub mod settings;
pub mod utils;

pub use glam::{Mat4, Quat, Vec2, Vec3};
