//! Vivecraft's VR Settings screens (`GuiMainVRSettings` and the screens it opens), on the
//! options screen as one of its hosted pages. The screens themselves (their buttons, sliders,
//! what a press does) are the `vivecraft` crate's port; this draws them with the game's own
//! widgets, as `GuiVROptionsBase.render` does with Minecraft's, and hands them the pointer.
use std::sync::LazyLock;
use std::time::Instant;

use horizon_client_render::{
    hud::{HudAtlas, HudBatch},
    mod_page::{self, Outcome as PageOutcome},
    text::Text,
    ui,
};
use mod_vivecraft::gui::framework::gui_vr_options_base::{ListRow, ListView, WidgetKind};
use mod_vivecraft::gui::settings::{KeyInfo, Outcome, SettingsGui};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use mod_vivecraft::settings::lang::Lang;
/// Vivecraft's text (`assets/vivecraft/lang/en_us.lang`).
static LANG: LazyLock<Lang> = LazyLock::new(Lang::en_us);

/// The settings file Vivecraft keeps beside `options.txt` (`optionsvr.txt`).
pub const FILE: &str = "optionsvr.txt";

/// What the VR keyboard typed for a text box of these screens (`GuiQuickCommandsList`), taken
/// by the page's next frame: text, or a Backspace (None).
static TYPED: Mutex<Vec<Option<String>>> = Mutex::new(Vec::new());
/// A text box of these screens had the focus last frame.
static FIELD_FOCUSED: AtomicBool = AtomicBool::new(false);

/// Whether a text box of the VR Settings has the focus (the VR keyboard then types into it).
pub(in crate::game) fn vivecraft_settings_text_focused() -> bool {
    FIELD_FOCUSED.load(Ordering::Relaxed)
}

/// The VR keyboard's text (`Some`) or Backspace (`None`) for the focused text box.
pub(in crate::game) fn vivecraft_settings_type(text: Option<String>) {
    TYPED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(text);
}

/// `Utils.milliTime()` for the text boxes' caret.
fn millis() -> u128 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis()
}

/// `Options.keyMappings` as `GuiRadialItemsList` lists them: the game's own (their 26.3
/// categories in `KeyMapping.Category` order) and Vivecraft's (`MCVR.getKeyBindings()`).
fn key_mappings(atlas: &HudAtlas) -> Vec<KeyInfo> {
    let categories = horizon_client::keybinds::CATEGORIES;
    let width = |s: &str| atlas.font.width_text(&Text::literal(s)) as i32;
    let category = |id: &str| -> (i32, String) {
        if let Some(order) = mod_vivecraft::gui::settings::vivecraft_category_order(id) {
            return (order, LANG.get(id));
        }
        match categories.iter().position(|c| *c == id) {
            Some(i) => (i as i32, horizon_client::lang::get(&format!("key.category.minecraft.{id}"))),
            // 1.18's `key.categories.ui`, which 26.3 has not: Guess: after the game's.
            None => (100, "Game Interface".to_owned()),
        }
    };
    let mut keys = Vec::new();
    for (name, _, cat) in horizon_client::keybinds::all_mappings() {
        let (category_order, category_label) = category(cat);
        let label = horizon_client::lang::get(name);
        keys.push(KeyInfo {
            name: (*name).to_owned(),
            category_order,
            category_label,
            label_width: width(&label),
            label,
        });
    }
    for (name, cat) in mod_vivecraft::gui::settings::VIVECRAFT_KEYS {
        let (category_order, category_label) = category(cat);
        let label = LANG.get(name);
        keys.push(KeyInfo {
            name: (*name).to_owned(),
            category_order,
            category_label,
            label_width: width(&label),
            label,
        });
    }
    keys
}

/// `VRTooltipManager`: a tooltip shows once the pointer has stayed within 15 pixels for 700 ms.
#[derive(Default)]
struct Tooltips {
    last: (f32, f32),
    still_since: Option<Instant>,
}

