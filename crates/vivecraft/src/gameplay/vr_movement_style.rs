//! `org.vivecraft.gameplay.VRMovementStyle`: how teleporting looks and behaves (the beam, its
//! sparkles and sounds, and whether the arc aims and letting go teleports).

/// `beamPng`: `minecraft:textures/entity/endercrystal/endercrystal_beam.png`.
pub const BEAM_PNG: &str = "textures/entity/endercrystal/endercrystal_beam.png";

/// `VRMovementStyle`. A style only sets the fields it names: the rest keep what the last style
/// set (kept, as Vivecraft does).
#[derive(Clone, Debug, PartialEq)]
pub struct VRMovementStyle {
    pub name: String,
    pub camera_slide: bool,
    pub air_sparkles: bool,
    pub destination_sparkles: bool,
    pub show_beam: bool,
    pub beam_wave: bool,
    pub beam_arc: bool,
    pub beam_spiral: bool,
    pub beam_grow: bool,
    pub render_vertical_strip: bool,
    pub beam_half_width: f32,
    pub beam_segment_length: f32,
    pub beam_spiral_radius: f32,
    pub beam_v_strips: i32,
    pub texture_scroll_speed: f32,
    /// A `ResourceLocation` in the `minecraft` namespace; `None` is Java's null.
    pub texture: Option<&'static str>,
    pub start_teleporting_sound: Option<String>,
    pub start_teleporting_sound_volume: f32,
    pub end_teleporting_sound: Option<String>,
    pub end_teleporting_sound_volume: f32,
    pub teleport_on_release: bool,
    pub arc_aiming: bool,
}

impl Default for VRMovementStyle {
    fn default() -> Self {
        Self::new()
    }
}

impl VRMovementStyle {
    /// `VRMovementStyle()`: every field Java's zero, then `setStyle("Arc")`. The chat line that
    /// prints is dropped here (Vivecraft prints it to the game's chat, if there is a game yet).
    pub fn new() -> Self {
        let mut style = Self {
            name: String::new(),
            camera_slide: false,
            air_sparkles: false,
            destination_sparkles: false,
            show_beam: false,
            beam_wave: false,
            beam_arc: false,
            beam_spiral: false,
            beam_grow: false,
            render_vertical_strip: false,
            beam_half_width: 0.0,
            beam_segment_length: 0.0,
            beam_spiral_radius: 0.0,
            beam_v_strips: 0,
            texture_scroll_speed: 0.0,
            texture: None,
            start_teleporting_sound: None,
            start_teleporting_sound_volume: 0.0,
            end_teleporting_sound: None,
            end_teleporting_sound_volume: 0.0,
            teleport_on_release: false,
            arc_aiming: false,
        };
        style.set_style("Arc");
        style
    }

    /// `setStyle(requestedStyle)`: returns the line Vivecraft prints to chat
    /// (`printChatMessage`). Java compares the names with `==`, which works for its string
    /// literals; this compares by value.
    pub fn set_style(&mut self, requested_style: &str) -> String {
        let mut flag = true;
        let end_sound = || Some("mob.endermen.portal".to_owned());
        match requested_style {
            "Minimal" => {
                self.name = requested_style.to_owned();
                self.camera_slide = false;
                self.air_sparkles = true;
                self.destination_sparkles = true;
                self.show_beam = false;
                self.start_teleporting_sound = None;
                self.end_teleporting_sound_volume = 0.8;
                self.end_teleporting_sound = end_sound();
                self.teleport_on_release = false;
                self.arc_aiming = false;
            }
            "Beam" => {
                self.name = requested_style.to_owned();
                self.camera_slide = false;
                self.air_sparkles = true;
                self.destination_sparkles = true;
                self.show_beam = true;
                self.beam_wave = false;
                self.beam_arc = false;
                self.beam_spiral = false;
                self.beam_grow = true;
                self.beam_half_width = 0.1;
                self.beam_segment_length = 0.1;
                self.beam_v_strips = 16;
                self.render_vertical_strip = true;
                self.texture_scroll_speed = 3.0;
                self.texture = Some(BEAM_PNG);
                self.start_teleporting_sound = None;
                self.end_teleporting_sound_volume = 0.8;
                self.end_teleporting_sound = end_sound();
                self.teleport_on_release = false;
                self.arc_aiming = false;
            }
            "Tunnel" => {
                self.name = requested_style.to_owned();
                self.camera_slide = false;
                self.air_sparkles = true;
                self.destination_sparkles = true;
                self.show_beam = true;
                self.beam_wave = false;
                self.beam_arc = false;
                self.beam_spiral = true;
                self.beam_grow = true;
                self.beam_half_width = 0.1;
                self.beam_spiral_radius = 1.6;
                self.render_vertical_strip = true;
                self.beam_v_strips = 16;
                self.texture_scroll_speed = 3.0;
                self.texture = Some(BEAM_PNG);
                self.start_teleporting_sound = None;
                self.end_teleporting_sound_volume = 0.8;
                self.end_teleporting_sound = end_sound();
                self.teleport_on_release = false;
                self.arc_aiming = false;
            }
            "Grapple" => {
                self.name = requested_style.to_owned();
                self.camera_slide = true;
                self.air_sparkles = false;
                self.destination_sparkles = true;
                self.show_beam = true;
                self.beam_wave = true;
                self.beam_arc = false;
                self.beam_spiral = false;
                self.beam_grow = true;
                self.beam_half_width = 0.05;
                self.beam_segment_length = 0.05;
                self.render_vertical_strip = false;
                self.beam_v_strips = 2;
                self.texture_scroll_speed = 7.0;
                self.texture = Some(BEAM_PNG);
                self.start_teleporting_sound_volume = 0.5;
                self.end_teleporting_sound_volume = 0.5;
                self.start_teleporting_sound = None;
                self.end_teleporting_sound = end_sound();
                self.teleport_on_release = false;
                self.arc_aiming = false;
            }
            "Arc" => {
                self.name = requested_style.to_owned();
                self.camera_slide = false;
                self.air_sparkles = false;
                self.destination_sparkles = false;
                self.show_beam = true;
                self.beam_wave = false;
                self.beam_arc = false;
                self.beam_spiral = false;
                self.beam_grow = false;
                self.beam_half_width = 0.1;
                self.beam_v_strips = 1;
                self.render_vertical_strip = true;
                self.texture_scroll_speed = 3.0;
                self.texture = Some(BEAM_PNG);
                self.start_teleporting_sound = None;
                self.end_teleporting_sound_volume = 0.7;
                self.end_teleporting_sound = None;
                self.teleport_on_release = true;
                self.arc_aiming = true;
            }
            _ => {
                flag = false;
            }
        }
        if flag {
            format!("Teleport style (RCTRL-M): {}", self.name)
        } else {
            format!("Unknown teleport style requested: {requested_style}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_arc() {
        let s = VRMovementStyle::new();
        assert_eq!(s.name, "Arc");
        assert!(s.arc_aiming && s.teleport_on_release);
        assert_eq!(s.texture, Some(BEAM_PNG));
    }

    #[test]
    fn styles_keep_fields_they_do_not_set() {
        let mut s = VRMovementStyle::new();
        assert_eq!(s.set_style("Grapple"), "Teleport style (RCTRL-M): Grapple");
        s.set_style("Arc");
        // Arc doesn't set these: Grapple's stay.
        assert_eq!(s.beam_segment_length, 0.05);
        assert_eq!(s.start_teleporting_sound_volume, 0.5);
        assert_eq!(s.set_style("Nope"), "Unknown teleport style requested: Nope");
        assert_eq!(s.name, "Arc");
    }
}
