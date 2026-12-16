// Layout operations used by the editor UI, drag and drop and keyboard shortcuts. Each one
// is a single undo step and keeps the layout valid (unique ids, keys inside the grid, no
// two keys in one cell, folder/mode keys pointing at things that exist).
import { invoke } from "@tauri-apps/api/core";
import { ed, type PageRef } from "./store";
import type { Action, Button, Config, Icon, Mode, Page } from "./types";

export interface KeyDraft {
  label: string;
  icon: Icon;
  action: Action;
  color?: string | null;
  i18n?: { ar?: string | null };
  tile?: boolean;
}

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

function draftMode(c: Config, id = ed.modeId()): Mode | undefined {
  return c.modes.find((m) => m.id === id);
}

/** Adds a key at `cell` (or the first free cell) and selects it. */
export function addKey(draft: KeyDraft, ref: PageRef = ed.pageRef(), cell?: { col: number; row: number }): string | null {
  const m = ed.mode();
  const target = ref.kind === "page" ? m?.pages.find((p) => p.id === ref.id) : m?.folders?.find((p) => p.id === ref.id);
  if (!m || !target) return null;
  const occupied = cell && target.buttons.some((b) => b.col === cell.col && b.row === cell.row);
  const at = cell && !occupied ? cell : ed.freeCell(target, m.grid);
  if (!at) {
    flash(`This page is full. Add a page or make the grid bigger.`);
    return null;
  }
  const id = ed.newId(draft.label || draft.action.type);
  ed.edit((c) => {
    ed.draftPage(c, ref)?.buttons.push({ id, col: at.col, row: at.row, ...clone(draft), i18n: draft.i18n ?? {}, color: draft.color ?? null });
  }, `add-${id}`);
  ed.setPageRef(ref);
  ed.setSelected(id);
  // App keys come with their long-press panel (a separate undo step).
  if (canHavePanel(draft as Button)) void createPanels([id]).catch(() => {});
  return id;
}

/** Moves a key to a cell; a key already there swaps into the old spot. */
export function moveKey(id: string, to: PageRef, cell: { col: number; row: number }) {
  const found = ed.findButton(id);
  if (!found) return;
  const fromRef: PageRef = (found.mode.folders ?? []).some((f) => f.id === found.page.id)
    ? { kind: "folder", id: found.page.id }
    : { kind: "page", id: found.page.id };
  if (fromRef.id === to.id && found.button.col === cell.col && found.button.row === cell.row) return;
  ed.edit((c) => {
    const from = ed.draftPage(c, fromRef, found.mode.id);
    const dest = ed.draftPage(c, to, found.mode.id);
    if (!from || !dest) return;
    const i = from.buttons.findIndex((b) => b.id === id);
    const key = from.buttons[i];
    if (!key) return;
    const other = dest.buttons.find((b) => b.col === cell.col && b.row === cell.row && b.id !== id);
    if (other) {
      if (from === dest) {
        other.col = key.col;
        other.row = key.row;
      } else {
        // Swap across pages.
        dest.buttons.splice(dest.buttons.indexOf(other), 1);
        other.col = key.col;
        other.row = key.row;
        from.buttons.push(other);
      }
    }
    if (from !== dest) {
      from.buttons.splice(from.buttons.indexOf(key), 1);
      dest.buttons.push(key);
    }
    key.col = cell.col;
    key.row = cell.row;
  });
}

/** Moves a key onto another page or folder, into its first free cell. */
export function moveKeyToPage(id: string, to: PageRef) {
  const m = ed.mode();
  const dest = to.kind === "page" ? m?.pages.find((p) => p.id === to.id) : m?.folders?.find((p) => p.id === to.id);
  if (!m || !dest || dest.buttons.some((b) => b.id === id)) return;
  const cell = ed.freeCell(dest, m.grid);
  if (!cell) return flash("That page is full.");
  moveKey(id, to, cell);
}

export function deleteKey(id: string) {
  ed.edit((c) => {
    for (const m of c.modes) {
      let panel: string | undefined;
      for (const p of [...m.pages, ...(m.folders ?? [])]) {
        const i = p.buttons.findIndex((b) => b.id === id);
        if (i >= 0) panel = p.buttons.splice(i, 1)[0]?.panel;
      }
      // Its panel goes with it, unless a duplicate of the key still uses it.
      if (panel && !usesPanel(m, panel)) m.folders = (m.folders ?? []).filter((f) => f.id !== panel);
    }
  });
  if (ed.selected() === id) ed.setSelected(null);
}

