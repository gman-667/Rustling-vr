//! `VROptionLayout` and `VROptionEntry`: a button's option, place and click.

use crate::gui::settings::{Handler, ScreenId};
use crate::settings::vr_options::VrOptions;

/// `VROptionLayout.Position`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    PosLeft,
    PosCenter,
    PosRight,
}

/// `VROptionLayout`.
#[derive(Clone, Debug)]
pub struct VROptionLayout {
    pub option: Option<VrOptions>,
    pub pos: Position,
    pub row: f32,
    pub enabled: bool,
    pub title: String,
    pub ordinal: usize,
    pub screen: Option<ScreenId>,
    pub custom_handler: Option<Handler>,
}

impl VROptionLayout {
    /// `new VROptionLayout(option, handler, pos, row, enabled, title)`.
    pub fn option(
        option: VrOptions,
        handler: Option<Handler>,
        pos: Position,
        row: f32,
        enabled: bool,
        title: Option<&str>,
    ) -> Self {
        Self {
            option: Some(option),
            pos,
            row,
            enabled,
            title: title.unwrap_or_default().to_owned(),
            ordinal: 0,
            screen: None,
            custom_handler: handler,
        }
    }

    /// `new VROptionLayout(screenClass, pos, row, enabled, title)`.
    pub fn screen(screen: ScreenId, pos: Position, row: f32, enabled: bool, title: &str) -> Self {
        Self {
            option: None,
            pos,
            row,
            enabled,
            title: title.to_owned(),
            ordinal: 0,
            screen: Some(screen),
            custom_handler: None,
        }
    }

    /// `new VROptionLayout(handler, pos, row, enabled, title)`.
    pub fn handler(handler: Handler, pos: Position, row: f32, enabled: bool, title: &str) -> Self {
        Self {
            option: None,
            pos,
            row,
            enabled,
            title: title.to_owned(),
            ordinal: 0,
            screen: None,
            custom_handler: Some(handler),
        }
    }

    /// `getX(screenWidth)`.
    pub fn get_x(&self, screen_width: i32) -> i32 {
        match self.pos {
            Position::PosLeft => screen_width / 2 - 155,
            Position::PosRight => screen_width / 2 - 155 + 160,
            Position::PosCenter => screen_width / 2 - 155 + 80,
        }
    }

    /// `getY(screenHeight)`.
    pub fn get_y(&self, screen_height: i32) -> i32 {
        ((screen_height / 6) as f32 + 21.0 * self.row - 10.0).ceil() as i32
    }

    /// `getOrdinal()`.
    pub fn get_ordinal(&self) -> usize {
        self.option.map_or(self.ordinal, VrOptions::ordinal)
    }
}

/// `VROptionEntry`.
#[derive(Clone, Debug)]
pub struct VROptionEntry {
    pub option: Option<VrOptions>,
    pub title: Option<String>,
    pub custom_handler: Option<Handler>,
    pub center: bool,
}

impl VROptionEntry {
    /// `new VROptionEntry(option)`.
    pub fn new(option: VrOptions) -> Self {
        Self {
            option: Some(option),
            title: None,
            custom_handler: None,
            center: false,
        }
    }

    /// `new VROptionEntry(option, center)`.
    pub fn centered(option: VrOptions, center: bool) -> Self {
        Self {
            center,
            ..Self::new(option)
        }
    }

    /// `new VROptionEntry(option, handler)`.
    pub fn with_handler(option: VrOptions, handler: Handler) -> Self {
        Self {
            custom_handler: Some(handler),
            ..Self::new(option)
        }
    }

    /// `new VROptionEntry(label, handler)`.
    pub fn label(label: &str, handler: Handler) -> Self {
        Self {
            option: None,
            title: Some(label.to_owned()),
            custom_handler: Some(handler),
            center: false,
        }
    }
}
