import { useEffect, useState, type ChangeEvent } from "react";
import { font } from "../tokens/values";
import { theme } from "./theme";
import { Icon } from "./icons";
import { Button, Card, PageTitle } from "./ui";
import {
  getPrompts,
  savePrompt,
  deletePrompt,
  setActivePrompt,
  testLlmTransform,
  type PromptPreset,
  type PromptStore,
  DEFAULT_PROMPT_STORE,
} from "./api";

export function Prompts() {
  const [store, setStore] = useState<PromptStore>(DEFAULT_PROMPT_STORE);
  const [isAdding, setIsAdding] = useState(false);
  const [editingPreset, setEditingPreset] = useState<PromptPreset | null>(null);
  const [nameInput, setNameInput] = useState("");
  const [descInput, setDescInput] = useState("");
  const [promptInput, setPromptInput] = useState("");

  const [testText, setTestText] = useState(
    "Basically um I wanted to see if we can sync tomorrow at 3pm regarding the release roadmap."
  );
  const [testResult, setTestResult] = useState("");
  const [testing, setTesting] = useState(false);
  const [testError, setTestError] = useState("");

  const refresh = () => {
    getPrompts().then(setStore);
  };

  useEffect(() => {
    refresh();
  }, []);

  const handleSelectActive = async (id: string) => {
    await setActivePrompt(id);
    refresh();
  };

  const openAdd = () => {
    setIsAdding(true);
    setEditingPreset(null);
    setNameInput("");
    setDescInput("");
    setPromptInput("");
  };

  const openEdit = (p: PromptPreset) => {
    setEditingPreset(p);
    setIsAdding(false);
    setNameInput(p.name);
    setDescInput(p.description);
    setPromptInput(p.system_prompt);
  };

  const cancelForm = () => {
    setIsAdding(false);
    setEditingPreset(null);
    setNameInput("");
    setDescInput("");
    setPromptInput("");
  };

  const handleSave = async () => {
    if (!nameInput.trim() || !promptInput.trim()) return;
    const preset: PromptPreset = editingPreset
      ? {
          ...editingPreset,
          name: nameInput.trim(),
          description: descInput.trim(),
          system_prompt: promptInput.trim(),
        }
      : {
          id: `prompt_${Date.now()}`,
          name: nameInput.trim(),
          description: descInput.trim(),
          system_prompt: promptInput.trim(),
          category: "transform",
          is_builtin: false,
        };
    await savePrompt(preset);
    cancelForm();
    refresh();
  };

  const handleDelete = async (id: string) => {
    await deletePrompt(id);
    refresh();
  };

  const handleRunTest = async () => {
    if (!testText.trim()) return;
    setTesting(true);
    setTestError("");
    setTestResult("");
    const activePreset = store.presets.find((p) => p.id === store.active_prompt_id) || store.presets[0];
    try {
      const res = await testLlmTransform(activePreset.system_prompt, testText);
      setTestResult(res);
    } catch (err: unknown) {
      setTestError(err instanceof Error ? err.message : String(err));
    } finally {
      setTesting(false);
    }
  };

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

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 20, maxWidth: 880 }}>
      <PageTitle
        sub="Formatting instructions used by the model to transform speech into structured, polished text."
        action={
          !isAdding && !editingPreset && (
            <Button variant="dark" size="md" onClick={openAdd}>
              <Icon name="plus" size={15} />
              New Mode
            </Button>
          )
        }
      >
        Cleanup & Formatting Modes
      </PageTitle>

      {/* Add / Edit Form */}
      {(isAdding || editingPreset) && (
        <Card style={{ background: "#ffffff" }} pad={24}>
          <div style={{ fontSize: 15, fontWeight: 600, color: theme.textStrong, marginBottom: 16 }}>
            {editingPreset ? "Edit Cleanup Mode" : "New Cleanup Mode"}
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
            <div>
              <label style={{ fontSize: 12, fontWeight: 500, color: theme.textMuted, display: "block", marginBottom: 6 }}>
                Mode Name
              </label>
              <input
                autoFocus
                value={nameInput}
                onChange={(e: ChangeEvent<HTMLInputElement>) => setNameInput(e.target.value)}
                placeholder="e.g. Concise Bullet Points"
                style={inputStyle}
              />
            </div>

            <div>
              <label style={{ fontSize: 12, fontWeight: 500, color: theme.textMuted, display: "block", marginBottom: 6 }}>
                Description
              </label>
              <input
                value={descInput}
                onChange={(e: ChangeEvent<HTMLInputElement>) => setDescInput(e.target.value)}
                placeholder="Brief summary of how this mode formats text."
                style={inputStyle}
              />
            </div>

            <div>
              <label style={{ fontSize: 12, fontWeight: 500, color: theme.textMuted, display: "block", marginBottom: 6 }}>
                System Instruction Prompt
              </label>
              <textarea
                value={promptInput}
                onChange={(e: ChangeEvent<HTMLTextAreaElement>) => setPromptInput(e.target.value)}
                placeholder="You are an editor. Rewrite the transcript into..."
                rows={3}
                style={{
                  ...inputStyle,
                  resize: "vertical",
                  fontFamily: font.mono,
                  fontSize: 12.5,
                }}
              />
            </div>

            <div style={{ display: "flex", justifyContent: "flex-end", gap: 10, marginTop: 4 }}>
              <Button variant="ghost" size="md" onClick={cancelForm}>
                Cancel
              </Button>
              <Button variant="accent" size="md" onClick={handleSave}>
                Save Mode
              </Button>
            </div>
          </div>
        </Card>
      )}

      {/* Preset List with Generous Rows */}
      <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
        {store.presets.map((p) => {
          const isActive = p.id === store.active_prompt_id;
          return (
            <div
              key={p.id}
              onClick={() => handleSelectActive(p.id)}
              style={{
                background: isActive ? "#f0fdf4" : theme.cardBg,
                border: `1px solid ${isActive ? "#10b981" : theme.border}`,
                borderRadius: 10,
                padding: "16px 18px",
                cursor: "pointer",
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                gap: 16,
                boxShadow: theme.shadow,
                transition: "all 120ms ease",
              }}
            >
              <div style={{ flex: 1, minWidth: 0 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                  <div
                    style={{
                      width: 16,
                      height: 16,
                      borderRadius: "50%",
                      border: `1.5px solid ${isActive ? "#10b981" : "#a1a1aa"}`,
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "center",
                      background: "#ffffff",
                      flexShrink: 0,
                    }}
                  >
                    {isActive && <div style={{ width: 8, height: 8, borderRadius: "50%", background: "#10b981" }} />}
                  </div>
                  <span style={{ fontSize: 14.5, fontWeight: 600, color: theme.textStrong }}>{p.name}</span>
                  {p.is_builtin && (
                    <span style={{ fontSize: 10.5, fontFamily: font.mono, fontWeight: 500, color: theme.textFaint, background: "#f5f5f4", padding: "2px 6px", borderRadius: 4 }}>
                      BUILT-IN
                    </span>
                  )}
                </div>
                <div style={{ fontSize: 13, lineHeight: 1.5, color: theme.textMuted, marginTop: 4, marginLeft: 26 }}>
                  {p.description}
                </div>
              </div>

              {!p.is_builtin && (
                <div style={{ display: "flex", gap: 8, alignItems: "center" }} onClick={(e) => e.stopPropagation()}>
                  <Button variant="ghost" size="sm" onClick={() => openEdit(p)}>
                    Edit
                  </Button>
                  <button
                    onClick={() => handleDelete(p.id)}
                    style={{
                      border: "none",
                      background: "transparent",
                      color: "#dc2626",
                      cursor: "pointer",
                      fontSize: 12,
                      padding: "6px 8px",
                      fontFamily: font.mono,
                      fontWeight: 500,
                    }}
                  >
                    Delete
                  </button>
                </div>
              )}
            </div>
          );
        })}
      </div>

      {/* Model Sandbox */}
      <Card style={{ marginTop: 4 }} pad={20}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 12 }}>
          <div style={{ fontSize: 14, fontWeight: 600, color: theme.textStrong }}>
            Live Inference Test
          </div>
          <Button variant="dark" size="sm" onClick={handleRunTest} disabled={testing}>
            {testing ? "Running..." : "Test Active Mode"}
          </Button>
        </div>

        <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 14 }}>
          <div>
            <div style={{ fontSize: 11.5, color: theme.textFaint, fontFamily: font.mono, fontWeight: 500, marginBottom: 6 }}>INPUT SPEECH</div>
            <textarea
              value={testText}
              onChange={(e: ChangeEvent<HTMLTextAreaElement>) => setTestText(e.target.value)}
              rows={3}
              style={inputStyle}
            />
          </div>
          <div>
            <div style={{ fontSize: 11.5, color: theme.textFaint, fontFamily: font.mono, fontWeight: 500, marginBottom: 6 }}>OUTPUT RESULT</div>
            <div
              style={{
                minHeight: 76,
                padding: "10px 12px",
                borderRadius: 8,
                background: "#f5f5f4",
                border: `1px solid ${theme.border}`,
                color: testResult ? theme.textStrong : theme.textMuted,
                fontSize: 13,
                lineHeight: 1.5,
              }}
            >
              {testing && <span style={{ color: "#059669" }}>Running local inference...</span>}
              {testError && <span style={{ color: "#dc2626" }}>{testError}</span>}
              {!testing && !testError && (testResult || "Result will appear here.")}
            </div>
          </div>
        </div>
      </Card>
    </div>
  );
}
