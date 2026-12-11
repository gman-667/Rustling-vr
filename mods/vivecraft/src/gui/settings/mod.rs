//! `org.vivecraft.gui.settings`: the VR Settings screens (`GuiMainVRSettings` and the screens
//! it opens), each its `init()` laid out on `GuiVROptionsBase`, and [`SettingsGui`], the open
//! screens in the order they were opened (each screen's `lastScreen`).

use crate::gui::framework::gui_vr_options_base::{
    GuiVROptionsBase, ListRow, ListView, Press, Widget, WidgetKind,
};
use crate::gui::framework::vr_option_layout::{Position, VROptionEntry, VROptionLayout};
use crate::settings::lang::Lang;
use crate::settings::vr_options::VrOptions;
use crate::settings::vr_settings::{ChatNotifications, MirrorMode};
use crate::settings::VRSettings;

/// A key mapping as `GuiRadialItemsList` and `GuiRadialConfiguration` show it
/// (`Options.keyMappings`, Vivecraft's own among them): its name, its category's sort place
/// (`KeyMapping.CATEGORY_SORT_ORDER`) and label, its label (`I18n.get(name)`) and that label's
/// width in the font.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyInfo {
    pub name: String,
    pub category_order: i32,
    pub category_label: String,
    pub label: String,
    pub label_width: i32,
}

/// Vivecraft's own key mappings (`MCVR.getKeyBindings()`, with `GuiHandler`'s), each with its
/// category: a vanilla one (`key.categories.*`, by its 26.3 id) or Vivecraft's
/// (`vivecraft.key.category.*`, sorted 8, 9 and 10 after vanilla's: `initializeBindings`).
pub const VIVECRAFT_KEYS: &[(&str, &str)] = &[
    ("vivecraft.key.rotateLeft", "movement"),
    ("vivecraft.key.rotateRight", "movement"),
    ("vivecraft.key.rotateAxis", "movement"),
    ("vivecraft.key.rotateFree", "movement"),
    ("vivecraft.key.walkabout", "movement"),
    ("vivecraft.key.teleport", "movement"),
    ("vivecraft.key.teleportFallback", "movement"),
    ("vivecraft.key.freeMoveRotate", "movement"),
    ("vivecraft.key.freeMoveStrafe", "movement"),
    ("vivecraft.key.toggleMovement", "movement"),
    ("vivecraft.key.quickTorch", "gameplay"),
    ("vivecraft.key.hotbarNext", "inventory"),
    ("vivecraft.key.hotbarPrev", "inventory"),
    ("vivecraft.key.hotbarScroll", "inventory"),
    ("vivecraft.key.hotbarSwipeX", "inventory"),
    ("vivecraft.key.hotbarSwipeY", "inventory"),
    ("vivecraft.key.ingameMenuButton", "ui"),
    ("vivecraft.key.radialMenu", "ui"),
    ("vivecraft.key.vrInteract", "gameplay"),
    ("vivecraft.key.swapMirrorView", "misc"),
    ("vivecraft.key.exportWorld", "misc"),
    ("vivecraft.key.toggleKeyboard", "ui"),
    ("vivecraft.key.moveThirdPersonCam", "misc"),
    ("vivecraft.key.togglePlayerList", "multiplayer"),
    ("vivecraft.key.toggleHandheldCam", "misc"),
    ("vivecraft.key.quickHandheldCam", "misc"),
    ("vivecraft.key.trackpadTouch", "misc"),
    ("vivecraft.key.guiLeftClick", "vivecraft.key.category.gui"),
    ("vivecraft.key.guiRightClick", "vivecraft.key.category.gui"),
    ("vivecraft.key.guiMiddleClick", "vivecraft.key.category.gui"),
    ("vivecraft.key.guiShift", "vivecraft.key.category.gui"),
    ("vivecraft.key.guiCtrl", "vivecraft.key.category.gui"),
    ("vivecraft.key.guiAlt", "vivecraft.key.category.gui"),
    ("vivecraft.key.guiScrollUp", "vivecraft.key.category.gui"),
    ("vivecraft.key.guiScrollDown", "vivecraft.key.category.gui"),
    ("vivecraft.key.guiScrollAxis", "vivecraft.key.category.gui"),
    ("vivecraft.key.keyboardClick", "vivecraft.key.category.keyboard"),
    ("vivecraft.key.keyboardShift", "vivecraft.key.category.keyboard"),
    ("vivecraft.key.climbeyGrab", "vivecraft.key.category.climbey"),
    ("vivecraft.key.climbeyJump", "vivecraft.key.category.climbey"),
];

/// `KeyMapping.CATEGORY_SORT_ORDER` of Vivecraft's own categories (`initializeBindings`), after
/// the game's.
pub fn vivecraft_category_order(category: &str) -> Option<i32> {
    match category {
        "vivecraft.key.category.gui" => Some(108),
        "vivecraft.key.category.climbey" => Some(109),
        "vivecraft.key.category.keyboard" => Some(110),
        _ => None,
    }
}

/// The game's key mappings, set by the game before the VR Settings open
/// ([`set_key_mappings`]).
static KEYS: std::sync::Mutex<Vec<KeyInfo>> = std::sync::Mutex::new(Vec::new());

/// The key mappings `GuiRadialItemsList` lists (`Options.keyMappings`), from the game.
pub fn set_key_mappings(keys: Vec<KeyInfo>) {
    *KEYS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = keys;
}

