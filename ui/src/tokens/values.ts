// VoiceFlow Unified Design Tokens

export const palette = {
  slate950: "#09090b",
  slate900: "#121215",
  slate850: "#18181b",
  slate800: "#27272a",
  slate700: "#3f3f46",
  slate600: "#52525b",
  slate500: "#71717a",
  slate400: "#a1a1aa",
  slate300: "#d4d4d8",
  slate200: "#e4e4e7",
  slate100: "#f4f4f5",
  slate050: "#fafafa",

  // Functional accents
  accent400: "#34d399",
  accent500: "#10b981",
  accent600: "#059669",
  accentGlow: "rgba(16, 185, 129, 0.2)",

  // Pill styling
  pillText: "#fafafa",
  pillTextMuted: "#a1a1aa",
  waveBar: "#10b981",

  // Semantic
  error: "#f87171",
  warn: "#fbbf24",
  info: "#60a5fa",
  success: "#10b981",
} as const;

export const pillFill = {
  base: "rgba(18, 18, 21, 0.96)",
  raised: "#18181b",
  border: "#27272a",
  shadow: "0 8px 24px rgba(0, 0, 0, 0.5)",
} as const;

export const geometry = {
  morphMs: 240,
  idleBar: { w: 108, h: 28 },
  restNub: { w: 32, h: 6, r: 6 },
  miniPill: { w: 320, h: 36, r: 18 },
  card: { w: 380, h: 140, r: 12 },
  wave: { minBars: 5, maxBars: 7, minH: 8, maxH: 24 },
  border: 1,
  overlayWindow: { w: 440, h: 320 },
} as const;

export const motion = {
  ease: "cubic-bezier(0.16, 1, 0.3, 1)",
  springDurationS: 0.18,
} as const;

export const font = {
  ui: '"Geist", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif',
  serif: 'Georgia, serif',
  mono: '"JetBrains Mono", monospace',
} as const;
