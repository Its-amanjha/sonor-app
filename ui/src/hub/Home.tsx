import { useEffect, useState } from "react";
import { font } from "../tokens/values";
import { theme } from "./theme";
import { Card, useStats, PageTitle } from "./ui";
import { Icon } from "./icons";
import { getHistory, type HistoryItem } from "./api";
import { dayKey, dayLabel, fmtCompact, fmtNum, fmtTimeOfDay } from "./format";

type Group = { key: string; label: string; items: HistoryItem[] };

function groupByDay(items: HistoryItem[]): Group[] {
  const now = new Date();
  const groups: Group[] = [];
  const index = new Map<string, Group>();
  for (const it of items) {
    const d = new Date(it.ts_unix * 1000);
    const k = dayKey(d);
    let g = index.get(k);
    if (!g) {
      g = { key: k, label: dayLabel(d, now), items: [] };
      index.set(k, g);
      groups.push(g);
    }
    g.items.push(it);
  }
  return groups;
}

function HistoryRow({ item }: { item: HistoryItem }) {
  const [copied, setCopied] = useState(false);
  const [hovered, setHovered] = useState(false);
  const d = new Date(item.ts_unix * 1000);
  const words = item.text.trim() ? item.text.trim().split(/\s+/).length : 0;

  const copy = () => {
    navigator.clipboard.writeText(item.text);
    setCopied(true);
    setTimeout(() => setCopied(false), 1400);
  };

  return (
    <div
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      style={{
        display: "flex",
        alignItems: "flex-start",
        gap: 16,
        padding: "14px 16px",
        borderRadius: 8,
        borderBottom: `1px solid ${theme.border}`,
        background: hovered ? "#f5f5f4" : "transparent",
        transition: "background 100ms ease",
      }}
    >
      {/* Timestamp */}
      <div
        style={{
          flex: "0 0 68px",
          fontSize: 12,
          color: theme.textFaint,
          fontFamily: font.mono,
          paddingTop: 2,
          letterSpacing: "-0.01em",
        }}
      >
        {fmtTimeOfDay(d)}
      </div>

      {/* Dictated Content */}
      <div style={{ flex: 1, minWidth: 0 }}>
        <div
          style={{
            fontSize: 14.5,
            lineHeight: 1.6,
            color: theme.textStrong,
            wordBreak: "break-word",
            letterSpacing: "-0.01em",
          }}
        >
          {item.text}
        </div>
        <div
          style={{
            display: "flex",
            alignItems: "center",
            gap: 10,
            fontSize: 12,
            color: theme.textMuted,
            marginTop: 6,
            fontFamily: font.mono,
          }}
        >
          <span>
            {words} {words === 1 ? "word" : "words"}
          </span>
          {item.app && <span>• {item.app}</span>}
        </div>
      </div>

      {/* Copy Action */}
      <button
        onClick={copy}
        title="Copy transcript"
        style={{
          border: `1px solid ${copied ? "#10b981" : theme.border}`,
          background: copied ? "rgba(16, 185, 129, 0.1)" : "#ffffff",
          color: copied ? "#059669" : theme.textBody,
          borderRadius: 6,
          padding: "6px 12px",
          cursor: "pointer",
          fontSize: 12,
          fontFamily: font.mono,
          fontWeight: 600,
          transition: "all 120ms ease",
          boxShadow: theme.shadowSoft,
          flex: "0 0 auto",
          marginTop: 2,
        }}
      >
        {copied ? "✓ Copied" : "Copy"}
      </button>
    </div>
  );
}

