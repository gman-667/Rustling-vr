//! `MCVR`: the parts the game's menus call. Starling's VR layer (horizon-xr) is the provider and
//! reads these each frame, where Vivecraft's menus call `MCVR.get()` directly.
use std::sync::atomic::{AtomicBool, Ordering};

static RESET_POSITION: AtomicBool = AtomicBool::new(false);

/// `MCVR.resetPosition()`, asked for (Reset Origin): the provider does it on its next frame.
pub fn request_reset_position() {
    RESET_POSITION.store(true, Ordering::Relaxed);
}

/// Whether a reset was asked for since the last call.
pub fn take_reset_position() -> bool {
    RESET_POSITION.swap(false, Ordering::Relaxed)
}