export function duplicateKey(id: string) {
  const found = ed.findButton(id);
  if (!found) return;
  const ref = refOf(found.mode, found.page);
  const cell = ed.freeCell(found.page, found.mode.grid, found.button);
  if (!cell) return flash("No free cell on this page.");
  const copy: Button = { ...clone(found.button), id: ed.newId(found.button.label), ...cell };
  ed.edit((c) => ed.draftPage(c, ref, found.mode.id)?.buttons.push(copy));
  ed.setSelected(copy.id);
}

// Copy / paste between pages and modes (in-app clipboard).
let clipboard: KeyDraft | null = null;
export function copyKey(id: string) {
  const b = ed.findButton(id)?.button;
  if (b) clipboard = clone({ label: b.label, icon: b.icon, action: b.action, color: b.color, i18n: b.i18n, ...(b.tile ? { tile: true } : {}) });
}
export function pasteKey() {
  if (!clipboard) return;
  const draft = clone(clipboard);
  // A folder key only makes sense in the mode that owns the folder.
  const folder = draft.action.type === "deck.folder" ? String(draft.action.folder ?? "") : "";
  if (folder && !(ed.mode()?.folders ?? []).some((f) => f.id === folder)) return flash("Folder keys can only be pasted in their own mode.");
  addKey(draft);
}

export function updateKey(id: string, fn: (b: Button) => void, coalesce?: string) {
  ed.edit((c) => {
    for (const m of c.modes)
      for (const p of [...m.pages, ...(m.folders ?? [])]) {
        const b = p.buttons.find((x) => x.id === id);
        if (b) fn(b);
      }
  }, coalesce);
}

export function refOf(m: Mode, p: Page): PageRef {
  return (m.folders ?? []).some((f) => f.id === p.id) ? { kind: "folder", id: p.id } : { kind: "page", id: p.id };
}

// ── pages & folders ──────────────────────────────────────────────────────────────────

export function addPage() {
  const m = ed.mode();
  if (!m) return;
  const id = ed.newId(`${m.id}-page`);
  ed.edit((c) => draftMode(c)?.pages.push({ id, buttons: [] }));
  ed.setPageRef({ kind: "page", id });
  ed.setSelected(null);
}

export function deletePage(id: string) {
  const m = ed.mode();
  if (!m || m.pages.length <= 1) return flash("A mode needs at least one page.");
  const idx = m.pages.findIndex((p) => p.id === id);
  ed.edit((c) => {
    const dm = draftMode(c);
    if (dm) dm.pages = dm.pages.filter((p) => p.id !== id);
  });
  const next = m.pages[Math.max(0, idx - 1)]?.id ?? m.pages[0]?.id ?? "";
  ed.setPageRef({ kind: "page", id: next === id ? (ed.mode()?.pages[0]?.id ?? "") : next });
  ed.setSelected(null);
}

/** Creates a folder plus the key that opens it, on the current page. */
export function addFolder(name = "Folder") {
  const m = ed.mode();
  const p = ed.page();
  if (!m || !p) return;
  const cell = ed.freeCell(p, m.grid);
  if (!cell) return flash("This page is full. Make room for the folder key first.");
  const folderId = ed.newId(`${m.id}-folder`);
  const keyId = ed.newId(name);
  const here = ed.pageRef();
  ed.edit((c) => {
    const dm = draftMode(c);
    if (!dm) return;
    (dm.folders ??= []).push({ id: folderId, buttons: [] });
    ed.draftPage(c, here)?.buttons.push({
      id: keyId,
      ...cell,
      label: name,
      i18n: {},
      icon: { kind: "builtin", name: "folder" },
      color: null,
      action: { type: "deck.folder", folder: folderId },
    });
  });
  ed.setSelected(keyId);
}

export function deleteFolder(id: string) {
  ed.edit((c) => {
    const dm = draftMode(c);
    if (!dm) return;
    dm.folders = (dm.folders ?? []).filter((f) => f.id !== id);
    for (const p of [...dm.pages, ...dm.folders]) {
      p.buttons = p.buttons.filter((b) => !(b.action.type === "deck.folder" && b.action.folder === id));
      for (const b of p.buttons) if (b.panel === id) delete b.panel;
    }
  });
  ed.setPageRef({ kind: "page", id: ed.mode()?.pages[0]?.id ?? "" });
  ed.setSelected(null);
}

/** Name shown for a folder: the label of the key that opens it. */
export function folderName(m: Mode, folderId: string): string {
  for (const p of [...m.pages, ...(m.folders ?? [])])
    for (const b of p.buttons) if (b.action.type === "deck.folder" && b.action.folder === folderId) return b.label;
  for (const p of [...m.pages, ...(m.folders ?? [])]) for (const b of p.buttons) if (b.panel === folderId) return `${b.label} panel`;
  return "Folder";
}

// ── app panels (long-press) ──────────────────────────────────────────────────────────

export function usesPanel(m: Mode, folderId: string): boolean {
  return [...m.pages, ...(m.folders ?? [])].some((p) => p.buttons.some((b) => b.panel === folderId));
}

