//! Starling VR: Vivecraft's radial menu (`RadialHandler`, `GuiRadial`) in the game. A (X with
//! `reverseHands`; Starling's layout: Vivecraft's oculus_defaults.json has it on B, which
//! teleports here) opens and closes it as `MCVR.processBindings`
//! does with `keyRadialMenu`; both controllers point at it
//! and their triggers press (`RadialHandler.processBindings`), and a press clicks the key
//! binding its button names. Its picture is drawn at the end of the HUD batch, from
//! `HudBatch::xr_radial_from`, which the renderer puts on the radial menu's own quad.
//!
//! The keyboard (`KeyboardHandler` with the flat `GuiKeyboard`) goes the same way: it opens on
//! a text field (`autoOpenKeyboard`, a field that can't lose focus, or a click on the field), on
//! `vivecraft.key.toggleKeyboard` (the radial menu's button, or a long press on the pause
//! button, Y's `long` in oculus_defaults.json, B's with `reverseHands`), sits under the open screen or ahead of the head, takes both controllers' rays, and its
//! keys type into the focused field as the game's input method and keys would. Its picture
//! goes on the same overlay quad (one of the two shows at a time).
use super::*;

use std::sync::Mutex;
use mod_vivecraft::gameplay::screenhandlers::GuiHandler;
use mod_vivecraft::gameplay::screenhandlers::gui_handler::{GuiContext, ScreenKind};
use mod_vivecraft::gameplay::screenhandlers::keyboard_handler::{KeyboardHandler, KeyboardInput};
use mod_vivecraft::gui::physical_keyboard::{KeyboardEvent, glfw};
use std::sync::atomic::{AtomicBool, Ordering};
use mod_vivecraft::gameplay::screenhandlers::radial_handler::{
    ControllerType, RadialEvent, RadialHandler, RadialInput,
};
use mod_vivecraft::gui::gui_radial::RadialPress;
use mod_vivecraft::provider::mcvr;

#[derive(Default)]
struct Radial {
    handler: RadialHandler,
    last: mcvr::Buttons,
    keyboard: KeyboardHandler,
    /// A text field had focus last frame.
    focused: bool,
    /// A screen was open last frame.
    screen_open: bool,
    /// Frames the screen has been open (a field focused in its first ones was focused by the
    /// screen, not by a click).
    screen_frames: u32,
    /// The pointer's left button was down last frame.
    mouse_down: bool,
    /// Frames left to see whether a click landed on a text field.
    tap_pending: u8,
    /// The pause button was held past its long press last frame / during this press.
    pause_long: bool,
    pause_press_long: bool,
}

/// `mcvr::Buttons` (`[right, left]`) in Vivecraft's controller order (0 the main hand, 1 the
/// other: swapped with `reverseHands`, as `MCOpenVR` swaps the controllers), so the main hand's
/// A (X reversed) is `primary[0]` (`keyRadialMenu` in Starling's layout), its B (Y reversed)
/// `secondary[0]` (`keyTeleport`, teleport.rs) and the other's Y (B reversed) `secondary[1]`
/// (`keyMenuButton`).
fn vivecraft_order(b: mcvr::Buttons, reversed: bool) -> mcvr::Buttons {
    if !reversed {
        return b;
    }
    let swap = |[r, l]: [bool; 2]| [l, r];
    mcvr::Buttons {
        trigger: swap(b.trigger),
        grip: swap(b.grip),
        primary: swap(b.primary),
        secondary: swap(b.secondary),
        stick_click: swap(b.stick_click),
        stick: [b.stick[1], b.stick[0]],
        ingame: b.ingame,
    }
}

/// `vivecraft.key.toggleKeyboard` pressed (the radial menu's button), for the next frame.
static TOGGLE_KEYBOARD: AtomicBool = AtomicBool::new(false);

/// `Utils.milliTime()`.
fn millis() -> i64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as i64
}