export function Home() {
  const stats = useStats();
  const [history, setHistory] = useState<HistoryItem[]>([]);
  const [query, setQuery] = useState("");

  useEffect(() => {
    let alive = true;
    const load = () => getHistory().then((h) => alive && setHistory(h));
    load();
    const id = setInterval(load, 8000);

    let un1: (() => void) | undefined;
    let un2: (() => void) | undefined;
    import("@tauri-apps/api/event").then(({ listen }) => {
      listen("voiceflow://dictation/completed", () => load()).then((u) => (un1 = u));
      listen("whimpr://dictation/completed", () => load()).then((u) => (un2 = u));
    }).catch(() => {});

    return () => {
      alive = false;
      clearInterval(id);
      un1?.();
      un2?.();
    };
  }, []);

  const q = query.trim().toLowerCase();
  const filtered = q ? history.filter((h) => h.text.toLowerCase().includes(q)) : history;
  const groups = groupByDay(filtered);

  return (
    <div style={{ maxWidth: 880 }}>
      <PageTitle sub="Transcribed speech activity and history across all your active applications.">
        Dictation History
      </PageTitle>

      {/* Metric Cards */}
      <div style={{ display: "grid", gridTemplateColumns: "repeat(3, 1fr)", gap: 12, marginBottom: 18 }}>
        <div style={{ padding: "14px 18px", background: theme.cardBg, border: `1px solid ${theme.border}`, borderRadius: 10, boxShadow: theme.shadow }}>
          <div style={{ fontSize: 11.5, fontFamily: font.mono, fontWeight: 500, color: theme.textFaint, textTransform: "uppercase", letterSpacing: "0.04em" }}>Total Words</div>
          <div style={{ fontSize: 24, fontWeight: 600, color: theme.textStrong, marginTop: 4, letterSpacing: "-0.02em" }}>{fmtCompact(stats.total_words)}</div>
        </div>
        <div style={{ padding: "14px 18px", background: theme.cardBg, border: `1px solid ${theme.border}`, borderRadius: 10, boxShadow: theme.shadow }}>
          <div style={{ fontSize: 11.5, fontFamily: font.mono, fontWeight: 500, color: theme.textFaint, textTransform: "uppercase", letterSpacing: "0.04em" }}>Average Velocity</div>
          <div style={{ fontSize: 24, fontWeight: 600, color: theme.textStrong, marginTop: 4, letterSpacing: "-0.02em" }}>
            {fmtNum(stats.avg_wpm)} <span style={{ fontSize: 13, fontWeight: 500, color: theme.textFaint }}>WPM</span>
          </div>
        </div>
        <div style={{ padding: "14px 18px", background: theme.cardBg, border: `1px solid ${theme.border}`, borderRadius: 10, boxShadow: theme.shadow }}>
          <div style={{ fontSize: 11.5, fontFamily: font.mono, fontWeight: 500, color: theme.textFaint, textTransform: "uppercase", letterSpacing: "0.04em" }}>Cleaned Sessions</div>
          <div style={{ fontSize: 24, fontWeight: 600, color: theme.textStrong, marginTop: 4, letterSpacing: "-0.02em" }}>{fmtCompact(stats.total_sessions)}</div>
        </div>
      </div>

      {/* Filter Bar */}
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: 10,
          background: theme.cardBg,
          border: `1px solid ${theme.border}`,
          borderRadius: 8,
          padding: "10px 14px",
          marginBottom: 14,
          boxShadow: theme.shadowSoft,
        }}
      >
        <Icon name="search" size={16} style={{ color: theme.textFaint }} />
        <input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Filter transcribed text..."
          style={{
            border: "none",
            outline: "none",
            background: "transparent",
            fontFamily: font.ui,
            fontSize: 14,
            color: theme.textStrong,
            width: "100%",
          }}
        />
      </div>

      {/* History List */}
      <Card pad={0} style={{ overflow: "hidden" }}>
        {history.length === 0 ? (
          <div style={{ padding: "48px 24px", textAlign: "center", color: theme.textMuted, fontSize: 14, lineHeight: 1.6 }}>
            Hold your Push-to-Talk key anywhere to speak. Your transcriptions will appear here.
          </div>
        ) : filtered.length === 0 ? (
          <div style={{ padding: "40px 24px", textAlign: "center", color: theme.textFaint, fontSize: 14 }}>
            No dictations match "{query}".
          </div>
        ) : (
          <div style={{ padding: "6px 8px" }}>
            {groups.map((g) => (
              <div key={g.key} style={{ marginTop: 10 }}>
                <div
                  style={{
                    fontSize: 11,
                    fontWeight: 600,
                    fontFamily: font.mono,
                    letterSpacing: "0.06em",
                    textTransform: "uppercase",
                    color: theme.textFaint,
                    padding: "6px 12px",
                  }}
                >
                  {g.label}
                </div>
                {g.items.map((it, i) => (
                  <HistoryRow key={`${it.ts_unix}-${i}`} item={it} />
                ))}
              </div>
            ))}
          </div>
        )}
      </Card>
    </div>
  );
}
