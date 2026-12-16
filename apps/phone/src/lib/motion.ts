// Spring physics as CSS easing, shared by the phone and the PC editor (no network code here).

export const reducedMotion = (): boolean => matchMedia("(prefers-reduced-motion: reduce)").matches;

/**
 * Simulates a damped spring and encodes it as a CSS `linear()` easing, so the release
 * runs on the compositor (transform only) yet moves like a real switch: fast, with one
 * small overshoot.
 */
export function springEasing(stiffness = 520, damping = 22, mass = 1): { easing: string; ms: number } {
  const dt = 1 / 240;
  let x = 0;
  let v = 0;
  const samples: number[] = [];
  let t = 0;
  let settled = 0;
  while (t < 2) {
    const force = -stiffness * (x - 1) - damping * v;
    v += (force / mass) * dt;
    x += v * dt;
    t += dt;
    samples.push(x);
    settled = Math.abs(x - 1) < 0.001 && Math.abs(v) < 0.01 ? settled + 1 : 0;
    if (settled > 12) break;
  }
  const step = Math.max(1, Math.floor(samples.length / 48));
  const points: string[] = ["0"];
  for (let i = step; i < samples.length; i += step) points.push((samples[i] ?? 1).toFixed(4));
  points.push("1");
  return { easing: `linear(${points.join(", ")})`, ms: Math.round(t * 1000) };
}

export function installMotionTokens() {
  const root = document.documentElement.style;
  if (CSS.supports("transition-timing-function", "linear(0, 1)")) {
    const release = springEasing(520, 20);
    root.setProperty("--ease-spring", release.easing);
    root.setProperty("--dur-spring", `${release.ms}ms`);
    const soft = springEasing(260, 24);
    root.setProperty("--ease-spring-soft", soft.easing);
    root.setProperty("--dur-spring-soft", `${soft.ms}ms`);
  }
}
