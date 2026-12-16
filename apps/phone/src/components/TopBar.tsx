import { For, Show, type JSX } from "solid-js";
import { deck, latency, link, selectMode } from "../lib/connection";
import { haptic } from "../lib/feel";
import { t } from "../lib/i18n";

export function StatusPill(): JSX.Element {
  const label = () => {
    const s = t();
    switch (link()) {
      case "connected":
        return s.connected;
      case "connecting":
        return s.connecting;
      case "reconnecting":
        return s.reconnecting;
      default:
        return s.offline;
    }
  };
  return (
    <div class="pill" data-state={link()} role="status" aria-live="polite">
      <i class="pill-dot" aria-hidden="true" />
      <span class="pill-label">{label()}</span>
      <Show when={link() === "connected" && latency() !== null}>
        <span class="pill-ms">
          {latency()} {t().ms}
        </span>
      </Show>
    </div>
  );
}

export function TopBar(): JSX.Element {
  return (
    <header class="bar">
      <nav class="modes" role="tablist" aria-label={t().modes}>
        <For each={deck.modes}>
          {(m) => (
            <button
              type="button"
              role="tab"
              class="mode"
              aria-selected={deck.activeMode === m.id}
              style={{ "--accent": m.accent }}
              onClick={() => {
                if (deck.activeMode !== m.id) haptic("tick");
                selectMode(m.id);
              }}
            >
              <i class="mode-dot" aria-hidden="true" />
              {m.name}
            </button>
          )}
        </For>
      </nav>
      <StatusPill />
    </header>
  );
}
