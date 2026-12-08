//! `GuiVROptionsBase`: a settings screen's buttons and sliders (`GuiVROptionButton`,
//! `GuiVROptionSlider`), the Back and Load Defaults buttons, and what a press does.

use crate::gui::framework::vr_option_layout::{Position, VROptionEntry, VROptionLayout};
use crate::gui::settings::{Handler, ScreenId};
use crate::settings::lang::Lang;
use crate::settings::vr_options::VrOptions;
use crate::settings::VRSettings;

/// `GuiVROptionsBase.DONE_BUTTON`, `DEFAULTS_BUTTON`.
pub const DONE_BUTTON: usize = 200;
pub const DEFAULTS_BUTTON: usize = 201;

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetKind {
    Button,
    /// A slider at `value` (0..1), dragged while `dragging`.
    Slider { value: f64, dragging: bool },
}

/// What a widget does when pressed.
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    /// Toggles or cycles the option (`settings.setOptionValue`).
    SetOption,
    /// Opens a screen of these.
    Open(ScreenId),
    /// A screen's own handler.
    Handler(Handler),
    /// Back (`btnDone`).
    Done,
    /// Load Defaults (`btnDefaults`).
    Defaults,
    Nothing,
}

/// A button or slider of the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Widget {
    /// `GuiVROptionButton.id`: the option's ordinal, or a fixed id.
    pub id: usize,
    pub option: Option<VrOptions>,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub message: String,
    /// `VROptionLayout`'s title key: the text, when not empty, instead of the option's.
    pub title: String,
    pub active: bool,
    pub visible: bool,
    pub kind: WidgetKind,
    pub press: Press,
    /// A screen's own handler, run before the press (a slider's `onClick` or a button's): when
    /// it returns true the press does nothing else.
    pub custom_handler: Option<Handler>,
}

impl Widget {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        self.visible
            && x >= f64::from(self.x)
            && y >= f64::from(self.y)
            && x < f64::from(self.x + self.width)
            && y < f64::from(self.y + self.height)
    }
}

/// `GuiVROptionsBase`'s state for one open screen.
#[derive(Clone, Debug)]
pub struct GuiVROptionsBase {
    pub id: ScreenId,
    pub vr_title: String,
    pub widgets: Vec<Widget>,
    pub reinit: bool,
    pub draw_default_buttons: bool,
    next_button_index: usize,
    /// Lines a screen draws under its buttons (`GuiVRControls`), each `(key, y from the
    /// middle)`.
    pub notes: Vec<(String, i32)>,
    /// `GuiMainVRSettings.isConfirm`.
    pub is_confirm: bool,
    pub width: i32,
    pub height: i32,
}

impl GuiVROptionsBase {
    pub fn new(id: ScreenId) -> Self {
        Self {
            id,
            vr_title: "Title".into(),
            widgets: Vec::new(),
            reinit: false,
            draw_default_buttons: true,
            next_button_index: 0,
            notes: Vec::new(),
            is_confirm: false,
            width: 0,
            height: 0,
        }
    }

    /// `clearWidgets()`.
    pub fn clear_widgets(&mut self) {
        self.widgets.clear();
    }

    /// `addDefaultButtons()`.
    pub fn add_default_buttons(&mut self, lang: &Lang) {
        let (w, h) = (self.width, self.height);
        self.widgets.push(Widget {
            id: DONE_BUTTON,
            option: None,
            x: w / 2 + 5,
            y: h - 30,
            width: 150,
            height: 20,
            message: lang.get("gui.back"),
            title: "gui.back".into(),
            active: true,
            visible: true,
            kind: WidgetKind::Button,
            press: Press::Done,
            custom_handler: None,
        });
        self.widgets.push(Widget {
            id: DEFAULTS_BUTTON,
            option: None,
            x: w / 2 - 155,
            y: h - 30,
            width: 150,
            height: 20,
            message: lang.get("vivecraft.gui.loaddefaults"),
            title: "vivecraft.gui.loaddefaults".into(),
            active: true,
            visible: true,
            kind: WidgetKind::Button,
            press: Press::Defaults,
            custom_handler: None,
        });
    }

