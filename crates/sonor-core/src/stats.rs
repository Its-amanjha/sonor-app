use std::path::Path;
use serde::{Deserialize, Serialize};

const TYPING_WPM_BASELINE: f64 = 45.0;
const DAY_SECS: i64 = 86_400;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub ts_unix: u64,
    pub words: u32,
    pub duration_ms: u32,
    pub chars: u32,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub app: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryItem {
    pub ts_unix: u64,
    pub text: String,
    pub app: Option<String>,
    pub words: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StatsStore {
    #[serde(default)]
    pub sessions: Vec<SessionRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatsSummary {
    pub total_words: u64,
    pub total_sessions: u64,
    pub total_speaking_secs: f64,
    pub avg_wpm: u32,
    pub best_wpm: u32,
    pub words_today: u64,
    pub wpm_today: u32,
    pub day_streak: u32,
    pub time_saved_secs: f64,
    pub last7_words: [u64; 7],
}

impl Default for StatsSummary {
    fn default() -> Self {
        Self {
            total_words: 0,
            total_sessions: 0,
            total_speaking_secs: 0.0,
            avg_wpm: 0,
            best_wpm: 0,
            words_today: 0,
            wpm_today: 0,
            day_streak: 0,
            time_saved_secs: 0.0,
            last7_words: [0; 7],
        }
    }
}

pub fn count_words(text: &str) -> u32 {
    text.split_whitespace().count() as u32
}

fn local_day(ts_unix: u64, tz_offset_minutes: i32) -> i64 {
    let local = ts_unix as i64 - (tz_offset_minutes as i64) * 60;
    local.div_euclid(DAY_SECS)
}

fn wpm(words: u64, secs: f64) -> u32 {
    if secs <= 0.0 || words == 0 {
        return 0;
    }
    (words as f64 / (secs / 60.0)).round() as u32
}

impl StatsStore {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self).unwrap_or_default())
    }

    pub fn record(
        &mut self,
        words: u32,
        duration_ms: u32,
        chars: u32,
        ts_unix: u64,
        text: String,
        app: Option<String>,
    ) {
        self.sessions.push(SessionRecord {
            ts_unix,
            words,
            duration_ms,
            chars,
            text,
            app,
        });
    }

    pub fn history(&self, limit: usize) -> Vec<HistoryItem> {
        self.sessions
            .iter()
            .rev()
            .filter(|s| !s.text.is_empty())
            .take(limit)
            .map(|s| HistoryItem {
                ts_unix: s.ts_unix,
                text: s.text.clone(),
                app: s.app.clone(),
                words: s.words,
            })
            .collect()
    }

    pub fn summary(&self, tz_offset_minutes: i32, now_unix: u64) -> StatsSummary {
        let total_words: u64 = self.sessions.iter().map(|s| s.words as u64).sum();
        let total_sessions = self.sessions.len() as u64;
        let total_speaking_secs: f64 =
            self.sessions.iter().map(|s| s.duration_ms as f64 / 1000.0).sum();

        let avg_wpm = wpm(total_words, total_speaking_secs);

        let best_wpm = self
            .sessions
            .iter()
            .filter(|s| s.words >= 3 && s.duration_ms >= 1000)
            .map(|s| wpm(s.words as u64, s.duration_ms as f64 / 1000.0))
            .max()
            .unwrap_or(0);

        let today = local_day(now_unix, tz_offset_minutes);

        let mut words_today: u64 = 0;
        let mut secs_today: f64 = 0.0;
        let mut last7_words = [0u64; 7];
        for s in &self.sessions {
            let day = local_day(s.ts_unix, tz_offset_minutes);
            if day == today {
                words_today += s.words as u64;
                secs_today += s.duration_ms as f64 / 1000.0;
            }
            let ago = today - day;
            if (0..7).contains(&ago) {
                last7_words[(6 - ago) as usize] += s.words as u64;
            }
        }
        let wpm_today = wpm(words_today, secs_today);

        use std::collections::HashSet;
        let active: HashSet<i64> = self
            .sessions
            .iter()
            .map(|s| local_day(s.ts_unix, tz_offset_minutes))
            .collect();
        let mut day_streak = 0u32;
        let mut d = if active.contains(&today) { today } else { today - 1 };
        while active.contains(&d) {
            day_streak += 1;
            d -= 1;
        }

        let typed_secs = total_words as f64 / TYPING_WPM_BASELINE * 60.0;
        let time_saved_secs = (typed_secs - total_speaking_secs).max(0.0);

        StatsSummary {
            total_words,
            total_sessions,
            total_speaking_secs,
            avg_wpm,
            best_wpm,
            words_today,
            wpm_today,
            day_streak,
            time_saved_secs,
            last7_words,
        }
    }
}
