// Phone integration: wake lock, fullscreen/landscape, install prompt, background pausing.
import { createSignal } from "solid-js";

export const isStandalone = (): boolean =>
  matchMedia("(display-mode: fullscreen)").matches ||
  matchMedia("(display-mode: standalone)").matches ||
  (navigator as Navigator & { standalone?: boolean }).standalone === true;

// ── Wake lock: the screen stays on while the deck is open ─────────────────────────────
let lock: WakeLockSentinel | null = null;

async function acquireWakeLock() {
  if (!("wakeLock" in navigator) || document.visibilityState !== "visible" || lock) return;
  try {
    lock = await navigator.wakeLock.request("screen");
    lock.addEventListener("release", () => {
      lock = null;
    });
  } catch {
    /* denied (battery saver): the deck still works */
  }
}

// ── Fullscreen when opened in a browser tab (installed apps already are) ─────────────
async function goFullscreen() {
  if (isStandalone() || document.fullscreenElement) return;
  try {
    await document.documentElement.requestFullscreen({ navigationUI: "hide" });
    await (screen.orientation as ScreenOrientation & { lock?: (o: string) => Promise<void> }).lock?.("landscape");
  } catch {
    /* not allowed here: the install banner explains the better way */
  }
}

// ── Install prompt ────────────────────────────────────────────────────────────────────
interface InstallEvent extends Event {
  prompt: () => Promise<void>;
  userChoice: Promise<{ outcome: string }>;
}
const [installEvent, setInstallEvent] = createSignal<InstallEvent | null>(null);
export const canInstall = () => installEvent() !== null && !isStandalone();

export async function install() {
  const e = installEvent();
  if (!e) return;
  await e.prompt();
  await e.userChoice;
  setInstallEvent(null);
}

export function initSystem() {
  void acquireWakeLock();
  document.addEventListener("visibilitychange", () => {
    // Idle animations stop costing battery when the screen is off or the app is hidden.
    document.documentElement.classList.toggle("paused", document.visibilityState !== "visible");
    if (document.visibilityState === "visible") void acquireWakeLock();
  });
  window.addEventListener("beforeinstallprompt", (e) => {
    e.preventDefault();
    setInstallEvent(e as InstallEvent);
  });
  window.addEventListener("appinstalled", () => setInstallEvent(null));
  window.addEventListener("pointerdown", () => void goFullscreen(), { once: true, capture: true });
  // Wake lock needs a gesture on some Android builds.
  window.addEventListener("pointerdown", () => void acquireWakeLock(), { capture: true });

  if ("serviceWorker" in navigator && location.protocol === "https:") {
    navigator.serviceWorker.register("./sw.js").catch(() => {
      /* offline shell is a bonus, never a blocker */
    });
  }
}
