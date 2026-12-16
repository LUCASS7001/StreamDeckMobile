// Pointer-based drag and drop for the editor. Native HTML5 drag shows a flat, laggy ghost
// in WebView2; this one moves a real copy of the key on the compositor (transform only)
// and finds drop targets by `data-drop` attributes under the pointer.
import { createSignal } from "solid-js";
import type { PageRef } from "./store";
import type { KeyDraft } from "./ops";

export type Payload =
  | { kind: "key"; id: string }
  | { kind: "new"; draft: KeyDraft; after?: (id: string) => void };

export type DropTarget =
  | { kind: "cell"; ref: PageRef; col: number; row: number }
  | { kind: "page"; ref: PageRef }
  | { kind: "trash" };

const START_PX = 5;

const [dragging, setDragging] = createSignal<Payload | null>(null);
const [over, setOver] = createSignal<DropTarget | null>(null);
export { dragging, over };

export function sameTarget(a: DropTarget | null, b: DropTarget | null): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

function targetAt(x: number, y: number): DropTarget | null {
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop]");
  if (!el) return null;
  const d = el.dataset;
  const ref = (): PageRef => ({ kind: d.refKind === "folder" ? "folder" : "page", id: d.refId ?? "" });
  switch (d.drop) {
    case "cell":
      return { kind: "cell", ref: ref(), col: Number(d.col), row: Number(d.row) };
    case "page":
      return { kind: "page", ref: ref() };
    case "trash":
      return { kind: "trash" };
    default:
      return null;
  }
}

/**
 * Call from `pointerdown`. A press without movement is a click (`onClick`); moving past a
 * few pixels starts the drag. `source` is copied as the drag ghost.
 */
export function beginDrag(
  e: PointerEvent,
  payload: Payload,
  source: HTMLElement,
  onDrop: (p: Payload, t: DropTarget) => void,
  onClick?: () => void,
) {
  if (e.button !== 0) return;
  const startX = e.clientX;
  const startY = e.clientY;
  const rect = source.getBoundingClientRect();
  const offX = startX - rect.left;
  const offY = startY - rect.top;
  let ghost: HTMLElement | null = null;
  let raf = 0;
  let last = { x: startX, y: startY };

  function place() {
    raf = 0;
    if (!ghost) return;
    ghost.style.transform = `translate(${last.x - offX}px, ${last.y - offY}px) scale(1.06) rotate(-1.5deg)`;
    const t = targetAt(last.x, last.y);
    if (!sameTarget(t, over())) setOver(t);
  }

  function start() {
    ghost = source.cloneNode(true) as HTMLElement;
    ghost.classList.add("drag-ghost");
    ghost.removeAttribute("data-drop");
    Object.assign(ghost.style, {
      position: "fixed",
      left: "0",
      top: "0",
      width: `${rect.width}px`,
      height: `${rect.height}px`,
      margin: "0",
      zIndex: "1000",
      pointerEvents: "none",
    });
    document.body.appendChild(ghost);
    document.body.classList.add("is-dragging");
    setDragging(payload);
    place();
  }

  function move(ev: PointerEvent) {
    last = { x: ev.clientX, y: ev.clientY };
    if (!ghost) {
      if (Math.hypot(ev.clientX - startX, ev.clientY - startY) < START_PX) return;
      start();
    }
    if (!raf) raf = requestAnimationFrame(place);
  }

  function finish(commit: boolean) {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("keydown", key);
    cancelAnimationFrame(raf);
    const wasDrag = ghost !== null;
    const target = wasDrag ? targetAt(last.x, last.y) : null;
    if (ghost) {
      const g = ghost;
      g.animate([{ opacity: 1 }, { opacity: 0, transform: `${g.style.transform} scale(0.9)` }], { duration: 140 }).finished.finally(() => g.remove());
    }
    document.body.classList.remove("is-dragging");
    setDragging(null);
    setOver(null);
    if (!commit) return;
    if (wasDrag) {
      if (target) onDrop(payload, target);
    } else onClick?.();
  }

  const up = () => finish(true);
  const key = (ev: KeyboardEvent) => ev.key === "Escape" && finish(false);
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
  window.addEventListener("keydown", key);
}
