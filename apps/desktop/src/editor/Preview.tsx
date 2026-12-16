// The centre of the editor: a landscape phone showing the deck exactly as the phone draws
// it (same key markup and styles), with drop targets on every cell and page tab.
import { createEffect, createMemo, For, Index, on, onMount, Show, type JSX } from "solid-js";
import { Glyph } from "../../../phone/src/components/Icons";
import { beginDrag, dragging, over, type DropTarget, type Payload } from "./drag";
import { addFolder, addPage, deleteFolder, deletePage, folderName, parentOf, setGrid, usesPanel } from "./ops";
import { ed, type PageRef } from "./store";
import type { Button, Icon, Mode } from "./types";
import { Ic, I } from "./ui";

/** Icons saved by the PC are served to the editor through the app's own `sdm:` protocol. */
const ICON_BASE: string = (globalThis as { __SDM_ICON_BASE__?: string }).__SDM_ICON_BASE__ ?? "http://sdm.localhost/";
export function iconUrl(src: string): string {
  return `${ICON_BASE}${src.replace(/^\/+/, "")}`;
}

/** Stable per-key offset so idle motion is not synchronised (same as the phone). */
function phase(id: string, period: number): string {
  let h = 2166136261;
  for (let i = 0; i < id.length; i++) h = Math.imul(h ^ id.charCodeAt(i), 16777619);
  return `${-((h >>> 0) % (period * 1000)) / 1000}s`;
}

export function KeyIcon(props: { icon: Icon; class?: string }): JSX.Element {
  return (
    <Show
      when={props.icon.kind !== "none"}
      fallback={<span class="glyph-key" />}
    >
      <Show when={props.icon.kind === "builtin" && props.icon} keyed>
        {(i) => <Glyph name={(i as { name: string }).name} class={props.class ?? "glyph glyph-key"} />}
      </Show>
      <Show when={props.icon.kind === "emoji" && props.icon} keyed>
        {(i) => <span class="emoji">{(i as { value: string }).value}</span>}
      </Show>
      <Show when={props.icon.kind === "image" && props.icon} keyed>
        {(i) => <img class="img-icon" src={iconUrl((i as { src: string }).src)} alt="" draggable={false} />}
      </Show>
    </Show>
  );
}

function PreviewKey(props: { b: Button; mode: Mode; refKind: PageRef["kind"]; refId: string; onDrop: (p: Payload, t: DropTarget) => void }): JSX.Element {
  let el!: HTMLButtonElement;
  let lastRect: DOMRect | null = null;

  // FLIP: when the key changes cell, glide from the old spot to the new one with a spring.
  createEffect(
    on(
      () => [props.b.col, props.b.row, props.mode.grid.cols, props.mode.grid.rows],
      () => {
        const now = el.getBoundingClientRect();
        if (lastRect && (lastRect.left !== now.left || lastRect.top !== now.top) && !dragging()) {
          const dx = lastRect.left - now.left;
          const dy = lastRect.top - now.top;
          el.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "translate(0, 0)" }], {
            duration: 420,
            easing: getComputedStyle(document.documentElement).getPropertyValue("--ease-spring").trim() || "ease-out",
          });
        }
        lastRect = now;
      },
    ),
  );
  onMount(() => (lastRect = el.getBoundingClientRect()));

  const color = () => props.b.color || props.mode.accent;
  const isTarget = () => {
    const o = over();
    return o?.kind === "cell" && o.ref.id === props.refId && o.col === props.b.col && o.row === props.b.row;
  };

  return (
    <button
      ref={el}
      type="button"
      class="key preview-key"
      classList={{
        selected: ed.selected() === props.b.id,
        "is-folder": props.b.action.type === "deck.folder",
        "has-panel": !!props.b.panel,
        lifted: dragging()?.kind === "key" && (dragging() as { id: string }).id === props.b.id,
        "drop-swap": isTarget(),
        "is-tile": !!props.b.tile && props.b.icon.kind === "image",
      }}
      style={{
        "grid-column": `${props.b.col + 1}`,
        "grid-row": `${props.b.row + 1}`,
        "--c": color(),
        "--glow-delay": phase(props.b.id, 7),
        "--float-delay": phase(`${props.b.id}~`, 6),
      }}
      data-drop="cell"
      data-ref-kind={props.refKind}
      data-ref-id={props.refId}
      data-col={props.b.col}
      data-row={props.b.row}
      aria-label={props.b.label}
      aria-pressed={ed.selected() === props.b.id}
      onPointerDown={(e) => {
        lastRect = el.getBoundingClientRect();
        beginDrag(e, { kind: "key", id: props.b.id }, el, props.onDrop, () => ed.setSelected(props.b.id));
      }}
      onDblClick={() => {
        if (props.b.action.type === "deck.folder") ed.setPageRef({ kind: "folder", id: String(props.b.action.folder ?? "") });
        else if (props.b.panel) ed.setPageRef({ kind: "folder", id: props.b.panel });
      }}
    >
      <span class="key-shadow" aria-hidden="true" />
      <span class="key-body">
        <span class="ring" aria-hidden="true">
          <span class="sweep" />
        </span>
        <span class="face">
          <Show when={props.b.tile && props.b.icon.kind === "image" && props.b.icon} keyed>
            {(i) => <img class="tile-img" src={iconUrl((i as { src: string }).src)} alt="" draggable={false} />}
          </Show>
          <span class="light" aria-hidden="true" />
          <span class="float" aria-hidden="true">
            <span class="react">
              <KeyIcon icon={props.b.icon} />
            </span>
          </span>
          <span class="label">{props.b.label || " "}</span>
          <Show when={props.b.panel}>
            <span class="panel-mark" aria-hidden="true">
              <i />
              <i />
              <i />
            </span>
          </Show>
        </span>
      </span>
    </button>
  );
}

