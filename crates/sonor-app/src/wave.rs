//! The moving line of bars that shows the microphone level. The values are
//! `Live`, so a new level redraws the bars without rebuilding a view.

use std::sync::Arc;

use rune::{Color, El, Live, el, row};

const BAR: f32 = 4.0;
/// Bars keep this share of their height in silence.
const FLOOR: f32 = 0.12;

#[derive(Clone)]
pub struct Wave(Arc<[Live<f32>]>);

impl Wave {
    pub fn new(bars: usize) -> Self {
        Self((0..bars).map(|_| Live::new(FLOOR)).collect())
    }

    /// Move every bar one step left and put `level` (0 to 1) at the right end.
    pub fn push(&self, level: f32) {
        for pair in self.0.windows(2) {
            pair[0].set(pair[1].get());
        }
        if let Some(last) = self.0.last() {
            last.set(level.clamp(FLOOR, 1.0));
        }
    }

    pub fn reset(&self) {
        for bar in self.0.iter() {
            bar.set(FLOOR);
        }
    }

    /// The newest `bars` levels.
    pub fn view(&self, height: f32, bars: usize, color: Color) -> El {
        self.view_with(height, bars, BAR, color)
    }

    /// Like [`Wave::view`], with bars and gaps `thick` points wide.
    pub fn view_with(&self, height: f32, bars: usize, thick: f32, color: Color) -> El {
        let skip = self.0.len().saturating_sub(bars);
        row().key("wave").h(height).gap(thick).center_y().children(self.0.iter().skip(skip).enumerate().map(|(i, bar)| {
            el().key(format!("bar-{i}")).size(thick, height).radius(thick / 2.0).fill(color).live_h_frac(bar)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_enter_on_the_right_and_stay_in_range() {
        let wave = Wave::new(3);
        wave.push(0.5);
        wave.push(9.0);
        let values: Vec<f32> = wave.0.iter().map(Live::get).collect();
        assert_eq!(values, [FLOOR, 0.5, 1.0]);
        wave.reset();
        assert!(wave.0.iter().all(|bar| bar.get() == FLOOR));
    }
}