    /// `init(VROptionLayout[] settings, boolean clear)`.
    pub fn init_layouts(
        &mut self,
        layouts: &[VROptionLayout],
        clear: bool,
        settings: &VRSettings,
        lang: &Lang,
    ) {
        if clear {
            self.clear_widgets();
        }
        for layout in layouts {
            let (x, y) = (layout.get_x(self.width), layout.get_y(self.height));
            let message = if layout.title.is_empty() {
                layout
                    .option
                    .map(|o| settings.get_button_display_string(o, lang))
                    .unwrap_or_default()
            } else {
                lang.get(&layout.title)
            };
            let base = Widget {
                id: layout.get_ordinal(),
                option: layout.option,
                x,
                y,
                width: 150,
                height: 20,
                message,
                title: layout.title.clone(),
                active: layout.enabled,
                visible: true,
                kind: WidgetKind::Button,
                press: Press::Nothing,
                custom_handler: layout.custom_handler,
            };
            let widget = match (layout.option, layout.screen) {
                (Some(option), _) if option.kind().enum_float => Widget {
                    message: settings.get_button_display_string(option, lang),
                    kind: WidgetKind::Slider {
                        value: option.normalize_value(settings.get_option_float_value(option)),
                        dragging: false,
                    },
                    press: Press::SetOption,
                    ..base
                },
                (Some(_), _) => Widget {
                    press: Press::SetOption,
                    ..base
                },
                (None, Some(screen)) => Widget {
                    press: Press::Open(screen),
                    ..base
                },
                (None, None) => match layout.custom_handler {
                    Some(h) => Widget {
                        press: Press::Handler(h),
                        ..base
                    },
                    None => base,
                },
            };
            self.widgets.push(widget);
        }
    }

    /// `init(VROptionEntry[] settings, boolean clear)`: entries laid out two to a row.
    pub fn init_entries(
        &mut self,
        entries: &[VROptionEntry],
        clear: bool,
        settings: &VRSettings,
        lang: &Lang,
    ) {
        if clear {
            self.clear_widgets();
            self.next_button_index = 0;
        }
        let mut list = Vec::new();
        if self.next_button_index < self.widgets.len() {
            self.next_button_index = self.widgets.len();
        }
        let mut i = self.next_button_index;
        for entry in entries {
            let position = if entry.center {
                Position::PosCenter
            } else if i % 2 == 0 {
                Position::PosLeft
            } else {
                Position::PosRight
            };
            if entry.center && i % 2 != 0 {
                i += 1;
            }
            let row = (i as f32 / 2.0).floor();
            if let Some(option) = entry.option {
                if option != VrOptions::DUMMY {
                    list.push(VROptionLayout::option(
                        option,
                        entry.custom_handler,
                        position,
                        row,
                        true,
                        entry.title.as_deref(),
                    ));
                }
            } else if let Some(handler) = entry.custom_handler {
                list.push(VROptionLayout::handler(
                    handler,
                    position,
                    row,
                    true,
                    entry.title.as_deref().unwrap_or_default(),
                ));
            }
            if entry.center {
                i += 1;
            }
            i += 1;
        }
        self.next_button_index = i;
        self.init_layouts(&list, false, settings, lang);
    }

    /// `init(VrOptions[] settings, boolean clear)`.
    pub fn init_options(
        &mut self,
        options: &[VrOptions],
        clear: bool,
        settings: &VRSettings,
        lang: &Lang,
    ) {
        let entries: Vec<_> = options.iter().map(|o| VROptionEntry::new(*o)).collect();
        self.init_entries(&entries, clear, settings, lang);
    }

    /// `loadDefaults()`: every option button of the screen back to its default.
    pub fn load_defaults(&self, settings: &mut VRSettings) {
        for widget in &self.widgets {
            if let Some(option) = widget.option {
                settings.load_default(option);
            }
        }
    }

    /// `ScreenUtils.getSelectedButton`: the widget under the pointer.
    pub fn widget_at(&self, x: f64, y: f64) -> Option<usize> {
        self.widgets.iter().position(|w| w.active && w.contains(x, y))
    }

    /// Refreshes every widget's text and slider from the settings (after a change).
    pub fn refresh(&mut self, settings: &VRSettings, lang: &Lang) {
        for widget in &mut self.widgets {
            let Some(option) = widget.option else { continue };
            if !matches!(widget.press, Press::SetOption) {
                continue;
            }
            // VROptionLayout.getButtonText().
            widget.message = if widget.title.is_empty() {
                settings.get_button_display_string(option, lang)
            } else {
                lang.get(&widget.title)
            };
            if let WidgetKind::Slider { value, .. } = &mut widget.kind {
                *value = option.normalize_value(settings.get_option_float_value(option));
            }
        }
    }

    /// `GuiVROptionSlider.setValueFromMouse` / `onClick`: the slider `index` to the pointer's
    /// `x`.
    pub fn slide(&mut self, index: usize, mouse_x: f64, settings: &mut VRSettings, lang: &Lang) {
        let Some(widget) = self.widgets.get_mut(index) else { return };
        let Some(option) = widget.option else { return };
        let WidgetKind::Slider { value, dragging } = &mut widget.kind else { return };
        let v = ((mouse_x - f64::from(widget.x + 4)) / f64::from(widget.width - 8)).clamp(0.0, 1.0);
        let d0 = option.denormalize_value(v as f32);
        settings.set_option_float_value(option, d0 as f32);
        *value = option.normalize_value(d0 as f32);
        *dragging = true;
        widget.message = settings.get_button_display_string(option, lang);
    }
}