/** Keys that can get a panel: ones that open or focus an app. */
export function canHavePanel(b: Button): boolean {
  return b.action.type === "app.open" || b.action.type === "app.focus";
}

type PanelDrafts = KeyDraft[];
/** One panel per key, sized for the key's own mode (OBS fits as many scenes as there is room for). */
const fetchPanels = (keys: { action: Action; fit: number }[]) =>
  Promise.all(keys.map((k) => invoke<PanelDrafts[]>("app_panels", { actions: [k.action], fit: k.fit }).then((r) => r[0] ?? [])));

/**
 * Gives app keys a long-press panel with the app's important controls. With `replace`, keys
 * that already have one get it rebuilt (new OBS scenes, a newer preset). Returns how many.
 */
async function createPanels(keyIds: string[], replace = false): Promise<number> {
  const found = keyIds.map((id) => ed.findButton(id)).filter((f) => !!f && (replace || !f.button.panel) && canHavePanel(f.button));
  if (found.length === 0) return 0;
  const panels = await fetchPanels(found.map((f) => ({ action: f!.button.action, fit: f!.mode.grid.cols * f!.mode.grid.rows })));
  const taken = new Set<string>();
  const plan: { modeId: string; keyId: string; folderId: string; old?: string; buttons: Button[] }[] = [];
  found.forEach((f, i) => {
    const drafts = panels[i] ?? [];
    if (!f || drafts.length === 0) return;
    const { cols, rows } = f.mode.grid;
    const fresh = (base: string) => {
      let id = ed.newId(base);
      while (taken.has(id)) id = ed.newId(base);
      taken.add(id);
      return id;
    };
    const folderId = fresh(`${f.button.label} panel`);
    const buttons = drafts.slice(0, cols * rows).map((d, n) => ({
      id: fresh(`${f.button.label} ${d.label}`),
      col: n % cols,
      row: Math.floor(n / cols),
      label: d.label,
      i18n: d.i18n ?? {},
      icon: d.icon,
      color: f.button.color ?? null,
      action: d.action,
    }));
    plan.push({ modeId: f.mode.id, keyId: f.button.id, folderId, old: f.button.panel, buttons });
  });
  if (plan.length === 0) return 0;
  ed.edit((c) => {
    for (const p of plan) {
      const m = c.modes.find((x) => x.id === p.modeId);
      const key = m && [...m.pages, ...(m.folders ?? [])].flatMap((pg) => pg.buttons).find((b) => b.id === p.keyId);
      if (!m || !key || key.panel !== p.old) continue;
      (m.folders ??= []).push({ id: p.folderId, buttons: p.buttons });
      key.panel = p.folderId;
      if (p.old && !usesPanel(m, p.old)) m.folders = m.folders.filter((f) => f.id !== p.old);
    }
  });
  return plan.length;
}

export async function addPanel(keyId: string) {
  try {
    const n = await createPanels([keyId]);
    if (n === 0) return flash("This app has no program name to control. Set “Process name” first.");
    const panel = ed.findButton(keyId)?.button.panel;
    if (panel) ed.setPageRef({ kind: "folder", id: panel });
  } catch (e) {
    flash(`Could not make the panel: ${String(e)}`);
  }
}

/** Rebuilds a key's panel from scratch (picks up new OBS scenes). One undo step. */
export async function refreshPanel(keyId: string) {
  const wasOpen = ed.pageRef().id === ed.findButton(keyId)?.button.panel;
  try {
    if ((await createPanels([keyId], true)) === 0) return flash("This app has no program name to control.");
    const panel = ed.findButton(keyId)?.button.panel;
    if (panel && wasOpen) ed.setPageRef({ kind: "folder", id: panel });
    flash("Panel rebuilt. Ctrl+Z brings the old one back.");
  } catch (e) {
    flash(`Could not rebuild the panel: ${String(e)}`);
  }
}

/** One click: every app key in every mode that has no panel yet gets one. */
export async function addPanelsEverywhere() {
  const ids = ed.cfg.modes.flatMap((m) => [...m.pages, ...(m.folders ?? [])].flatMap((p) => p.buttons)).filter((b) => canHavePanel(b) && !b.panel).map((b) => b.id);
  try {
    const n = await createPanels(ids);
    flash(n === 0 ? "Every app key already has a panel." : `${n} app ${n === 1 ? "key has" : "keys have"} a long-press panel now. Ctrl+Z undoes it.`);
  } catch (e) {
    flash(`Could not make the panels: ${String(e)}`);
  }
}