fn key_mappings() -> Vec<KeyInfo> {
    KEYS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// `GuiRadialItemsList.buildList()`: `Arrays.sort(keyMappings)` (`KeyMapping.compareTo`: by
/// category order, then by label), a category row before each category's first mapping.
fn radial_items_list(keys: &[KeyInfo]) -> Vec<ListRow> {
    let mut keys = keys.to_vec();
    keys.sort_by(|a, b| {
        a.category_order.cmp(&b.category_order).then_with(|| a.label.cmp(&b.label))
    });
    let mut rows = Vec::new();
    let mut last: Option<i32> = None;
    for k in keys {
        if last != Some(k.category_order) {
            last = Some(k.category_order);
            rows.push(ListRow::Category(k.category_label.clone()));
        }
        rows.push(ListRow::Mapping { name: k.name, label: k.label });
    }
    rows
}

/// The screens (`Class<? extends Screen>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenId {
    MainVRSettings,
    HUDSettings,
    RenderOpticsSettings,
    QuickCommandEditor,
    OtherHUDSettings,
    StandingSettings,
    RoomscaleSettings,
    VRControls,
    RadialConfiguration,
    SeatedOptions,
    TeleportSettings,
    FreeMoveSettings,
    MenuWorldSettings,
}

/// The screens' own button handlers (their lambdas).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handler {
    /// `GuiMainVRSettings`: Play Mode asks before going seated.
    PlayModeSeated,
    /// `resetOrigin()`.
    ResetOrigin,
    /// The seated confirmation's Cancel and OK.
    ConfirmCancel,
    ConfirmOk,
    /// `GuiHUDSettings`: the keyboard type hides the keyboard.
    PhysicalKeyboard,
    /// Buttons that open a screen.
    OpenMenuWorld,
    OpenTeleport,
    OpenFreeMove,
    /// `GuiMenuWorldSettings`: Starling has no menu world to reload.
    MenuWorldRefresh,
    MenuWorldLoadNew,
}

/// What the game has to do after a press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// A setting changed: save them (`saveOptions`).
    Changed,
    /// The VR Settings closed: back to the screen they were opened from.
    Close,
    /// `MCVR.resetPosition()`, then close every screen.
    ResetOrigin,
    /// `KeyboardHandler.setOverlayShowing(false)`.
    HideKeyboard,
    /// `GuiHandler.onScreenChanged(screen, screen, false)`: the menu follows the face again.
    ReplaceGui,
}

