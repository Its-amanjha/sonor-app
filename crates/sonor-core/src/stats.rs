//! Dictation statistics, saved safely.
//!
//! Saves are atomic, the file is compact JSON (it is rewritten after every
//! dictation), and an unreadable file is copied to `<name>.broken.json` before
//! the store starts empty, the same way as settings.
//!
//! Day math: `tz_offset_minutes` is the value of JavaScript's
//! `Date.getTimezoneOffset()` (minutes to add to local time to get UTC, so
//! `480` for UTC-8 and `-330` for UTC+5:30). A local day is
//! `(ts - offset * 60) / 86400`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::settings::{
    broken_candidates, mark_needs_backup, quarantine_broken, read_text_with_retry, write_atomic,
    LoadStatus,
};

const TYPING_WPM_BASELINE: f64 = 45.0;
const DAY_SECS: i64 = 86_400;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionRecord {
    #[serde(default)]
    pub ts_unix: u64,
    #[serde(default)]
    pub words: u32,
    #[serde(default)]
    pub duration_ms: u32,
    #[serde(default)]
    pub chars: u32,
    /// The dictated text. Empty when "keep history" is off, or after
    /// [`StatsStore::clear_history`].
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
#[serde(default)]
pub struct StatsStore {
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

/// Result of [`StatsStore::load_checked`].
#[derive(Debug, Clone)]
pub struct StatsLoad {
    pub store: StatsStore,
    pub status: LoadStatus,
}

impl StatsLoad {
    /// A short sentence the user can see, or `None` when all is well.
    pub fn warning(&self) -> Option<String> {
        match &self.status {
            LoadStatus::Loaded | LoadStatus::Missing => None,
            LoadStatus::Recovered {
                backup: Some(path),
                reason,
            } => Some(format!(
                "stats.json could not be used ({}). History starts empty again and the old file was copied to {}.",
                reason,
                path.display()
            )),
            LoadStatus::Recovered {
                backup: None,
                reason,
            } => Some(format!(
                "stats.json could not be used ({}). History starts empty again and the old file could not be copied.",
                reason
            )),
        }
    }
}

/// Delete the damaged-file backups of `path`, and leftover temp files from an
/// interrupted save.
///
/// Use this together with [`StatsStore::clear_history`], which clears the live
/// store, then save the store. The damaged backups can still hold the dictated
/// text and the app names, and editing the text out of a damaged file can miss
/// it, so the files are deleted:
///
/// - `stats.broken.json`, `stats.2.broken.json`, ...
/// - `.stats.json.tmp-*` in the same folder
///
/// No other file is touched. Returns the number of deleted files, and an error
/// when one of them cannot be deleted.
pub fn clear_history_files(path: &Path) -> std::io::Result<usize> {
    let mut deleted = 0;

    for candidate in broken_candidates(path) {
        match std::fs::remove_file(&candidate) {
            Ok(()) => deleted += 1,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp_prefix = format!(".{}.tmp-", file_stem_with_ext(path));
    let entries = match std::fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(deleted),
        Err(err) => return Err(err),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(&tmp_prefix) {
            continue;
        }
        match std::fs::remove_file(entry.path()) {
            Ok(()) => deleted += 1,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }

    Ok(deleted)
}

/// `stats.json` stays `stats.json`: the temp file uses the full file name.
fn file_stem_with_ext(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data".to_string())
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
    /// Load the store, or an empty one. Use [`StatsStore::load_checked`] to
    /// learn about a damaged file.
    pub fn load(path: &Path) -> Self {
        Self::load_checked(path).store
    }

    pub fn load_checked(path: &Path) -> StatsLoad {
        match read_text_with_retry(path) {
            Ok(raw) => match serde_json::from_str::<StatsStore>(&raw) {
                Ok(store) => StatsLoad {
                    store,
                    status: LoadStatus::Loaded,
                },
                Err(_) => Self::recover(path, "invalid JSON"),
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => StatsLoad {
                store: StatsStore::default(),
                status: LoadStatus::Missing,
            },
            Err(_) => Self::recover(path, "file could not be read"),
        }
    }

    fn recover(path: &Path, reason: &str) -> StatsLoad {
        let backup = match quarantine_broken(path) {
            Ok(backup) => Some(backup),
            Err(_) => {
                mark_needs_backup(path);
                None
            }
        };
        StatsLoad {
            store: StatsStore::default(),
            status: LoadStatus::Recovered {
                backup,
                reason: reason.to_string(),
            },
        }
    }

    /// Save atomically: a crash leaves the old file or the new one. The file
    /// is compact JSON because it is rewritten after every dictation.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        write_atomic(path, json.as_bytes())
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

    /// Record one dictation and respect the "keep history" setting. When the
    /// setting is off, only counts are kept: the app name is dropped too.
    #[allow(clippy::too_many_arguments)]
    pub fn record_kept(
        &mut self,
        words: u32,
        duration_ms: u32,
        chars: u32,
        ts_unix: u64,
        text: String,
        app: Option<String>,
        keep_history: bool,
    ) {
        if keep_history {
            self.record(words, duration_ms, chars, ts_unix, text, app);
        } else {
            self.record(words, duration_ms, chars, ts_unix, String::new(), None);
        }
    }

    /// Delete the saved text of every dictation. Counts, totals and streaks
    /// stay. Returns the number of records that had text.
    ///
    /// This works on the store in memory only. Call [`clear_history_files`]
    /// with the same path to also delete the damaged-file backups, then
    /// [`StatsStore::save`].
    pub fn clear_history(&mut self) -> usize {
        let mut cleared = 0;
        for s in &mut self.sessions {
            if !s.text.is_empty() {
                s.text.clear();
                cleared += 1;
            }
            s.app = None;
        }
        cleared
    }

    pub fn has_history(&self) -> bool {
        self.sessions.iter().any(|s| !s.text.is_empty())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::needs_backup;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// 1970-01-20 00:00:00 UTC: a plain day boundary.
    const DAY0: u64 = 19 * DAY_SECS as u64;
    const TZ_UTC: i32 = 0;
    /// JavaScript `getTimezoneOffset()` for UTC+5:30.
    const TZ_IST: i32 = -330;
    /// JavaScript `getTimezoneOffset()` for UTC-8.
    const TZ_PST: i32 = 480;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "sonor-stats-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).expect("temp dir");
            Self { path }
        }

        fn file(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn dir_entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("read dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn session(ts: u64, words: u32, duration_ms: u32, text: &str) -> SessionRecord {
        SessionRecord {
            ts_unix: ts,
            words,
            duration_ms,
            chars: text.len() as u32,
            text: text.to_string(),
            app: Some("notepad".to_string()),
        }
    }

    fn store(sessions: Vec<SessionRecord>) -> StatsStore {
        StatsStore { sessions }
    }

    #[test]
    fn empty_history_gives_zeroes() {
        let s = store(Vec::new());
        let sum = s.summary(TZ_UTC, DAY0);
        assert_eq!(sum, StatsSummary::default());
        assert_eq!(sum.last7_words, [0; 7]);
        assert!(!s.has_history());
        assert!(s.history(10).is_empty());
    }

    #[test]
    fn words_per_minute_is_words_over_speaking_time() {
        // 100 words in 60 s = 100 wpm.
        let s = store(vec![session(DAY0 + 60, 100, 60_000, "a b c")]);
        let sum = s.summary(TZ_UTC, DAY0 + 120);
        assert_eq!(sum.avg_wpm, 100);
        assert_eq!(sum.wpm_today, 100);
        assert_eq!(sum.best_wpm, 100);
        assert_eq!(sum.total_speaking_secs, 60.0);
    }

    #[test]
    fn short_or_empty_sessions_do_not_win_best_wpm() {
        // 1 word in 0.1 s would be 600 wpm: too short to count.
        let s = store(vec![
            session(DAY0 + 10, 1, 100, "hi"),
            session(DAY0 + 20, 10, 6_000, "some longer text"),
        ]);
        let sum = s.summary(TZ_UTC, DAY0 + 60);
        assert_eq!(sum.best_wpm, 100);
    }

    #[test]
    fn zero_duration_does_not_divide_by_zero() {
        let s = store(vec![session(DAY0 + 10, 5, 0, "hello there")]);
        let sum = s.summary(TZ_UTC, DAY0 + 60);
        assert_eq!(sum.avg_wpm, 0);
        assert_eq!(sum.wpm_today, 0);
        assert_eq!(sum.total_words, 5);
    }

    #[test]
    fn today_is_the_local_day_not_the_utc_day() {
        // 23:00 UTC on day 0 is 04:30 on day 1 in IST.
        let ts = DAY0 + 23 * 3600;
        let s = store(vec![session(ts, 20, 12_000, "hello")]);

        let utc = s.summary(TZ_UTC, ts);
        assert_eq!(utc.words_today, 20);
        assert_eq!(utc.last7_words[6], 20);

        let ist = s.summary(TZ_IST, ts);
        assert_eq!(ist.words_today, 20);
        assert_eq!(ist.last7_words[6], 20);

        // On the next UTC day the UTC view has no words today, the IST view has.
        let later = s.summary(TZ_UTC, DAY0 + DAY_SECS as u64 + 3600);
        assert_eq!(later.words_today, 0);
        let later_ist = s.summary(TZ_IST, DAY0 + DAY_SECS as u64 + 3600);
        assert_eq!(later_ist.words_today, 20);
    }

    #[test]
    fn midnight_splits_one_minute_into_two_days() {
        let last_minute = DAY0 + DAY_SECS as u64 - 60; // 23:59
        let first_minute = DAY0 + DAY_SECS as u64 + 60; // 00:01 next day
        let s = store(vec![
            session(last_minute, 5, 3_000, "before midnight"),
            session(first_minute, 7, 3_000, "after midnight"),
        ]);

        // Just before midnight: only the first record is today.
        let before = s.summary(TZ_UTC, DAY0 + DAY_SECS as u64 - 1);
        assert_eq!(before.words_today, 5);

        // Just after midnight: only the second record is today.
        let after = s.summary(TZ_UTC, first_minute);
        assert_eq!(after.words_today, 7);

        // The two days are separate in the 7-day grid.
        assert_eq!(after.last7_words[5], 5);
        assert_eq!(after.last7_words[6], 7);
        assert_eq!(after.total_words, 12);
    }

    #[test]
    fn pst_evening_is_still_the_same_local_day() {
        // 02:00 UTC on day 1 is 18:00 on day 0 in PST (offset +480).
        let ts = DAY0 + DAY_SECS as u64 + 2 * 3600;
        let s = store(vec![session(ts, 30, 18_000, "evening notes")]);
        // 10:00 UTC on day 1 is 02:00 on day 1 in PST: not today.
        let morning = s.summary(TZ_PST, DAY0 + DAY_SECS as u64 + 10 * 3600);
        assert_eq!(morning.words_today, 0);
        // 03:00 UTC on day 1 is 19:00 on day 0 in PST: still today.
        let evening = s.summary(TZ_PST, ts + 3600);
        assert_eq!(evening.words_today, 30);
    }

    #[test]
    fn streak_counts_consecutive_local_days() {
        let s = store(vec![
            session(DAY0 - 2 * DAY_SECS as u64 + 3600, 10, 6_000, "a"),
            session(DAY0 - DAY_SECS as u64 + 3600, 10, 6_000, "b"),
            session(DAY0 + 3600, 10, 6_000, "c"),
        ]);

        // Today has words: streak 3.
        assert_eq!(s.summary(TZ_UTC, DAY0 + 7200).day_streak, 3);
        // The next day has no words yet, but the streak ending yesterday
        // still counts.
        let next = DAY0 + DAY_SECS as u64 + 7200;
        assert_eq!(s.summary(TZ_UTC, next).day_streak, 3);
        // Two empty days later the streak is gone.
        let later = DAY0 + 2 * DAY_SECS as u64 + 7200;
        assert_eq!(s.summary(TZ_UTC, later).day_streak, 0);
    }

    #[test]
    fn streak_is_zero_after_a_gap_and_without_history() {
        let s = store(vec![session(DAY0 - 5 * DAY_SECS as u64, 4, 2_000, "old")]);
        assert_eq!(s.summary(TZ_UTC, DAY0).day_streak, 0);
        assert_eq!(store(Vec::new()).summary(TZ_UTC, DAY0).day_streak, 0);
    }

    #[test]
    fn streak_follows_the_local_day_around_midnight() {
        // Daily records at 23:30 UTC: in IST each one is the next local day.
        let a = DAY0 + 23 * 3600 + 1800;
        let s = store(vec![
            session(a, 5, 2_000, "one"),
            session(a + DAY_SECS as u64, 5, 2_000, "two"),
        ]);
        let now = a + DAY_SECS as u64 + 1800;
        assert_eq!(s.summary(TZ_IST, now).day_streak, 2);
        // Every IST local day matches, so the UTC view also sees 2 days.
        assert_eq!(s.summary(TZ_UTC, now).day_streak, 2);
    }

    #[test]
    fn last7_grid_is_oldest_first_and_holds_seven_days() {
        let mut sessions = Vec::new();
        for d in 0..9u64 {
            sessions.push(session(DAY0 - d * DAY_SECS as u64 + 3600, (d + 1) as u32, 3_000, "x"));
        }
        let s = store(sessions);
        let sum = s.summary(TZ_UTC, DAY0 + 7200);
        // Today (d=0) is last, yesterday before it, 6 days ago first.
        assert_eq!(sum.last7_words, [7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(sum.words_today, 1);
    }

    #[test]
    fn future_records_do_not_break_the_grid() {
        let s = store(vec![session(DAY0 + 3 * DAY_SECS as u64, 9, 4_000, "clock skew")]);
        let sum = s.summary(TZ_UTC, DAY0);
        assert_eq!(sum.words_today, 0);
        assert_eq!(sum.last7_words, [0; 7]);
        assert_eq!(sum.total_words, 9);
    }

    #[test]
    fn time_saved_never_goes_negative() {
        // Speaking 10 s for 1 word is slower than typing it.
        let s = store(vec![session(DAY0 + 10, 1, 10_000, "hi")]);
        assert_eq!(s.summary(TZ_UTC, DAY0 + 60).time_saved_secs, 0.0);
    }

    #[test]
    fn clear_history_keeps_totals() {
        let mut s = store(vec![
            session(DAY0 + 60, 10, 6_000, "hello world"),
            session(DAY0 + 120, 5, 3_000, "second one"),
        ]);
        let before = s.summary(TZ_UTC, DAY0 + 200);
        assert!(s.has_history());
        assert_eq!(s.history(10).len(), 2);

        let cleared = s.clear_history();
        assert_eq!(cleared, 2);
        assert!(!s.has_history());
        assert!(s.history(10).is_empty());

        let after = s.summary(TZ_UTC, DAY0 + 200);
        assert_eq!(after.total_words, before.total_words);
        assert_eq!(after.total_sessions, before.total_sessions);
        assert_eq!(after.total_speaking_secs, before.total_speaking_secs);
        assert_eq!(after.words_today, before.words_today);
        assert_eq!(after.day_streak, before.day_streak);
        assert_eq!(after.last7_words, before.last7_words);

        // App names are dropped too.
        assert!(s.sessions.iter().all(|r| r.app.is_none()));
        assert_eq!(s.clear_history(), 0);
    }

    #[test]
    fn record_kept_drops_text_when_history_is_off() {
        let mut s = StatsStore::default();
        s.record_kept(4, 2_000, 20, DAY0 + 10, "keep me".to_string(), Some("app".to_string()), true);
        s.record_kept(6, 3_000, 30, DAY0 + 20, "drop me".to_string(), Some("app".to_string()), false);

        assert_eq!(s.sessions.len(), 2);
        assert_eq!(s.sessions[0].text, "keep me");
        assert_eq!(s.sessions[0].app.as_deref(), Some("app"));
        assert_eq!(s.sessions[1].text, "");
        assert_eq!(s.sessions[1].app, None);
        assert_eq!(s.sessions[1].words, 6);
        assert_eq!(s.summary(TZ_UTC, DAY0 + 60).total_words, 10);
    }

    #[test]
    fn missing_file_loads_empty() {
        let dir = TempDir::new();
        let load = StatsStore::load_checked(&dir.file("stats.json"));
        assert_eq!(load.status, LoadStatus::Missing);
        assert!(load.store.sessions.is_empty());
        assert!(load.warning().is_none());
    }

    #[test]
    fn truncated_file_is_backed_up_and_not_lost() {
        let dir = TempDir::new();
        let path = dir.file("stats.json");
        let cut = r#"{"sessions": [{"ts_unix": 5, "words": 3, "dura"#;
        std::fs::write(&path, cut).unwrap();

        let load = StatsStore::load_checked(&path);
        assert!(load.status.is_recovered());
        assert!(load.store.sessions.is_empty());
        assert!(load.warning().unwrap().contains("stats.broken.json"));
        assert_eq!(
            std::fs::read_to_string(dir.file("stats.broken.json")).unwrap(),
            cut
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), cut);
    }

    #[test]
    fn save_round_trip_and_atomic() {
        let dir = TempDir::new();
        let path = dir.file("stats.json");
        let s = store(vec![session(DAY0 + 30, 3, 1_500, "round trip")]);
        s.save(&path).unwrap();

        assert_eq!(dir_entries(&dir.path), vec!["stats.json".to_string()]);

        let load = StatsStore::load_checked(&path);
        assert_eq!(load.status, LoadStatus::Loaded);
        assert_eq!(load.store.sessions, s.sessions);
    }

    #[test]
    fn old_stats_file_still_loads() {
        let dir = TempDir::new();
        let path = dir.file("stats.json");
        // Older files had no text and no app fields.
        std::fs::write(
            &path,
            r#"{"sessions": [{"ts_unix": 1700000000, "words": 12, "duration_ms": 4000, "chars": 60}]}"#,
        )
        .unwrap();

        let load = StatsStore::load_checked(&path);
        assert_eq!(load.status, LoadStatus::Loaded);
        assert_eq!(load.store.sessions.len(), 1);
        assert_eq!(load.store.sessions[0].words, 12);
        assert_eq!(load.store.sessions[0].text, "");
        assert_eq!(load.store.sessions[0].app, None);
    }

    // --- Round 2: compact file, history in backups, save guard -----------

    #[test]
    fn stats_file_is_compact_json() {
        let dir = TempDir::new();
        let path = dir.file("stats.json");
        store(vec![session(DAY0 + 30, 3, 1_500, "small")]).save(&path).unwrap();

        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains('\n'), "the save is not one line");
        assert!(!raw.contains("  "), "the save is indented");
        assert_eq!(StatsStore::load(&path).sessions.len(), 1);
    }

    #[test]
    fn repeated_broken_load_makes_one_backup() {
        let dir = TempDir::new();
        let path = dir.file("stats.json");
        std::fs::write(&path, r#"{"sessions": [{"words": 1"#).unwrap();

        for _ in 0..3 {
            assert!(StatsStore::load_checked(&path).status.is_recovered());
        }
        assert_eq!(
            dir_entries(&dir.path),
            vec!["stats.broken.json".to_string(), "stats.json".to_string()]
        );
    }

    // --- Round 3: clear history by deleting the damaged backups ----------

    #[test]
    fn clear_history_deletes_damaged_backups_and_leftover_temp_files() {
        let dir = TempDir::new();
        let path = dir.file("stats.json");

        // The damage is an unescaped quote inside the text, and the record has
        // an app name. Editing text out of such a file can miss it.
        std::fs::write(
            &path,
            r#"{"sessions": [{"text": "my "secret" words", "app": "Notepad.exe", "words": 3"#,
        )
        .unwrap();
        assert!(StatsStore::load_checked(&path).status.is_recovered());
        let first = dir.file("stats.broken.json");
        assert!(first.exists());

        // A second, different damaged file gets the numbered copy.
        std::fs::write(&path, r#"{"sessions": [{"text": "another note"#).unwrap();
        assert!(StatsStore::load_checked(&path).status.is_recovered());
        let second = dir.file("stats.2.broken.json");
        assert!(second.exists());

        // Leftover temp files from an interrupted save.
        let tmp_a = dir.file(".stats.json.tmp-1234-0");
        let tmp_b = dir.file(".stats.json.tmp-1234-1");
        std::fs::write(&tmp_a, r#"{"sessions": [{"text": "my "secret" words"#).unwrap();
        std::fs::write(&tmp_b, "half a write").unwrap();

        // Other files in the folder must stay.
        let other = dir.file("stats-old.json");
        let other_tmp = dir.file(".other.json.tmp-1234-0");
        std::fs::write(&other, "keep me").unwrap();
        std::fs::write(&other_tmp, "keep me too").unwrap();

        assert_eq!(clear_history_files(&path).unwrap(), 4);
        assert_eq!(
            dir_entries(&dir.path),
            vec![
                ".other.json.tmp-1234-0".to_string(),
                "stats-old.json".to_string(),
                "stats.json".to_string(),
            ]
        );
        // Nothing left to delete.
        assert_eq!(clear_history_files(&path).unwrap(), 0);
    }

    #[test]
    fn clear_history_files_is_quiet_without_backups() {
        let dir = TempDir::new();
        assert_eq!(clear_history_files(&dir.file("stats.json")).unwrap(), 0);
    }

    #[test]
    fn clear_history_files_reports_a_file_it_cannot_delete() {
        let dir = TempDir::new();
        let path = dir.file("stats.json");
        std::fs::write(&path, r#"{"sessions": [{"words": 3"#).unwrap();
        assert!(StatsStore::load_checked(&path).status.is_recovered());

        // A folder sits where a numbered backup would be, so it cannot be
        // deleted as a file.
        let blocked = dir.file("stats.2.broken.json");
        std::fs::create_dir(&blocked).unwrap();
        std::fs::create_dir_all(blocked.join("child")).unwrap();

        let err = clear_history_files(&path).unwrap_err();
        assert!(!err.to_string().is_empty());
        assert!(blocked.is_dir(), "the folder was removed");
        assert!(!dir.file("stats.broken.json").exists(), "the first backup stayed");
    }

    #[test]
    fn save_refuses_to_overwrite_until_the_file_is_backed_up() {
        let dir = TempDir::new();
        let path = dir.file("stats.json");
        let original = r#"{"sessions": [{"words": 4, "dura"#;
        std::fs::write(&path, original).unwrap();

        // A folder where the first backup should go makes the copy fail.
        let blocked = dir.file("stats.broken.json");
        std::fs::create_dir(&blocked).unwrap();

        let load = StatsStore::load_checked(&path);
        assert!(load.status.is_recovered());
        assert!(load.warning().unwrap().contains("could not be copied"));

        let err = StatsStore::default().save(&path).unwrap_err();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            original,
            "the save overwrote the file that has no backup"
        );
        assert!(err.to_string().contains("backed up"), "got: {err}");
        assert!(needs_backup(&path));

        std::fs::remove_dir(&blocked).unwrap();
        StatsStore::default().save(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&blocked).unwrap(), original);
        assert!(!needs_backup(&path));
    }

    /// Task 3: report the file size after 10,000 dictations and the time one
    /// save takes. Ignored by default so the normal test run stays quiet.
    /// Run with `cargo test -p sonor-core --release -- --ignored --nocapture`.
    #[test]
    #[ignore = "measurement: prints stats.json size and save time for 10,000 dictations"]
    fn measure_10k_dictations() {
        let dir = TempDir::new();
        let path = dir.file("stats.json");
        let mut s = StatsStore::default();
        // About 20 words and 120 characters per dictation.
        let text = "the quick brown fox jumps over the lazy dog while the team reviews the plan for next week";
        let words = count_words(text);

        for i in 0..10_000u64 {
            s.record_kept(
                words,
                9_000,
                text.len() as u32,
                DAY0 + i * 60,
                text.to_string(),
                Some("Code.exe".to_string()),
                true,
            );
        }

        let start = std::time::Instant::now();
        s.save(&path).unwrap();
        let elapsed = start.elapsed();
        let size = std::fs::metadata(&path).unwrap().len();

        println!(
            "10,000 dictations with history: stats.json is {} bytes ({:.1} KiB); one atomic save took {:?}",
            size,
            size as f64 / 1024.0,
            elapsed
        );

        s.clear_history();
        let start = std::time::Instant::now();
        s.save(&path).unwrap();
        let elapsed = start.elapsed();
        let size = std::fs::metadata(&path).unwrap().len();
        println!(
            "10,000 dictations without history: stats.json is {} bytes ({:.1} KiB); one atomic save took {:?}",
            size,
            size as f64 / 1024.0,
            elapsed
        );
    }
}
