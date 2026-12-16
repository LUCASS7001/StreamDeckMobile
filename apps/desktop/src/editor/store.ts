// Editor state: the layout being edited, undo/redo, auto-save, and what is selected.
//
// Every change goes through `edit()`, which snapshots the layout for undo, applies the
// change and schedules a save. Saving validates on the PC side and pushes the new layout
// to every phone, so the phone is the live preview of the editor too.
import { batch, createRoot, createSignal } from "solid-js";
import { createStore, produce, reconcile, unwrap } from "solid-js/store";
import { invoke } from "@tauri-apps/api/core";
import type { ActionMeta, Button, Config, InstalledApp, Mode, Page } from "./types";

const HISTORY_LIMIT = 150;
const SAVE_DELAY_MS = 350;
/** Typing into the same field within this window counts as one undo step. */
const COALESCE_MS = 1200;

export type SaveState = { kind: "idle" | "saving" | "saved" } | { kind: "error"; message: string };

export interface PageRef {
  kind: "page" | "folder";
  id: string;
}

function createEditor() {
  const [cfg, setCfg] = createStore<Config>({
    version: 1,
    settings: { language: "auto", haptics: true, clickSound: false, port: 443, smartSwitch: true },
    activeMode: "",
    modes: [],
  });
  const [loaded, setLoaded] = createSignal(false);
  const [saveState, setSaveState] = createSignal<SaveState>({ kind: "idle" });
  const [catalog, setCatalog] = createSignal<ActionMeta[]>([]);
  const [apps, setApps] = createSignal<InstalledApp[]>([]);

  // Selection
  const [modeId, setModeId] = createSignal("");
  const [pageRef, setPageRef] = createSignal<PageRef>({ kind: "page", id: "" });
  const [selected, setSelected] = createSignal<string | null>(null);

  // History
  const [past, setPast] = createSignal<string[]>([]);
  const [future, setFuture] = createSignal<string[]>([]);
  let lastCoalesce = "";
  let lastEditAt = 0;
  let saveTimer: number | undefined;
  let saving = Promise.resolve();

  const snapshot = () => JSON.stringify(unwrap(cfg));

  async function load() {
    const [c, cat] = await Promise.all([invoke<Config>("get_config"), invoke<ActionMeta[]>("action_catalog")]);
    batch(() => {
      setCfg(reconcile(c));
      setCatalog(cat);
      if (!c.modes.some((m) => m.id === modeId())) selectMode(c.activeMode);
      setLoaded(true);
    });
    void invoke<InstalledApp[]>("installed_apps").then(setApps);
  }

  /** The PC changed the layout behind our back (file edited, mode switched by a phone). */
  async function refreshFromPc() {
    if (saveTimer !== undefined) return; // our own edit is about to land; it wins
    await saving;
    const c = await invoke<Config>("get_config");
    if (JSON.stringify(c) === snapshot()) return;
    batch(() => {
      setCfg(reconcile(c));
      if (!c.modes.some((m) => m.id === modeId())) selectMode(c.activeMode);
      ensurePageExists();
    });
  }

  function scheduleSave() {
    clearTimeout(saveTimer);
    setSaveState({ kind: "saving" });
    saveTimer = window.setTimeout(() => {
      saveTimer = undefined;
      const body = JSON.parse(snapshot()) as Config;
      saving = invoke("save_config", { config: body })
        .then(() => void setSaveState({ kind: "saved" }))
        .catch((e: unknown) => void setSaveState({ kind: "error", message: String(e) }));
    }, SAVE_DELAY_MS);
  }

  /**
   * Applies one change. `coalesce` names the field being typed into, so a word typed
   * letter by letter undoes in one step.
   */
  function edit(fn: (c: Config) => void, coalesce?: string) {
    const now = Date.now();
    const merge = coalesce !== undefined && coalesce === lastCoalesce && now - lastEditAt < COALESCE_MS;
    if (!merge) {
      setPast((p) => [...p.slice(-HISTORY_LIMIT + 1), snapshot()]);
      setFuture([]);
    }
    lastCoalesce = coalesce ?? "";
    lastEditAt = now;
    setCfg(produce(fn));
    scheduleSave();
  }

  function restore(text: string) {
    batch(() => {
      setCfg(reconcile(JSON.parse(text) as Config));
      if (!cfg.modes.some((m) => m.id === modeId())) selectMode(cfg.activeMode);
      ensurePageExists();
      if (selected() && !findButton(selected() ?? "")) setSelected(null);
    });
    lastCoalesce = "";
    scheduleSave();
  }

  function undo() {
    const p = past();
    const prev = p[p.length - 1];
    if (prev === undefined) return;
    setFuture((f) => [...f, snapshot()]);
    setPast(p.slice(0, -1));
    restore(prev);
  }

  function redo() {
    const f = future();
    const next = f[f.length - 1];
    if (next === undefined) return;
    setPast((p) => [...p, snapshot()]);
    setFuture(f.slice(0, -1));
    restore(next);
  }

  // ── lookups ────────────────────────────────────────────────────────────────────────

  const mode = (): Mode | undefined => cfg.modes.find((m) => m.id === modeId());

  function page(): Page | undefined {
    const m = mode();
    const r = pageRef();
    if (!m) return undefined;
    return (r.kind === "page" ? m.pages : (m.folders ?? [])).find((p) => p.id === r.id);
  }

  function findButton(id: string): { mode: Mode; page: Page; button: Button } | undefined {
    for (const m of cfg.modes)
      for (const p of [...m.pages, ...(m.folders ?? [])])
        for (const b of p.buttons) if (b.id === id) return { mode: m, page: p, button: b };
    return undefined;
  }

  /** Same lookup on a draft inside `edit()`. */
  function draftPage(c: Config, ref: PageRef = pageRef(), mId = modeId()): Page | undefined {
    const m = c.modes.find((x) => x.id === mId);
    if (!m) return undefined;
    return (ref.kind === "page" ? m.pages : (m.folders ??= [])).find((p) => p.id === ref.id);
  }

  function selectMode(id: string) {
    const m = cfg.modes.find((x) => x.id === id);
    batch(() => {
      setModeId(id);
      setPageRef({ kind: "page", id: m?.pages[0]?.id ?? "" });
      setSelected(null);
    });
  }

  function ensurePageExists() {
    if (!page()) setPageRef({ kind: "page", id: mode()?.pages[0]?.id ?? "" });
  }

  // ── ids & cells ────────────────────────────────────────────────────────────────────

  function allIds(): Set<string> {
    const ids = new Set<string>();
    for (const m of cfg.modes) {
      ids.add(m.id);
      for (const p of [...m.pages, ...(m.folders ?? [])]) {
        ids.add(p.id);
        for (const b of p.buttons) ids.add(b.id);
      }
    }
    return ids;
  }

  function newId(prefix: string): string {
    const ids = allIds();
    const base = prefix.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 24) || "key";
    for (;;) {
      const id = `${base}-${Math.random().toString(36).slice(2, 7)}`;
      if (!ids.has(id)) return id;
    }
  }

  function freeCell(p: Page, grid: { cols: number; rows: number }, after?: { col: number; row: number }) {
    const taken = new Set(p.buttons.map((b) => `${b.col},${b.row}`));
    const start = after ? after.row * grid.cols + after.col + 1 : 0;
    const total = grid.cols * grid.rows;
    for (let i = 0; i < total; i++) {
      const n = (start + i) % total;
      const col = n % grid.cols;
      const row = Math.floor(n / grid.cols);
      if (!taken.has(`${col},${row}`)) return { col, row };
    }
    return undefined;
  }

  return {
    cfg,
    loaded,
    saveState,
    catalog,
    apps,
    modeId,
    pageRef,
    setPageRef,
    selected,
    setSelected,
    canUndo: () => past().length > 0,
    canRedo: () => future().length > 0,
    load,
    refreshFromPc,
    edit,
    undo,
    redo,
    mode,
    page,
    findButton,
    draftPage,
    selectMode,
    newId,
    freeCell,
  };
}

export const ed = createRoot(createEditor);
export type Editor = typeof ed;