impl ScreenId {
    /// `init()`.
    fn init(self, gui: &mut GuiVROptionsBase, settings: &VRSettings, lang: &Lang) {
        use VrOptions as O;
        let s = settings;
        gui.notes.clear();
        match self {
            ScreenId::MainVRSettings => {
                if !gui.is_confirm {
                    gui.vr_title = "vivecraft.options.screen.main".into();
                    if s.seated {
                        let seated = [
                            VROptionLayout::screen(
                                ScreenId::SeatedOptions,
                                Position::PosLeft,
                                4.0,
                                true,
                                "vivecraft.options.screen.seated.button",
                            ),
                            VROptionLayout::option(
                                O::RESET_ORIGIN,
                                Some(Handler::ResetOrigin),
                                Position::PosRight,
                                4.0,
                                true,
                                None,
                            ),
                        ];
                        gui.init_layouts(&seated, true, s, lang);
                    } else {
                        let standing = [
                            VROptionLayout::screen(
                                ScreenId::StandingSettings,
                                Position::PosLeft,
                                4.0,
                                true,
                                "vivecraft.options.screen.standing.button",
                            ),
                            VROptionLayout::screen(
                                ScreenId::RoomscaleSettings,
                                Position::PosRight,
                                4.0,
                                true,
                                "vivecraft.options.screen.roomscale.button",
                            ),
                            VROptionLayout::screen(
                                ScreenId::VRControls,
                                Position::PosLeft,
                                5.0,
                                true,
                                "vivecraft.options.screen.controls.button",
                            ),
                            VROptionLayout::screen(
                                ScreenId::RadialConfiguration,
                                Position::PosRight,
                                5.0,
                                true,
                                "vivecraft.options.screen.radialmenu.button",
                            ),
                        ];
                        gui.init_layouts(&standing, true, s, lang);
                        if s.allow_standing_origin_offset {
                            let reset = [VROptionLayout::option(
                                O::RESET_ORIGIN,
                                Some(Handler::ResetOrigin),
                                Position::PosLeft,
                                7.0,
                                true,
                                None,
                            )];
                            gui.init_layouts(&reset, false, s, lang);
                        }
                    }
                    let always = [
                        VROptionLayout::screen(
                            ScreenId::HUDSettings,
                            Position::PosLeft,
                            1.0,
                            true,
                            "vivecraft.options.screen.gui.button",
                        ),
                        VROptionLayout::screen(
                            ScreenId::RenderOpticsSettings,
                            Position::PosLeft,
                            0.0,
                            true,
                            "vivecraft.options.screen.stereorendering.button",
                        ),
                        VROptionLayout::screen(
                            ScreenId::QuickCommandEditor,
                            Position::PosRight,
                            0.0,
                            true,
                            "vivecraft.options.screen.quickcommands.button",
                        ),
                        VROptionLayout::screen(
                            ScreenId::OtherHUDSettings,
                            Position::PosRight,
                            1.0,
                            true,
                            "vivecraft.options.screen.guiother.button",
                        ),
                        VROptionLayout::option(O::WORLD_SCALE, None, Position::PosLeft, 6.0, true, None),
                        VROptionLayout::option(
                            O::WORLD_ROTATION,
                            None,
                            Position::PosRight,
                            6.0,
                            true,
                            None,
                        ),
                        VROptionLayout::option(
                            O::PLAY_MODE_SEATED,
                            Some(Handler::PlayModeSeated),
                            Position::PosCenter,
                            2.0,
                            true,
                            None,
                        ),
                    ];
                    gui.init_layouts(&always, false, s, lang);
                    gui.add_default_buttons(lang);
                } else {
                    gui.vr_title = "vivecraft.messages.seatedmode".into();
                    let confirm = [
                        VROptionLayout::handler(
                            Handler::ConfirmCancel,
                            Position::PosRight,
                            2.0,
                            true,
                            "gui.cancel",
                        ),
                        VROptionLayout::handler(
                            Handler::ConfirmOk,
                            Position::PosLeft,
                            2.0,
                            true,
                            "vivecraft.gui.ok",
                        ),
                    ];
                    gui.init_layouts(&confirm, true, s, lang);
                }
            }
            ScreenId::HUDSettings => {
                gui.vr_title = "vivecraft.options.screen.gui".into();
                let entries = [
                    VROptionEntry::new(O::HUD_HIDE),
                    VROptionEntry::new(O::HUD_LOCK_TO),
                    VROptionEntry::new(O::HUD_SCALE),
                    VROptionEntry::new(O::HUD_DISTANCE),
                    VROptionEntry::new(O::HUD_OCCLUSION),
                    VROptionEntry::new(O::HUD_OPACITY),
                    VROptionEntry::new(O::RENDER_MENU_BACKGROUND),
                    VROptionEntry::new(O::TOUCH_HOTBAR),
                    VROptionEntry::new(O::AUTO_OPEN_KEYBOARD),
                    VROptionEntry::new(O::MENU_ALWAYS_FOLLOW_FACE),
                    VROptionEntry::with_handler(O::PHYSICAL_KEYBOARD, Handler::PhysicalKeyboard),
                    VROptionEntry::new(O::GUI_APPEAR_OVER_BLOCK),
                    VROptionEntry::new(O::PHYSICAL_KEYBOARD_SCALE),
                    VROptionEntry::label("vivecraft.options.screen.menuworld.button", Handler::OpenMenuWorld),
                    VROptionEntry::new(O::PHYSICAL_KEYBOARD_THEME),
                ];
                gui.init_entries(&entries, true, s, lang);
                gui.add_default_buttons(lang);
            }
            ScreenId::OtherHUDSettings => {
                gui.vr_title = "vivecraft.options.screen.guiother".into();
                let options = [
                    O::CROSSHAIR_SCALE,
                    O::RENDER_CROSSHAIR_MODE,
                    O::RENDER_BLOCK_OUTLINE_MODE,
                    O::MENU_CROSSHAIR_SCALE,
                    O::CROSSHAIR_OCCLUSION,
                    O::CROSSHAIR_SCALES_WITH_DISTANCE,
                    O::CHAT_NOTIFICATIONS,
                ];
                gui.init_options(&options, true, s, lang);
                if matches!(s.chat_notifications, ChatNotifications::Sound | ChatNotifications::Both) {
                    gui.init_options(&[O::CHAT_NOTIFICATION_SOUND], false, s, lang);
                }
                gui.add_default_buttons(lang);
            }
            ScreenId::RenderOpticsSettings => {
                gui.vr_title = "vivecraft.options.screen.stereorendering".into();
                let mut options = vec![
                    O::RENDER_SCALEFACTOR,
                    O::MIRROR_DISPLAY,
                    O::FSAA,
                    O::STENCIL_ON,
                    O::HANDHELD_CAMERA_RENDER_SCALE,
                    O::HANDHELD_CAMERA_FOV,
                    O::RELOAD_EXTERNAL_CAMERA,
                    O::MIRROR_EYE,
                ];
                for option in &mut options {
                    // VRHotkeys.hasExternalCameraConfig(): Starling has no external camera.
                    if *option == O::RELOAD_EXTERNAL_CAMERA {
                        *option = O::DUMMY;
                    }
                    if *option == O::MIRROR_EYE
                        && !matches!(s.display_mirror_mode, MirrorMode::Cropped | MirrorMode::Single)
                    {
                        *option = O::DUMMY;
                    }
                }
                gui.init_options(&options, true, s, lang);
                match s.display_mirror_mode {
                    MirrorMode::MixedReality => {
                        let mut mr = vec![
                            O::MIXED_REALITY_UNITY_LIKE,
                            O::MIXED_REALITY_RENDER_HANDS,
                            O::MIXED_REALITY_KEY_COLOR,
                            O::MIXED_REALITY_FOV,
                            O::MIXED_REALITY_UNDISTORTED,
                            O::MONO_FOV,
                            O::MIXED_REALITY_ALPHA_MASK,
                            O::MIXED_REALITY_RENDER_CAMERA_MODEL,
                        ];
                        for option in &mut mr {
                            let hide = match *option {
                                O::MONO_FOV => {
                                    !s.mixed_reality_undistorted || !s.mixed_reality_unity_like
                                }
                                O::MIXED_REALITY_ALPHA_MASK | O::MIXED_REALITY_UNDISTORTED => {
                                    !s.mixed_reality_unity_like
                                }
                                O::MIXED_REALITY_KEY_COLOR => {
                                    s.mixed_reality_alpha_mask && s.mixed_reality_unity_like
                                }
                                _ => false,
                            };
                            if hide {
                                *option = O::DUMMY;
                            }
                        }
                        gui.init_options(&mr, false, s, lang);
                    }
                    MirrorMode::FirstPerson => gui.init_options(&[O::MONO_FOV], false, s, lang),
                    MirrorMode::ThirdPerson => gui.init_options(
                        &[O::MIXED_REALITY_FOV, O::MIXED_REALITY_RENDER_CAMERA_MODEL],
                        false,
                        s,
                        lang,
                    ),
                    _ => {}
                }
                gui.add_default_buttons(lang);
            }
            ScreenId::StandingSettings => {
                gui.vr_title = "vivecraft.options.screen.standing".into();
                let entries = [
                    VROptionEntry::new(O::WALK_UP_BLOCKS),
                    VROptionEntry::new(O::VEHICLE_ROTATION),
                    VROptionEntry::new(O::WALK_MULTIPLIER),
                    VROptionEntry::new(O::WORLD_ROTATION_INCREMENT),
                    VROptionEntry::new(O::BCB_ON),
                    VROptionEntry::new(O::ALLOW_STANDING_ORIGIN_OFFSET),
                    VROptionEntry::centered(O::FORCE_STANDING_FREE_MOVE, true),
                    VROptionEntry::centered(O::DUMMY, true),
                    VROptionEntry::label("vivecraft.options.screen.teleport.button", Handler::OpenTeleport),
                    VROptionEntry::label("vivecraft.options.screen.freemove.button", Handler::OpenFreeMove),
                ];
                gui.init_entries(&entries, true, s, lang);
                gui.add_default_buttons(lang);
            }
            ScreenId::RoomscaleSettings => {
                gui.vr_title = "vivecraft.options.screen.roomscale".into();
                let options = [
                    O::WEAPON_COLLISION,
                    O::REALISTIC_JUMP,
                    O::REALISTIC_SNEAK,
                    O::REALISTIC_CLIMB,
                    O::REALISTIC_ROW,
                    O::REALISTIC_SWIM,
                    O::BOW_MODE,
                    O::BACKPACK_SWITCH,
                    O::ALLOW_CRAWLING,
                ];
                gui.init_options(&options, true, s, lang);
                gui.add_default_buttons(lang);
            }
            ScreenId::TeleportSettings => {
                gui.vr_title = "vivecraft.options.screen.teleport".into();
                gui.init_options(&[O::SIMULATE_FALLING, O::LIMIT_TELEPORT], true, s, lang);
                if s.vr_limited_survival_teleport {
                    let limits = [O::TELEPORT_UP_LIMIT, O::TELEPORT_DOWN_LIMIT, O::TELEPORT_HORIZ_LIMIT];
                    gui.init_options(&limits, false, s, lang);
                }
                gui.add_default_buttons(lang);
            }
            ScreenId::FreeMoveSettings => {
                gui.vr_title = "vivecraft.options.screen.freemove".into();
                if s.seated {
                    let seated = [O::SEATED_HMD, O::FOV_REDUCTION, O::INERTIA_FACTOR];
                    gui.init_options(&seated, true, s, lang);
                } else {
                    let standing = [
                        O::FREEMOVE_MODE,
                        O::FOV_REDUCTION,
                        O::INERTIA_FACTOR,
                        O::MOVEMENT_MULTIPLIER,
                        O::AUTO_SPRINT,
                        O::AUTO_SPRINT_THRESHOLD,
                        O::ANALOG_MOVEMENT,
                    ];
                    gui.init_options(&standing, true, s, lang);
                }
                if s.use_fov_reduction {
                    let fov = [O::FOV_REDUCTION_MIN, O::FOV_REDUCTION_OFFSET];
                    gui.init_options(&fov, false, s, lang);
                }
                gui.add_default_buttons(lang);
            }
            ScreenId::SeatedOptions => {
                gui.vr_title = "vivecraft.options.screen.seated".into();
                let entries = [
                    VROptionEntry::new(O::X_SENSITIVITY),
                    VROptionEntry::new(O::Y_SENSITIVITY),
                    VROptionEntry::new(O::KEYHOLE),
                    VROptionEntry::new(O::SEATED_HUD_XHAIR),
                    VROptionEntry::new(O::WALK_UP_BLOCKS),
                    VROptionEntry::new(O::WORLD_ROTATION_INCREMENT),
                    VROptionEntry::new(O::VEHICLE_ROTATION),
                    VROptionEntry::new(O::DUMMY),
                    VROptionEntry::centered(O::SEATED_FREE_MOVE, true),
                    VROptionEntry::centered(O::RIGHT_CLICK_DELAY, false),
                    VROptionEntry::label("vivecraft.options.screen.teleport.button", Handler::OpenTeleport),
                    VROptionEntry::label("vivecraft.options.screen.freemove.button", Handler::OpenFreeMove),
                    VROptionEntry::new(O::THIRDPERSON_ITEMTRANSFORMS),
                ];
                gui.init_entries(&entries, true, s, lang);
                gui.add_default_buttons(lang);
            }
            ScreenId::MenuWorldSettings => {
                gui.vr_title = "vivecraft.options.screen.menuworld".into();
                let entries = [
                    VROptionEntry::new(O::MENU_WORLD_SELECTION),
                    VROptionEntry::label("vivecraft.gui.menuworld.refresh", Handler::MenuWorldRefresh),
                    VROptionEntry::new(O::DUMMY),
                    VROptionEntry::label("vivecraft.gui.menuworld.loadnew", Handler::MenuWorldLoadNew),
                ];
                gui.init_entries(&entries, true, s, lang);
                gui.add_default_buttons(lang);
            }
            ScreenId::VRControls => {
                gui.vr_title = "vivecraft.options.screen.controls".into();
                let mut entries = vec![VROptionEntry::centered(O::DUMMY, true); 6];
                entries.extend([
                    VROptionEntry::new(O::REVERSE_HANDS),
                    VROptionEntry::new(O::RIGHT_CLICK_DELAY),
                    VROptionEntry::new(O::ALLOW_ADVANCED_BINDINGS),
                    VROptionEntry::new(O::THIRDPERSON_ITEMTRANSFORMS),
                ]);
                gui.init_entries(&entries, true, s, lang);
                gui.add_default_buttons(lang);
                // render(): three lines of text in the middle.
                gui.notes = vec![
                    ("vivecraft.messages.controls.1".into(), -9 / 2 - 9 - 3),
                    ("vivecraft.messages.controls.2".into(), -9 / 2),
                    ("vivecraft.messages.controls.3".into(), -9 / 2 + 9 + 3),
                ];
            }
            ScreenId::RadialConfiguration => {
                gui.vr_title = "vivecraft.options.screen.radialmenu".into();
                gui.clear_widgets();
                gui.texts.clear();
                let (w, h) = (gui.width, gui.height);
                if gui.radial_select.is_some() {
                    gui.add_button(w / 2 - 155, h - 25, 150, 20, lang.get("gui.cancel"), Press::RadialCancel);
                    gui.add_button(w / 2 - 155, 25, 150, 20, lang.get("vivecraft.gui.clear"), Press::RadialClear);
                    let scroll = gui.list.as_ref().map_or(0.0, |l| l.scroll);
                    let mut list = ListView::new(63, h - 32, 20, radial_items_list(&key_mappings()));
                    list.scroll = scroll.min(list.max_scroll());
                    gui.list = Some(list);
                    gui.draw_default_buttons = false;
                } else {
                    gui.list = None;
                    gui.draw_default_buttons = true;
                    let set = if gui.radial_shift {
                        "vivecraft.gui.radialmenu.mainset"
                    } else {
                        "vivecraft.gui.radialmenu.alternateset"
                    };
                    gui.add_button(w / 2 + 2, 30, 150, 20, lang.get(set), Press::RadialSet);
                    let options = [VROptionLayout::option(
                        O::RADIAL_MODE_HOLD,
                        None,
                        Position::PosLeft,
                        0.0,
                        true,
                        None,
                    )];
                    gui.init_layouts(&options, false, s, lang);
                    let arr = if gui.radial_shift { &s.vr_radial_items_alt } else { &s.vr_radial_items };
                    let keys = key_mappings();
                    let (cx, cy) = (w / 2, h / 2);
                    // 8 buttons at least 120 wide around the middle, 48 apart up and down.
                    let l = 48;
                    for (k, name) in arr.iter().enumerate() {
                        let key = keys.iter().find(|m| m.name.eq_ignore_ascii_case(name));
                        let label = key.map(|m| m.label.clone()).unwrap_or_default();
                        let i2 = key.map_or(0, |m| m.label_width).max(120);
                        let (j2, k2) = match k {
                            0 => (0, -l),
                            1 => (i2 / 2 + 8, -l / 2),
                            2 => (i2 / 2 + 32, 0),
                            3 => (i2 / 2 + 8, l / 2),
                            4 => (0, l),
                            5 => (-i2 / 2 - 8, l / 2),
                            6 => (-i2 / 2 - 32, 0),
                            _ => (-i2 / 2 - 8, -l / 2),
                        };
                        gui.add_button(cx + j2 - i2 / 2, cy + k2, i2, 20, label, Press::RadialSlot(k));
                    }
                    gui.add_default_buttons(lang);
                    // render(): the hints under the buttons (5635925, 13777015).
                    gui.texts.push((lang.get("vivecraft.messages.radialmenubind.1"), w / 2, h - 50, 0x55_FF55));
                }
                if gui.radial_shift {
                    gui.texts.push((lang.get("vivecraft.messages.radialmenubind.2"), w / 2, h - 36, 0xD2_3877));
                }
            }
            ScreenId::QuickCommandEditor => {
                gui.vr_title = "vivecraft.options.screen.quickcommands".into();
                gui.clear_widgets();
                // GuiQuickCommandsList: the twelve commands, each a text box with its X.
                if gui.fields.len() != s.vr_quick_commands.len() {
                    gui.fields = s.vr_quick_commands.to_vec();
                }
                let h = gui.height;
                let scroll = gui.list.as_ref().map_or(0.0, |l| l.scroll);
                let rows = (0..gui.fields.len()).map(ListRow::Command).collect();
                let mut list = ListView::new(32, h - 32, 20, rows);
                list.scroll = scroll.min(list.max_scroll());
                gui.list = Some(list);
                gui.add_default_buttons(lang);
            }
        }
    }

