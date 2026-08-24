import { useEffect, useMemo, useState, type ChangeEvent } from "react";
import { font } from "../tokens/values";
import { theme } from "./theme";
import { Icon } from "./icons";
import { Button, Card, PageTitle } from "./ui";
import { getSnippets, saveSnippet, deleteSnippet, type Snippet } from "./api";

export function Snippets() {
  const [snippets, setSnippets] = useState<Snippet[]>([]);
  const [search, setSearch] = useState("");
  const [isAdding, setIsAdding] = useState(false);
  const [editingSnippet, setEditingSnippet] = useState<Snippet | null>(null);
  const [triggerInput, setTriggerInput] = useState("");
  const [expansionInput, setExpansionInput] = useState("");

  const refresh = () => {
    getSnippets().then(setSnippets);
  };

  useEffect(() => {
    refresh();
  }, []);

  const openAdd = () => {
    setIsAdding(true);
    setEditingSnippet(null);
    setTriggerInput("");
    setExpansionInput("");
  };

  const openEdit = (s: Snippet) => {
    setEditingSnippet(s);
    setIsAdding(false);
    setTriggerInput(s.trigger);
    setExpansionInput(s.expansion);
  };

  const cancelForm = () => {
    setIsAdding(false);
    setEditingSnippet(null);
    setTriggerInput("");
    setExpansionInput("");
  };

  const handleSave = async () => {
    if (!triggerInput.trim() || !expansionInput.trim()) return;
    const snippet: Snippet = editingSnippet
      ? {
          ...editingSnippet,
          trigger: triggerInput.trim(),
          expansion: expansionInput.trim(),
        }
      : {
          id: `snip_${Date.now()}`,
          trigger: triggerInput.trim(),
          expansion: expansionInput.trim(),
          enabled: true,
          created_at: Date.now(),
        };
    await saveSnippet(snippet);
    cancelForm();
    refresh();
  };

  const handleDelete = async (id: string) => {
    await deleteSnippet(id);
    refresh();
  };

  const handleToggle = async (s: Snippet) => {
    const updated = { ...s, enabled: !s.enabled };
    await saveSnippet(updated);
    refresh();
  };

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return snippets;
    return snippets.filter(
      (s) =>
        s.trigger.toLowerCase().includes(q) ||
        s.expansion.toLowerCase().includes(q)
    );
  }, [snippets, search]);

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
        sub="Speak trigger phrases to expand them into links, addresses, email signatures, or templates."
        action={
          !isAdding && !editingSnippet && (
            <Button variant="dark" size="md" onClick={openAdd}>
              <Icon name="plus" size={15} />
              New Shortcut
            </Button>
          )
        }
      >
        Voice Shortcuts & Snippets
      </PageTitle>

      {/* Add / Edit Form */}
      {(isAdding || editingSnippet) && (
        <Card style={{ background: "#ffffff" }} pad={24}>
          <div style={{ fontSize: 15, fontWeight: 600, color: theme.textStrong, marginBottom: 16 }}>
            {editingSnippet ? "Edit Voice Shortcut" : "New Voice Shortcut"}
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
            <div>
              <label style={{ fontSize: 12, fontWeight: 500, color: theme.textMuted, display: "block", marginBottom: 6 }}>
                Spoken Trigger Phrase
              </label>
              <input
                autoFocus
                value={triggerInput}
                onChange={(e: ChangeEvent<HTMLInputElement>) => setTriggerInput(e.target.value)}
                placeholder="e.g. 'my meeting link' or 'send my cal'"
                style={inputStyle}
              />
            </div>

            <div>
              <label style={{ fontSize: 12, fontWeight: 500, color: theme.textMuted, display: "block", marginBottom: 6 }}>
                Expanded Output Text
              </label>
              <textarea
                value={expansionInput}
                onChange={(e: ChangeEvent<HTMLTextAreaElement>) => setExpansionInput(e.target.value)}
                placeholder="Paste the full link, email signature, or multi-line template..."
                rows={3}
                style={{
                  ...inputStyle,
                  resize: "vertical",
                }}
              />
            </div>

            <div style={{ display: "flex", justifyContent: "flex-end", gap: 10, marginTop: 4 }}>
              <Button variant="ghost" size="md" onClick={cancelForm}>
                Cancel
              </Button>
              <Button variant="accent" size="md" onClick={handleSave}>
                Save Shortcut
              </Button>
            </div>
          </div>
        </Card>
      )}

      {/* Search Bar */}
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: 10,
          background: theme.cardBg,
          border: `1px solid ${theme.border}`,
          borderRadius: 8,
          padding: "10px 14px",
          boxShadow: theme.shadowSoft,
        }}
      >
        <Icon name="search" size={16} style={{ color: theme.textFaint }} />
        <input
          value={search}
          onChange={(e: ChangeEvent<HTMLInputElement>) => setSearch(e.target.value)}
          placeholder="Filter voice triggers or expansions..."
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

      {/* Snippet List with Generous Rows */}
      <Card pad={0} style={{ overflow: "hidden" }}>
        {filtered.length === 0 ? (
          <div style={{ padding: "48px 24px", textAlign: "center", color: theme.textFaint, fontSize: 14 }}>
            {search ? "No shortcuts match your search." : "Click 'New Shortcut' to add your first voice shortcut."}
          </div>
        ) : (
          filtered.map((s, idx) => (
            <div
              key={s.id}
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                padding: "16px 20px",
                borderBottom: idx === filtered.length - 1 ? "none" : `1px solid ${theme.border}`,
                background: idx % 2 === 0 ? "transparent" : "#fafaf9",
                transition: "background 100ms ease",
              }}
            >
              <div style={{ flex: 1, minWidth: 0, paddingRight: 20 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                  <span
                    style={{
                      fontFamily: font.mono,
                      fontSize: 13,
                      fontWeight: 600,
                      color: s.enabled ? "#059669" : theme.textMuted,
                      background: s.enabled ? "#f0fdf4" : "#f5f5f4",
                      border: `1px solid ${s.enabled ? "rgba(16,185,129,0.25)" : theme.border}`,
                      padding: "3px 8px",
                      borderRadius: 5,
                    }}
                  >
                    "{s.trigger}"
                  </span>
                  <span style={{ fontSize: 12, color: theme.textFaint }}>→</span>
                </div>
                <div
                  style={{
                    fontSize: 13.5,
                    lineHeight: 1.5,
                    color: s.enabled ? theme.textBody : theme.textFaint,
                    marginTop: 8,
                    whiteSpace: "pre-wrap",
                    wordBreak: "break-word",
                    maxHeight: 52,
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                  }}
                >
                  {s.expansion}
                </div>
              </div>

              <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                <button
                  onClick={() => handleToggle(s)}
                  style={{
                    border: `1px solid ${s.enabled ? "rgba(16,185,129,0.3)" : theme.border}`,
                    background: s.enabled ? "#f0fdf4" : "#f5f5f4",
                    color: s.enabled ? "#059669" : theme.textMuted,
                    cursor: "pointer",
                    padding: "5px 10px",
                    borderRadius: 6,
                    fontSize: 11.5,
                    fontFamily: font.mono,
                    fontWeight: 600,
                    transition: "all 100ms ease",
                  }}
                >
                  {s.enabled ? "ACTIVE" : "PAUSED"}
                </button>

                <Button variant="ghost" size="sm" onClick={() => openEdit(s)}>
                  Edit
                </Button>
                <button
                  onClick={() => handleDelete(s.id)}
                  title="Delete shortcut"
                  style={{
                    border: "none",
                    background: "transparent",
                    color: "#dc2626",
                    cursor: "pointer",
                    padding: "6px",
                    borderRadius: 4,
                    display: "flex",
                    alignItems: "center",
                  }}
                >
                  <Icon name="close" size={15} />
                </button>
              </div>
            </div>
          ))
        )}
      </Card>
    </div>
  );
}
