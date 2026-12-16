// Mirrors crates/sdm-core/src/protocol.rs and view.rs. Keep in sync with PROTOCOL_VERSION.
export const PROTOCOL_VERSION = 1;

export type Lang = "en" | "ar" | "auto";

export type Icon =
  | { kind: "none" }
  | { kind: "builtin"; name: string }
  | { kind: "emoji"; value: string }
  | { kind: "image"; src: string };

export type Tone = "info" | "ok" | "warn" | "bad" | "live";

/** What a live key shows right now (stats, timers, now playing, running state...). */
export interface Live {
  text?: string;
  sub?: string;
  badge?: string;
  tone?: Tone;
  /** 0..1, drawn as a bar along the bottom of the key. */
  progress?: number;
  /** Picture to fill the key with (OBS scene thumbnail). */
  image?: string;
  active?: boolean;
}

export interface ButtonView {
  id: string;
  col: number;
  row: number;
  label: string;
  icon: Icon;
  color: string;
  on?: boolean;
  /** Folder keys open this folder locally instead of calling the PC. */
  folder?: string;
  /** Folder a long-press opens: the app's panel. A tap still presses the key. */
  panel?: string;
  /** The image icon fills the whole key (game cover art). */
  tile?: boolean;
  /** Acts while held (push-to-talk): send hold down/up instead of press. */
  hold?: boolean;
  /** Shows a live sound meter, fed by `meters` messages. */
  meter?: boolean;
  live?: Live;
}

export interface PageView {
  id: string;
  buttons: ButtonView[];
}

export interface ModeView {
  id: string;
  name: string;
  accent: string;
  grid: { cols: number; rows: number };
  pages: PageView[];
  folders?: PageView[];
}

export interface DeckView {
  lang: Lang;
  haptics: boolean;
  clickSound: boolean;
  activeMode: string;
  modes: ModeView[];
}

export type PairingState = "pending" | "approved" | "denied";

export type ServerMsg =
  | { t: "hello"; protocol: number; serverVersion: string; deviceName: string }
  | { t: "pairing"; state: PairingState }
  | { t: "snapshot"; rev: number; deck: DeckView }
  | { t: "result"; req: number; ok: boolean; error?: string }
  | { t: "state"; button: string; on: boolean }
  | { t: "mode"; mode: string; auto?: boolean }
  | { t: "live"; button: string; live?: Live }
  /** Sound levels (0..1) of meter keys, ~20 times a second; keys not listed are silent. */
  | { t: "meters"; levels: Record<string, number> }
  | { t: "pong"; ts: number }
  | { t: "error"; code: string; message: string };

export type ClientMsg =
  | { t: "hello"; protocol: number; client: string; lang?: string }
  | { t: "press"; req: number; button: string }
  | { t: "hold"; button: string; down: boolean }
  | { t: "setMode"; mode: string }
  | { t: "ping"; ts: number };
