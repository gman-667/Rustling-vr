# Vivecraft for Starling

This crate is a port to Rust of Vivecraft for Minecraft 1.18
(<https://github.com/jrbudda/Vivecraft_118>), file by file, following its package layout:

| Vivecraft (Java)                                        | Here (Rust)                                   |
|---------------------------------------------------------|-----------------------------------------------|
| `org.vivecraft.settings.VRSettings`                      | `src/settings/vr_settings.rs`                 |
| `org.vivecraft.gameplay.screenhandlers.GuiHandler`       | `src/gameplay/screenhandlers/gui_handler.rs`  |
| `org.vivecraft.utils.math` / `Utils` (the rotations)     | `src/utils/math.rs`                           |

Vivecraft's code (Minecrift's `/src/`) is Copyright Pete Tabram and Mark Browning 2013 and
the Vivecraft contributors, licensed under the GNU Lesser General Public License 3.0 or later.
This port is under the same licence (LGPL-3.0-or-later), and kept in this crate on its own,
apart from Starling's code, which only calls it.

OpenVR (jopenvr, `org.vivecraft.provider.openvr_jna`) is not ported: Starling reads the headset
and the controllers through OpenXR (crates/horizon-xr), which hands this crate the poses
Vivecraft's `MCVR` would.
