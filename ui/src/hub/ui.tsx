import { useEffect, useState } from "react";
import type { CSSProperties, ReactNode } from "react";
import { font, palette } from "../tokens/values";
import { theme } from "./theme";
import { getStats, type StatsSummary, EMPTY_STATS } from "./api";

// ── Card ─────────────────────────────────────────────────────────────────────
export function Card({
  children,
  style,
  pad = 20,
  hoverable = false,
  onClick,
}: {
  children: ReactNode;
  style?: CSSProperties;
  pad?: number;
  hoverable?: boolean;
  onClick?: () => void;
}) {
  const [hovered, setHovered] = useState(false);

  return (
    <div
      onClick={onClick}
      onMouseEnter={() => hoverable && setHovered(true)}
      onMouseLeave={() => hoverable && setHovered(false)}
      style={{
        background: theme.cardBg,
        border: `1px solid ${hovered ? theme.borderStrong : theme.border}`,
        borderRadius: 10,
        padding: pad,
        boxShadow: theme.shadow,
        transition: "border-color 140ms ease",
        cursor: onClick ? "pointer" : "default",
        ...style,
      }}
    >
      {children}
    </div>
  );
}

// ── Status dot ───────────────────────────────────────────────────────────────
export function Dot({ ok, size = 7 }: { ok: boolean; size?: number }) {
  return (
    <span
      style={{
        display: "inline-block",
        width: size,
        height: size,
        borderRadius: 9999,
        background: ok ? palette.accent500 : palette.error,
        marginRight: 8,
        flex: "0 0 auto",
      }}
    />
  );
}

// ── Button ───────────────────────────────────────────────────────────────────
export function Button({
  children,
  onClick,
  variant = "dark",
  size = "md",
  disabled = false,
  type = "button",
  style,
}: {
  children: ReactNode;
  onClick?: () => void;
  variant?: "dark" | "accent" | "ghost" | "danger";
  size?: "sm" | "md" | "lg";
  disabled?: boolean;
  type?: "button" | "submit";
  style?: CSSProperties;
}) {
  const pad = size === "sm" ? "5px 10px" : size === "lg" ? "10px 18px" : "7px 14px";
  const fontSize = size === "sm" ? 12 : size === "lg" ? 14 : 13;

  const palettes = {
    dark: {
      background: disabled ? "#f5f5f4" : "#18181b",
      color: disabled ? theme.textFaint : "#ffffff",
      border: `1px solid ${disabled ? theme.border : "#18181b"}`,
    },
    accent: {
      background: disabled ? "rgba(16, 185, 129, 0.2)" : "#059669",
      color: "#ffffff",
      border: "1px solid #059669",
    },
    ghost: {
      background: "transparent",
      color: theme.textBody,
      border: `1px solid ${theme.border}`,
    },
    danger: {
      background: "rgba(248, 113, 113, 0.1)",
      color: "#dc2626",
      border: "1px solid rgba(248, 113, 113, 0.25)",
    },
  } satisfies Record<string, CSSProperties>;

  return (
    <button
      type={type}
      onClick={onClick}
      disabled={disabled}
      style={{
        cursor: disabled ? "not-allowed" : "pointer",
        borderRadius: 6,
        padding: pad,
        fontSize,
        fontWeight: 500,
        fontFamily: font.ui,
        display: "inline-flex",
        alignItems: "center",
        justifyContent: "center",
        gap: 6,
        whiteSpace: "nowrap",
        transition: "all 120ms ease",
        opacity: disabled ? 0.5 : 1,
        ...palettes[variant],
        ...style,
      }}
    >
      {children}
    </button>
  );
}

// ── Segmented Control ────────────────────────────────────────────────────────
export function Segmented<T extends string>({
  options,
  value,
  onChange,
  full = false,
}: {
  options: { value: T; label: string }[];
  value: T;
  onChange: (v: T) => void;
  full?: boolean;
}) {
  return (
    <div
      style={{
        display: full ? "grid" : "inline-flex",
        gridTemplateColumns: full ? `repeat(${options.length}, 1fr)` : undefined,
        background: "#f5f5f4",
        borderRadius: 8,
        padding: 2,
        gap: 2,
        border: `1px solid ${theme.border}`,
      }}
    >
      {options.map((o) => {
        const active = value === o.value;
        return (
          <button
            key={o.value}
            onClick={() => onChange(o.value)}
            style={{
              border: "none",
              cursor: "pointer",
              borderRadius: 6,
              padding: "5px 12px",
              fontSize: 12,
              fontFamily: font.ui,
              textAlign: "center",
              color: active ? "#18181b" : theme.textMuted,
              background: active ? "#ffffff" : "transparent",
              boxShadow: active ? "0 1px 2px rgba(0, 0, 0, 0.06)" : "none",
              fontWeight: active ? 600 : 400,
              transition: "all 120ms ease",
            }}
          >
            {o.label}
          </button>
        );
      })}
    </div>
  );
}

// ── Badge ────────────────────────────────────────────────────────────────────
export function Badge({
  children,
  variant = "neutral",
}: {
  children: ReactNode;
  variant?: "neutral" | "accent" | "warning";
}) {
  const styles = {
    neutral: {
      background: "#f5f5f4",
      color: theme.textMuted,
      border: `1px solid ${theme.border}`,
    },
    accent: {
      background: "rgba(16, 185, 129, 0.08)",
      color: "#059669",
      border: "1px solid rgba(16, 185, 129, 0.2)",
    },
    warning: {
      background: "rgba(251, 191, 36, 0.1)",
      color: "#d97706",
      border: "1px solid rgba(251, 191, 36, 0.25)",
    },
  } satisfies Record<string, CSSProperties>;

  return (
    <span
      style={{
        display: "inline-flex",
        alignItems: "center",
        gap: 4,
        borderRadius: 4,
        padding: "2px 6px",
        fontSize: 11,
        fontFamily: font.mono,
        fontWeight: 500,
        ...styles[variant],
      }}
    >
      {children}
    </span>
  );
}

// ── Page Heading ─────────────────────────────────────────────────────────────
export function PageTitle({
  children,
  sub,
  badge,
  action,
}: {
  children: ReactNode;
  sub?: ReactNode;
  badge?: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div
      style={{
        marginBottom: 20,
        display: "flex",
        alignItems: "flex-start",
        justifyContent: "space-between",
        gap: 16,
      }}
    >
      <div>
        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <h1
            style={{
              fontFamily: font.ui,
              fontSize: 20,
              fontWeight: 600,
              letterSpacing: "-0.02em",
              margin: 0,
              color: theme.textStrong,
              lineHeight: 1.2,
            }}
          >
            {children}
          </h1>
          {badge}
        </div>
        {sub && (
          <p
            style={{
              color: theme.textMuted,
              fontSize: 13,
              lineHeight: 1.5,
              margin: "4px 0 0",
              fontFamily: font.ui,
            }}
          >
            {sub}
          </p>
        )}
      </div>
      {action && <div>{action}</div>}
    </div>
  );
}

// ── Live Stats Hook ──────────────────────────────────────────────────────────
export function useStats(): StatsSummary {
  const [stats, setStats] = useState<StatsSummary>(EMPTY_STATS);
  useEffect(() => {
    let alive = true;
    const load = () => getStats().then((s) => alive && setStats(s));
    load();
    const id = setInterval(load, 4000);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, []);
  return stats;
}
