import { font } from "../tokens/values";
import { theme } from "./theme";
import { Card, PageTitle } from "./ui";

export function Help() {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 18, maxWidth: 880 }}>
      <PageTitle sub="Quick guide on using Push-to-Talk and tailoring your voice workflow.">
        Documentation & Shortcuts
      </PageTitle>

      <Card style={{ background: "#ffffff" }} pad={24}>
        <div style={{ fontSize: 15, fontWeight: 600, color: theme.textStrong, marginBottom: 12 }}>
          How Push-to-Talk Dictation Works
        </div>
        <div style={{ fontSize: 13.5, lineHeight: 1.65, color: theme.textBody }}>
          1. Place your text cursor in any application (Slack, VS Code, Browser, Discord, Word, etc.).<br />
          2. <strong>Press and hold</strong> <kbd style={{ background: "#f5f5f4", border: `1px solid ${theme.border}`, padding: "2px 6px", borderRadius: 4, fontFamily: font.mono }}>Ctrl</kbd> + <kbd style={{ background: "#f5f5f4", border: `1px solid ${theme.border}`, padding: "2px 6px", borderRadius: 4, fontFamily: font.mono }}>Alt</kbd> (or <kbd style={{ background: "#f5f5f4", border: `1px solid ${theme.border}`, padding: "2px 6px", borderRadius: 4, fontFamily: font.mono }}>F8</kbd>).<br />
          3. Speak naturally. The floating overlay will display your live audio frequency.<br />
          4. <strong>Release the key</strong> when you are finished speaking. Sonor will clean up stutters, apply vocabulary corrections, expand snippets, and insert text at your cursor.
        </div>
      </Card>

      <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 14 }}>
        <Card style={{ background: "#ffffff" }} pad={20}>
          <div style={{ fontSize: 14, fontWeight: 600, color: theme.textStrong, marginBottom: 8 }}>
            Voice Snippets & Shortcuts
          </div>
          <div style={{ fontSize: 13, lineHeight: 1.55, color: theme.textMuted }}>
            Create trigger phrases under <strong>Voice Snippets</strong>. When you speak "my zoom link", Sonor replaces it with your full meeting URL.
          </div>
        </Card>

        <Card style={{ background: "#ffffff" }} pad={20}>
          <div style={{ fontSize: 14, fontWeight: 600, color: theme.textStrong, marginBottom: 8 }}>
            Custom Vocabulary
          </div>
          <div style={{ fontSize: 13, lineHeight: 1.55, color: theme.textMuted }}>
            Add technical terms, brand names, and coworkers' names under <strong>Vocabulary</strong> so Whisper spells them accurately every single time.
          </div>
        </Card>
      </div>
    </div>
  );
}
