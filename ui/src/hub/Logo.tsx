export function SonorLogo({
  size = 26,
  showText = true,
  className = "",
}: {
  size?: number;
  showText?: boolean;
  className?: string;
}) {
  return (
    <div
      className={className}
      style={{
        display: "inline-flex",
        alignItems: "center",
        gap: 10,
        userSelect: "none",
      }}
    >
      {/* Sonor Distinctive Acoustic Emblem */}
      <div
        style={{
          width: size,
          height: size,
          borderRadius: Math.round(size * 0.28),
          background: "#121215",
          border: "1px solid #27272a",
          boxShadow: "0 1.5px 4px rgba(0, 0, 0, 0.18), inset 0 1px 0 rgba(255, 255, 255, 0.1)",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          flexShrink: 0,
          position: "relative",
          overflow: "hidden",
        }}
      >
        <svg
          width={Math.round(size * 0.65)}
          height={Math.round(size * 0.65)}
          viewBox="0 0 20 20"
          fill="none"
        >
          <defs>
            <linearGradient id="sonorGlow" x1="2" y1="2" x2="18" y2="18" gradientUnits="userSpaceOnUse">
              <stop stopColor="#34d399" />
              <stop offset="1" stopColor="#059669" />
            </linearGradient>
          </defs>
          
          {/* Sonor Acoustic Soundmark: S-Acoustic Wave Reflector */}
          {/* Top Arc */}
          <path
            d="M 5.5 6 C 7 3.8, 14.5 3.8, 15 7 C 15.5 10.2, 5 9.8, 5 13 C 5 16.2, 12.5 16.2, 14.5 14"
            stroke="url(#sonorGlow)"
            strokeWidth="2.2"
            strokeLinecap="round"
          />

          {/* Harmonic Center Pulse */}
          <circle cx="10" cy="10" r="1.5" fill="#fafafa" />

          {/* Acoustic Echo Bars */}
          <line x1="3.5" y1="9" x2="3.5" y2="11" stroke="#52525b" strokeWidth="1.6" strokeLinecap="round" />
          <line x1="16.5" y1="9" x2="16.5" y2="11" stroke="#52525b" strokeWidth="1.6" strokeLinecap="round" />
        </svg>
      </div>

      {showText && (
        <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
          <span
            style={{
              fontFamily: '"Geist", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
              fontWeight: 700,
              fontSize: 15,
              letterSpacing: "-0.03em",
              color: "#18181b",
            }}
          >
            Sonor
          </span>
          <span
            style={{
              fontSize: 9.5,
              fontWeight: 600,
              color: "#059669",
              fontFamily: '"JetBrains Mono", monospace',
              background: "#ecfdf5",
              border: "1px solid #a7f3d0",
              padding: "1px 5px",
              borderRadius: 4,
              letterSpacing: "0.02em",
            }}
          >
            v0.1
          </span>
        </div>
      )}
    </div>
  );
}

export const VoiceFlowLogo = SonorLogo;
export default SonorLogo;
