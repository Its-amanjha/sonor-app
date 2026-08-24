import { useEffect, useRef, useState, type ChangeEvent } from "react";
import { font } from "../tokens/values";
import { theme } from "./theme";
import { Button, Card, PageTitle } from "./ui";
import { startDictation, stopDictation } from "./api";
import { listen } from "@tauri-apps/api/event";

type DictPayload = { text: string; duration_secs: number };
type BarPayload = { state: string };

export function Scratchpad() {
  const [content, setContent] = useState("");
  const [copied, setCopied] = useState(false);
  const [fontSize, setFontSize] = useState<"md" | "lg">("md");
  const [recordingState, setRecordingState] = useState<"idle" | "recording" | "transcribing">("idle");
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);

  useEffect(() => {
    let un1: (() => void) | undefined;
    let un2: (() => void) | undefined;
    let un3: (() => void) | undefined;
    let un4: (() => void) | undefined;
    const handledIds = new Set<string | number>();

    const handleDict = (p: DictPayload & { id?: number }) => {
      if (!p.text || !p.text.trim()) return;
      const key = p.id ?? p.text.trim();
      if (handledIds.has(key)) return;
      handledIds.add(key);
      if (handledIds.size > 200) handledIds.clear();

      const textToInsert = p.text.trim();

      setContent((prev) => {
        const textarea = textareaRef.current;
        if (textarea && document.activeElement === textarea) {
          const start = textarea.selectionStart ?? prev.length;
          const end = textarea.selectionEnd ?? prev.length;
          const before = prev.slice(0, start);
          const after = prev.slice(end);
          const sepBefore = before.length > 0 && !before.endsWith(" ") && !before.endsWith("\n") ? " " : "";
          const sepAfter = after.length > 0 && !after.startsWith(" ") && !after.startsWith("\n") ? " " : "";
          const next = `${before}${sepBefore}${textToInsert}${sepAfter}${after}`;
          
          setTimeout(() => {
            if (textareaRef.current) {
              const newPos = start + sepBefore.length + textToInsert.length;
              textareaRef.current.setSelectionRange(newPos, newPos);
              textareaRef.current.focus();
            }
          }, 10);
          return next;
        } else {
          const trimmed = prev.trim();
          return trimmed ? `${trimmed}\n\n${textToInsert}` : textToInsert;
        }
      });
    };

    const handleState = (payload: BarPayload) => {
      if (payload.state === "recording") setRecordingState("recording");
      else if (payload.state === "transcribing" || payload.state === "cleaning") setRecordingState("transcribing");
      else setRecordingState("idle");
    };

    listen<DictPayload & { id?: number }>("sonor://dictation/completed", (e) => handleDict(e.payload)).then((u) => (un1 = u)).catch(() => {});
    listen<DictPayload & { id?: number }>("voiceflow://dictation/completed", (e) => handleDict(e.payload)).then((u) => (un2 = u)).catch(() => {});
    listen<BarPayload>("voiceflow://flowbar/state", (e) => handleState(e.payload)).then((u) => (un3 = u)).catch(() => {});
    listen<BarPayload>("whimpr://flowbar/state", (e) => handleState(e.payload)).then((u) => (un4 = u)).catch(() => {});

    return () => {
      un1?.();
      un2?.();
      un3?.();
      un4?.();
    };
  }, []);

  const words = content.trim() ? content.trim().split(/\s+/).length : 0;
  const chars = content.length;
  const readTimeSecs = Math.max(1, Math.round((words / 200) * 60));

  const handleCopy = () => {
    if (!content) return;
    navigator.clipboard.writeText(content);
    setCopied(true);
    setTimeout(() => setCopied(false), 1400);
  };

  const handleClear = () => {
    setContent("");
    textareaRef.current?.focus();
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16, height: "calc(100vh - 80px)", maxWidth: 880 }}>
      <PageTitle
        sub="A distraction-free notepad to speak, draft long-form thoughts, and shape text before copying elsewhere."
        action={
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => setFontSize(fontSize === "md" ? "lg" : "md")}
            >
              {fontSize === "md" ? "Large Text" : "Standard Text"}
            </Button>
            <Button variant="ghost" size="sm" onClick={handleClear} disabled={!content}>
              Clear
            </Button>
            <Button variant="dark" size="sm" onClick={handleCopy} disabled={!content}>
              {copied ? "✓ Copied" : "Copy All"}
            </Button>
          </div>
        }
      >
        Scratchpad
      </PageTitle>

      <Card
        pad={0}
        style={{
          flex: 1,
          display: "flex",
          flexDirection: "column",
          overflow: "hidden",
          background: "#ffffff",
          borderRadius: 12,
        }}
      >
        {/* Helper Banner & In-App Microphone Trigger */}
        <div
          style={{
            padding: "8px 18px",
            background: recordingState === "recording" ? "#ecfdf5" : "#fbfbfa",
            borderBottom: `1px solid ${recordingState === "recording" ? "#a7f3d0" : theme.border}`,
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            fontSize: 12,
            color: theme.textMuted,
            transition: "all 150ms ease",
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <span style={{ fontSize: 14 }}>{recordingState === "recording" ? "🔴" : "🎙️"}</span>
            <span style={{ color: recordingState === "recording" ? "#065f46" : theme.textBody, fontWeight: recordingState === "recording" ? 600 : 400 }}>
              {recordingState === "recording"
                ? "Listening to your voice... release Ctrl + Alt to insert."
                : recordingState === "transcribing"
                ? "Transcribing and formatting text..."
                : (
                  <>
                    Hold <kbd style={{ background: "#ffffff", border: `1px solid ${theme.border}`, padding: "1px 5px", borderRadius: 4, fontFamily: font.mono, fontWeight: 600, color: "#18181b" }}>Ctrl + Alt</kbd> (or <kbd style={{ background: "#ffffff", border: `1px solid ${theme.border}`, padding: "1px 5px", borderRadius: 4, fontFamily: font.mono, fontWeight: 600, color: "#18181b" }}>F8</kbd>) anywhere to speak.
                  </>
                )}
            </span>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            {/* Interactive Hold-to-Talk Button */}
            <button
              onMouseDown={() => void startDictation()}
              onMouseUp={() => void stopDictation()}
              onTouchStart={() => void startDictation()}
              onTouchEnd={() => void stopDictation()}
              style={{
                background: recordingState === "recording" ? "#059669" : "#18181b",
                color: "#ffffff",
                border: "none",
                borderRadius: 6,
                padding: "4px 10px",
                fontSize: 11,
                fontFamily: font.mono,
                fontWeight: 600,
                cursor: "pointer",
                display: "flex",
                alignItems: "center",
                gap: 5,
                boxShadow: theme.shadowSoft,
                userSelect: "none",
              }}
            >
              <span style={{ fontSize: 10 }}>●</span>
              {recordingState === "recording" ? "Release to Finish" : "Hold to Talk"}
            </button>

            <span style={{ fontSize: 11, fontFamily: font.mono, color: "#059669", fontWeight: 500 }}>
              Live Stream Active
            </span>
          </div>
        </div>

        {/* Main Textarea */}
        <textarea
          ref={textareaRef}
          value={content}
          onChange={(e: ChangeEvent<HTMLTextAreaElement>) => setContent(e.target.value)}
          placeholder="Start speaking by holding Ctrl + Alt, or click 'Hold to Talk' above..."
          autoFocus
          style={{
            flex: 1,
            width: "100%",
            padding: "20px 22px",
            border: "none",
            outline: "none",
            resize: "none",
            fontFamily: font.ui,
            fontSize: fontSize === "lg" ? 17 : 14.5,
            lineHeight: 1.7,
            color: "#18181b",
            background: "transparent",
            boxSizing: "border-box",
          }}
        />

        {/* Footer Meta Bar */}
        <div
          style={{
            padding: "10px 18px",
            borderTop: `1px solid ${theme.border}`,
            background: "#fafaf9",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            fontSize: 11.5,
            fontFamily: font.mono,
            color: theme.textMuted,
          }}
        >
          <div style={{ display: "flex", gap: 16 }}>
            <span>
              <strong style={{ color: theme.textStrong }}>{words}</strong> {words === 1 ? "word" : "words"}
            </span>
            <span>
              <strong style={{ color: theme.textStrong }}>{chars}</strong> chars
            </span>
            <span>
              ~<strong style={{ color: theme.textStrong }}>{readTimeSecs}</strong>s read time
            </span>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 6, color: "#059669" }}>
            <div style={{ width: 6, height: 6, borderRadius: "50%", background: "#10b981" }} />
            <span>Ready for Voice</span>
          </div>
        </div>
      </Card>
    </div>
  );
}
