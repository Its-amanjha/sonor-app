//! Colours, sizes and text sizes. Values come from the approved design in `plans/design/v5`.

use rune::{Color, TextStyle};

pub const WINDOW: (f32, f32) = (960.0, 620.0);
pub const HEADER: f32 = 44.0;
/// Width of the strip with the page icons and their names.
pub const RAIL: f32 = 72.0;
/// Width of the list of days and programs.
pub const SIDE: f32 = 226.0;
/// Space around the page.
pub const PAD: f32 = 22.0;

pub const READING: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0);
pub const NOTE: TextStyle = TextStyle::new(16.0, 400.0).lh(26.0);
pub const TITLE: TextStyle = TextStyle::new(15.0, 600.0).lh(20.0);
pub const INPUT: TextStyle = TextStyle::new(16.0, 400.0).lh(22.0);
pub const BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
pub const MEDIUM: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0);
pub const STRONG: TextStyle = TextStyle::new(14.0, 600.0).lh(20.0);
pub const SMALL: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0);
pub const SMALL_MEDIUM: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
pub const KEYCAP: TextStyle = TextStyle::new(13.0, 500.0).lh(17.0);
/// The name under a page icon.
pub const NAME: TextStyle = TextStyle::new(12.0, 500.0).lh(15.0);
pub const LETTER: TextStyle = TextStyle::new(12.0, 600.0).lh(16.0);

/// Sonor is dark on every PC. Every colour is solid, so the window can be drawn
/// without the graphics chip and its large driver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// The strip on the left and the top of the window.
    pub frame: Color,
    /// Behind the side list and the page.
    pub page: Color,
    pub card: Color,
    pub card_edge: Color,
    pub ink: Color,
    pub soft: Color,
    /// Around the selected thing and the talk box.
    pub edge: Color,
    /// Thin lines between areas.
    pub line: Color,
    pub hover: Color,
    pub selected: Color,
    pub field: Color,
    /// Text on a light button.
    pub dark: Color,
    /// A switch that is on, and off.
    pub on: Color,
    pub off: Color,
    /// Days you used Sonor.
    pub sun: Color,
    pub on_sun: Color,
    /// Only for the microphone being open.
    pub live: Color,
}

impl Theme {
    pub fn new() -> Self {
        let c = Color::srgb;
        Self {
            frame: c(0x161618),
            page: c(0x0b0b0d),
            card: c(0x17171a),
            card_edge: c(0x26262b),
            ink: c(0xf2f2f4),
            soft: c(0xa3a3ab),
            edge: c(0x36363b),
            line: c(0x232327),
            hover: c(0x1c1c20),
            selected: c(0x26262a),
            field: c(0x222226),
            dark: c(0x111113),
            on: c(0x4a8dff),
            off: c(0x3d3d43),
            sun: c(0xffb938),
            on_sun: c(0x241700),
            live: c(0xff5f52),
        }
    }
}
