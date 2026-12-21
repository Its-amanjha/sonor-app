//! The floating bar at the bottom of the screen. It never takes the keyboard
//! focus, and clicks beside it reach the window below.

use std::time::Duration;

use rune::tok::motion;
use rune::{
    Align, App, AppHandle, Color, Cx, El, OverlayHandle, OverlayInput, OverlayOptions, OverlaySpec, ScreenEdge,
    TextStyle, el, row, text,
};

use crate::app::Sonor;
use crate::theme::Theme;
use crate::wave::Wave;

const SIZE: (f32, f32) = (420.0, 48.0);
/// The thin line while nothing happens.
const IDLE: (f32, f32) = (40.0, 5.0);
const HEIGHT: f32 = 24.0;
const BARS: usize = 11;
const LABEL: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum BarView {
    #[default]
    Ready,
    Listening,
    Writing,
    Done(u32),
    Problem(String),
}

impl BarView {
    /// How long the bar stays before it shrinks back to the thin line.
    pub fn lasts(&self) -> Option<Duration> {
        match self {
            Self::Done(_) => Some(Duration::from_millis(900)),
            Self::Problem(_) => Some(Duration::from_secs(4)),
            _ => None,
        }
    }

    fn label(&self) -> Option<String> {
        match self {
            Self::Ready | Self::Listening => None,
            Self::Writing => Some("Writing".into()),
            Self::Done(1) => Some("1 word".into()),
            Self::Done(words) => Some(format!("{words} words")),
            Self::Problem(message) => Some(message.clone()),
        }
    }
}

pub struct Bar {
    pub view: BarView,
    pub wave: Wave,
    app: Option<AppHandle<Sonor>>,
}

impl Bar {
    fn new(app: Option<AppHandle<Sonor>>) -> Self {
        Self { view: BarView::Ready, wave: Wave::new(BARS), app }
    }
}

/// Adds the hidden bar and returns its handle and the wave the engine feeds.
pub fn install(app: &mut App<Sonor>) -> (OverlayHandle<Bar>, Wave) {
    let state = Bar::new(Some(app.handle()));
    let wave = state.wave.clone();
    let options = OverlayOptions { input: OverlayInput::Regions, ..OverlayOptions::default() };
    let spec = OverlaySpec::new("sonor-bar", SIZE, view)
        .edge(ScreenEdge::Bottom)
        .align(Align::Center)
        .margin(12.0)
        .options(options);
    (app.overlay(spec, state), wave)
}

fn view(bar: &Bar, _: &mut Cx<Bar>) -> El {
    let theme = Theme::new(false);
    let white = Color::WHITE;
    let label = |label: String| text(label).key("label").font(LABEL).color(theme.ink).truncate();

    let pill = row()
        .key("pill")
        .hit()
        .center()
        .fill(Color::srgb(0x08080a).alpha(0.96))
        .border(1.0, white.alpha(0.12))
        .shadow(2.0, 8.0, Color::BLACK.alpha(0.35))
        .motion(motion::SNAPPY);
    let pill = match &bar.view {
        BarView::Ready => pill
            .size(IDLE.0, IDLE.1)
            .radius(IDLE.1 / 2.0)
            .role("button")
            .label("Open Sonor")
            .on_press(|bar: &mut Bar| {
                if let Some(app) = &bar.app {
                    app.open();
                }
            }),
        BarView::Listening => {
            let wave = bar.wave.view_with(14.0, BARS, 2.0, theme.live);
            pill.h(HEIGHT).px(11.0).radius(HEIGHT / 2.0).label("Listening").child(wave)
        }
        other => pill.h(HEIGHT).px(11.0).max_w(SIZE.0 - 20.0).radius(HEIGHT / 2.0).children(other.label().map(label)),
    };
    el().w_full().h_full().pb(10.0).justify_center().items_end().child(pill)
}

/// Pictures of the bar: set `SONOR_BAR=1` and use `--snap` with one of these scenes.
#[cfg(debug_assertions)]
pub fn pictures() -> rune::AppSpec<Bar> {
    rune::AppSpec {
        scenes: &[
            ("ready", |_| {}),
            ("listening", |bar| {
                bar.view = BarView::Listening;
                [0.3, 0.7, 0.45, 0.9, 1.0, 0.6, 0.8, 0.35, 0.65, 0.4, 0.2].into_iter().for_each(|level| bar.wave.push(level));
            }),
            ("writing", |bar| bar.view = BarView::Writing),
            ("done", |bar| bar.view = BarView::Done(9)),
            ("problem", |bar| bar.view = BarView::Problem("No microphone found. Plug one in and try again.".into())),
        ],
        fonts: &[include_bytes!("../fonts/Geist.ttf")],
        families: ("Geist", "ui-monospace"),
        ..rune::AppSpec::new("Sonor bar", SIZE, || Bar::new(None), view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn width(state: BarView) -> f32 {
        let mut bar = Bar::new(None);
        bar.view = state;
        let mut rt = Runtime::new(bar, view, SIZE, Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        rt.presented("pill").expect("the bar is drawn").0[2]
    }

    #[test]
    fn every_state_fits_inside_the_overlay() {
        assert_eq!(width(BarView::Ready), IDLE.0);
        assert!(width(BarView::Listening) < 70.0, "the bar stays small while you talk");
        for state in [
            BarView::Listening,
            BarView::Writing,
            BarView::Done(9),
            BarView::Problem("Could not start the microphone because another app is using it right now, sorry".into()),
        ] {
            let width = width(state.clone());
            assert!(width > IDLE.0 && width <= SIZE.0 - 20.0, "{state:?} is {width} wide");
        }
    }

    #[test]
    fn one_word_is_singular() {
        assert_eq!(BarView::Done(1).label().unwrap(), "1 word");
        assert_eq!(BarView::Done(9).label().unwrap(), "9 words");
    }
}