#[derive(Default)]
pub struct VivecraftScreen {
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
        let settings = mod_vivecraft::settings::shared();
        if !self.gui.is_open() {
            self.gui = SettingsGui::open(&settings, &LANG, w, h);
        } else {
            self.gui.resize(&settings, &LANG, w, h);
        }
    }

    fn outcome(outcome: Outcome) -> PageOutcome {
        match outcome {
            Outcome::Nothing => PageOutcome::Nothing,
            Outcome::Changed | Outcome::HideKeyboard | Outcome::ReplaceGui => PageOutcome::Changed,
            Outcome::ResetOrigin => {
                mod_vivecraft::provider::mcvr::request_reset_position();
                PageOutcome::Close
            }
            Outcome::Close => PageOutcome::Close,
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
            horizon_client_render::hud::rgba(0, 0, 0, 0xE0),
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

impl mod_page::Page for VivecraftScreen {
    fn open(&mut self) {
        self.gui = SettingsGui::default();
    }
    fn draw(&mut self, batch: &mut HudBatch, atlas: &HudAtlas, cursor: (f32, f32)) {
        let screen = self;
        if !screen.gui.is_open() {
            mod_vivecraft::gui::settings::set_key_mappings(key_mappings(atlas));
        }
        screen.ensure((batch.width, batch.height));
        {
            let settings = mod_vivecraft::settings::shared();
            screen.gui.update(&settings, &LANG);
        }
        // The VR keyboard's typing since the last frame, into the focused text box.
        let typed =
            std::mem::take(&mut *TYPED.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        for t in typed {
            match t {
                Some(text) => screen.gui.type_text(&text),
                None => {
                    screen.gui.backspace();
                }
            }
        }
        FIELD_FOCUSED.store(screen.gui.text_focused(), Ordering::Relaxed);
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
        if let Some(list) = &current.list {
            draw_list(batch, atlas, cursor, list, current.width, &current.fields, current.focused_field);
        }
        for (text, cx, y, color) in &current.texts {
            let half = w / 2.0;
            ui::centered_text(
                batch,
                atlas,
                &Text::legacy(text),
                *cx as f32 - half,
                *y as f32,
                w,
                0xFF00_0000 | color,
            );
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
    fn click(&mut self, at: (f32, f32), size: (f32, f32), drag: bool, right: bool) -> PageOutcome {
        self.ensure(size);
        let mut settings = mod_vivecraft::settings::shared();
        let outcome = if drag {
            self.gui.mouse_dragged(f64::from(at.0), f64::from(at.1), &mut settings, &LANG)
        } else {
            let button = if right { 1 } else { 0 };
            self.gui.mouse_clicked(f64::from(at.0), f64::from(at.1), button, &mut settings, &LANG)
        };
        drop(settings);
        Self::outcome(outcome)
    }
    fn release(&mut self) {
        self.gui.mouse_released();
    }
    fn key(&mut self, key: winit::keyboard::KeyCode) -> PageOutcome {
        // keyPressed: Escape is Back (onDoneClicked, then saveOptions and the screen before).
        if key == winit::keyboard::KeyCode::Escape {
            let outcome = self.gui.back(&mut mod_vivecraft::settings::shared());
            return Self::outcome(outcome);
        }
        // EditBox.keyPressed: Backspace in a focused text box.
        if key == winit::keyboard::KeyCode::Backspace {
            self.gui.backspace();
        }
        PageOutcome::Nothing
    }
}

/// `visibleList.render`: `GuiRadialItemsList`'s bindings under their categories, or
/// `GuiQuickCommandsList`'s text boxes with their X, then the scroll bar.
#[allow(clippy::too_many_arguments)]
fn draw_list(
    batch: &mut HudBatch,
    atlas: &HudAtlas,
    cursor: (f32, f32),
    list: &ListView,
    width: i32,
    fields: &[String],
    focused: Option<usize>,
) {
    // Guess: the menus' list background stands in for 1.18's darkened dirt.
    ui::list_background(batch, atlas, list.top as f32, list.bottom as f32, true);
    let left = list.row_left(width);
    let hovered = list.row_at(width, f64::from(cursor.0), f64::from(cursor.1));
    for (i, row) in list.rows.iter().enumerate() {
        if !list.shown(i) {
            continue;
        }
        let top = list.row_top(i);
        match row {
            // CategoryEntry: centred, 6777215.
            ListRow::Category(label) => {
                let lw = atlas.font.width_text(&Text::literal(label.as_str()));
                batch.text(
                    atlas,
                    label,
                    (width / 2) as f32 - (lw / 2.0).floor(),
                    (top + list.item_height - 9 - 1) as f32,
                    0xFF67_697F,
                    false,
                );
            }
            // MappingEntry: green under the pointer.
            ListRow::Mapping { label, .. } => {
                let color = if hovered == Some(i) { 0xFF55_FF55 } else { 0xFFFF_FFFF };
                batch.text(
                    atlas,
                    label,
                    (width / 2 - 90 / 2) as f32,
                    (top + list.item_height / 2 - 9 / 2) as f32,
                    color,
                    false,
                );
            }
            // CommandEntry: the EditBox (200 by 20) and its X button.
            ListRow::Command(j) => {
                let (x, y) = (left as f32, top as f32);
                let on = focused == Some(*j);
                let sprite = if on { "widget/text_field_highlighted" } else { "widget/text_field" };
                ui::blit_sprite(batch, atlas, sprite, x, y, 200.0, 20.0, u32::MAX);
                let text = fields.get(*j).map_or("", String::as_str);
                if on {
                    ui::append_field(
                        batch,
                        atlas,
                        text,
                        (x + 4.0, y + 6.0, 192.0),
                        (0xFFE0_E0E0, true),
                        32,
                        false,
                        false,
                        millis(),
                    );
                } else {
                    batch.text(atlas, text, x + 4.0, y + 6.0, 0xFFE0_E0E0, true);
                }
                let bx = x + 202.0;
                let hover = ui::hovered(cursor, bx, y, 18.0, 18.0);
                ui::button(batch, atlas, bx, y, 18.0, 18.0, &Text::literal("X"), true, hover);
            }
        }
    }
    if list.max_scroll() > 0.0 {
        ui::scrollbar_sprites(
            batch,
            atlas,
            ListView::scrollbar_x(width) as f32,
            list.top as f32,
            list.bottom as f32,
            (list.max_position() + 4) as f32,
            list.scroll as f32,
        );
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
        mod_vivecraft::settings::shared().load_entry(key, value);
    }
    fn save(&self, line: &mut dyn FnMut(&str, &str)) {
        let text = mod_vivecraft::settings::shared().save();
        for l in text.lines() {
            if let Some((k, v)) = l.split_once(':') {
                line(k, v);
            }
        }
    }
    fn is_default(&self) -> bool {
        mod_vivecraft::settings::shared().save() == mod_vivecraft::settings::VRSettings::default().save()
    }
}

/// A line of Vivecraft's text.
pub fn lang(key: &str) -> String {
    LANG.get(key)
}

/// `LangHelper.get(key, params...)`: a line of Vivecraft's text with its parameters.
pub fn lang_format(key: &str, params: &[&str]) -> String {
    LANG.format(key, params)
}
