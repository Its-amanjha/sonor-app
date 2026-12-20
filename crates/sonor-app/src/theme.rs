//! Colours and text sizes. Values come from the approved design in `plans/design/v3`.

use rune::{Color, Cx, TextStyle};

pub const WINDOW: (f32, f32) = (920.0, 640.0);
pub const HEADER: f32 = 52.0;
pub const DOCK: f32 = 48.0;
/// Width of the list on the left of a page.
pub const LIST: f32 = 384.0;
/// Space around the content on the right of a page.
pub const PAD: f32 = 28.0;

pub const READING: TextStyle = TextStyle::new(21.0, 450.0).lh(31.0).tracking(-0.2);
pub const TITLE: TextStyle = TextStyle::new(19.0, 600.0).lh(26.0).tracking(-0.2);
pub const NOTE: TextStyle = TextStyle::new(18.0, 400.0).lh(29.0);
pub const INPUT: TextStyle = TextStyle::new(16.0, 400.0).lh(22.0);
pub const BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
pub const MEDIUM: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0);
pub const SMALL: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0);
pub const KEYCAP: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0);

/// Sonor is dark on every PC: smoked glass over the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// The window's own colour. See-through when Windows blurs the desktop behind it.
    pub glass: Color,
    pub ink: Color,
    pub soft: Color,
    /// Thin lines between areas.
    pub line: Color,
    pub hover: Color,
    pub selected: Color,
    pub field: Color,
    /// A switch that is on.
    pub on: Color,
    /// Only for the microphone being open.
    pub live: Color,
}

impl Theme {
    pub fn of<S: 'static>(cx: &Cx<S>) -> Self {
        Self::new(cx.window_backdrop().is_active())
    }

    pub fn new(see_through: bool) -> Self {
        let white = Color::WHITE;
        let glass = Color::srgb(0x141416);
        Self {
            glass: if see_through { glass.alpha(0.80) } else { glass },
            ink: Color::srgb(0xf4f4f5),
            soft: Color::srgb(0xa5a5ad),
            line: white.alpha(0.09),
            hover: white.alpha(0.055),
            selected: white.alpha(0.11),
            field: white.alpha(0.07),
            on: Color::srgb(0x4a8dff),
            live: Color::srgb(0xff5f52),
        }
    }
}
