//! An options page a native mod adds (Vivecraft's VR Settings): a button on the Options screen
//! in FOV's place opens it, and the mod draws it and takes its clicks and keys. The game knows
//! no mod's page; a mod registers one with [`register`] before the Options screen opens.
use std::sync::{Mutex, PoisonError};

use crate::{
    clipboard,
    hud::{HudAtlas, HudBatch},
    options_ui::Event,
    settings::Settings,
    settings_shell::{Capture, Hosted, Output},
};

/// What a click or key on the page did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// A button pressed: its click plays.
    Click,
    /// A setting changed: its click plays and the settings are saved.
    Changed,
    /// The page closes (Done, Escape on its first screen), the settings saved.
    Close,
}

/// A mod's options page.
pub trait Page: Send {
    /// The page opens, afresh.
    fn open(&mut self) {}
    /// `Screen.renderBackground`; by default the menus' own.
    fn draw_background(&mut self, batch: &mut HudBatch, atlas: &HudAtlas, in_world: bool) {
        crate::ui::menu_background(batch, atlas, 0.0, 0.0, batch.width, batch.height, in_world);
    }
    fn draw(&mut self, batch: &mut HudBatch, atlas: &HudAtlas, cursor: (f32, f32));
    /// A press (or, with `drag`, a drag) at `at`, on a page `size` big.
    fn click(&mut self, at: (f32, f32), size: (f32, f32), drag: bool, right: bool) -> Outcome;
    fn release(&mut self) {}
    fn key(&mut self, _key: winit::keyboard::KeyCode) -> Outcome {
        Outcome::Nothing
    }
}

/// A registered page: its button's label, its title's language key, and the page.
pub struct Registered {
    pub button: String,
    pub title: &'static str,
    pub page: Box<dyn Page>,
}

static PAGE: Mutex<Option<Registered>> = Mutex::new(None);

/// Adds the mod's options page (one; a second replaces the first).
pub fn register(button: String, title: &'static str, page: Box<dyn Page>) {
    *PAGE.lock().unwrap_or_else(PoisonError::into_inner) = Some(Registered { button, title, page });
}

/// The registered page's button label, if a mod registered one.
pub fn button() -> Option<String> {
    PAGE.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|r| r.button.clone())
}

/// The registered page's title key.
pub(crate) fn title() -> &'static str {
    PAGE.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map_or("options.title", |r| r.title)
}

fn with<R>(f: impl FnOnce(&mut (dyn Page + 'static)) -> R) -> Option<R> {
    let mut guard = PAGE.lock().unwrap_or_else(PoisonError::into_inner);
    let out = guard.as_mut().map(|r| f(&mut *r.page));
    drop(guard);
    out
}

/// The options screen's host of the registered page.
#[derive(Default)]
pub(crate) struct ModPageHost;

impl ModPageHost {
    fn outputs(outcome: Outcome) -> Vec<Output> {
        match outcome {
            Outcome::Nothing => Vec::new(),
            Outcome::Click => vec![Output::Event(Event::ButtonClick)],
            Outcome::Changed => {
                vec![Output::Event(Event::ButtonClick), Output::Event(Event::Changed)]
            }
            Outcome::Close => vec![
                Output::Event(Event::ButtonClick),
                Output::Event(Event::Changed),
                Output::Done,
            ],
        }
    }
}

impl Hosted for ModPageHost {
    fn open(&mut self) {
        with(|p| p.open());
    }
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
        with(|p| p.draw_background(batch, atlas, in_world));
    }
    fn draw_contents(&mut self, batch: &mut HudBatch, atlas: &HudAtlas, cursor: (f32, f32)) {
        with(|p| p.draw(batch, atlas, cursor));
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
        let outcome = with(|p| p.click(at, size, drag, right)).unwrap_or(Outcome::Nothing);
        // A drag plays no click.
        if drag && matches!(outcome, Outcome::Click | Outcome::Changed) {
            return Vec::new();
        }
        Self::outputs(outcome)
    }
    fn release(&mut self) -> Option<Vec<Output>> {
        with(|p| p.release());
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
        let outcome = with(|p| p.key(key)).unwrap_or(Outcome::Nothing);
        Self::outputs(outcome)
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