/** Where "Back" goes from a folder: the page holding the key that opens it. */
export function parentOf(m: Mode, folderId: string): PageRef {
  for (const p of [...m.pages, ...(m.folders ?? [])])
    if (p.id !== folderId && p.buttons.some((b) => b.panel === folderId || (b.action.type === "deck.folder" && b.action.folder === folderId))) return refOf(m, p);
  return { kind: "page", id: m.pages[0]?.id ?? "" };
}

export function removePanel(keyId: string) {
  const found = ed.findButton(keyId);
  const panel = found?.button.panel;
  if (!found || !panel) return;
  ed.edit((c) => {
    const m = c.modes.find((x) => x.id === found.mode.id);
    if (!m) return;
    for (const p of [...m.pages, ...(m.folders ?? [])]) for (const b of p.buttons) if (b.id === keyId) delete b.panel;
    if (!usesPanel(m, panel)) m.folders = (m.folders ?? []).filter((f) => f.id !== panel);
  });
  if (ed.pageRef().id === panel) ed.setPageRef({ kind: "page", id: ed.mode()?.pages[0]?.id ?? "" });
}

// ── grid ─────────────────────────────────────────────────────────────────────────────

/** Changes the grid; keys that no longer fit move to free cells or a new page. */
export function setGrid(cols: number, rows: number) {
  const m = ed.mode();
  if (!m) return;
  cols = Math.min(12, Math.max(1, cols));
  rows = Math.min(8, Math.max(1, rows));
  if (cols === m.grid.cols && rows === m.grid.rows) return;
  ed.edit((c) => {
    const dm = draftMode(c);
    if (!dm) return;
    dm.grid = { cols, rows };
    const overflow: Button[] = [];
    for (const p of [...dm.pages, ...(dm.folders ?? [])]) {
      const out = p.buttons.filter((b) => b.col >= cols || b.row >= rows);
      p.buttons = p.buttons.filter((b) => b.col < cols && b.row < rows);
      for (const b of out) {
        const cell = ed.freeCell(p, dm.grid);
        if (cell) p.buttons.push({ ...b, ...cell });
        else overflow.push(b);
      }
    }
    // Whatever still does not fit goes onto new pages at the end.
    while (overflow.length) {
      const pg: Page = { id: ed.newId(`${dm.id}-page`), buttons: [] };
      for (let i = 0; i < cols * rows && overflow.length; i++) {
        const b = overflow.shift();
        if (b) pg.buttons.push({ ...b, col: i % cols, row: Math.floor(i / cols) });
      }
      dm.pages.push(pg);
    }
  });
}

// ── modes ────────────────────────────────────────────────────────────────────────────

const ACCENTS = ["#5EF2B5", "#FF6B81", "#7AA2FF", "#B794FF", "#FFB547", "#4FD1E8", "#FF8A5B", "#E8A0FF"];

export function addMode() {
  const id = ed.newId("mode");
  const accent = ACCENTS[ed.cfg.modes.length % ACCENTS.length] ?? "#5EF2B5";
  ed.edit((c) => {
    c.modes.push({ id, name: "New mode", i18n: {}, accent, grid: { cols: 5, rows: 3 }, pages: [{ id: `${id}-1`, buttons: [] }], folders: [], auto: null });
  });
  ed.selectMode(id);
}

export function deleteMode(id: string) {
  if (ed.cfg.modes.length <= 1) return flash("You need at least one mode.");
  ed.edit((c) => {
    c.modes = c.modes.filter((m) => m.id !== id);
    const first = c.modes[0]?.id ?? "";
    if (c.activeMode === id) c.activeMode = first;
    if (c.settings.homeMode === id) c.settings.homeMode = null;
    for (const m of c.modes)
      for (const p of [...m.pages, ...(m.folders ?? [])]) p.buttons = p.buttons.filter((b) => !(b.action.type === "deck.mode" && b.action.mode === id));
  });
  ed.selectMode(ed.cfg.modes[0]?.id ?? "");
}

export function updateSettings(fn: (s: Config["settings"]) => void) {
  ed.edit((c) => fn(c.settings));
}

export function updateMode(fn: (m: Mode) => void, coalesce?: string) {
  const id = ed.modeId();
  ed.edit((c) => {
    const m = c.modes.find((x) => x.id === id);
    if (m) fn(m);
  }, coalesce);
}

export function moveMode(id: string, by: -1 | 1) {
  ed.edit((c) => {
    const i = c.modes.findIndex((m) => m.id === id);
    const j = i + by;
    if (i < 0 || j < 0 || j >= c.modes.length) return;
    const [m] = c.modes.splice(i, 1);
    if (m) c.modes.splice(j, 0, m);
  });
}

// ── notices ──────────────────────────────────────────────────────────────────────────

type Listener = (text: string) => void;
let listener: Listener = () => {};
export function onFlash(l: Listener) {
  listener = l;
}
export function flash(text: string) {
  listener(text);
}
