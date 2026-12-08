//! Being ported.
#![cfg(all(target_os = "android", feature = "xr"))]
use super::*;

impl Game<'_> {
    pub(in crate::game) fn vivecraft_body_tick(&mut self) {}
}
