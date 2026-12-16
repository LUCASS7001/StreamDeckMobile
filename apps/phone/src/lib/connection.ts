// The single WebSocket to the PC: reconnects by itself, keeps the last deck for instant
// start-up, and confirms optimistic presses.
import { batch, createSignal } from "solid-js";
import { createStore, produce, reconcile } from "solid-js/store";
import { showToast } from "../components/Toast";
import { t } from "./i18n";
import {
  PROTOCOL_VERSION,
  type ButtonView,
  type ClientMsg,
  type DeckView,
  type Live,
  type PairingState,
  type ServerMsg,
} from "./protocol";

export type Link = "connecting" | "connected" | "reconnecting" | "offline";

const CACHE_KEY = "sdm.deck.v1";
const PING_EVERY = 10_000;
const PONG_TIMEOUT = 4_000;
const PRESS_TIMEOUT = 4_000;
const CLIENT = `pwa/${__APP_VERSION__}`;

export interface PressOutcome {
  ok: boolean;
  error?: string;
}

function loadCachedDeck(): DeckView | null {
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    return raw ? (JSON.parse(raw) as DeckView) : null;
  } catch {
    return null;
  }
}

const [link, setLink] = createSignal<Link>("connecting");
const [pairing, setPairing] = createSignal<PairingState | null>(null);
const [deviceName, setDeviceName] = createSignal("");
const [latency, setLatency] = createSignal<number | null>(null);
const [fatal, setFatal] = createSignal<string | null>(null);
const [hasDeck, setHasDeck] = createSignal(loadCachedDeck() !== null);
const [deck, setDeck] = createStore<DeckView>(
  loadCachedDeck() ?? { lang: "auto", haptics: true, clickSound: false, activeMode: "", modes: [] },
);

/** Live sound levels by key id (OBS mic and desktop audio). Fine-grained: a key only
 *  re-renders when its own level moves. */
const [meters, setMeters] = createStore<Record<string, number>>({});
export const meterOf = (id: string): number | undefined => meters[id];

export { deck, deviceName, fatal, hasDeck, latency, link, pairing };

let ws: WebSocket | null = null;
let attempt = 0;
let reqSeq = 1;
let retryTimer: number | undefined;
let pingTimer: number | undefined;
let pongTimer: number | undefined;
const waiting = new Map<number, { resolve: (o: PressOutcome) => void; timer: number }>();

function wsUrl(): string {
  const u = new URL("ws", location.href);
  u.protocol = location.protocol === "https:" ? "wss:" : "ws:";
  return u.href;
}

function send(msg: ClientMsg): boolean {
  if (ws?.readyState !== WebSocket.OPEN) return false;
  ws.send(JSON.stringify(msg));
  return true;
}

function persist() {
  try {
    localStorage.setItem(CACHE_KEY, JSON.stringify(deck));
  } catch {
    /* storage full or blocked: the live deck still works */
  }
}

function settleAll(error: string) {
  for (const [, w] of waiting) {
    clearTimeout(w.timer);
    w.resolve({ ok: false, error });
  }
  waiting.clear();
}

function onMessage(msg: ServerMsg) {
  switch (msg.t) {
    case "hello":
      setDeviceName(msg.deviceName);
      break;
    case "pairing":
      setPairing(msg.state);
      break;
    case "snapshot":
      batch(() => {
        setDeck(reconcile(msg.deck, { key: "id", merge: true }));
        setPairing("approved");
        setHasDeck(true);
        setLink("connected");
      });
      attempt = 0;
      persist();
      break;
    case "result": {
      const w = waiting.get(msg.req);
      if (w) {
        clearTimeout(w.timer);
        waiting.delete(msg.req);
        w.resolve({ ok: msg.ok, error: msg.error });
      }
      break;
    }
    case "state":
      setButtonOn(msg.button, msg.on);
      break;
    case "mode":
      if (msg.auto && msg.mode !== deck.activeMode) {
        const name = deck.modes.find((m) => m.id === msg.mode)?.name ?? msg.mode;
        showToast(t().autoSwitched.replace("{mode}", name));
      }
      setDeck("activeMode", msg.mode);
      persist();
      break;
    case "live":
      setButtonLive(msg.button, msg.live);
      break;
    case "meters":
      setMeters(reconcile(msg.levels));
      break;
    case "pong":
      clearTimeout(pongTimer);
      setLatency(Math.max(1, Math.round(performance.now() - msg.ts)));
      break;
    case "error":
      if (msg.code === "protocol") setFatal(msg.message);
      break;
  }
}

