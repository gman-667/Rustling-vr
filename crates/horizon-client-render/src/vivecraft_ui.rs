//! Vivecraft's VR Settings screens (`GuiMainVRSettings` and the screens it opens), on the
//! options screen as one of its hosted pages. The screens themselves (their buttons, sliders,
//! what a press does) are the `vivecraft` crate's port; this draws them with the game's own
//! widgets, as `GuiVROptionsBase.render` does with Minecraft's, and hands them the pointer.
use std::sync::LazyLock;
use std::time::Instant;

use vivecraft::gui::framework::gui_vr_options_base::WidgetKind;
use vivecraft::gui::settings::{Outcome, SettingsGui};
use vivecraft::settings::lang::Lang;

use crate::{
    clipboard,
    hud::{HudAtlas, HudBatch},
    options_ui::Event,
    settings::Settings,
    settings_shell::{Capture, Hosted, Output},
    text::Text,
    ui,
};

/// Vivecraft's text (`assets/vivecraft/lang/en_us.lang`).
static LANG: LazyLock<Lang> = LazyLock::new(Lang::en_us);

/// The settings file Vivecraft keeps beside `options.txt` (`optionsvr.txt`).
pub const FILE: &str = "optionsvr.txt";

/// `VRTooltipManager`: a tooltip shows once the pointer has stayed within 15 pixels for 700 ms.
#[derive(Default)]
struct Tooltips {
    last: (f32, f32),
    still_since: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct VivecraftScreen {
    gui: SettingsGui,
    tooltips: Tooltips,
}

impl VivecraftScreen {
    fn size(batch_or: (f32, f32)) -> (i32, i32) {
        (batch_or.0 as i32, batch_or.1 as i32)
    }

    /// Opens `GuiMainVRSettings` when nothing is open yet, at `size`; else lays it out again.
    fn ensure(&mut self, size: (f32, f32)) {
        let (w, h) = Self::size(size);
        let settings = vivecraft::settings::shared();
        if !self.gui.is_open() {
            self.gui = SettingsGui::open(&settings, &LANG, w, h);
        } else {
            self.gui.resize(&settings, &LANG, w, h);
        }
    }

    fn outcome(&mut self, outcome: Outcome) -> Vec<Output> {
        match outcome {
            Outcome::Nothing => Vec::new(),
            Outcome::Changed | Outcome::HideKeyboard | Outcome::ReplaceGui => {
                vec![Output::Event(Event::ButtonClick)]
            }
            Outcome::ResetOrigin => {
                vivecraft::provider::mcvr::request_reset_position();
                vec![
                    Output::Event(Event::ButtonClick),
                    Output::Event(Event::Changed),
                    Output::Done,
                ]
            }
            Outcome::Close => vec![
                Output::Event(Event::ButtonClick),
                Output::Event(Event::Changed),
                Output::Done,
            ],
        }
    }

