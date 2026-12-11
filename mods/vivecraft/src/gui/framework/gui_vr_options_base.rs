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
    /// `GuiRadialConfiguration`: the radial button `i` (0 at the top, clockwise) picks a binding
    /// (`selectedIndex = i; isselectmode = true`).
    RadialSlot(usize),
    /// `GuiRadialConfiguration`: Alternate Set / Main Set (`isShift = !isShift`).
    RadialSet,
    /// `GuiRadialConfiguration`: Cancel in the binding list.
    RadialCancel,
    /// `GuiRadialConfiguration`: Clear in the binding list (`setKey(null)`).
    RadialClear,
    Nothing,
}

/// A row of a screen's list (`ObjectSelectionList.Entry`).
#[derive(Clone, Debug, PartialEq)]
pub enum ListRow {
    /// `GuiRadialItemsList.CategoryEntry`: a category's label, centred.
    Category(String),
    /// `GuiRadialItemsList.MappingEntry`: a key mapping (its name, and its label).
    Mapping { name: String, label: String },
    /// `GuiQuickCommandsList.CommandEntry`: quick command `i`'s text box (200 wide) and its
    /// X button (18 by 18, 2 to its right).
    Command(usize),
}

/// `AbstractSelectionList` as `ObjectSelectionList` lays it out (1.18): rows `item_height`
/// high between `top` and `bottom`, 220 wide in the middle, the scroll bar at `width / 2 +
/// 124`.
#[derive(Clone, Debug, PartialEq)]
pub struct ListView {
    pub top: i32,
    pub bottom: i32,
    pub item_height: i32,
    pub scroll: f64,
    pub rows: Vec<ListRow>,
    /// The pointer's last y while the scroll bar is dragged (`scrolling`).
    scrolling: Option<f64>,
}

impl ListView {
    /// `AbstractSelectionList.getRowWidth()`.
    pub const ROW_WIDTH: i32 = 220;

    pub fn new(top: i32, bottom: i32, item_height: i32, rows: Vec<ListRow>) -> Self {
        Self { top, bottom, item_height, scroll: 0.0, rows, scrolling: None }
    }

    /// `getRowLeft()`.
    pub fn row_left(&self, width: i32) -> i32 {
        width / 2 - Self::ROW_WIDTH / 2 + 2
    }

    /// `getRowTop(i)`.
    pub fn row_top(&self, i: usize) -> i32 {
        self.top + 4 - self.scroll as i32 + i as i32 * self.item_height
    }

    /// `getMaxPosition()`.
    pub fn max_position(&self) -> i32 {
        self.rows.len() as i32 * self.item_height
    }

    /// `getMaxScroll()`.
    pub fn max_scroll(&self) -> f64 {
        f64::from((self.max_position() - (self.bottom - self.top - 4)).max(0))
    }

    /// `getScrollbarPosition()`.
    pub fn scrollbar_x(width: i32) -> i32 {
        width / 2 + 124
    }

    /// Whether row `i` is drawn: Guess: a row only partly inside the list is left out, as
    /// Starling draws the list without `enableScissor`.
    pub fn shown(&self, i: usize) -> bool {
        let top = self.row_top(i);
        top >= self.top && top + self.item_height <= self.bottom
    }

    /// `getEntryAtPosition(x, y)`.
    pub fn row_at(&self, width: i32, x: f64, y: f64) -> Option<usize> {
        let half = f64::from(Self::ROW_WIDTH / 2);
        let mid = f64::from(width / 2);
        if x < mid - half || x > mid + half || y < f64::from(self.top) || y >= f64::from(self.bottom) {
            return None;
        }
        let at = (y - f64::from(self.top) + self.scroll - 4.0).floor() as i32;
        if at < 0 {
            return None;
        }
        let i = (at / self.item_height) as usize;
        (i < self.rows.len() && self.shown(i)).then_some(i)
    }

    fn clamp(&mut self) {
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    /// `updateScrollingState`: a press on the scroll bar starts dragging it. True if it did.
    pub fn press_scrollbar(&mut self, width: i32, x: f64, y: f64) -> bool {
        let bar = f64::from(Self::scrollbar_x(width));
        if x >= bar && x < bar + 6.0 && self.max_scroll() > 0.0 {
            self.scrolling = Some(y);
            true
        } else {
            false
        }
    }

    /// `mouseDragged` while the scroll bar is held.
    pub fn drag(&mut self, y: f64) -> bool {
        let Some(last) = self.scrolling else { return false };
        let (top, bottom) = (f64::from(self.top), f64::from(self.bottom));
        if y < top {
            self.scroll = 0.0;
        } else if y > bottom {
            self.scroll = self.max_scroll();
        } else {
            let height = bottom - top;
            let content = f64::from(self.max_position()).max(1.0);
            let bar = (height * height / content).clamp(32.0, height - 8.0);
            let step = (self.max_scroll() / (height - bar)).max(1.0);
            self.scroll += (y - last) * step;
        }
        self.clamp();
        self.scrolling = Some(y);
        true
    }

    /// `mouseReleased`.
    pub fn release(&mut self) {
        self.scrolling = None;
    }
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
    /// `visibleList`.
    pub list: Option<ListView>,
    /// Lines a screen draws itself (`render`'s `drawCenteredString`): text, its centre's x, y
    /// and colour (RGB).
    pub texts: Vec<(String, i32, i32, u32)>,
    /// `GuiQuickCommandsList`'s text boxes (`txt.getValue()`), kept across `init`.
    pub fields: Vec<String>,
    /// The text box with the focus.
    pub focused_field: Option<usize>,
    /// `GuiRadialConfiguration.isShift`: the alternate set is shown.
    pub radial_shift: bool,
    /// `GuiRadialConfiguration.selectedIndex` while `isselectmode`.
    pub radial_select: Option<usize>,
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
            list: None,
            texts: Vec::new(),
            fields: Vec::new(),
            focused_field: None,
            radial_shift: false,
            radial_select: None,
        }
    }

    /// `addRenderableWidget(new Button(x, y, w, h, message, press))`.
    #[allow(clippy::too_many_arguments)]
    pub fn add_button(&mut self, x: i32, y: i32, width: i32, height: i32, message: String, press: Press) {
        self.widgets.push(Widget {
            id: self.widgets.len(),
            option: None,
            x,
            y,
            width,
            height,
            message,
            title: String::new(),
            active: true,
            visible: true,
            kind: WidgetKind::Button,
            press,
            custom_handler: None,
        });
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
