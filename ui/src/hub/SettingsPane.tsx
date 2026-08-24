import { useState } from "react";
import { theme } from "./theme";
import { Button, Card, Segmented, PageTitle } from "./ui";
import { setApiKey, type Settings, type Status } from "./api";

export function SettingsPane({
  settings,
  onChange,
  status,
  refresh,
}: {
  settings: Settings;
  onChange: (s: Settings) => void;
  status: Status;
  refresh: () => void;
}) {
  const [openAiKey, setOpenAiKey] = useState("");
  const [anthropicKey, setAnthropicKey] = useState("");
  const [savedKey, setSavedKey] = useState<string | null>(null);

  const saveKey = async (provider: "openai" | "anthropic", key: string) => {
    if (!key.trim()) return;
    await setApiKey(provider, key.trim());
    setSavedKey(provider);
    setTimeout(() => setSavedKey(null), 2000);
    refresh();
  };

  const inputStyle = {
    width: "100%",
    background: "#ffffff",
    border: `1px solid ${theme.border}`,
    borderRadius: 6,
    padding: "8px 10px",
    color: theme.textStrong,
    fontSize: 13,
    outline: "none",
    boxSizing: "border-box" as const,
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16, maxWidth: 860 }}>
      <PageTitle sub="Configure speech cleanup engine, models, API keys, and audio feedback.">
        Settings
      </PageTitle>

      {/* Engine Mode */}
      <Card style={{ background: "#ffffff" }}>
        <div style={{ fontSize: 13.5, fontWeight: 600, color: theme.textStrong, marginBottom: 12 }}>
          Speech Cleanup Engine
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
            <div>
              <div style={{ fontSize: 13, color: theme.textStrong }}>Cleanup Provider</div>
              <div style={{ fontSize: 12, color: theme.textMuted, marginTop: 2 }}>
                Select whether speech is cleaned locally or via fast cloud LLM.
              </div>
            </div>

            <Segmented
              options={[
                { value: "local", label: "Local Model" },
                { value: "open_ai", label: "OpenAI / Groq" },
                { value: "anthropic", label: "Claude" },
                { value: "raw", label: "Raw Whisper" },
              ]}
              value={settings.cleanup_mode}
              onChange={(v) => onChange({ ...settings, cleanup_mode: v })}
            />
          </div>

          <div style={{ borderTop: `1px solid ${theme.border}`, paddingTop: 14, display: "flex", alignItems: "center", justifyContent: "space-between" }}>
            <div>
              <div style={{ fontSize: 13, color: theme.textStrong }}>Cleanup Intensity</div>
              <div style={{ fontSize: 12, color: theme.textMuted, marginTop: 2 }}>
                How aggressively stuttering and filler words ('um', 'like') are removed.
              </div>
            </div>

            <Segmented
              options={[
                { value: "none", label: "Off" },
                { value: "light", label: "Light" },
                { value: "medium", label: "Balanced" },
                { value: "high", label: "High" },
              ]}
              value={settings.cleanup_level}
              onChange={(v) => onChange({ ...settings, cleanup_level: v })}
            />
          </div>
        </div>
      </Card>

      {/* API Keys */}
      <Card style={{ background: "#ffffff" }}>
        <div style={{ fontSize: 13.5, fontWeight: 600, color: theme.textStrong, marginBottom: 12 }}>
          Cloud Engine API Keys
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <div>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 4 }}>
              <label style={{ fontSize: 12, color: theme.textStrong, fontWeight: 500 }}>
                OpenAI / OpenRouter API Key
              </label>
              {status.has_openai_key && (
                <span style={{ fontSize: 11, color: "#059669", fontWeight: 500 }}>✓ Key Saved in Secure Vault</span>
              )}
            </div>
            <div style={{ display: "flex", gap: 8 }}>
              <input
                type="password"
                value={openAiKey}
                onChange={(e) => setOpenAiKey(e.target.value)}
                placeholder={status.has_openai_key ? "••••••••••••••••" : "sk-..."}
                style={inputStyle}
              />
              <Button
                variant="dark"
                size="sm"
                onClick={() => saveKey("openai", openAiKey)}
                disabled={!openAiKey.trim()}
              >
                {savedKey === "openai" ? "Saved" : "Save"}
              </Button>
            </div>
          </div>

          <div style={{ borderTop: `1px solid ${theme.border}`, paddingTop: 14 }}>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 4 }}>
              <label style={{ fontSize: 12, color: theme.textStrong, fontWeight: 500 }}>
                Anthropic API Key
              </label>
              {status.has_anthropic_key && (
                <span style={{ fontSize: 11, color: "#059669", fontWeight: 500 }}>✓ Key Saved in Secure Vault</span>
              )}
            </div>
            <div style={{ display: "flex", gap: 8 }}>
              <input
                type="password"
                value={anthropicKey}
                onChange={(e) => setAnthropicKey(e.target.value)}
                placeholder={status.has_anthropic_key ? "••••••••••••••••" : "sk-ant-..."}
                style={inputStyle}
              />
              <Button
                variant="dark"
                size="sm"
                onClick={() => saveKey("anthropic", anthropicKey)}
                disabled={!anthropicKey.trim()}
              >
                {savedKey === "anthropic" ? "Saved" : "Save"}
              </Button>
            </div>
          </div>
        </div>
      </Card>

      {/* Audio Feedback */}
      <Card style={{ background: "#ffffff" }}>
        <div style={{ fontSize: 13.5, fontWeight: 600, color: theme.textStrong, marginBottom: 12 }}>
          Audio & Chimes
        </div>

        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
          <div>
            <div style={{ fontSize: 13, color: theme.textStrong }}>Push-to-Talk Chime</div>
            <div style={{ fontSize: 12, color: theme.textMuted, marginTop: 2 }}>
              Play subtle earcon when dictation starts and stops.
            </div>
          </div>

          <button
            onClick={() => onChange({ ...settings, sound_on_start: !settings.sound_on_start })}
            style={{
              border: `1px solid ${settings.sound_on_start ? "rgba(16,185,129,0.3)" : theme.border}`,
              background: settings.sound_on_start ? "#f0fdf4" : "#f5f5f4",
              color: settings.sound_on_start ? "#059669" : theme.textMuted,
              padding: "5px 12px",
              borderRadius: 6,
              fontSize: 12,
              fontWeight: 600,
              cursor: "pointer",
            }}
          >
            {settings.sound_on_start ? "ENABLED" : "MUTED"}
          </button>
        </div>
      </Card>
    </div>
  );
}