    /// The screen's own `loadDefaults()` extras.
    fn load_defaults(self, gui: &GuiVROptionsBase, settings: &mut VRSettings) {
        gui.load_defaults(settings);
        match self {
            ScreenId::HUDSettings => settings.hide_gui = false,
            ScreenId::RenderOpticsSettings => settings.mono_fov = 70.0,
            ScreenId::QuickCommandEditor => {
                settings.vr_quick_commands = VRSettings::default().vr_quick_commands;
            }
            ScreenId::RadialConfiguration => {
                let defaults = VRSettings::default();
                settings.vr_radial_items = defaults.vr_radial_items;
                settings.vr_radial_items_alt = defaults.vr_radial_items_alt;
            }
            _ => {}
        }
    }
}

/// The VR Settings screens open, the last on top.
#[derive(Clone, Debug, Default)]
pub struct SettingsGui {
    stack: Vec<GuiVROptionsBase>,
    /// The slider being dragged.
    dragging: Option<usize>,
}

impl SettingsGui {
    /// Opens `GuiMainVRSettings` on a GUI `width` x `height` GUI pixels.
    pub fn open(settings: &VRSettings, lang: &Lang, width: i32, height: i32) -> Self {
        let mut gui = Self::default();
        gui.push(ScreenId::MainVRSettings, settings, lang, width, height);
        gui
    }

