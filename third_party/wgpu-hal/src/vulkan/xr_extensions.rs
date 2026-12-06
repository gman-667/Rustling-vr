//! Horizon's patch (Starling VR): the Vulkan extensions an OpenXR runtime asks for
//! (`xrGetVulkanInstanceExtensionsKHR` and `xrGetVulkanDeviceExtensionsKHR`, XR_KHR_vulkan_enable),
//! set before the game opens its device and added to every instance and device made after.
//! Nothing is added until `set` is called, so nothing changes off the headset.

use alloc::vec::Vec;
use core::ffi::CStr;
use std::sync::Mutex;

static EXTENSIONS: Mutex<(Vec<&'static CStr>, Vec<&'static CStr>)> =
    Mutex::new((Vec::new(), Vec::new()));

/// The runtime's instance and device extensions, for the instances and devices made from now on.
pub fn set(instance: Vec<&'static CStr>, device: Vec<&'static CStr>) {
    *EXTENSIONS.lock().unwrap_or_else(|e| e.into_inner()) = (instance, device);
}

/// Adds the runtime's instance extensions to `extensions`, each once.
pub(super) fn add_instance(extensions: &mut Vec<&'static CStr>) {
    let set = EXTENSIONS.lock().unwrap_or_else(|e| e.into_inner());
    for name in &set.0 {
        if !extensions.contains(name) {
            log::info!("Vulkan instance extension for OpenXR: {name:?}");
            extensions.push(name);
        }
    }
}

/// Adds the runtime's device extensions to `extensions`, each once.
pub(super) fn add_device(extensions: &mut Vec<&'static CStr>) {
    let set = EXTENSIONS.lock().unwrap_or_else(|e| e.into_inner());
    for name in &set.1 {
        if !extensions.contains(name) {
            log::info!("Vulkan device extension for OpenXR: {name:?}");
            extensions.push(name);
        }
    }
}
