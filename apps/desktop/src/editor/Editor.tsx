// The deck editor: modes on top, library on the left, the phone in the middle, the
// inspector on the right. Changes save by themselves and show on the phone right away.
import { createEffect, createSignal, For, on, onCleanup, onMount, Show, type JSX } from "solid-js";
import { listen } from "@tauri-apps/api/event";
import { IconSprite } from "../../../phone/src/components/Icons";
import type { DropTarget, Payload } from "./drag";
import { Inspector } from "./Inspector";
import { Library } from "./Library";
import { addKey, addMode, copyKey, deleteKey, duplicateKey, moveKey, moveKeyToPage, onFlash, pasteKey } from "./ops";
import { Preview } from "./Preview";
import { ed } from "./store";
import { Ic, I } from "./ui";
import "./editor.css";

function onDrop(p: Payload, t: DropTarget) {
  if (p.kind === "key") {
    if (t.kind === "trash") deleteKey(p.id);
    else if (t.kind === "cell") moveKey(p.id, t.ref, { col: t.col, row: t.row });
    else moveKeyToPage(p.id, t.ref);
    return;
  }
  if (t.kind === "trash") return;
  const id = t.kind === "cell" ? addKey(p.draft, t.ref, { col: t.col, row: t.row }) : addKey(p.draft, t.ref);
  if (id) p.after?.(id);
}

function typing(e: KeyboardEvent): boolean {
  const el = e.target as HTMLElement | null;
  return !!el && (el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName));
}

function SaveBadge(): JSX.Element {
  const s = () => ed.saveState();
  return (
    <span class="save" data-state={s().kind} role="status" title={s().kind === "error" ? (s() as { message: string }).message : undefined}>
      <i />
      {{ idle: "All changes saved", saving: "Saving…", saved: "Saved · live on phone", error: "Not saved" }[s().kind]}
    </span>
  );
}

export function Editor(): JSX.Element {
  const [search, setSearch] = createSignal("");
  const [toast, setToast] = createSignal<string | null>(null);
  let toastTimer: number | undefined;

  function flashText(text: string) {
    setToast(text);
    clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => setToast(null), 4200);
  }
  onFlash(flashText);

  // A refused save (e.g. the file on disk changed shape) is explained once, not just badged.
  createEffect(
    on(ed.saveState, (s) => {
      if (s.kind === "error") flashText(`Not saved: ${s.message}. Undo the last change or fix it, and it saves again.`);
    }),
  );

  onMount(() => {
    void ed.load().catch((e: unknown) => setToast(`Could not load the layout: ${String(e)}`));
    let un: (() => void) | undefined;
    void listen("hub", () => void ed.refreshFromPc()).then((f) => (un = f));

    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const k = e.key.toLowerCase();
      if (mod && k === "f") {
        e.preventDefault();
        document.getElementById("library-search")?.focus();
        return;
      }
      if (mod && (k === "z" || k === "y")) {
        // Inside a text field, let the field undo its own typing first.
        if (typing(e)) return;
        e.preventDefault();
        if (k === "y" || e.shiftKey) ed.redo();
        else ed.undo();
        return;
      }
      if (typing(e)) return;
      const sel = ed.selected();
      if (mod && k === "v") return (e.preventDefault(), pasteKey());
      if (!sel) return;
      if (e.key === "Delete" || e.key === "Backspace") return (e.preventDefault(), deleteKey(sel));
      if (mod && k === "d") return (e.preventDefault(), duplicateKey(sel));
      if (mod && k === "c") return (e.preventDefault(), copyKey(sel));
      if (mod && k === "x") return (e.preventDefault(), copyKey(sel), deleteKey(sel));
      if (e.key === "Escape") return ed.setSelected(null);
      const arrows: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
      const d = arrows[e.key];
      const found = ed.findButton(sel);
      if (d && found) {
        e.preventDefault();
        const col = found.button.col + d[0];
        const row = found.button.row + d[1];
        if (col < 0 || row < 0 || col >= found.mode.grid.cols || row >= found.mode.grid.rows) return;
        if (e.altKey) moveKey(sel, ed.pageRef(), { col, row });
        else {
          const next = found.page.buttons.find((b) => b.col === col && b.row === row);
          if (next) ed.setSelected(next.id);
        }
      }
    };
    window.addEventListener("keydown", onKey);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey);
      un?.();
    });
  });

  return (
    <div class="editor">
      <IconSprite />
      <div class="editor-bar">
        <div class="mode-tabs" role="tablist" aria-label="Modes">
          <For each={ed.cfg.modes}>
            {(m) => (
              <button
                type="button"
                role="tab"
                class="mode-tab"
                aria-selected={ed.modeId() === m.id}
                style={{ "--accent": m.accent }}
                onClick={() => ed.selectMode(m.id)}
              >
                <i class="swatch" />
                {m.name || "Untitled"}
                <Show when={ed.cfg.activeMode === m.id}>
                  <span class="live" title="Showing on the phone now">
                    Live
                  </span>
                </Show>
              </button>
            )}
          </For>
          <button type="button" class="mode-tab add" onClick={addMode} title="Add a mode">
            <Ic d={I.plus} /> Mode
          </button>
        </div>
        <div class="row">
          <SaveBadge />
          <div class="history">
            <button type="button" class="icon-btn" aria-label="Undo" title="Undo (Ctrl+Z)" disabled={!ed.canUndo()} onClick={ed.undo}>
              <Ic d={I.undo} />
            </button>
            <button type="button" class="icon-btn" aria-label="Redo" title="Redo (Ctrl+Y)" disabled={!ed.canRedo()} onClick={ed.redo}>
              <Ic d={I.redo} />
            </button>
          </div>
        </div>
      </div>

      <Show when={ed.loaded()} fallback={<div class="editor-loading" aria-busy="true" />}>
        <div class="editor-body">
          <Library onDrop={onDrop} search={search} setSearch={setSearch} />
          <Preview onDrop={onDrop} />
          <Inspector />
        </div>
      </Show>

      <div class="editor-hints" aria-hidden="true">
        <span><kbd>Drag</kbd> move or swap</span>
        <span><kbd>Alt</kbd>+<kbd>←↑→↓</kbd> nudge</span>
        <span><kbd>Ctrl D</kbd> duplicate</span>
        <span><kbd>Ctrl C</kbd>/<kbd>V</kbd> copy, paste</span>
        <span><kbd>Del</kbd> delete</span>
        <span><kbd>Ctrl Z</kbd>/<kbd>Y</kbd> undo, redo</span>
      </div>

      <Show when={toast()}>
        <div class="toast" role="alert">
          <Ic d={I.warn} />
          {toast()}
        </div>
      </Show>
    </div>
  );
}
