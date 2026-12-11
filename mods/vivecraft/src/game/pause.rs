//! Starling VR: the buttons Vivecraft adds to the pause menu (`PauseScreen` patch: Chat, Social,
//! Commands, Overlay, Profiler, Screenshot, Calibrate Height), on a page of the pause menu
//! (`horizon_hooks::pages`, `Place::Pause`): Starling's pause menu has no room for Vivecraft's
//! own grid, so its buttons are one row there, which opens them. `GuiQuickCommandsInGame`'s
//! twelve commands are on the same page, under Commands.
//!
//! A press is kept here and done by the game on its next frame (`vivecraft_take_pause_action`,
//! events.rs): the menu closes (`setScreen(null)`) and the button's action runs.
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use horizon_hooks::pages::{Act, Place, Row};

/// What a button of the page does.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::game) enum PauseAction {
    /// `setScreen(new ChatScreen(""))` (the keyboard opens on its field).
    Chat,
    /// `setScreen(new SocialInteractionsScreen())`.
    Social,
    /// `options.renderDebug = !renderDebug; setScreen(null)`.
    Overlay,
    /// `setScreen(null); grabScreenShot = true`.
    Screenshot,
    /// `AutoCalibration.calibrateManual(); saveOptions(); setScreen(null)`.
    CalibrateHeight,
    /// `GuiQuickCommandsInGame`: `setScreen(null); player.chat(command)`.
    Command(String),
}

/// The press the game does next frame.
static PENDING: Mutex<Option<PauseAction>> = Mutex::new(None);
/// What each row of the page does, as `rows` last built them.
static ROWS: Mutex<Vec<Option<PauseAction>>> = Mutex::new(Vec::new());
/// `Minecraft.isMultiplayerServer()`, published by the game each frame.
static MULTIPLAYER: AtomicBool = AtomicBool::new(false);

/// The page's text as labels: the engine translates a label, and shows a text it has no
/// translation for as it is, so Vivecraft's English text (and the quick commands) go as they
/// are, each kept once for the game's lifetime.
fn label(text: String) -> &'static str {
    static KEPT: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let kept = kept.get_or_insert_with(HashSet::new);
    if let Some(s) = kept.get(text.as_str()) {
        return s;
    }
    let s: &'static str = Box::leak(text.into_boxed_str());
    kept.insert(s);
    s
}

fn lang(key: &str) -> &'static str {
    label(super::fnr_vivecraft_settings_page::lang(key))
}

/// Whether the game is on a server of another (`isMultiplayerServer`): the pause menu adds
/// Social beside Chat.
pub(in crate::game) fn vivecraft_set_multiplayer(on: bool) {
    MULTIPLAYER.store(on, Ordering::Relaxed);
}

/// A button pressed on the page since the last call.
pub(in crate::game) fn vivecraft_take_pause_action() -> Option<PauseAction> {
    PENDING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
}

struct PausePage;

impl horizon_hooks::pages::Page for PausePage {
    fn id(&self) -> &'static str {
        "vivecraft.pause"
    }
    fn title(&self) -> &'static str {
        // Guess: the row's label (Vivecraft has none: its buttons are on the menu itself).
        "Vivecraft"
    }
    fn place(&self) -> Place {
        Place::Pause
    }
    fn rows(&self, rows: &mut Vec<Row>) {
        let settings = mod_vivecraft::settings::shared().clone();
        let mut actions = Vec::new();
        let mut add = |rows: &mut Vec<Row>, row: Row, action: Option<PauseAction>| {
            rows.push(row);
            actions.push(action);
        };
        // Chat (and Social, on another's server), then Commands.
        add(rows, Row::button(lang("vivecraft.gui.chat")).half(), Some(PauseAction::Chat));
        if MULTIPLAYER.load(Ordering::Relaxed) {
            add(rows, Row::button(lang("vivecraft.gui.social")).half(), Some(PauseAction::Social));
        }
        add(rows, Row::button(lang("vivecraft.gui.overlay")).half(), Some(PauseAction::Overlay));
        // Guess: the profiler charts (`renderDebugCharts`) are not reachable from the mod: the
        // button is shown greyed.
        add(rows, Row::button(lang("vivecraft.gui.profiler")).half().active(false), None);
        add(
            rows,
            Row::button(lang("vivecraft.gui.screenshot")).half(),
            Some(PauseAction::Screenshot),
        );
        if !settings.seated {
            add(
                rows,
                Row::button(lang("vivecraft.gui.calibrateheight")).half(),
                Some(PauseAction::CalibrateHeight),
            );
        }
        // `vivecraft.gui.movethirdpersoncam` and `alignkatwalk`: no mirror camera, no KAT Walk.
        add(rows, Row::Heading(lang("vivecraft.gui.commands")), None);
        for command in &settings.vr_quick_commands {
            add(
                rows,
                Row::button(label(command.clone())).half(),
                Some(PauseAction::Command(command.clone())),
            );
        }
        *ROWS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = actions;
    }
    fn act(&self, row: usize, act: Act) {
        if !matches!(act, Act::Press | Act::PressBack) {
            return;
        }
        let action = ROWS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(row)
            .cloned()
            .flatten();
        if let Some(action) = action {
            *PENDING.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(action);
        }
    }
    fn back(&self) -> &'static str {
        "gui.cancel"
    }
}

static PAGE: PausePage = PausePage;

/// The game starts: the page goes on the pause menu (from the `pause` mixin, before the
/// registries are sealed).
pub fn register() {
    if let Err(e) = horizon_hooks::pages::register(&PAGE) {
        log::error!("Vivecraft: its pause menu page came too late: {e}");
    }
}