export function Preview(props: { onDrop: (p: Payload, t: DropTarget) => void }): JSX.Element {
  const mode = () => ed.mode();
  const page = () => ed.page();
  const ref = () => ed.pageRef();
  const cells = createMemo(() => {
    const m = mode();
    if (!m) return [];
    const out: { col: number; row: number }[] = [];
    for (let row = 0; row < m.grid.rows; row++) for (let col = 0; col < m.grid.cols; col++) out.push({ col, row });
    return out;
  });
  const isOver = (t: DropTarget) => JSON.stringify(over()) === JSON.stringify(t);

  return (
    <Show when={mode()}>
      {(m) => (
        <div class="preview" style={{ "--accent": m().accent }}>
          <div class="preview-toolbar">
            <div class="crumbs">
              <span class="crumb-mode">
                <i class="swatch" style={{ background: m().accent }} />
                {m().name}
              </span>
              <Ic d={I.chevron} class="ic crumb-sep" />
              <span>
                {ref().kind === "folder"
                  ? folderName(m(), ref().id)
                  : `Page ${m().pages.findIndex((p) => p.id === ref().id) + 1} of ${m().pages.length}`}
              </span>
            </div>
            <div class="grid-size" role="group" aria-label="Grid size">
              <span class="muted small">Grid</span>
              <Stepper value={m().grid.cols} min={1} max={12} label="Columns" onChange={(v) => setGrid(v, m().grid.rows)} />
              <span class="times">×</span>
              <Stepper value={m().grid.rows} min={1} max={8} label="Rows" onChange={(v) => setGrid(m().grid.cols, v)} />
            </div>
          </div>

          <div class="phone">
            <div class="phone-screen">
              <div class="phone-bar">
                <div class="phone-modes">
                  <For each={ed.cfg.modes.slice(0, 6)}>
                    {(x) => (
                      <span class="phone-mode" classList={{ on: x.id === m().id }} style={{ "--accent": x.accent }}>
                        <i />
                        {x.name}
                      </span>
                    )}
                  </For>
                </div>
                <span class="phone-pill">
                  <i />
                  Connected
                </span>
              </div>
              <Show when={ref().kind === "folder"}>
                <div class="phone-folder-head">
                  <button type="button" class="folder-back" onClick={() => ed.setPageRef(parentOf(m(), ref().id))}>
                    <Glyph name="back" class="glyph" />
                    <span>Back</span>
                  </button>
                  <span class="folder-title">{folderName(m(), ref().id)}</span>
                </div>
              </Show>
              <div
                class="page preview-grid"
                style={{
                  "grid-template-columns": `repeat(${m().grid.cols}, minmax(0, 1fr))`,
                  "grid-template-rows": `repeat(${m().grid.rows}, minmax(0, 1fr))`,
                }}
              >
                <Index each={cells()}>
                  {(c) => (
                    <div
                      class="cell"
                      classList={{ over: isOver({ kind: "cell", ref: ref(), col: c().col, row: c().row }) }}
                      style={{ "grid-column": `${c().col + 1}`, "grid-row": `${c().row + 1}` }}
                      data-drop="cell"
                      data-ref-kind={ref().kind}
                      data-ref-id={ref().id}
                      data-col={c().col}
                      data-row={c().row}
                      onClick={() => ed.setSelected(null)}
                    >
                      <Ic d={I.plus} class="ic cell-plus" />
                    </div>
                  )}
                </Index>
                <Show when={page() && page()!.buttons.length === 0 && !dragging()}>
                  <div class="empty-page" aria-hidden="true">
                    <Glyph name="plus" class="glyph" />
                    <span>{ref().kind === "folder" ? "Empty folder" : "Empty page"}</span>
                    <small>Drag an app or action here from the list on the left</small>
                  </div>
                </Show>
                <Show when={page()} keyed>
                  {(p) => (
                    <For each={p.buttons}>
                      {(b) => <PreviewKey b={b} mode={m()} refKind={ref().kind} refId={p.id} onDrop={props.onDrop} />}
                    </For>
                  )}
                </Show>
              </div>
              <Show when={ref().kind === "page" && m().pages.length > 1}>
                <div class="dots">
                  <For each={m().pages}>{(p) => <span class="dot" aria-selected={p.id === ref().id} />}</For>
                </div>
              </Show>
            </div>
          </div>

          <div class="pages-bar">
            <div class="tabs" role="tablist" aria-label="Pages">
              <For each={m().pages}>
                {(p, i) => (
                  <button
                    type="button"
                    role="tab"
                    class="tab"
                    classList={{ over: isOver({ kind: "page", ref: { kind: "page", id: p.id } }) }}
                    aria-selected={ref().kind === "page" && ref().id === p.id}
                    data-drop="page"
                    data-ref-kind="page"
                    data-ref-id={p.id}
                    onClick={() => {
                      ed.setPageRef({ kind: "page", id: p.id });
                      ed.setSelected(null);
                    }}
                  >
                    Page {i() + 1}
                    <span class="tab-count">{p.buttons.length}</span>
                  </button>
                )}
              </For>
              <button type="button" class="tab tab-add" onClick={addPage} title="Add a page">
                <Ic d={I.plus} />
              </button>
              <span class="tabs-sep" />
              {/* App panels are opened from their key ("Edit panel" or double-click), so only the
                  one being edited shows here; ordinary folders are always listed. */}
              <For each={(m().folders ?? []).filter((f) => !usesPanel(m(), f.id) || ref().id === f.id)}>
                {(f) => (
                  <button
                    type="button"
                    role="tab"
                    class="tab tab-folder"
                    classList={{ over: isOver({ kind: "page", ref: { kind: "folder", id: f.id } }) }}
                    aria-selected={ref().kind === "folder" && ref().id === f.id}
                    data-drop="page"
                    data-ref-kind="folder"
                    data-ref-id={f.id}
                    onClick={() => {
                      ed.setPageRef({ kind: "folder", id: f.id });
                      ed.setSelected(null);
                    }}
                  >
                    <Glyph name="folder" class="glyph tab-glyph" />
                    {folderName(m(), f.id)}
                    <span class="tab-count">{f.buttons.length}</span>
                  </button>
                )}
              </For>
              <button type="button" class="tab tab-add" onClick={() => addFolder()} title="Add a folder">
                <Glyph name="folder" class="glyph tab-glyph" />
                <Ic d={I.plus} />
              </button>
            </div>
            <div class="pages-actions">
              <Show when={dragging()?.kind === "key"}>
                <div class="trash" classList={{ over: isOver({ kind: "trash" }) }} data-drop="trash">
                  <Ic d={I.trash} />
                  Drop to delete
                </div>
              </Show>
              <Show when={!dragging()}>
                <Show
                  when={ref().kind === "folder"}
                  fallback={
                    <button type="button" class="btn ghost sm" disabled={m().pages.length <= 1} onClick={() => deletePage(ref().id)}>
                      <Ic d={I.trash} /> Delete page
                    </button>
                  }
                >
                  <button type="button" class="btn ghost sm" onClick={() => deleteFolder(ref().id)}>
                    <Ic d={I.trash} /> Delete folder
                  </button>
                </Show>
              </Show>
            </div>
          </div>
        </div>
      )}
    </Show>
  );
}

export function Stepper(props: { value: number; min: number; max: number; label: string; onChange: (v: number) => void }): JSX.Element {
  return (
    <span class="stepper" aria-label={props.label}>
      <button type="button" aria-label={`Fewer ${props.label.toLowerCase()}`} disabled={props.value <= props.min} onClick={() => props.onChange(props.value - 1)}>
        <Ic d={I.minus} />
      </button>
      <span class="stepper-value">{props.value}</span>
      <button type="button" aria-label={`More ${props.label.toLowerCase()}`} disabled={props.value >= props.max} onClick={() => props.onChange(props.value + 1)}>
        <Ic d={I.plus} />
      </button>
    </span>
  );
}