    fn draw_tooltip(&mut self, batch: &mut HudBatch, atlas: &HudAtlas, cursor: (f32, f32)) {
        let t = &mut self.tooltips;
        let near = (cursor.0 - t.last.0).abs() <= 15.0 && (cursor.1 - t.last.1).abs() <= 15.0;
        if !near || t.still_since.is_none() {
            t.last = cursor;
            t.still_since = Some(Instant::now());
            return;
        }
        if t.still_since.is_some_and(|at| at.elapsed().as_millis() < 700) {
            return;
        }
        let Some(text) = self.gui.tooltip(f64::from(cursor.0), f64::from(cursor.1), &LANG) else {
            return;
        };
        // TooltipProviderVROptions.getTooltipBounds.
        let (w, h) = (batch.width as i32, batch.height as i32);
        let x = w / 2 - 150;
        let mut y = h / 6 - 7;
        if cursor.1 as i32 <= y + 98 {
            y += 105;
        }
        let (rw, rh) = (300, 94);
        let mut lines = Vec::new();
        for line in text.split('\n') {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                lines.push(String::new());
                continue;
            }
            // Wrapped to the box's width less 10, a wrapped line keeping the first's indent.
            let indent: String = line.chars().take_while(|c| *c == ' ').collect();
            let mut current = String::new();
            for word in line.split(' ') {
                let tried = if current.is_empty() {
                    word.to_owned()
                } else {
                    format!("{current} {word}")
                };
                if !current.is_empty()
                    && atlas.font.width_text(&Text::legacy(&tried)) > (rw - 10) as f32
                {
                    lines.push(current);
                    current = format!("{indent}{word}");
                } else {
                    current = tried;
                }
            }
            lines.push(current);
        }
        if lines.len() > 8 {
            lines.truncate(8);
            if let Some(last) = lines.last_mut() {
                last.push_str(" ...");
            }
        }
        // -536870912: black at 0xE0.
        batch.fill(
            atlas,
            x as f32,
            y as f32,
            rw as f32,
            rh as f32,
            crate::hud::rgba(0, 0, 0, 0xE0),
        );
        // Formatting codes carry over from line to line, as Utils.styleToFormatString keeps them.
        let mut carried = String::new();
        for (l, line) in lines.iter().enumerate() {
            let shown = format!("{carried}{line}");
            batch.text_styled(
                atlas,
                &Text::legacy(&shown),
                (x + 5) as f32,
                (y + 5 + l as i32 * 11) as f32,
                0xFFDD_DDDD,
                true,
            );
            let mut chars = shown.chars();
            while let Some(c) = chars.next() {
                if c == '§'
                    && let Some(code) = chars.next()
                {
                    if code == 'r' {
                        carried.clear();
                    } else {
                        carried.push('§');
                        carried.push(code);
                    }
                }
            }
        }
    }
}

