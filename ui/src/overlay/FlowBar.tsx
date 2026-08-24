import { useEffect, useRef, useState } from "react";
import { palette, pillFill, geometry, font } from "../tokens/values";

export type BarState =
  | "idle"
  | "recording"
  | "locked"
  | "transcribing"
  | "done"
  | "cancelled"
  | "error";

type StateEvent = { state: BarState };
type WaveformEvent = { bars: number[] };

async function tauriListen<T>(event: string, cb: (payload: T) => void): Promise<() => void> {
  try {
    const { listen } = await import("@tauri-apps/api/event");
    return await listen<T>(event, (e) => cb(e.payload));
  } catch {
    return () => {};
  }
}

function DottedWaveform({ bars }: { bars: number[] }) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const barsRef = useRef<number[]>(bars);
  barsRef.current = bars;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    let raf = 0;
    const N = 16;
    const draw = () => {
      const dpr = window.devicePixelRatio || 1;
      const w = canvas.clientWidth;
      const h = canvas.clientHeight;
      if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
        canvas.width = w * dpr;
        canvas.height = h * dpr;
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, w, h);
      const dotW = 2.2;
      const gap = (w - N * dotW) / (N - 1);
      const t = performance.now();

      ctx.fillStyle = "#10b981";

      for (let i = 0; i < N; i++) {
        const real = barsRef.current[barsRef.current.length - 1 - (i % barsRef.current.length)];
        const shimmer = 0.12 + 0.05 * Math.abs(Math.sin(t / 240 + i * 0.6));
        const amp = Math.max(shimmer, real ?? 0);
        const bh = 3 + amp * 20;
        const x = i * (dotW + gap);
        const y = (h - bh) / 2;
        ctx.beginPath();
        ctx.roundRect(x, y, dotW, bh, dotW / 2);
        ctx.fill();
      }
      raf = requestAnimationFrame(draw);
    };
    raf = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(raf);
  }, []);

  return <canvas ref={canvasRef} style={{ width: "100%", height: 28 }} />;
}

export function FlowBar() {
  const [state, setState] = useState<BarState>("idle");
  const [bars, setBars] = useState<number[]>([]);

  useEffect(() => {
    let un1: (() => void) | undefined;
    let un2: (() => void) | undefined;
    let un3: (() => void) | undefined;
    let un4: (() => void) | undefined;
    tauriListen<StateEvent>("voiceflow://flowbar/state", (p) => setState(p.state)).then((u) => (un1 = u));
    tauriListen<WaveformEvent>("voiceflow://audio/waveform", (p) => setBars(p.bars)).then((u) => (un2 = u));
    tauriListen<StateEvent>("whimpr://flowbar/state", (p) => setState(p.state)).then((u) => (un3 = u));
    tauriListen<WaveformEvent>("whimpr://audio/waveform", (p) => setBars(p.bars)).then((u) => (un4 = u));
    return () => {
      un1?.();
      un2?.();
      un3?.();
      un4?.();
    };
  }, []);

  const recording = state === "recording" || state === "locked";
  const isIdle = state === "idle";
  const processing = state === "transcribing";
  const statusText =
    state === "transcribing"
      ? "Cleaning up..."
      : state === "error"
      ? "Error"
      : state === "cancelled"
      ? "Discarded"
      : "Done";

  const dims = isIdle
    ? { w: 104, h: 28 }
    : recording
    ? { w: 220, h: 38 }
    : { w: 160, h: 32 };

  return (
    <div
      style={{
        position: "fixed",
        inset: 0,
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        fontFamily: font.ui,
        userSelect: "none",
      }}
    >
      <div
        aria-label={`VoiceFlow ${state}`}
        onClick={async () => {
          if (isIdle) {
            try {
              const { invoke } = await import("@tauri-apps/api/core");
              await invoke("open_hub");
            } catch {}
          }
        }}
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          gap: 8,
          height: dims.h,
          width: dims.w,
          padding: recording ? "0 10px" : "0 12px",
          background: pillFill.base,
          border: `1px solid ${recording ? "#10b981" : "#27272a"}`,
          borderRadius: 9999,
          boxShadow: pillFill.shadow,
          color: palette.pillText,
          transition: `all ${geometry.morphMs}ms ease`,
          overflow: "hidden",
          fontSize: 12,
          cursor: isIdle ? "pointer" : "default",
        }}
      >
        {isIdle ? (
          <div
            style={{
              display: "flex",
              alignItems: "center",
              gap: 6.5,
              fontWeight: 600,
              color: "#fafafa",
              userSelect: "none",
            }}
          >
            <div
              style={{
                width: 6.5,
                height: 6.5,
                borderRadius: "50%",
                background: "#10b981",
                boxShadow: "0 0 6px rgba(16, 185, 129, 0.6)",
              }}
            />
            <span style={{ fontSize: 12, letterSpacing: "-0.02em", fontFamily: '"Geist", -apple-system, sans-serif' }}>
              Sonor
            </span>
          </div>
        ) : recording ? (
          <div style={{ flex: 1, minWidth: 0 }}>
            <DottedWaveform bars={bars} />
          </div>
        ) : (
          <span style={{ color: processing ? "#10b981" : palette.pillTextMuted, fontWeight: 500, fontSize: 12 }}>
            {statusText}
          </span>
        )}
      </div>
    </div>
  );
}
