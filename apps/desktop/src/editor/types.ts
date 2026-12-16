// Mirrors crates/sdm-core/src/config.rs: the layout file the editor reads and writes.

export type Icon =
  | { kind: "none" }
  | { kind: "builtin"; name: string }
  | { kind: "emoji"; value: string }
  | { kind: "image"; src: string };

export interface I18n {
  ar?: string | null;
}

export interface Action {
  type: string;
  [param: string]: unknown;
}

export interface Button {
  id: string;
  col: number;
  row: number;
  label: string;
  i18n?: I18n;
  icon: Icon;
  color?: string | null;
  /** Draw an image icon full-bleed (game cover art). */
  tile?: boolean;
  /** Folder a long-press opens on the phone (the app's panel). A tap still runs `action`. */
  panel?: string;
  action: Action;
}

export interface Page {
  id: string;
  buttons: Button[];
}

export interface AutoSwitch {
  enabled: boolean;
  apps: string[];
  games?: boolean;
  trigger: "focus" | "running";
}

export interface Mode {
  id: string;
  name: string;
  i18n?: I18n;
  accent: string;
  grid: { cols: number; rows: number };
  pages: Page[];
  folders?: Page[];
  auto?: AutoSwitch | null;
}

export interface Settings {
  language: "auto" | "en" | "ar";
  haptics: boolean;
  clickSound: boolean;
  port: number;
  smartSwitch: boolean;
  homeMode?: string | null;
}

export interface Config {
  version: number;
  settings: Settings;
  activeMode: string;
  modes: Mode[];
}

/** From sdm-actions: describes one action type for the picker. */
export interface ParamMeta {
  key: string;
  label: string;
  /** "text" | "keys" | "path" | "url" | "choice:a|b" | "bool" | "actions" | "folder" | "mode" */
  kind: string;
  required: boolean;
}

export interface ActionMeta {
  kind: string;
  name: string;
  category: string;
  description: string;
  params: ParamMeta[];
  toggle: boolean;
  /** Refresh interval of the key's live info in ms; 0 = no live info. */
  liveMs: number;
  /** Acts while held (push-to-talk). */
  hold: boolean;
}

/** From the desktop app's `capabilities` command: what this PC can do. */
export interface Capabilities {
  tools: { id: string; name: string; found: boolean }[];
  obs: "offline" | "notInstalled" | "serverOff" | "authFailed" | "connected";
  games: { id: string; name: string; store: "steam" | "epic"; url: string; process?: string | null; cover?: string | null }[];
  projects: { name: string; path: string; editor: "code" | "cursor"; scripts: string[]; cargo: boolean; git: boolean }[];
}

export interface InstalledApp {
  name: string;
  target: string;
}