    fn push(&mut self, id: ScreenId, settings: &VRSettings, lang: &Lang, width: i32, height: i32) {
        let mut screen = GuiVROptionsBase::new(id);
        screen.width = width;
        screen.height = height;
        id.init(&mut screen, settings, lang);
        self.stack.push(screen);
        self.dragging = None;
    }

    pub fn is_open(&self) -> bool {
        !self.stack.is_empty()
    }

    /// The screen on top.
    pub fn current(&self) -> Option<&GuiVROptionsBase> {
        self.stack.last()
    }

    /// The window's GUI size changed: every screen lays itself out again.
    pub fn resize(&mut self, settings: &VRSettings, lang: &Lang, width: i32, height: i32) {
        for screen in &mut self.stack {
            if screen.width != width || screen.height != height {
                screen.width = width;
                screen.height = height;
                screen.id.init(screen, settings, lang);
            }
        }
    }

    /// `render()`'s `reinit`, and the text of every button from the settings.
    pub fn update(&mut self, settings: &VRSettings, lang: &Lang) {
        if let Some(screen) = self.stack.last_mut() {
            if screen.reinit {
                screen.reinit = false;
                screen.id.init(screen, settings, lang);
            } else {
                screen.refresh(settings, lang);
            }
        }
    }

    /// Back (`btnDone`, Escape): the screen's `onDoneClicked()` (which may keep it open), then
    /// the screen before, or out of the VR Settings.
    pub fn back(&mut self, settings: &mut VRSettings) -> Outcome {
        if let Some(screen) = self.stack.last_mut() {
            match screen.id {
                // GuiRadialConfiguration.onDoneClicked: out of the binding list only.
                ScreenId::RadialConfiguration if screen.radial_select.is_some() => {
                    screen.radial_select = None;
                    screen.list = None;
                    screen.reinit = true;
                    return Outcome::Changed;
                }
                // GuiQuickCommandEditor.onDoneClicked: the text boxes into vrQuickCommands.
                ScreenId::QuickCommandEditor => {
                    for (i, text) in screen.fields.iter().enumerate() {
                        if let Some(c) = settings.vr_quick_commands.get_mut(i) {
                            c.clone_from(text);
                        }
                    }
                }
                _ => {}
            }
        }
        self.stack.pop();
        self.dragging = None;
        if let Some(screen) = self.stack.last_mut() {
            screen.reinit = true;
            Outcome::Changed
        } else {
            Outcome::Close
        }
    }