impl Hosted for VivecraftScreen {
    fn open(&mut self) {}
    fn opened_focus(&self) -> Option<[f32; 4]> {
        None
    }
    fn clear_opened_focus(&mut self) {}
    fn clicks_step(&mut self, _on: bool) {}
    fn pressable_at(&mut self, _s: &Settings, _size: (f32, f32), _at: (f32, f32)) -> bool {
        false
    }
    fn slider_at(&mut self, _s: &Settings, _size: (f32, f32), _at: (f32, f32)) -> bool {
        false
    }
    fn discard_draw(&mut self) {}
    fn draw_background(
        &mut self,
        _s: &Settings,
        batch: &mut HudBatch,
        atlas: &HudAtlas,
        in_world: bool,
        _waiting: Option<Capture>,
    ) {
        // Screen.renderBackground.
        ui::menu_background(batch, atlas, 0.0, 0.0, batch.width, batch.height, in_world);
    }
    fn draw_contents(&mut self, batch: &mut HudBatch, atlas: &HudAtlas, cursor: (f32, f32)) {
        let screen = self;
        screen.ensure((batch.width, batch.height));
        {
            let settings = vivecraft::settings::shared();
            screen.gui.update(&settings, &LANG);
        }
        let Some(current) = screen.gui.current() else { return };
        let w = batch.width;
        // drawCenteredString(Lang.get(vrTitle), width / 2, 15, white).
        ui::centered_text(
            batch,
            atlas,
            &Text::legacy(&LANG.get(&current.vr_title)),
            0.0,
            15.0,
            w,
            u32::MAX,
        );
        for widget in &current.widgets {
            if !widget.visible {
                continue;
            }
            let (x, y, ww, wh) = (
                widget.x as f32,
                widget.y as f32,
                widget.width as f32,
                widget.height as f32,
            );
            let hover = widget.active && ui::hovered(cursor, x, y, ww, wh);
            let label = Text::legacy(&widget.message);
            match widget.kind {
                WidgetKind::Button => {
                    ui::button(batch, atlas, x, y, ww, wh, &label, widget.active, hover)
                }
                WidgetKind::Slider { value, dragging } => ui::slider(
                    batch,
                    atlas,
                    x,
                    y,
                    ww,
                    &label,
                    value as f32,
                    hover,
                    widget.active,
                    dragging,
                ),
            }
        }
        let mid = (batch.height as i32) / 2;
        for (key, dy) in &current.notes {
            ui::centered_text(
                batch,
                atlas,
                &Text::legacy(&LANG.get(key)),
                0.0,
                (mid + dy) as f32,
                w,
                u32::MAX,
            );
        }
        screen.draw_tooltip(batch, atlas, cursor);
    }
    fn click(
        &mut self,
        _s: &mut Settings,
        at: (f32, f32),
        size: (f32, f32),
        drag: bool,
        right: bool,
        _shift: bool,
    ) -> Vec<Output> {
        let screen = self;
        screen.ensure(size);
        let outcome = {
            let mut settings = vivecraft::settings::shared();
            if drag {
                screen.gui.mouse_dragged(f64::from(at.0), &mut settings, &LANG)
            } else {
                let button = if right { 1 } else { 0 };
                screen
                    .gui
                    .mouse_clicked(f64::from(at.0), f64::from(at.1), button, &mut settings, &LANG)
            }
        };
        if drag {
            // A drag plays no click.
            return match outcome {
                Outcome::Nothing | Outcome::Changed => Vec::new(),
                other => screen.outcome(other),
            };
        }
        screen.outcome(outcome)
    }
    fn release(&mut self) -> Option<Vec<Output>> {
        self.gui.mouse_released();
        None
    }
    fn reveal(&mut self, _s: &Settings, _size: (f32, f32), _rect: [f32; 4]) -> Option<f32> {
        None
    }
    fn wheel(
        &mut self,
        _s: &mut Settings,
        _size: (f32, f32),
        _at: (f32, f32),
        _amount: f32,
    ) -> Vec<Output> {
        Vec::new()
    }
    fn scroll(&mut self, _s: &Settings, _size: (f32, f32), _amount: f32) {}
    fn key(
        &mut self,
        _s: &mut Settings,
        key: winit::keyboard::KeyCode,
        _text: Option<&str>,
        _shift: bool,
        _size: (f32, f32),
    ) -> Vec<Output> {
        // keyPressed: Escape is Back (onDoneClicked, then saveOptions and the screen before).
        if key == winit::keyboard::KeyCode::Escape {
            let outcome = self.gui.back();
            return self.outcome(outcome);
        }
        Vec::new()
    }
    fn typing(&self) -> bool {
        false
    }
    fn blur_search(&mut self) {}
    fn clear_focus(&mut self) {}
    fn type_text(&mut self, _text: &str) {}
    fn shortcut(
        &mut self,
        _shortcut: clipboard::EditShortcut,
        _clipboard: &mut dyn clipboard::Clipboard,
    ) -> bool {
        false
    }
}

/// The VR settings' lines in `optionsvr.txt` (`VRSettings.loadOptions` / `saveOptions`).
pub struct Store;
/// Registered by the game (Starling VR) before it starts.
pub static STORE: Store = Store;

impl horizon_hooks::settings::Store for Store {
    fn file(&self) -> &'static str {
        FILE
    }
    fn owns(&self, _key: &str) -> bool {
        true
    }
    fn load(&self, key: &str, value: &str) {
        vivecraft::settings::shared().load_entry(key, value);
    }
    fn save(&self, line: &mut dyn FnMut(&str, &str)) {
        let text = vivecraft::settings::shared().save();
        for l in text.lines() {
            if let Some((k, v)) = l.split_once(':') {
                line(k, v);
            }
        }
    }
    fn is_default(&self) -> bool {
        vivecraft::settings::shared().save() == vivecraft::settings::VRSettings::default().save()
    }
}

/// A line of Vivecraft's text.
pub fn lang(key: &str) -> String {
    LANG.get(key)
}
