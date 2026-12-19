//! Colours, text sizes and the few controls every screen shares.
//! Values come from the approved design in `plans/design`.

use rune::{Color, Cx, El, IntoPressHandler, TextStyle, row, text};

pub const WINDOW: (f32, f32) = (920.0, 640.0);
/// Space between the window's sides and the text.
pub const SIDE: f32 = 40.0;

pub const BRAND: TextStyle = TextStyle::new(19.0, 700.0).tracking(-0.38);
pub const H1: TextStyle = TextStyle::new(32.0, 600.0).lh(40.0).tracking(-0.64);
/// The latest dictation when it is too long for [`H1`].
pub const H1_LONG: TextStyle = TextStyle::new(20.0, 500.0).lh(28.0).tracking(-0.2);
pub const LEAD: TextStyle = TextStyle::new(19.0, 600.0).tracking(-0.19);
pub const ROW: TextStyle = TextStyle::new(17.0, 400.0).lh(25.0);
pub const BODY: TextStyle = TextStyle::new(15.0, 400.0).lh(22.0);
pub const BODY_MEDIUM: TextStyle = TextStyle::new(15.0, 500.0).lh(22.0);
pub const BODY_STRONG: TextStyle = TextStyle::new(15.0, 600.0).lh(22.0);
pub const TAB_ACTIVE: TextStyle = TextStyle::new(15.0, 700.0).lh(22.0);
pub const SMALL: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub bg: Color,
    /// The dock, and a row under the pointer.
    pub side: Color,
    pub ink: Color,
    pub soft: Color,
    pub line: Color,
    pub field: Color,
    /// Only for the microphone being open, and the keyboard focus ring.
    pub signal: Color,
    pub on_signal: Color,
}

impl Theme {
    pub fn new(dark: bool) -> Self {
        let c = Color::srgb;
        if dark {
            Self {
                bg: c(0x15171d),
                side: c(0x1f222a),
                ink: c(0xf3f4f7),
                soft: c(0xa5abba),
                line: c(0x30343f),
                field: c(0x22252e),
                signal: c(0xff7a61),
                on_signal: c(0x1c0a06),
            }
        } else {
            Self {
                bg: c(0xffffff),
                side: c(0xf1f2f6),
                ink: c(0x14161c),
                soft: c(0x565b69),
                line: c(0xdfe1e8),
                field: c(0xf1f2f6),
                signal: c(0xc9301c),
                on_signal: c(0xffffff),
            }
        }
    }

    pub fn of<S: 'static>(cx: &Cx<S>) -> Self {
        Self::new(cx.system_dark())
    }

    /// The main button of a screen: solid ink. One per screen.
    pub fn solid_button<M>(&self, key: &'static str, label: &str, press: impl IntoPressHandler<M>) -> El {
        self.button(key, label, press)
            .fill(self.ink)
            .hover(self.bg.alpha(0.14))
            .press(self.bg.alpha(0.24))
            .child(text(label).font(BODY_STRONG).color(self.bg))
    }

    /// A button without a background until the pointer is over it.
    pub fn quiet_button<M>(&self, key: &'static str, label: &str, press: impl IntoPressHandler<M>) -> El {
        self.button(key, label, press)
            .hover_fill(self.field)
            .press_fill(self.line)
            .child(text(label).font(BODY).color(self.soft))
    }

    fn button<M>(&self, key: &'static str, label: &str, press: impl IntoPressHandler<M>) -> El {
        row()
            .key(key)
            .h(40.0)
            .px(18.0)
            .radius(8.0)
            .center()
            .role("button")
            .label(label)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 2.0, self.signal)
            .on_press(press)
    }
}