function eachButton(id: string, f: (b: ButtonView) => void) {
  setDeck(
    "modes",
    produce((modes) => {
      for (const m of modes)
        for (const p of [...m.pages, ...(m.folders ?? [])]) for (const b of p.buttons) if (b.id === id) f(b);
    }),
  );
}

/** Live values change often; they are not written to the offline cache. */
export function setButtonLive(id: string, live: Live | undefined) {
  eachButton(id, (b) => {
    if (live) b.live = live;
    else delete b.live;
  });
}

/** Push-to-talk keys: finger down / finger up. */
export function hold(button: string, down: boolean): boolean {
  return send({ t: "hold", button, down });
}

export function setButtonOn(id: string, on: boolean) {
  setDeck(
    "modes",
    produce((modes) => {
      for (const m of modes) for (const p of m.pages) for (const b of p.buttons) if (b.id === id) b.on = on;
    }),
  );
}

function schedulePing() {
  clearInterval(pingTimer);
  pingTimer = window.setInterval(() => {
    if (!send({ t: "ping", ts: performance.now() })) return;
    clearTimeout(pongTimer);
    // No pong: the socket is dead even if the browser has not noticed (Wi-Fi switch, PC asleep).
    pongTimer = window.setTimeout(() => ws?.close(), PONG_TIMEOUT);
  }, PING_EVERY);
}

export function connect() {
  clearTimeout(retryTimer);
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) return;
  setLink(hasDeck() && attempt > 0 ? "reconnecting" : attempt > 0 ? "reconnecting" : "connecting");
  const sock = new WebSocket(wsUrl());
  ws = sock;
  sock.onopen = () => {
    sock.send(
      JSON.stringify({ t: "hello", protocol: PROTOCOL_VERSION, client: CLIENT, lang: navigator.language } satisfies ClientMsg),
    );
    schedulePing();
  };
  sock.onmessage = (e) => {
    try {
      onMessage(JSON.parse(String(e.data)) as ServerMsg);
    } catch {
      /* ignore malformed frames */
    }
  };
  sock.onclose = () => {
    if (ws !== sock) return;
    ws = null;
    setMeters(reconcile({}));
    clearInterval(pingTimer);
    clearTimeout(pongTimer);
    settleAll("Lost connection to the PC");
    setLatency(null);
    if (pairing() === "denied") {
      setLink("offline");
      return;
    }
    attempt += 1;
    setLink(attempt > 3 && !navigator.onLine ? "offline" : "reconnecting");
    // Exponential back-off with jitter, capped at 8 s.
    const delay = Math.min(8000, 400 * 2 ** Math.min(attempt, 5)) * (0.7 + Math.random() * 0.6);
    retryTimer = window.setTimeout(connect, delay);
  };
}

/** Reconnect immediately (app came back to the foreground, network came back). */
export function nudge() {
  if (!ws || ws.readyState === WebSocket.CLOSED || ws.readyState === WebSocket.CLOSING) {
    attempt = Math.min(attempt, 1);
    connect();
  } else if (ws.readyState === WebSocket.OPEN) {
    send({ t: "ping", ts: performance.now() });
  }
}

export function retryPairing() {
  setPairing(null);
  attempt = 0;
  ws?.close();
  ws = null;
  connect();
}

export function press(button: string): Promise<PressOutcome> {
  const req = reqSeq++;
  if (!send({ t: "press", req, button })) {
    return Promise.resolve({ ok: false, error: "Not connected to the PC" });
  }
  return new Promise((resolve) => {
    const timer = window.setTimeout(() => {
      waiting.delete(req);
      resolve({ ok: false, error: "The PC did not answer" });
    }, PRESS_TIMEOUT);
    waiting.set(req, { resolve, timer });
  });
}

export function selectMode(mode: string) {
  if (deck.activeMode === mode) return;
  setDeck("activeMode", mode);
  send({ t: "setMode", mode });
  persist();
}

window.addEventListener("online", nudge);
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") nudge();
});
