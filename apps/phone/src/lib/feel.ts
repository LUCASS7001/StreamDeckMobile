// Everything that makes a press feel physical: spring easing, haptics and the click sound.
import { deck } from "./connection";

export { reducedMotion, springEasing, installMotionTokens } from "./motion";

// ── Haptics (Android vibration patterns) ──────────────────────────────────────────────
type Feel = "down" | "up" | "success" | "error" | "toggle" | "tick";
const PATTERNS: Record<Feel, number | number[]> = {
  down: 12, // crisp key-down
  up: 5, // lighter release
  success: [0, 18, 6], // a soft confirming pulse after release
  error: [30, 50, 30, 50, 30], // three firm buzzes
  toggle: [8, 30, 14],
  tick: 4, // page / mode change
};

export function haptic(kind: Feel) {
  if (!deck.haptics || typeof navigator.vibrate !== "function") return;
  try {
    navigator.vibrate(PATTERNS[kind]);
  } catch {
    /* some browsers throw before the first user gesture */
  }
}

// ── Click sound (Web Audio, synthesised: no file, ~0 ms latency) ─────────────────────
let ctx: AudioContext | null = null;

export function unlockAudio() {
  if (!deck.clickSound) return;
  ctx ??= new AudioContext({ latencyHint: "interactive" });
  if (ctx.state === "suspended") void ctx.resume();
}

export function click(kind: "down" | "up") {
  if (!deck.clickSound || !ctx) return;
  const now = ctx.currentTime;
  const len = kind === "down" ? 0.018 : 0.012;
  const buf = ctx.createBuffer(1, Math.ceil(ctx.sampleRate * len), ctx.sampleRate);
  const data = buf.getChannelData(0);
  for (let i = 0; i < data.length; i++) data[i] = (Math.random() * 2 - 1) * (1 - i / data.length) ** 3;
  const src = ctx.createBufferSource();
  src.buffer = buf;
  const filter = ctx.createBiquadFilter();
  filter.type = "bandpass";
  filter.frequency.value = kind === "down" ? 3200 : 4200;
  filter.Q.value = 1.4;
  const gain = ctx.createGain();
  gain.gain.value = kind === "down" ? 0.5 : 0.25;
  src.connect(filter).connect(gain).connect(ctx.destination);
  src.start(now);
}
