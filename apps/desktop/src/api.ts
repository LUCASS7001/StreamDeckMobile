import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface ServerStatus {
  state: "starting" | "running" | "error";
  url: string | null;
  message: string | null;
  tailscaleVersion: string | null;
  tailscaleVersionOk: boolean;
}
export interface Device { nodeId: string; name: string; os: string; user: string; approvedAt: number }
export interface Peer { nodeId: string; name: string; os: string; user: string }
export interface ModeSummary { id: string; name: string; accent: string; keys: number; active: boolean }
export interface UiState {
  version: string;
  status: ServerStatus;
  qrSvg: string | null;
  devices: Device[];
  pending: Peer[];
  clients: number;
  configPath: string;
  modes: ModeSummary[];
  autostart: boolean;
}
export interface UpdateInfo { version: string; notes: string | null }
export interface LogLine { time: string; level: string; message: string; fields: string }

export const api = {
  state: () => invoke<UiState>("get_state"),
  approve: (nodeId: string) => invoke<boolean>("approve", { nodeId }),
  deny: (nodeId: string) => invoke<boolean>("deny", { nodeId }),
  revoke: (nodeId: string) => invoke<void>("revoke", { nodeId }),
  setMode: (mode: string) => invoke<void>("set_mode", { mode }),
  openConfig: () => invoke<void>("open_config"),
  openFolder: (which: "config" | "logs") => invoke<void>("open_folder", { which }),
  copy: (text: string) => invoke<void>("copy_text", { text }),
  setAutostart: (on: boolean) => invoke<boolean>("set_autostart", { on }),
  logs: () => invoke<LogLine[]>("recent_logs"),
  onHub: (cb: () => void) => listen("hub", cb),
  checkUpdate: () => invoke<UpdateInfo | null>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
};
