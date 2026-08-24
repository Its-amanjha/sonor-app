// VoiceFlow Clean Precision Light Theme (Wispr Flow / Apple Notes style)
// Crisp porcelain surfaces, refined stone borders, and dark graphite typography.

export const theme = {
  // Surfaces
  pageBg: "#FAFAF9",          // Warm clean porcelain
  sidebarBg: "#F5F5F4",       // Subtle stone-100 sidebar
  cardBg: "#FFFFFF",          // Crisp white cards
  cardBgSubtle: "#F5F5F4",    // Item highlight / hover
  cardBgElevated: "#FFFFFF",  // Inputs / popups
  track: "#E7E5E4",
  hover: "rgba(0, 0, 0, 0.03)",
  hoverActive: "rgba(0, 0, 0, 0.06)",

  // Borders
  border: "#E7E5E4",          // Crisp 1px stone border
  borderStrong: "#D6D3D1",
  borderFocus: "#10B981",

  // Typography
  textStrong: "#18181B",      // Deep charcoal/black
  textBody: "#27272A",        // High-contrast dark body
  textMuted: "#71717A",       // Subdued metadata
  textFaint: "#A1A1AA",       // Shortcuts, timestamps

  // Accents (Subtle Emerald)
  accent: "#10B981",
  accentDeep: "#059669",
  accentBright: "#047857",
  accentSoft: "rgba(16, 185, 129, 0.08)",
  accentSoftHover: "rgba(16, 185, 129, 0.14)",
  accentSoftBorder: "rgba(16, 185, 129, 0.25)",

  // Shadows
  shadow: "0 1px 3px rgba(0, 0, 0, 0.05), 0 1px 2px rgba(0, 0, 0, 0.03)",
  shadowSoft: "0 1px 2px rgba(0, 0, 0, 0.04)",
  shadowGlow: "none",
} as const;
