//! Starling VR: the renderer's frames for a headset (horizon-xr) instead of the window.
//!
//! When a headset's runtime is installed (`install`), the renderer draws offscreen and hands each
//! finished frame here before the encoder that drew it is submitted: the headset records its own
//! copy of it into the same encoder, and finishes its frame once that encoder is on the queue. With
//! nothing installed (every phone) nothing here runs and the window shows the game as before.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// What takes the frames: horizon-xr's OpenXR session.
pub trait XrFrames: Send {
    /// The frame's finished `image` (the size of the game's window, its format the window's) and
    /// the encoder that drew it, still open. Records whatever puts it into the headset's view and
    /// returns whether it did: only then does `submitted` follow.
    fn record(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        image: &wgpu::Texture,
    ) -> bool;
    /// The encoder `record` wrote to went to the queue.
    fn submitted(&mut self);
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static FRAMES: Mutex<Option<Box<dyn XrFrames>>> = Mutex::new(None);

/// Sends the frames to `frames` from the next renderer made on: called before the game opens its
/// device.
pub fn install(frames: Box<dyn XrFrames>) {
    *FRAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some(frames);
    ACTIVE.store(true, Ordering::SeqCst);
}

/// Whether a headset takes the frames: the renderer then draws offscreen.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// `XrFrames::record` of the installed frames; false with none.
pub(crate) fn record(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    image: &wgpu::Texture,
) -> bool {
    if !active() {
        return false;
    }
    FRAMES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .is_some_and(|frames| frames.record(device, encoder, image))
}

/// `XrFrames::submitted` of the installed frames.
pub(crate) fn submitted() {
    if let Some(frames) = FRAMES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        frames.submitted();
    }
}
