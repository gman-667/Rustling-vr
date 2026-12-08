//! `org.vivecraft.gui`: the settings screens (`gui.settings`) on their framework
//! (`gui.framework`). They are kept as a model here (buttons, sliders, where each is, what a
//! click does); Starling draws them with its own vanilla widgets and sends the clicks back.

pub mod framework;
pub mod gui_keyboard;
pub mod gui_radial;
pub mod physical_keyboard;
pub mod settings;
