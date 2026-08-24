import { useState } from "react";
import { font } from "../tokens/values";
import { theme } from "./theme";
import { Icon, type IconName } from "./icons";
import { VoiceFlowLogo } from "./Logo";
import { Dot } from "./ui";

export type Page =
  | "home"
  | "scratchpad"
  | "prompts"
  | "snippets"
  | "dictionary"
  | "insights"
  | "help"
  | "settings";

type NavDef = { key: Page; label: string; icon: IconName };

const MAIN_NAV_ITEMS: NavDef[] = [
  { key: "home", label: "Dictations", icon: "home" },
  { key: "scratchpad", label: "Scratchpad", icon: "scratchpad" },
  { key: "prompts", label: "Cleanup Modes", icon: "style" },
  { key: "snippets", label: "Voice Snippets", icon: "snippets" },
  { key: "dictionary", label: "Vocabulary", icon: "dictionary" },
  { key: "insights", label: "Insights", icon: "insights" },
];

const BOTTOM_NAV_ITEMS: NavDef[] = [
  { key: "help", label: "Documentation", icon: "help" },
  { key: "settings", label: "Settings", icon: "settings" },
];

function NavItem({ item, active, onClick }: { item: NavDef; active: boolean; onClick: () => void }) {
  const [hovered, setHovered] = useState(false);

  return (
    <button
      onClick={onClick}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      style={{
        display: "flex",
        alignItems: "center",
        gap: 10,
        width: "100%",
        textAlign: "left",
        border: "none",
        cursor: "pointer",
        padding: "8px 12px",
        borderRadius: 7,
        fontSize: 13.5,
        fontFamily: font.ui,
        fontWeight: active ? 600 : 400,
        color: active ? "#18181b" : hovered ? "#18181b" : "#71717a",
        background: active ? "#eaeae8" : hovered ? "rgba(0, 0, 0, 0.04)" : "transparent",
        transition: "all 100ms ease",
      }}
    >
      <Icon
        name={item.icon}
        size={16}
        style={{
          color: active ? "#059669" : hovered ? "#27272a" : "#a1a1aa",
          transition: "color 100ms ease",
          flexShrink: 0,
        }}
      />
      <span>{item.label}</span>
    </button>
  );
}

export function Sidebar({ page, setPage }: { page: Page; setPage: (p: Page) => void }) {
  return (
    <aside
      style={{
        width: 220,
        flex: "0 0 220px",
        borderRight: `1px solid ${theme.border}`,
        background: theme.sidebarBg,
        display: "flex",
        flexDirection: "column",
        padding: "20px 14px",
      }}
    >
      {/* Brand Header */}
      <div style={{ padding: "0 6px 20px" }}>
        <VoiceFlowLogo size={24} />
      </div>

      {/* Main Navigation */}
      <nav style={{ display: "flex", flexDirection: "column", gap: 2 }}>
        {MAIN_NAV_ITEMS.map((n) => (
          <NavItem key={n.key} item={n} active={page === n.key} onClick={() => setPage(n.key)} />
        ))}
      </nav>

      {/* Spacer to push Settings & Docs to the lowest position */}
      <div style={{ flex: 1 }} />

      {/* Bottom Group (Documentation & Settings at lowest) */}
      <div
        style={{
          display: "flex",
          flexDirection: "column",
          gap: 2,
          borderTop: `1px solid ${theme.border}`,
          paddingTop: 12,
          marginBottom: 12,
        }}
      >
        {BOTTOM_NAV_ITEMS.map((n) => (
          <NavItem key={n.key} item={n} active={page === n.key} onClick={() => setPage(n.key)} />
        ))}
      </div>

      {/* Status Footer */}
      <div
        style={{
          padding: "9px 12px",
          borderRadius: 8,
          background: "#ffffff",
          border: `1px solid ${theme.border}`,
          boxShadow: theme.shadowSoft,
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
          <Dot ok={true} size={6.5} />
          <span style={{ fontSize: 12, fontWeight: 500, color: theme.textMuted }}>Engine Ready</span>
        </div>
        <span
          style={{
            fontFamily: font.mono,
            fontSize: 10.5,
            fontWeight: 500,
            color: "#059669",
            background: "#f0fdf4",
            border: "1px solid rgba(16, 185, 129, 0.25)",
            padding: "2px 6px",
            borderRadius: 4,
          }}
        >
          Ctrl + Alt
        </span>
      </div>
    </aside>
  );
}