    /// `mouseClicked(x, y, button)`.
    pub fn mouse_clicked(
        &mut self,
        x: f64,
        y: f64,
        button: i32,
        settings: &mut VRSettings,
        lang: &Lang,
    ) -> Outcome {
        let Some(screen) = self.stack.last_mut() else { return Outcome::Nothing };
        let Some(index) = screen.widget_at(x, y) else {
            return if button == 0 { self.list_clicked(x, y, settings) } else { Outcome::Nothing };
        };
        // EditBox.mouseClicked: a press off the text box takes its focus.
        screen.focused_field = None;
        if button != 0 {
            // actionPerformedRightClick: nothing on these screens.
            return Outcome::Nothing;
        }
        let widget: Widget = screen.widgets[index].clone();
        let (width, height) = (screen.width, screen.height);
        // The screen's own handler first; true means it did the press.
        if let Some(handler) = widget.custom_handler {
            let (done, outcome) = self.handle(handler, settings, lang, width, height);
            if done {
                return outcome;
            }
            if outcome != Outcome::Nothing && outcome != Outcome::Changed {
                // A handler that did something and lets the press go on (the keyboard).
                let rest = self.press(index, &widget, x, settings, lang, width, height);
                return if rest == Outcome::Nothing { outcome } else { rest };
            }
        }
        self.press(index, &widget, x, settings, lang, width, height)
    }