/// The game's key for a GLFW key the keyboards press.
fn glfw_key(key: i32) -> Option<KeyCode> {
    Some(match key {
        glfw::KEY_C => KeyCode::KeyC,
        glfw::KEY_V => KeyCode::KeyV,
        glfw::KEY_X => KeyCode::KeyX,
        glfw::KEY_SLASH => KeyCode::Slash,
        glfw::KEY_ESCAPE => KeyCode::Escape,
        glfw::KEY_ENTER => KeyCode::Enter,
        glfw::KEY_TAB => KeyCode::Tab,
        glfw::KEY_BACKSPACE => KeyCode::Backspace,
        glfw::KEY_RIGHT => KeyCode::ArrowRight,
        glfw::KEY_LEFT => KeyCode::ArrowLeft,
        glfw::KEY_DOWN => KeyCode::ArrowDown,
        glfw::KEY_UP => KeyCode::ArrowUp,
        glfw::KEY_LEFT_CONTROL => KeyCode::ControlLeft,
        _ => return None,
    })
}

/// What the frame's overlay draws, once the lock is let go.
enum Overlay {
    Radial(mod_vivecraft::gui::gui_radial::GuiRadial, mod_vivecraft::gui::gui_radial::Hovered),
    Keyboard(
        mod_vivecraft::gui::gui_keyboard::GuiKeyboard,
        mod_vivecraft::gui::gui_radial::Hovered,
    ),
}

static RADIAL: Mutex<Option<Radial>> = Mutex::new(None);

/// `KeyMapping.getName()` translated, as `GuiRadial.init` labels a button: None for a name no
/// binding has (no button there).
fn key_name(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let vivecraft = super::fnr_vivecraft_settings_page::lang(name);
    if vivecraft != name {
        return Some(vivecraft);
    }
    let vanilla = horizon_client::lang::get(name);
    (vanilla != name).then_some(vanilla)
}

