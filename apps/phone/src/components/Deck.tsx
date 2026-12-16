// The pages of one mode, side by side in a native scroll-snap strip: swipes get real
// momentum from the browser, and taps on keys cancel cleanly when a swipe starts.
import { createEffect, createMemo, createSignal, For, on, onCleanup, Show, type JSX } from "solid-js";
import { haptic } from "../lib/feel";
import { t } from "../lib/i18n";
import type { ModeView, PageView } from "../lib/protocol";
import { Glyph } from "./Icons";
import { Key } from "./Key";

function gridStyle(mode: ModeView): JSX.CSSProperties {
  return {
    "grid-template-columns": `repeat(${mode.grid.cols}, minmax(0, 1fr))`,
    "grid-template-rows": `repeat(${mode.grid.rows}, minmax(0, 1fr))`,
  };
}

export function Deck(props: { mode: ModeView }): JSX.Element {
  let strip!: HTMLDivElement;
  const [page, setPage] = createSignal(0);
  const [folderId, setFolderId] = createSignal<string | null>(null);
  const folder = createMemo<PageView | undefined>(() => {
    const id = folderId();
    return id ? props.mode.folders?.find((f) => f.id === id) : undefined;
  });
  /** The key that opens the folder (a folder key, or an app key whose panel it is). */
  const opener = createMemo(() => {
    const id = folderId();
    if (!id) return undefined;
    for (const p of [...props.mode.pages, ...(props.mode.folders ?? [])])
      for (const b of p.buttons) if (b.folder === id || b.panel === id) return b;
    return undefined;
  });
  const folderTitle = () => opener()?.label ?? "";

  // A folder that disappears from the layout (edited on the PC) closes by itself.
  createEffect(() => {
    if (folderId() && !folder()) setFolderId(null);
  });

  // Android's back gesture closes the folder instead of leaving the app: opening pushes
  // one history entry, closing pops it.
  let pushed = false;
  if (history.state?.sdmFolder) history.replaceState(null, ""); // left over from a reload
  function openFolder(id: string) {
    if (!pushed) {
      history.pushState({ sdmFolder: id }, "");
      pushed = true;
    }
    setFolderId(id);
  }
  function closeFolder() {
    if (pushed) history.back();
    else setFolderId(null);
  }
  const onPop = () => {
    pushed = false;
    setFolderId(null);
  };
  window.addEventListener("popstate", onPop);
  onCleanup(() => {
    window.removeEventListener("popstate", onPop);
    if (pushed) history.back();
  });
  const isEmpty = () => props.mode.pages.every((p) => p.buttons.length === 0);

  createEffect(
    on(
      () => props.mode.pages.length,
      (n) => {
        if (page() >= n) setPage(Math.max(0, n - 1));
      },
    ),
  );

  let raf = 0;
  function onScroll() {
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(() => {
      const w = strip.clientWidth || 1;
      const p = Math.round(Math.abs(strip.scrollLeft) / w);
      if (p !== page()) {
        setPage(p);
        haptic("tick");
      }
    });
  }

  function goTo(i: number) {
    const dir = getComputedStyle(strip).direction === "rtl" ? -1 : 1;
    strip.scrollTo({ left: dir * i * strip.clientWidth, behavior: "smooth" });
  }

  return (
    <section class="deck" style={{ "--accent": props.mode.accent }} aria-label={props.mode.name}>
      <Show
        when={!isEmpty()}
        fallback={
          <div class="empty">
            <Glyph name="apps" class="glyph empty-icon" />
            <h2>{t().emptyTitle}</h2>
            <p>{t().emptyBody}</p>
          </div>
        }
      >
        <div class="stage" classList={{ "folder-open": !!folder() }}>
          <div class="strip" ref={strip} onScroll={onScroll} inert={!!folder()}>
            <For each={props.mode.pages}>
              {(p) => (
                <div class="page" style={gridStyle(props.mode)}>
                  <For each={p.buttons}>{(b, i) => <Key b={b} index={i()} onOpenFolder={openFolder} />}</For>
                </div>
              )}
            </For>
          </div>
          <Show when={folder()} keyed>
            {(f) => (
              <div class="folder" role="dialog" aria-label={folderTitle()}>
                <div class="folder-head">
                  <button type="button" class="folder-back" onClick={closeFolder} aria-label={t().back}>
                    <Glyph name="back" class="glyph" />
                    <span>{t().back}</span>
                  </button>
                  <Show when={opener()?.panel === f.id && opener()?.icon}>
                    {(icon) => (
                      <span class="folder-icon" aria-hidden="true">
                        <Show
                          when={icon().kind === "image" && (icon() as { src: string }).src}
                          fallback={<Glyph name={icon().kind === "builtin" ? (icon() as { name: string }).name : "apps"} class="glyph" />}
                        >
                          {(src) => <img src={src()} alt="" draggable={false} />}
                        </Show>
                      </span>
                    )}
                  </Show>
                  <span class="folder-title">{folderTitle()}</span>
                </div>
                <div class="page folder-page" style={gridStyle(props.mode)}>
                  <For each={f.buttons}>{(b, i) => <Key b={b} index={i()} onOpenFolder={openFolder} />}</For>
                </div>
              </div>
            )}
          </Show>
        </div>
        <div class="dots" role="tablist" classList={{ hidden: !!folder() }}>
          <Show when={props.mode.pages.length > 1}>
            <For each={props.mode.pages}>
              {(p, i) => (
                <button
                  type="button"
                  class="dot"
                  role="tab"
                  aria-label={`${i() + 1} / ${props.mode.pages.length}`}
                  aria-selected={page() === i()}
                  data-page={p.id}
                  onClick={() => goTo(i())}
                />
              )}
            </For>
          </Show>
        </div>
      </Show>
    </section>
  );
}