    #[allow(clippy::too_many_arguments)]
    fn press(
        &mut self,
        index: usize,
        widget: &Widget,
        x: f64,
        settings: &mut VRSettings,
        lang: &Lang,
        width: i32,
        height: i32,
    ) -> Outcome {
        let Some(screen) = self.stack.last_mut() else { return Outcome::Nothing };
        let id = screen.id;
        match &widget.press {
            Press::SetOption => {
                let Some(option) = widget.option else { return Outcome::Nothing };
                if matches!(widget.kind, WidgetKind::Slider { .. }) {
                    screen.slide(index, x, settings, lang);
                    self.dragging = Some(index);
                    return Outcome::Changed;
                }
                settings.set_option_value(option);
                // actionPerformed: the screens that lay out again on a change.
                screen.reinit = true;
                screen.refresh(settings, lang);
                if id == ScreenId::HUDSettings && option == VrOptions::MENU_ALWAYS_FOLLOW_FACE {
                    return Outcome::ReplaceGui;
                }
                Outcome::Changed
            }
            Press::Open(next) => {
                let next = *next;
                self.push(next, settings, lang, width, height);
                Outcome::Changed
            }
            Press::Handler(handler) => {
                let handler = *handler;
                self.handle(handler, settings, lang, width, height).1
            }
            Press::Done => self.back(settings),
            Press::RadialSlot(i) => {
                screen.radial_select = Some(*i);
                screen.reinit = true;
                Outcome::Changed
            }
            Press::RadialSet => {
                screen.radial_shift = !screen.radial_shift;
                screen.reinit = true;
                Outcome::Changed
            }
            Press::RadialCancel => {
                screen.radial_select = None;
                screen.list = None;
                screen.reinit = true;
                Outcome::Changed
            }
            Press::RadialClear => Self::set_radial_key(screen, None, settings),
            Press::Defaults => {
                id.load_defaults(screen, settings);
                if id == ScreenId::QuickCommandEditor {
                    // The text boxes show the defaults again.
                    screen.fields.clear();
                    screen.focused_field = None;
                }
                if id == ScreenId::MainVRSettings {
                    // MCVR.seatedRot = 0, clearOffset().
                    settings.world_rotation = 0.0;
                }
                screen.reinit = true;
                Outcome::Changed
            }
            Press::Nothing => Outcome::Nothing,
        }
    }

    /// A handler: whether it did the press, and what the game does.
    fn handle(
        &mut self,
        handler: Handler,
        settings: &mut VRSettings,
        lang: &Lang,
        width: i32,
        height: i32,
    ) -> (bool, Outcome) {
        let Some(screen) = self.stack.last_mut() else { return (true, Outcome::Nothing) };
        match handler {
            Handler::PlayModeSeated => {
                screen.reinit = true;
                if !settings.seated {
                    screen.is_confirm = true;
                    (true, Outcome::Changed)
                } else {
                    (false, Outcome::Changed)
                }
            }
            Handler::ResetOrigin => {
                self.stack.clear();
                (true, Outcome::ResetOrigin)
            }
            Handler::ConfirmCancel => {
                screen.reinit = true;
                screen.is_confirm = false;
                (false, Outcome::Changed)
            }
            Handler::ConfirmOk => {
                settings.seated = true;
                screen.reinit = true;
                screen.is_confirm = false;
                (false, Outcome::Changed)
            }
            Handler::PhysicalKeyboard => (false, Outcome::HideKeyboard),
            Handler::OpenMenuWorld => {
                self.push(ScreenId::MenuWorldSettings, settings, lang, width, height);
                (true, Outcome::Changed)
            }
            Handler::OpenTeleport => {
                self.push(ScreenId::TeleportSettings, settings, lang, width, height);
                (true, Outcome::Changed)
            }
            Handler::OpenFreeMove => {
                self.push(ScreenId::FreeMoveSettings, settings, lang, width, height);
                (true, Outcome::Changed)
            }
            Handler::MenuWorldRefresh | Handler::MenuWorldLoadNew => (true, Outcome::Nothing),
        }
    }

    /// `GuiRadialConfiguration.setKey(key)`: binding `name` (None: nothing) on the button being
    /// set, into `vrRadialItems` (or `vrRadialItemsAlt`), and out of the binding list.
    fn set_radial_key(
        screen: &mut GuiVROptionsBase,
        name: Option<&str>,
        settings: &mut VRSettings,
    ) -> Outcome {
        let Some(i) = screen.radial_select.take() else { return Outcome::Nothing };
        let arr = if screen.radial_shift {
            &mut settings.vr_radial_items_alt
        } else {
            &mut settings.vr_radial_items
        };
        if let Some(slot) = arr.get_mut(i) {
            *slot = name.unwrap_or_default().to_owned();
        }
        screen.reinit = true;
        screen.list = None;
        Outcome::Changed
    }

    /// `visibleList.mouseClicked`: the scroll bar, a binding of `GuiRadialItemsList`, or a
    /// quick command's text box or X.
    fn list_clicked(&mut self, x: f64, y: f64, settings: &mut VRSettings) -> Outcome {
        let Some(screen) = self.stack.last_mut() else { return Outcome::Nothing };
        screen.focused_field = None;
        let width = screen.width;
        let Some(list) = screen.list.as_mut() else { return Outcome::Nothing };
        if list.press_scrollbar(width, x, y) {
            return Outcome::Nothing;
        }
        let Some(row) = list.row_at(width, x, y) else { return Outcome::Nothing };
        let (left, top) = (f64::from(list.row_left(width)), f64::from(list.row_top(row)));
        match list.rows[row].clone() {
            ListRow::Mapping { name, .. } => Self::set_radial_key(screen, Some(&name), settings),
            ListRow::Command(i) => {
                // CommandEntry: the X (18 by 18 at the box's right, 2 apart) empties the box and
                // focuses it; a press on the box focuses it.
                let on_x = x >= left + 202.0 && x < left + 220.0 && y >= top && y < top + 18.0;
                if on_x {
                    if let Some(text) = screen.fields.get_mut(i) {
                        text.clear();
                    }
                    screen.focused_field = Some(i);
                    return Outcome::Nothing;
                }
                if x >= left && x < left + 200.0 && y >= top && y < top + 20.0 {
                    screen.focused_field = Some(i);
                }
                Outcome::Nothing
            }
            ListRow::Category(_) => Outcome::Nothing,
        }
    }

