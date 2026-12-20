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

const SIZE: (f32, f32) = (520.0, 88.0);
const BARS: usize = 14;
const LABEL: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0);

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
            Self::Writing => Some("Writing it down".into()),
            Self::Done(1) => Some("Pasted 1 word".into()),
            Self::Done(words) => Some(format!("Pasted {words} words")),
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
        .fill(theme.glass.alpha(0.94))
        .border(1.0, white.alpha(0.17))
        .shadow(6.0, 20.0, Color::BLACK.alpha(0.35))
        .motion(motion::SNAPPY);
    let pill = match &bar.view {
        BarView::Ready => pill
            .size(72.0, 8.0)
            .radius(4.0)
            .role("button")
            .label("Open Sonor")
            .on_press(|bar: &mut Bar| {
                if let Some(app) = &bar.app {
                    app.open();
                }
            }),
        BarView::Listening => {
            let wave = bar.wave.view(22.0, BARS, theme.live);
            pill.h(38.0).px(16.0).gap(11.0).radius(19.0).label("Listening").child(wave).child(label("Listening".into()))
        }
        other => pill.h(38.0).px(16.0).max_w(SIZE.0 - 40.0).radius(19.0).children(other.label().map(label)),
    };
    el().w_full().h_full().pb(20.0).justify_center().items_end().child(pill)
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
        assert_eq!(width(BarView::Ready), 72.0);
        for state in [
            BarView::Listening,
            BarView::Writing,
            BarView::Done(9),
            BarView::Problem("Could not start the microphone because another app is using it right now, sorry".into()),
        ] {
            let width = width(state.clone());
            assert!(width > 72.0 && width <= SIZE.0 - 40.0, "{state:?} is {width} wide");
        }
    }

    #[test]
    fn one_word_is_singular() {
        assert_eq!(BarView::Done(1).label().unwrap(), "Pasted 1 word");
        assert_eq!(BarView::Done(9).label().unwrap(), "Pasted 9 words");
    }
}
