//! Starling VR: Vivecraft's radial menu (`RadialHandler`, `GuiRadial`) in the game. B opens and
//! closes it as `MCVR.processBindings` does with `keyRadialMenu`; both controllers point at it
//! and their triggers press (`RadialHandler.processBindings`), and a press clicks the key
//! binding its button names. Its picture is drawn at the end of the HUD batch, from
//! `HudBatch::xr_radial_from`, which the renderer puts on the radial menu's own quad.
#![cfg(all(target_os = "android", feature = "xr"))]
use super::*;

use std::sync::Mutex;
use vivecraft::gameplay::screenhandlers::gui_handler::GuiContext;
use vivecraft::gameplay::screenhandlers::radial_handler::{
    ControllerType, RadialEvent, RadialHandler, RadialInput,
};
use vivecraft::gui::gui_radial::RadialPress;
use vivecraft::provider::mcvr;

#[derive(Default)]
struct Radial {
    handler: RadialHandler,
    last: mcvr::Buttons,
}

static RADIAL: Mutex<Option<Radial>> = Mutex::new(None);

/// `KeyMapping.getName()` translated, as `GuiRadial.init` labels a button: None for a name no
/// binding has (no button there).
fn key_name(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let vivecraft = horizon_client_render::vivecraft_ui::lang(name);
    if vivecraft != name {
        return Some(vivecraft);
    }
    let vanilla = horizon_client::lang::get(name);
    (vanilla != name).then_some(vanilla)
}

impl Game<'_> {
    /// The radial menu's frame: its bindings, then its picture at the end of `batch`.
    pub(in crate::game) fn draw_vivecraft_radial(&mut self, batch: &mut HudBatch, size: [u32; 2]) {
        let mut guard = RADIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let radial = guard.get_or_insert_with(Radial::default);
        let buttons = mcvr::buttons();
        let last = std::mem::replace(&mut radial.last, buttons);
        let settings = vivecraft::settings::shared().clone();
        let poses = mcvr::room_poses();
        let playing = self.screen == Screen::Playing && self.title.is_none() && self.player.is_some();
        let Some(hmd) = poses.hmd else {
            mcvr::set_radial_quad(None);
            return;
        };
        let ctx = GuiContext {
            hmd,
            controllers: poses.controllers,
            play_area: None,
            in_menu_room: self.player.is_none(),
            has_level: self.player.is_some(),
            hit_block: None,
            slim: false,
            sneaking: false,
            keyboard_showing: false,
        };
        let gui = [batch.width as i32, batch.height as i32];
        let atlas = &self.gui.atlas;
        let text_width =
            |s: &str| atlas.font.width_text(&horizon_client::text::Text::literal(s)) as i32;
        // GuiHandler.onScreenChanged: a screen opening closes the menu; and the menu button.
        if radial.handler.is_showing() && (!playing || (buttons.secondary[1] && !last.secondary[1]))
        {
            radial.handler.set_overlay_showing(false, None, &settings, &ctx, gui, &key_name, &text_width);
        }
        // MCVR.processBindings: keyRadialMenu (B, on the right controller) toggles it.
        if playing && buttons.secondary[0] && !last.secondary[0] {
            let showing = !radial.handler.is_showing();
            radial.handler.set_overlay_showing(
                showing,
                Some(ControllerType::Right),
                &settings,
                &ctx,
                gui,
                &key_name,
                &text_width,
            );
        }
        let aspect = batch.height / batch.width;
        radial.handler.process_gui(&settings, &ctx, 1.0, aspect, size);
        let input = RadialInput {
            shift_pressed: [buttons.grip[0] && !last.grip[0], buttons.grip[1] && !last.grip[1]],
            shift_down: buttons.grip,
            click_pressed: [
                buttons.trigger[0] && !last.trigger[0],
                buttons.trigger[1] && !last.trigger[1],
            ],
            click_down: buttons.trigger,
            radial_menu_down: buttons.secondary[0],
        };
        let events =
            radial.handler.process_bindings(&settings, &input, gui, size, &key_name, &text_width);
        let showing = radial.handler.is_showing();
        mcvr::set_radial_quad(
            showing.then_some((radial.handler.pos_room, radial.handler.rotation_room)),
        );
        let hovered = showing.then(|| radial.handler.ui.hovered(gui, size));
        let ui = radial.handler.ui.clone();
        drop(guard);
        for event in events {
            if let RadialEvent::Press(RadialPress::Binding(name)) = event {
                self.vivecraft_press_binding(&name);
            }
        }
        let Some(hovered) = hovered else { return };
        // GuiRadial.render: renderBackground (in a world, Screen's dark gradient), the buttons
        // each lit by the cursor over it, then both cursors (drawMouseMenuQuad).
        batch.xr_radial_from = Some(batch.vertices.len() as u32);
        let atlas = &self.gui.atlas;
        batch.fill_gradient(atlas, (0.0, 0.0, batch.width, batch.height), 0xC010_1010, 0xD010_1010);
        for b in &ui.buttons {
            let hover = hovered.left == Some(b.index) || hovered.right == Some(b.index);
            horizon_client::ui::button(
                batch,
                atlas,
                b.x as f32,
                b.y as f32,
                b.width as f32,
                b.height as f32,
                &horizon_client::text::Text::literal(b.label.clone()),
                true,
                hover,
            );
        }
        let scale = vivecraft::settings::shared().menu_crosshair_scale;
        let s = 15.0 * scale;
        for [x, y] in hovered.cursors {
            if x < 0 || y < 0 {
                continue;
            }
            horizon_client::ui::blit_sprite(
                batch,
                atlas,
                "hud/crosshair",
                x as f32 - s / 2.0,
                y as f32 - s / 2.0,
                s,
                s,
                u32::MAX,
            );
        }
    }

    /// `VRInputAction.pressBinding(); unpressBinding(2)` for the binding `name`: a vanilla key
    /// binding is clicked; Vivecraft's own are not hooked up yet.
    fn vivecraft_press_binding(&mut self, name: &str) {
        if name.starts_with("vivecraft.") {
            log::info!("Vivecraft: radial menu: {name} is not hooked up yet");
            return;
        }
        if let Err(e) = self.click_mapping(name) {
            log::warn!("Vivecraft: radial menu: {name}: {e:?}");
        }
    }
}
