import { useEffect, useState } from "react";
import { font, palette } from "../tokens/values";
import { theme } from "./theme";
import { Button, Card, Badge, PageTitle } from "./ui";
import { Icon } from "./icons";
import {
  addDictionaryEntry,
  getDictionary,
  removeDictionaryEntry,
  type DictEntry,
} from "./api";

function AddForm({ onDone }: { onDone: () => void }) {
  const [correct, setCorrect] = useState("");
  const [heard, setHeard] = useState("");
  const inputStyle = {
    width: "100%",
    background: "#ffffff",
    border: `1px solid ${theme.border}`,
    borderRadius: 8,
    padding: "10px 12px",
    color: theme.textStrong,
    fontFamily: font.ui,
    fontSize: 13.5,
    outline: "none",
    boxSizing: "border-box" as const,
  };

  const submit = async () => {
    const word = correct.trim();
    if (!word) return;
    const mishears = heard
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    await addDictionaryEntry(word, mishears);
    onDone();
  };

  return (
    <Card style={{ marginBottom: 18, background: "#ffffff" }} pad={24}>
      <div style={{ fontSize: 15, fontWeight: 600, color: theme.textStrong, marginBottom: 14 }}>
        Add Vocabulary Word
      </div>
      <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
        <div>
          <label style={{ fontSize: 12, fontWeight: 500, color: theme.textMuted, display: "block", marginBottom: 6 }}>
            Target Spelled Word
          </label>
          <input
            autoFocus
            value={correct}
            onChange={(e) => setCorrect(e.target.value)}
            placeholder="e.g. VoiceFlow or Kubernetes"
            style={inputStyle}
            onKeyDown={(e) => {
              if (e.key === "Enter") void submit();
            }}
          />
        </div>
        <div>
          <label style={{ fontSize: 12, fontWeight: 500, color: theme.textMuted, display: "block", marginBottom: 6 }}>
            Phonetic / Misheard Variants <span style={{ color: theme.textFaint }}>(optional, comma-separated)</span>
          </label>
          <input
            value={heard}
            onChange={(e) => setHeard(e.target.value)}
            placeholder="e.g. voice flow, boys flow, kubenetes"
            style={inputStyle}
            onKeyDown={(e) => {
              if (e.key === "Enter") void submit();
            }}
          />
        </div>
      </div>
      <div style={{ display: "flex", gap: 10, marginTop: 14, justifyContent: "flex-end" }}>
        <Button variant="ghost" size="md" onClick={onDone}>
          Cancel
        </Button>
        <Button variant="accent" size="md" onClick={() => void submit()}>
          Save Word
        </Button>
      </div>
    </Card>
  );
}

function EntryRow({ entry, onRemove }: { entry: DictEntry; onRemove: () => void }) {
  const [hover, setHover] = useState(false);
  return (
    <div
      onMouseEnter={() => setHover(true)}
      onMouseLeave={() => setHover(false)}
      style={{
        display: "flex",
        alignItems: "center",
        justifyContent: "space-between",
        gap: 16,
        padding: "14px 18px",
        borderRadius: 8,
        borderBottom: `1px solid ${theme.border}`,
        background: hover ? "#f5f5f4" : "transparent",
        transition: "background 100ms ease",
      }}
    >
      <div style={{ minWidth: 0, display: "flex", alignItems: "center", gap: 12 }}>
        <span style={{ fontSize: 14.5, fontWeight: 600, color: theme.textStrong }}>{entry.correct}</span>
        {entry.auto && (
          <Badge variant="accent">AUTO-LEARNED</Badge>
        )}
        {entry.mishears.length > 0 && (
          <span style={{ fontSize: 13, color: theme.textMuted, fontFamily: font.mono }}>
            → heard as {entry.mishears.join(", ")}
          </span>
        )}
      </div>
      <button
        onClick={onRemove}
        title="Remove"
        style={{
          border: "none",
          background: "transparent",
          color: palette.error,
          cursor: "pointer",
          borderRadius: 4,
          padding: 6,
          opacity: hover ? 1 : 0,
          transition: "opacity 100ms ease",
          display: "flex",
          alignItems: "center",
        }}
      >
        <Icon name="close" size={15} />
      </button>
    </div>
  );
}

export function DictionaryPane() {
  const [entries, setEntries] = useState<DictEntry[]>([]);
  const [query, setQuery] = useState("");
  const [adding, setAdding] = useState(false);

  const load = () => getDictionary().then(setEntries);
  useEffect(() => {
    void load();
  }, []);

  const remove = async (correct: string) => {
    await removeDictionaryEntry(correct);
    await load();
  };

  const q = query.trim().toLowerCase();
  const filtered = q ? entries.filter((e) => e.correct.toLowerCase().includes(q)) : entries;

  return (
    <div style={{ maxWidth: 880 }}>
      <PageTitle
        sub="Teach Sonor proper nouns, names, and industry jargon it should always transcribe accurately."
        action={
          <Button variant="dark" size="md" onClick={() => setAdding((a) => !a)}>
            <Icon name="plus" size={15} />
            Add Word
          </Button>
        }
      >
        Custom Vocabulary
      </PageTitle>

      {/* Search */}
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
          placeholder="Filter vocabulary words..."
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

      {adding && (
        <AddForm
          onDone={() => {
            setAdding(false);
            void load();
          }}
        />
      )}

      <Card pad={0} style={{ overflow: "hidden" }}>
        {filtered.length === 0 ? (
          <div style={{ padding: "48px 24px", textAlign: "center", color: theme.textFaint, fontSize: 14 }}>
            {entries.length === 0
              ? "No words in dictionary yet. Sonor will auto-learn words you correct."
              : `No words match "${query}".`}
          </div>
        ) : (
          <div style={{ padding: "6px 8px" }}>
            {filtered.map((e) => (
              <EntryRow key={e.correct} entry={e} onRemove={() => void remove(e.correct)} />
            ))}
          </div>
        )}
      </Card>
    </div>
  );
}