impl Game<'_> {
    /// The radial menu's and the keyboard's frame: their bindings, then the one showing's
    /// picture at the end of `batch`.
    pub(in crate::game) fn draw_vivecraft_radial(&mut self, batch: &mut HudBatch, size: [u32; 2]) {
        // World haptics, chat notifications, the pause menu's buttons and the touched hotbar
        // slot (events.rs), before the overlay's picture.
        self.vivecraft_events_frame(batch);
        // What the keyboard reads of the game before the lock: a text field with focus, the
        // kind of field, a click on one (`mc.screen`, `EditBox.isFocused`).
        let screen_open = !(self.screen == Screen::Playing
            && !self.screen_over_playing()
            && self.title.is_none());
        // The VR Settings' text boxes (the quick commands) too.
        let focused = self.text_field_focused()
            || super::fnr_vivecraft_settings_page::vivecraft_settings_text_focused();
        let context = self.text_context();
        let mouse_down = self.physical_buttons.contains(&MouseButton::Left);
        let mut guard = RADIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let radial = guard.get_or_insert_with(Radial::default);
        let clicked = mouse_down && !std::mem::replace(&mut radial.mouse_down, mouse_down);
        if clicked && screen_open {
            radial.tap_pending = 6;
        }
        let on_field = if radial.tap_pending > 0 {
            radial.tap_pending -= 1;
            drop(guard);
            let on = self.on_text_field() == Some(true);
            guard = RADIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            on
        } else {
            false
        };
        let radial = guard.get_or_insert_with(Radial::default);
        if on_field {
            radial.tap_pending = 0;
        }
        let settings = mod_vivecraft::settings::shared().clone();
        let buttons = vivecraft_order(mcvr::buttons(), settings.reverse_hands);
        let last = std::mem::replace(&mut radial.last, buttons);
        // Vivecraft's controllers: 0 the main hand.
        let poses = super::fnr_vivecraft_movement::vivecraft_room_poses(&settings);
        // `keyToggleKeyboard` (the pause button's long press) clicks once it is long;
        // `keyMenuButton` clicks on a shorter press's release (the VR layer's pause comes then).
        let pause_long = super::fnr_vivecraft_xr::vivecraft_pause_long();
        let long_pressed = pause_long && !std::mem::replace(&mut radial.pause_long, pause_long);
        if long_pressed {
            radial.pause_press_long = true;
        }
        let menu_click =
            !buttons.secondary[1] && last.secondary[1] && !radial.pause_press_long;
        if !buttons.secondary[1] {
            radial.pause_press_long = false;
        }
        let playing = self.screen == Screen::Playing && self.title.is_none() && self.player.is_some();
        let Some(hmd) = poses.hmd else {
            mcvr::set_radial_quad(None);
            drop(guard);
            self.vivecraft_physical_keyboard_frame(batch, None, &settings);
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
            keyboard_showing: radial.keyboard.is_showing(),
        };
        let gui = [batch.width as i32, batch.height as i32];
        let atlas = &self.gui.atlas;
        let text_width =
            |s: &str| atlas.font.width_text(&horizon_client::text::Text::literal(s)) as i32;
        // MCVR.processBindings' `keyMenuButton`, each `consumeClick` taking the click: with the
        // keyboard showing and no screen it only hides the keyboard; with the radial menu
        // showing it only closes the menu; else, with a screen open (`mc.screen != null`, the
        // title screens too) Escape is pressed and let go (`InputSimulator.pressKey(256)`,
        // `releaseKey(256)`), with none `mc.pauseGame(false)` (here the same Escape, which
        // pauses in a world), then the keyboard hides. The VR layer sends no pause of its own
        // for this button (`ext::Layout::pause_button_mod`), so a press that closes the radial
        // menu or the keyboard doesn't also pause.
        // MCVR.processBindings: `keyInventory` (X, the global set: menus too) on an
        // `AbstractContainerScreen` closes it (`player.closeContainer()`); in a world the VR
        // layer's pad has it. Not while the keyboard shows (its A and X click keys here).
        let inventory_click = screen_open
            && buttons.primary[1]
            && !last.primary[1]
            && !radial.keyboard.is_showing();
        let keyboard_closes = menu_click && radial.keyboard.is_showing() && !screen_open;
        let radial_closes = menu_click && !keyboard_closes && radial.handler.is_showing();
        let menu_escape = menu_click && !keyboard_closes && !radial_closes;
        if keyboard_closes {
            radial.keyboard.set_overlay_showing(
                false,
                false,
                &mut settings.clone(),
                &ctx,
                None,
                gui,
                &mut GuiHandler::default(),
                &mut RadialHandler::default(),
            );
        }
        // GuiHandler.onScreenChanged: a screen opening closes the menu; and the menu button
        // (`keyMenuButton` with `RadialHandler.isShowing()`).
        if radial.handler.is_showing() && (!playing || radial_closes)
        {
            radial.handler.set_overlay_showing(false, None, &settings, &ctx, gui, &key_name, &text_width);
        }
        // MCVR.processBindings: keyRadialMenu toggles it, from controller 0
        // (`ControllerType.RIGHT`, the main hand either way). Starling's layout: the main hand's
        // A (X reversed), freed by the use key moving to the left trigger (Guess: the user asked
        // only for B to teleport; Vivecraft's own button for it is B).
        if playing && buttons.primary[0] && !last.primary[0] {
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
            // Guess: the menu opening puts the keyboard away (one overlay quad).
            if showing {
                radial.keyboard.set_overlay_showing(
                    false,
                    false,
                    &mut settings.clone(),
                    &ctx,
                    None,
                    gui,
                    &mut GuiHandler::default(),
                    &mut RadialHandler::default(),
                );
            }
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
            radial_menu_down: buttons.primary[0],
        };
        let events =
            radial.handler.process_bindings(&settings, &input, gui, size, &key_name, &text_width);

        // KeyboardHandler: the physical keyboard (`physicalKeyboard`, Vivecraft's default) in
        // the world (view.rs), or the flat one (`GuiKeyboard`) on the overlay quad.
        let mut kb_settings = settings;
        let physical = kb_settings.physical_keyboard;
        let (gui_pos_room, gui_rotation_room, gui_scale) =
            super::fnr_vivecraft_xr::vivecraft_gui_place();
        let mut gui_handler = GuiHandler::default();
        gui_handler.gui_pos_room = gui_pos_room.filter(|_| screen_open);
        gui_handler.gui_rotation_room = gui_rotation_room.filter(|_| screen_open);
        gui_handler.gui_scale = gui_scale;
        let screen = screen_open.then_some(ScreenKind::Other);
        if screen_open != radial.screen_open {
            radial.screen_frames = 0;
            radial.screen_open = screen_open;
            // GuiHandler.onScreenChanged: a keyboard opened for a screen goes with it
            // (`keyboardForGui`), else it is placed again (`orientOverlay(newScreen != null)`).
            if !screen_open && radial.keyboard.keyboard_for_gui {
                radial.keyboard.set_overlay_showing(
                    false,
                    false,
                    &mut kb_settings,
                    &ctx,
                    screen,
                    gui,
                    &mut gui_handler,
                    &mut radial.handler,
                );
            } else {
                radial.keyboard.orient_overlay(screen_open, &kb_settings, &ctx, &gui_handler);
            }
        } else if screen_open {
            radial.screen_frames = radial.screen_frames.saturating_add(1);
        }
        // The screen's quad is placed by the headset a frame after it opens: the keyboard
        // follows it under the screen once it is known.
        if radial.keyboard.is_showing()
            && screen_open
            && !radial.keyboard.keyboard_for_gui
            && gui_handler.gui_pos_room.is_some()
        {
            radial.keyboard.orient_overlay(true, &kb_settings, &ctx, &gui_handler);
        }
        // EditBox.setFocused (autoOpenKeyboard), a field that can't lose focus (chat, a sign, a
        // book, a command block), or a click on a field: the keyboard opens.
        let gained = focused && !radial.focused;
        radial.focused = focused;
        let fixed = matches!(context, Some("chat" | "sign" | "book" | "command"));
        let open = (gained && (kb_settings.auto_open_keyboard || fixed))
            || (gained && screen_open && radial.screen_frames > 10)
            || (on_field && focused);
        // vivecraft.key.toggleKeyboard: the radial menu's button, or the pause button's long
        // press (the global action set: in a world and on menus).
        let toggle = TOGGLE_KEYBOARD.swap(false, Ordering::Relaxed) || long_pressed;
        let want = if toggle {
            Some(!radial.keyboard.is_showing())
        } else if open && !radial.keyboard.is_showing() {
            Some(true)
        } else {
            None
        };
        if let Some(want) = want {
            radial.keyboard.set_overlay_showing(
                want,
                false,
                &mut kb_settings,
                &ctx,
                screen,
                gui,
                &mut gui_handler,
                &mut radial.handler,
            );
            log::info!(
                "Vivecraft: keyboard {} ({})",
                if radial.keyboard.is_showing() { "shown" } else { "hidden" },
                context.unwrap_or("no text field")
            );
        }
        // `keyMenuButton`'s last case: `KeyboardHandler.setOverlayShowing(false)` after Escape.
        if menu_escape && radial.keyboard.is_showing() {
            radial.keyboard.set_overlay_showing(
                false,
                false,
                &mut kb_settings,
                &ctx,
                screen,
                gui,
                &mut gui_handler,
                &mut radial.handler,
            );
        }
        let mut key_events = Vec::new();
        let mut key_hovered = None;
        if radial.keyboard.is_showing() {
            key_events.extend(radial.keyboard.process_gui(
                &kb_settings,
                &ctx,
                gui_scale,
                aspect,
                size,
                screen_open,
                millis(),
            ));
            // keyKeyboardClick and keyKeyboardShift: the triggers and the grips. Guess: with a
            // screen open the headset hides the triggers from the mod (menus are the laser's),
            // so A and X click the keyboard there too.
            let click_down = [0, 1].map(|c| {
                buttons.trigger[c] || (screen_open && buttons.primary[c])
            });
            let last_down =
                [0, 1].map(|c| last.trigger[c] || (screen_open && last.primary[c]));
            let kb_input = KeyboardInput {
                shift_pressed: (buttons.grip[0] && !last.grip[0])
                    || (buttons.grip[1] && !last.grip[1]),
                shift_down: buttons.grip[0] || buttons.grip[1],
                click_pressed: [0, 1].map(|c| click_down[c] && !last_down[c]),
                click_down,
            };
            let pressed = radial.keyboard.process_bindings(&kb_settings, &kb_input, gui, size);
            // Guess: a key pressed pulses the controller as PhysicalKeyboard's do (600 µs);
            // GuiKeyboard's clicks have none of their own.
            if !pressed.is_empty() {
                for c in 0..2 {
                    if kb_input.click_pressed[c] && radial.keyboard.is_using_controller(if c == 0 {
                        ControllerType::Right
                    } else {
                        ControllerType::Left
                    }) {
                        super::fnr_vivecraft_trackers::vivecraft_haptic_pulse(c, 600);
                    }
                }
            }
            key_events.extend(pressed);
            if !physical {
                let hovered = radial.keyboard.ui.hovered(&kb_settings, gui, size);
                key_hovered = Some(hovered);
            }
        }
        // The physical keyboard's boxes and labels (`PhysicalKeyboard.render`), for view.rs.
        let physical_frame = (physical && radial.keyboard.is_showing()).then(|| {
            let time = millis() as f32 / 50.0;
            let render = radial.keyboard.physical_keyboard.render(&kb_settings, time, &text_width, 9);
            super::fnr_vivecraft_view::PhysicalKeyboardFrame {
                render,
                pos_room: radial.keyboard.pos_room,
                rotation_room: radial.keyboard.rotation_room,
            }
        });

        let keyboard = radial.keyboard.is_showing() && !physical;
        let showing = radial.handler.is_showing() && !keyboard;
        mcvr::set_radial_quad(if keyboard {
            Some((radial.keyboard.pos_room, radial.keyboard.rotation_room))
        } else {
            showing.then_some((radial.handler.pos_room, radial.handler.rotation_room))
        });
        let overlay = if let Some(hovered) = key_hovered {
            Some(Overlay::Keyboard(radial.keyboard.ui.clone(), hovered))
        } else if showing {
            let hovered = radial.handler.ui.hovered(gui, size);
            Some(Overlay::Radial(radial.handler.ui.clone(), hovered))
        } else {
            None
        };
        drop(guard);
        self.vivecraft_physical_keyboard_frame(batch, physical_frame, &kb_settings);
        for event in events {
            if let RadialEvent::Press(RadialPress::Binding(name)) = event {
                self.vivecraft_press_binding(&name);
            }
        }
        self.vivecraft_keyboard_events(key_events);
        if menu_escape {
            self.vivecraft_menu_escape();
        }
        // The inventory and the containers (chests, furnaces, ...) are Starling's `Inventory`
        // and `Creative` screens; key.inventory there closes them (the creative search tab
        // keeps it, as vanilla's focused search box).
        if inventory_click
            && self.player.is_some()
            && matches!(self.screen, Screen::Inventory | Screen::Creative)
            && let Err(e) = self.click_mapping("key.inventory")
        {
            log::warn!("Vivecraft: X on a container: key.inventory: {e:?}");
        }
        let Some(overlay) = overlay else { return };
        // TwoHandedScreen.render: a cursor coming onto a button pulses its controller.
        let hovered = match &overlay {
            Overlay::Radial(_, h) | Overlay::Keyboard(_, h) => *h,
        };
        if hovered.pulse_right {
            super::fnr_vivecraft_trackers::vivecraft_haptic_pulse(0, 300);
        }
        if hovered.pulse_left {
            super::fnr_vivecraft_trackers::vivecraft_haptic_pulse(1, 300);
        }
        // GuiRadial.render / GuiKeyboard.render: renderBackground (in a world, Screen's dark
        // gradient), the buttons each lit by the cursor over it (and the keyboard's title),
        // then both cursors (drawMouseMenuQuad).
        batch.xr_radial_from = Some(batch.vertices.len() as u32);
        let atlas = &self.gui.atlas;
        batch.fill_gradient(atlas, (0.0, 0.0, batch.width, batch.height), 0xC010_1010, 0xD010_1010);
        let draw_button = |batch: &mut HudBatch, x: i32, y: i32, w: i32, h: i32, label: &str, hover: bool| {
            horizon_client::ui::button(
                batch,
                atlas,
                x as f32,
                y as f32,
                w as f32,
                h as f32,
                &horizon_client::text::Text::literal(label.to_owned()),
                true,
                hover,
            );
        };
        match &overlay {
            Overlay::Radial(ui, _) => {
                for b in &ui.buttons {
                    let hover = hovered.left == Some(b.index) || hovered.right == Some(b.index);
                    draw_button(batch, b.x, b.y, b.width, b.height, &b.label, hover);
                }
            }
            Overlay::Keyboard(ui, _) => {
                let title = mod_vivecraft::gui::gui_keyboard::TITLE;
                let w = atlas.font.width(title);
                batch.text(atlas, title, ui.width as f32 / 2.0 - w / 2.0, 2.0, 0xFF_FFFFFF, true);
                for (i, b) in ui.buttons.iter().enumerate() {
                    let hover = hovered.left == Some(i) || hovered.right == Some(i);
                    draw_button(batch, b.x, b.y, b.width, b.height, &b.label, hover);
                }
            }
        }
        let scale = mod_vivecraft::settings::shared().menu_crosshair_scale;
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

    /// `keyMenuButton` with a screen open: `InputSimulator.pressKey(GLFW_KEY_ESCAPE)` and
    /// `releaseKey`, as the keyboard's Escape reaches the open screen (a title screen's page
    /// takes it as its own Escape: `Screen.onClose` / back). With no screen, `mc.pauseGame`:
    /// Escape in the world opens the pause menu.
    fn vivecraft_menu_escape(&mut self) {
        log::info!("Vivecraft: menu button: Escape");
        if let Some(title) = self.title.as_mut() {
            title.escape();
            return;
        }
        let key = KeyCode::Escape;
        if let Err(e) = self.control_key_down(key, key) {
            log::warn!("Vivecraft: menu button: Escape: {e:?}");
        }
        self.keys.remove(&key);
        self.physical_keys.remove(&key);
    }

    /// `InputSimulator`'s calls from the keyboard: characters go into the focused text field
    /// as the input method's would, keys as the keyboard's (a title screen's field takes
    /// Backspace, Enter and Tab itself, as it does from Android's keyboard).
    fn vivecraft_keyboard_events(&mut self, events: Vec<KeyboardEvent>) {
        for event in events {
            match event {
                // A text box of the VR Settings (GuiQuickCommandsList) takes the typing.
                KeyboardEvent::TypeChar(c)
                    if super::fnr_vivecraft_settings_page::vivecraft_settings_text_focused() =>
                {
                    super::fnr_vivecraft_settings_page::vivecraft_settings_type(Some(c.to_string()));
                }
                KeyboardEvent::TypeChar(c) => self.ime_commit(&c.to_string()),
                KeyboardEvent::PressKey(key) => {
                    let Some(key) = glfw_key(key) else { continue };
                    if key == KeyCode::Backspace
                        && super::fnr_vivecraft_settings_page::vivecraft_settings_text_focused()
                    {
                        super::fnr_vivecraft_settings_page::vivecraft_settings_type(None);
                        continue;
                    }
                    if key == KeyCode::ControlLeft {
                        self.physical_keys.insert(key);
                        continue;
                    }
                    if self.title.as_mut().is_some_and(|t| t.text_focused()) {
                        match key {
                            KeyCode::Backspace => {
                                self.title_edit(None, true);
                                continue;
                            }
                            KeyCode::Enter => {
                                if let Some(t) = self.title.as_mut() {
                                    t.confirm_edit();
                                }
                                continue;
                            }
                            KeyCode::Tab => {
                                if let Some(t) = self.title.as_mut() {
                                    t.tab();
                                }
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if let Err(e) = self.control_key_down(key, key) {
                        log::warn!("Vivecraft: keyboard: {key:?}: {e:?}");
                    }
                }
                KeyboardEvent::ReleaseKey(key) => {
                    let Some(key) = glfw_key(key) else { continue };
                    self.keys.remove(&key);
                    self.physical_keys.remove(&key);
                }
                // SimpleSoundInstance.forUI(UI_BUTTON_CLICK, 1.0F): volume 0.25.
                KeyboardEvent::ClickSound => {
                    self.audio.play("minecraft:ui.button.click", None, 0.25, 1.0);
                }
                KeyboardEvent::HapticPulse(controller, micros) => {
                    let c = if controller == ControllerType::Left { 1 } else { 0 };
                    super::fnr_vivecraft_trackers::vivecraft_haptic_pulse(c, micros);
                }
            }
        }
    }

    /// `VRInputAction.pressBinding(); unpressBinding(2)` for the binding `name`: a vanilla key
    /// binding is clicked; Vivecraft's own do what `MCVR.processBindings` does on their click.
    fn vivecraft_press_binding(&mut self, name: &str) {
        let key = name.to_ascii_lowercase();
        match key.as_str() {
            "vivecraft.key.togglekeyboard" => {
                TOGGLE_KEYBOARD.store(true, Ordering::Relaxed);
                return;
            }
            // keyRotateLeft / keyRotateRight: `worldRotation += / -= worldRotationIncrement`.
            "vivecraft.key.rotateleft" => {
                super::fnr_vivecraft_xr::vivecraft_rotate(true);
                return;
            }
            "vivecraft.key.rotateright" => {
                super::fnr_vivecraft_xr::vivecraft_rotate(false);
                return;
            }
            // keyTogglePlayerList: `gui.showPlayerList = !showPlayerList`.
            "vivecraft.key.toggleplayerlist" => {
                self.vivecraft_toggle_player_list();
                return;
            }
            // keyToggleMovement: free move or teleport (teleport.rs).
            "vivecraft.key.togglemovement" => {
                self.vivecraft_toggle_movement();
                return;
            }
            "vivecraft.key.quicktorch" => {
                self.vivecraft_quick_torch();
                return;
            }
            // keyToggleHandheldCam / keyQuickHandheldCam: CameraTracker (the handheld camera)
            // is not ported, so they do nothing.
            "vivecraft.key.togglehandheldcam" | "vivecraft.key.quickhandheldcam" => {
                log::info!("Vivecraft: radial menu: {name}: the handheld camera is not ported");
                return;
            }
            _ => {}
        }
        if name.starts_with("vivecraft.") {
            log::info!("Vivecraft: radial menu: {name} is not hooked up yet");
            return;
        }
        // key.chat (T) and key.command (/) are not gameplay mappings to the game's
        // `click_mapping` (multiplayer), which refused them (run11.log: "key.chat:
        // NotGameplay"): their click opens the chat screen, as vanilla's `handleKeybinds` does
        // (`openChatScreen("")` / `openChatScreen("/")`).
        if matches!(name, "key.chat" | "key.command") {
            let prefix = if name == "key.command" { "/" } else { "" };
            if let Err(e) = self.open_chat(prefix) {
                log::warn!("Vivecraft: radial menu: {name}: {e}");
            }
            return;
        }
        if let Err(e) = self.click_mapping(name) {
            log::warn!("Vivecraft: radial menu: {name}: {e:?}");
        }
    }

    /// `keyQuickTorch` (`MCVR.processBindings`): the first torch of the hotbar (a `BlockItem`
    /// of a `TorchBlock`) is selected, used where the main hand points (`startUseItem`), and the
    /// slot selected before is selected again.
    fn vivecraft_quick_torch(&mut self) {
        // TorchBlock's items: the torches and the redstone torch (RedstoneTorchBlock extends it).
        const TORCHES: [&str; 4] = [
            "minecraft:torch",
            "minecraft:soul_torch",
            "minecraft:copper_torch",
            "minecraft:redstone_torch",
        ];
        if self.player.is_none() || self.screen != Screen::Playing {
            return;
        }
        let slot = (0..9).find(|&j| {
            self.inventory[j].as_ref().is_some_and(|s| TORCHES.contains(&&*s.item))
        });
        let Some(slot) = slot else { return };
        let previous = self.selected;
        self.selected = slot;
        self.remote_use(mod_api::InteractionAttempt::Press);
        self.selected = previous;
    }
}
