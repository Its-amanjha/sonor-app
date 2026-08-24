import { useEffect, useMemo, useState } from "react";
import { font } from "../tokens/values";
import { theme } from "./theme";
import { Card, useStats } from "./ui";
import { getHistory, getDictionary, type HistoryItem, type DictEntry } from "./api";
import { fmtNum, fmtCompact, dayKey } from "./format";
import { listen } from "@tauri-apps/api/event";

function ArcGauge({ wpm }: { wpm: number }) {
  const percentile =
    wpm >= 140
      ? "Top 1%"
      : wpm >= 100
      ? "Top 2%"
      : wpm >= 75
      ? "Top 5%"
      : wpm >= 50
      ? "Top 15%"
      : wpm > 0
      ? "Top 30%"
      : "0 WPM";

  const maxWpm = 180;
  const progress = Math.min(1, Math.max(0, wpm / maxWpm));
  const dashOffset = 220 * (1 - progress);

  return (
    <div style={{ display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center", position: "relative", marginTop: 8 }}>
      <svg width={180} height={95} viewBox="0 0 180 95">
        {/* Track */}
        <path
          d="M 20 85 A 70 70 0 0 1 160 85"
          fill="none"
          stroke="#e7e5e4"
          strokeWidth={16}
          strokeLinecap="round"
        />
        {/* Dynamic Forest Teal Progress */}
        {wpm > 0 && (
          <path
            d="M 20 85 A 70 70 0 0 1 160 85"
            fill="none"
            stroke="#115e59"
            strokeWidth={16}
            strokeDasharray={220}
            strokeDashoffset={dashOffset}
            strokeLinecap="round"
          />
        )}
      </svg>
      {/* Center Label */}
      <div style={{ position: "absolute", bottom: 2, textAlign: "center" }}>
        <div style={{ fontSize: 11, color: theme.textMuted, fontWeight: 500 }}>
          {wpm > 0 ? "Rating" : "Speed"}
        </div>
        <div style={{ fontSize: 15, fontWeight: 700, color: "#18181b", lineHeight: 1.1 }}>
          {percentile}
        </div>
      </div>
    </div>
  );
}

interface AppMetadata {
  name: string;
  icon: string;
  color: string;
}

function formatAppName(raw?: string | null): AppMetadata {
  if (!raw) return { name: "Desktop App", icon: "💻", color: "#0d9488" };
  const lower = raw.toLowerCase();

  if (lower.includes("code")) return { name: "VS Code", icon: "💻", color: "#115e59" };
  if (lower.includes("cursor")) return { name: "Cursor IDE", icon: "⚡", color: "#0d9488" };
  if (lower.includes("chrome")) return { name: "Google Chrome", icon: "🌐", color: "#14b8a6" };
  if (lower.includes("msedge") || lower.includes("edge")) return { name: "Microsoft Edge", icon: "🌐", color: "#0f766e" };
  if (lower.includes("brave")) return { name: "Brave Browser", icon: "🦁", color: "#d97706" };
  if (lower.includes("firefox")) return { name: "Firefox", icon: "🦊", color: "#ea580c" };
  if (lower.includes("discord")) return { name: "Discord", icon: "💬", color: "#5865f2" };
  if (lower.includes("slack")) return { name: "Slack", icon: "💬", color: "#4a154b" };
  if (lower.includes("telegram")) return { name: "Telegram", icon: "✈️", color: "#0284c7" };
  if (lower.includes("teams")) return { name: "Microsoft Teams", icon: "👥", color: "#4f46e5" };
  if (lower.includes("whatsapp")) return { name: "WhatsApp", icon: "📱", color: "#16a34a" };
  if (lower.includes("terminal") || lower.includes("powershell") || lower.includes("cmd")) return { name: "Terminal", icon: "⌨️", color: "#18181b" };
  if (lower.includes("outlook") || lower.includes("mail")) return { name: "Outlook", icon: "✉️", color: "#0284c7" };
  if (lower.includes("notepad")) return { name: "Notepad", icon: "📝", color: "#71717a" };
  if (lower.includes("obsidian")) return { name: "Obsidian", icon: "💎", color: "#7c3aed" };
  if (lower.includes("sonor") || lower.includes("voiceflow") || lower.includes("whimpr")) return { name: "Sonor Scratchpad", icon: "🎙️", color: "#059669" };

  // Clean filename extension e.g. "my_app.exe" -> "My App"
  const clean = raw.replace(/\.exe$/i, "").replace(/[-_]/g, " ");
  const capitalized = clean.charAt(0).toUpperCase() + clean.slice(1);
  return { name: capitalized, icon: "🖥️", color: "#0d9488" };
}

export function Insights() {
  const stats = useStats();
  const [activeTab, setActiveTab] = useState<"usage" | "voice">("usage");
  const [history, setHistory] = useState<HistoryItem[]>([]);
  const [dictEntries, setDictEntries] = useState<DictEntry[]>([]);

  const loadData = () => {
    getHistory().then(setHistory);
    getDictionary().then(setDictEntries);
  };

  useEffect(() => {
    loadData();

    let un1: (() => void) | undefined;
    let un2: (() => void) | undefined;

    listen("sonor://dictation/completed", () => loadData()).then((u) => (un1 = u)).catch(() => {});
    listen("voiceflow://dictation/completed", () => loadData()).then((u) => (un2 = u)).catch(() => {});

    return () => {
      un1?.();
      un2?.();
    };
  }, []);

  // 1. Real Metrics
  const totalWords = stats.total_words;
  const avgWpm = stats.avg_wpm;
  const totalSessions = stats.total_sessions;
  const autoDictCount = dictEntries.filter((e) => e.auto).length;

  // 2. Real Dynamic App Aggregation
  const appStats = useMemo(() => {
    const map = new Map<string, { name: string; icon: string; color: string; count: number; words: number }>();

    for (const h of history) {
      const info = formatAppName(h.app);
      const wCount = h.text.trim() ? h.text.trim().split(/\s+/).length : 0;

      const existing = map.get(info.name) || { ...info, count: 0, words: 0 };
      existing.count += 1;
      existing.words += wCount;
      map.set(info.name, existing);
    }

    const list = Array.from(map.values()).sort((a, b) => b.words - a.words || b.count - a.count);
    const totalWordsAll = list.reduce((acc, it) => acc + it.words, 0) || 1;

    // Palette shades for the bar layers
    const barColors = ["#115e59", "#0d9488", "#14b8a6", "#2dd4bf", "#5eead4"];

    return {
      apps: list.slice(0, 4).map((a, idx) => ({
        ...a,
        color: barColors[idx % barColors.length],
        pct: Math.max(1, Math.round((a.words / totalWordsAll) * 100)),
      })),
      totalAppsCount: list.length,
      hasRealApps: list.length > 0,
    };
  }, [history]);

  // 3. Real 16-Week Calendar Heatmap from exact history timestamps
  const { gridCols, longestStreak } = useMemo(() => {
    const dayMap = new Map<string, number>();
    for (const it of history) {
      const d = new Date(it.ts_unix * 1000);
      const k = dayKey(d);
      const wCount = it.text.trim() ? it.text.trim().split(/\s+/).length : 0;
      dayMap.set(k, (dayMap.get(k) || 0) + wCount);
    }

    const weeks = 16;
    const cols: { key: string; level: number; isToday: boolean; count: number }[][] = [];
    const today = new Date();
    const todayK = dayKey(today);

    let maxStreak = 0;
    let currRun = 0;

    for (let w = weeks - 1; w >= 0; w--) {
      const col: { key: string; level: number; isToday: boolean; count: number }[] = [];
      for (let d = 0; d < 6; d++) {
        const cellDate = new Date();
        cellDate.setDate(today.getDate() - (w * 7 + (5 - d)));
        const k = dayKey(cellDate);
        const count = dayMap.get(k) || 0;
        const isToday = k === todayK;

        let level = 0;
        if (count > 150) level = 3;
        else if (count > 50) level = 2;
        else if (count > 0) level = 1;

        if (count > 0) {
          currRun++;
          if (currRun > maxStreak) maxStreak = currRun;
        } else {
          currRun = 0;
        }

        col.push({ key: k, level, isToday, count });
      }
      cols.push(col);
    }

    return {
      gridCols: cols,
      longestStreak: Math.max(stats.day_streak, maxStreak),
      activeDaysCount: dayMap.size,
    };
  }, [history, stats.day_streak]);

  // 4. Distinct Vocabulary calculation for "Your voice"
  const distinctWords = useMemo(() => {
    const set = new Set<string>();
    for (const h of history) {
      for (const w of h.text.toLowerCase().split(/\s+/)) {
        const clean = w.replace(/[^a-z0-9]/g, "");
        if (clean.length > 2) set.add(clean);
      }
    }
    return set.size;
  }, [history]);

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 20, maxWidth: 1040 }}>
      {/* Header */}
      <div>
        <h1
          style={{
            fontSize: 32,
            fontWeight: 700,
            letterSpacing: "-0.03em",
            margin: 0,
            color: "#18181b",
          }}
        >
          Insights
        </h1>

        {/* Navigation Tabs */}
        <div style={{ display: "flex", gap: 20, marginTop: 18, borderBottom: `1px solid ${theme.border}`, paddingBottom: 2 }}>
          <button
            onClick={() => setActiveTab("usage")}
            style={{
              border: "none",
              background: "transparent",
              fontSize: 13.5,
              fontWeight: activeTab === "usage" ? 600 : 500,
              color: activeTab === "usage" ? "#18181b" : theme.textMuted,
              cursor: "pointer",
              padding: "4px 2px 8px",
              position: "relative",
              fontFamily: font.ui,
            }}
          >
            Your usage
            {activeTab === "usage" && (
              <div
                style={{
                  position: "absolute",
                  bottom: -1,
                  left: 0,
                  right: 0,
                  height: 2,
                  background: "#18181b",
                  borderRadius: 1,
                }}
              />
            )}
          </button>

          <button
            onClick={() => setActiveTab("voice")}
            style={{
              border: "none",
              background: "transparent",
              fontSize: 13.5,
              fontWeight: activeTab === "voice" ? 600 : 500,
              color: activeTab === "voice" ? "#18181b" : theme.textMuted,
              cursor: "pointer",
              padding: "4px 2px 8px",
              position: "relative",
              fontFamily: font.ui,
            }}
          >
            Your voice
            {activeTab === "voice" && (
              <div
                style={{
                  position: "absolute",
                  bottom: -1,
                  left: 0,
                  right: 0,
                  height: 2,
                  background: "#18181b",
                  borderRadius: 1,
                }}
              />
            )}
          </button>
        </div>
      </div>

      {activeTab === "usage" ? (
        <>
          {/* Top 3-Card Bento Grid with Live Data */}
          <div style={{ display: "grid", gridTemplateColumns: "1.1fr 1.2fr 1.5fr", gap: 14 }}>
            {/* Card 1: Words Per Minute */}
            <Card style={{ background: "#ffffff", borderRadius: 14, display: "flex", flexDirection: "column", justifyContent: "space-between" }} pad={22}>
              <div>
                <div style={{ fontSize: 32, fontWeight: 700, color: "#18181b", letterSpacing: "-0.02em", lineHeight: 1 }}>
                  {avgWpm}
                </div>
                <div style={{ fontSize: 11, fontFamily: font.mono, fontWeight: 600, color: theme.textFaint, textTransform: "uppercase", letterSpacing: "0.06em", marginTop: 8 }}>
                  WORDS PER MINUTE <span style={{ opacity: 0.6 }}>ⓘ</span>
                </div>
              </div>
              <ArcGauge wpm={avgWpm} />
            </Card>

            {/* Card 2: Fixes Made by Flow */}
            <Card style={{ background: "#ffffff", borderRadius: 14, display: "flex", flexDirection: "column", justifyContent: "space-between" }} pad={22}>
              <div>
                <div style={{ fontSize: 32, fontWeight: 700, color: "#18181b", letterSpacing: "-0.02em", lineHeight: 1 }}>
                  {totalSessions}
                </div>
                <div style={{ fontSize: 11, fontFamily: font.mono, fontWeight: 600, color: theme.textFaint, textTransform: "uppercase", letterSpacing: "0.06em", marginTop: 8 }}>
                  FIXES MADE BY FLOW
                </div>
              </div>

              <div style={{ borderTop: `1px solid ${theme.border}`, paddingTop: 14, display: "flex", flexDirection: "column", gap: 8 }}>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", fontSize: 13, color: theme.textBody }}>
                  <span>{totalSessions} words formatted</span>
                  <span style={{ color: theme.textFaint, fontSize: 12 }}>ⓘ</span>
                </div>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", fontSize: 13, color: theme.textBody }}>
                  <span>{autoDictCount} auto-learned fixes</span>
                  <span style={{ color: theme.textFaint, fontSize: 12 }}>ⓘ</span>
                </div>
              </div>
            </Card>

            {/* Card 3: Total Words Dictated */}
            <Card style={{ background: "#ffffff", borderRadius: 14, display: "flex", flexDirection: "column", justifyContent: "space-between" }} pad={22}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start" }}>
                <div>
                  <div style={{ fontSize: 32, fontWeight: 700, color: "#18181b", letterSpacing: "-0.02em", lineHeight: 1 }}>
                    {fmtNum(totalWords)}
                  </div>
                  <div style={{ fontSize: 11, fontFamily: font.mono, fontWeight: 600, color: theme.textFaint, textTransform: "uppercase", letterSpacing: "0.06em", marginTop: 8 }}>
                    TOTAL WORDS DICTATED
                  </div>
                </div>

                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: 4,
                    background: "#ecfdf5",
                    color: "#047857",
                    fontSize: 11.5,
                    fontFamily: font.mono,
                    fontWeight: 600,
                    padding: "4px 8px",
                    borderRadius: 6,
                  }}
                >
                  <span>↗</span>
                  <span>100% on-device</span>
                </div>
              </div>

              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-end", marginTop: 14 }}>
                <div>
                  <div style={{ fontSize: 12.5, color: theme.textMuted, display: "flex", alignItems: "center", gap: 6 }}>
                    <span>💻 Desktop</span>
                  </div>
                  <div style={{ fontSize: 13, fontWeight: 600, color: theme.textStrong, marginTop: 2 }}>
                    {fmtNum(totalWords)} {totalWords === 1 ? "word" : "words"}
                  </div>
                </div>

                <div
                  style={{
                    border: `1px solid ${theme.border}`,
                    background: "#f5f5f4",
                    color: theme.textMuted,
                    borderRadius: 8,
                    padding: "6px 12px",
                    fontSize: 11.5,
                    fontFamily: font.mono,
                    fontWeight: 500,
                  }}
                >
                  {stats.words_today} today
                </div>
              </div>
            </Card>
          </div>

          {/* Bottom 2-Card Bento Grid with Live Data */}
          <div style={{ display: "grid", gridTemplateColumns: "1fr 1.15fr", gap: 14 }}>
            {/* Card 4: Real Desktop Usage by Actual App Name */}
            <Card style={{ background: "#ffffff", borderRadius: 14 }} pad={22}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 18 }}>
                <h2 style={{ fontSize: 19, fontWeight: 700, color: "#18181b", margin: 0 }}>
                  Desktop usage
                </h2>
                <span style={{ fontSize: 11, fontFamily: font.mono, fontWeight: 600, color: theme.textFaint }}>
                  TOTAL APPS USED | {appStats.totalAppsCount}
                </span>
              </div>

              <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
                {appStats.hasRealApps ? (
                  appStats.apps.map((app) => (
                    <div key={app.name} style={{ display: "flex", alignItems: "center", gap: 12 }}>
                      <span style={{ fontSize: 15, flex: "0 0 20px" }}>{app.icon}</span>
                      <div style={{ flex: 1, background: "#f5f5f4", borderRadius: 6, height: 26, overflow: "hidden", position: "relative" }}>
                        <div
                          style={{
                            width: `${app.pct}%`,
                            minWidth: 32,
                            height: "100%",
                            background: app.color,
                            borderRadius: 6,
                            display: "flex",
                            alignItems: "center",
                            paddingLeft: 8,
                            color: "#ffffff",
                            fontSize: 11,
                            fontWeight: 600,
                            fontFamily: font.mono,
                            transition: "width 240ms ease",
                          }}
                        >
                          {app.pct}%
                        </div>
                      </div>
                      <span style={{ fontSize: 11, fontFamily: font.mono, fontWeight: 600, color: theme.textMuted, width: 140, textOverflow: "ellipsis", overflow: "hidden", whiteSpace: "nowrap" }}>
                        {app.words} {app.words === 1 ? "WORD" : "WORDS"} • {app.name.toUpperCase()}
                      </span>
                    </div>
                  ))
                ) : (
                  <>
                    <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
                      <span style={{ fontSize: 15, flex: "0 0 20px" }}>💻</span>
                      <div style={{ flex: 1, background: "#f5f5f4", borderRadius: 6, height: 26, overflow: "hidden" }}>
                        <div style={{ width: "0%", height: "100%", background: "#115e59", borderRadius: 6 }} />
                      </div>
                      <span style={{ fontSize: 11, fontFamily: font.mono, fontWeight: 600, color: theme.textFaint, width: 140 }}>
                        VS CODE
                      </span>
                    </div>
                    <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
                      <span style={{ fontSize: 15, flex: "0 0 20px" }}>🌐</span>
                      <div style={{ flex: 1, background: "#f5f5f4", borderRadius: 6, height: 26, overflow: "hidden" }}>
                        <div style={{ width: "0%", height: "100%", background: "#0d9488", borderRadius: 6 }} />
                      </div>
                      <span style={{ fontSize: 11, fontFamily: font.mono, fontWeight: 600, color: theme.textFaint, width: 140 }}>
                        GOOGLE CHROME
                      </span>
                    </div>
                    <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
                      <span style={{ fontSize: 15, flex: "0 0 20px" }}>💬</span>
                      <div style={{ flex: 1, background: "#f5f5f4", borderRadius: 6, height: 26, overflow: "hidden" }}>
                        <div style={{ width: "0%", height: "100%", background: "#14b8a6", borderRadius: 6 }} />
                      </div>
                      <span style={{ fontSize: 11, fontFamily: font.mono, fontWeight: 600, color: theme.textFaint, width: 140 }}>
                        DISCORD / SLACK
                      </span>
                    </div>
                    <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
                      <span style={{ fontSize: 15, flex: "0 0 20px" }}>🎙️</span>
                      <div style={{ flex: 1, background: "#f5f5f4", borderRadius: 6, height: 26, overflow: "hidden" }}>
                        <div style={{ width: "0%", height: "100%", background: "#059669", borderRadius: 6 }} />
                      </div>
                      <span style={{ fontSize: 11, fontFamily: font.mono, fontWeight: 600, color: theme.textFaint, width: 140 }}>
                        SONOR SCRATCHPAD
                      </span>
                    </div>
                  </>
                )}
              </div>
            </Card>

            {/* Card 5: Real Multi-Month Streak & Activity Grid */}
            <Card style={{ background: "#ffffff", borderRadius: 14 }} pad={22}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 14 }}>
                <h2 style={{ fontSize: 19, fontWeight: 700, color: "#18181b", margin: 0 }}>
                  {stats.day_streak} day streak
                </h2>
                <span style={{ fontSize: 11, fontFamily: font.mono, fontWeight: 600, color: theme.textFaint }}>
                  LONGEST STREAK | {longestStreak} {longestStreak === 1 ? "DAY" : "DAYS"}
                </span>
              </div>

              {/* Month Header Pagination */}
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", fontSize: 11, color: theme.textMuted, marginBottom: 8, paddingLeft: 28, paddingRight: 4 }}>
                <span>Apr</span>
                <span>May</span>
                <span>Jun</span>
                <span>Jul</span>
                <span>Aug</span>
              </div>

              <div style={{ display: "flex", gap: 8 }}>
                {/* Day of Week Labels */}
                <div style={{ display: "flex", flexDirection: "column", justifyContent: "space-between", fontSize: 9.5, color: theme.textFaint, paddingBottom: 2 }}>
                  <span>Sun</span>
                  <span>Mon</span>
                  <span>Tue</span>
                  <span>Wed</span>
                  <span>Thu</span>
                  <span>Fri</span>
                </div>

                {/* 16-Week Columns */}
                <div style={{ display: "flex", gap: 4, flex: 1 }}>
                  {gridCols.map((col, cIdx) => (
                    <div key={cIdx} style={{ display: "flex", flexDirection: "column", gap: 4, flex: 1 }}>
                      {col.map((cell) => {
                        let bg = "#f5f5f4";
                        if (cell.level === 1) bg = "#ccfbf1";
                        if (cell.level === 2) bg = "#5eead4";
                        if (cell.level === 3) bg = "#14b8a6";

                        return (
                          <div
                            key={cell.key}
                            title={`${cell.key}: ${cell.count} words`}
                            style={{
                              aspectRatio: "1/1",
                              borderRadius: 3,
                              background: bg,
                              border: cell.isToday ? "1.5px solid #0d9488" : "none",
                              transition: "all 150ms ease",
                            }}
                          />
                        );
                      })}
                    </div>
                  ))}
                </div>
              </div>
            </Card>
          </div>
        </>
      ) : (
        /* "Your voice" Tab View */
        <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 14 }}>
          <Card style={{ background: "#ffffff", borderRadius: 14 }} pad={22}>
            <h2 style={{ fontSize: 19, fontWeight: 700, color: "#18181b", margin: 0 }}>
              Vocabulary Diversity
            </h2>
            <div style={{ fontSize: 36, fontWeight: 700, color: "#115e59", marginTop: 16 }}>
              {fmtCompact(distinctWords)}
            </div>
            <div style={{ fontSize: 12, color: theme.textMuted, marginTop: 4 }}>
              Unique spoken vocabulary terms recognized by Sonor.
            </div>
          </Card>

          <Card style={{ background: "#ffffff", borderRadius: 14 }} pad={22}>
            <h2 style={{ fontSize: 19, fontWeight: 700, color: "#18181b", margin: 0 }}>
              Dictionary Corrections
            </h2>
            <div style={{ fontSize: 36, fontWeight: 700, color: "#059669", marginTop: 16 }}>
              {dictEntries.length}
            </div>
            <div style={{ fontSize: 12, color: theme.textMuted, marginTop: 4 }}>
              Active custom word replacements & mishear mappings.
            </div>
          </Card>
        </div>
      )}
    </div>
  );
}