    /// Whether a text box has the focus (the VR keyboard types into it).
    pub fn text_focused(&self) -> bool {
        self.stack.last().is_some_and(|s| s.focused_field.is_some())
    }

    /// `EditBox.charTyped` on the focused text box: the text at its end (Guess: Starling's box
    /// keeps its caret at the end). `EditBox`'s default limit is 32 characters.
    pub fn type_text(&mut self, text: &str) {
        let Some(screen) = self.stack.last_mut() else { return };
        let Some(i) = screen.focused_field else { return };
        let Some(field) = screen.fields.get_mut(i) else { return };
        for c in text.chars() {
            // SharedConstants.isAllowedChatCharacter.
            if c == '\u{a7}' || c < ' ' || c == '\u{7f}' || field.chars().count() >= 32 {
                continue;
            }
            field.push(c);
        }
    }

    /// `EditBox.keyPressed` Backspace on the focused text box. True if a box took it.
    pub fn backspace(&mut self) -> bool {
        let Some(screen) = self.stack.last_mut() else { return false };
        let Some(i) = screen.focused_field else { return false };
        if let Some(field) = screen.fields.get_mut(i) {
            field.pop();
        }
        true
    }

    /// `mouseDragged`: the slider being dragged follows the pointer, or the list's scroll bar.
    pub fn mouse_dragged(&mut self, x: f64, y: f64, settings: &mut VRSettings, lang: &Lang) -> Outcome {
        if let Some(list) = self.stack.last_mut().and_then(|s| s.list.as_mut())
            && list.drag(y)
        {
            return Outcome::Nothing;
        }
        let (Some(index), Some(screen)) = (self.dragging, self.stack.last_mut()) else {
            return Outcome::Nothing;
        };
        screen.slide(index, x, settings, lang);
        Outcome::Changed
    }

    /// `mouseReleased`.
    pub fn mouse_released(&mut self) {
        if let Some(list) = self.stack.last_mut().and_then(|s| s.list.as_mut()) {
            list.release();
        }
        if let (Some(index), Some(screen)) = (self.dragging.take(), self.stack.last_mut())
            && let Some(Widget { kind: WidgetKind::Slider { dragging, .. }, .. }) =
                screen.widgets.get_mut(index)
        {
            *dragging = false;
        }
    }

    /// The tooltip of the widget under the pointer (`TooltipProviderVROptions`): the
    /// option's `.tooltip` text.
    pub fn tooltip(&self, x: f64, y: f64, lang: &Lang) -> Option<String> {
        let screen = self.stack.last()?;
        let widget = &screen.widgets[screen.widget_at(x, y)?];
        let option = widget.option?;
        let key = format!("vivecraft.options.{}.tooltip", option.name());
        lang.has(&key).then(|| lang.get(&key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_screen_is_vivecrafts() {
        let lang = Lang::en_us();
        let settings = VRSettings::default();
        let gui = SettingsGui::open(&settings, &lang, 427, 240);
        let screen = gui.current().unwrap();
        assert_eq!(lang.get(&screen.vr_title), "VR Settings");
        let labels: Vec<_> = screen.widgets.iter().map(|w| w.message.as_str()).collect();
        assert!(labels.contains(&"Back"), "{labels:?}");
        assert!(labels.iter().any(|l| l.starts_with("Play Mode")), "{labels:?}");
        // Stereo Rendering... at the top left (row 0).
        let optics = screen
            .widgets
            .iter()
            .find(|w| w.title == "vivecraft.options.screen.stereorendering.button")
            .unwrap();
        assert_eq!((optics.x, optics.y), (427 / 2 - 155, 240 / 6 - 10));
    }

    #[test]
    fn hud_lock_button_cycles() {
        let lang = Lang::en_us();
        let mut settings = VRSettings::default();
        let mut gui = SettingsGui::open(&settings, &lang, 427, 240);
        let hud = gui
            .current()
            .unwrap()
            .widgets
            .iter()
            .find(|w| w.title == "vivecraft.options.screen.gui.button")
            .cloned()
            .unwrap();
        gui.mouse_clicked(f64::from(hud.x + 2), f64::from(hud.y + 2), 0, &mut settings, &lang);
        assert_eq!(gui.current().unwrap().id, ScreenId::HUDSettings);
        let lock = gui
            .current()
            .unwrap()
            .widgets
            .iter()
            .find(|w| w.option == Some(VrOptions::HUD_LOCK_TO))
            .cloned()
            .unwrap();
        gui.mouse_clicked(f64::from(lock.x + 2), f64::from(lock.y + 2), 0, &mut settings, &lang);
        assert_eq!(settings.vr_hud_lock_mode, crate::settings::vr_settings::HUDLock::Hand);
        gui.update(&settings, &lang);
        assert_eq!(gui.back(&mut settings), Outcome::Changed);
        assert_eq!(gui.back(&mut settings), Outcome::Close);
    }
}
