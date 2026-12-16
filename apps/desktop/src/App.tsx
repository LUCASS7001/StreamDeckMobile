import { createResource, createSignal, For, onCleanup, onMount, Show, type JSX } from "solid-js";
import { api, type LogLine, type Peer, type UiState, type UpdateInfo } from "./api";
import { Editor } from "./editor/Editor";

function Icon(props: { d: string; class?: string }): JSX.Element {
  return (
    <svg class={props.class ?? "ic"} viewBox="0 0 24 24" aria-hidden="true">
      <path d={props.d} />
    </svg>
  );
}
const I = {
  copy: "M9 9h10v10H9zM5 15V5h10",
  check: "M5 12.5l4.5 4.5L19 7.5",
  phone: "M8 3h8a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM11 18h2",
  shield: "M12 3l7.5 3v5.5c0 4.5-3.2 8-7.5 9.5-4.3-1.5-7.5-5-7.5-9.5V6zM9 12l2 2 4-4",
  file: "M7 3h7l5 5v13H7zM14 3v5h5",
  folder: "M3.5 7.5A1.5 1.5 0 0 1 5 6h4.2l2 2H19a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z",
  list: "M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01",
  warn: "M12 4l9 16H3zM12 10v4M12 17h.01",
  x: "M6.5 6.5l11 11M17.5 6.5l-11 11",
  download: "M12 4v11M7 10.5l5 5 5-5M5 20h14",
};

function StatusPill(props: { s: UiState["status"] }): JSX.Element {
  const label = () =>
    props.s.state === "running" ? "Live on your tailnet" : props.s.state === "starting" ? "Starting" : "Needs attention";
  return (
    <span class="pill" data-state={props.s.state}>
      <i class="dot" />
      {label()}
    </span>
  );
}

function PairingDialog(props: { peer: Peer; onDone: () => void }): JSX.Element {
  const [busy, setBusy] = createSignal(false);
  const act = async (approve: boolean) => {
    setBusy(true);
    await (approve ? api.approve(props.peer.nodeId) : api.deny(props.peer.nodeId));
    props.onDone();
  };
  return (
    <div class="scrim" role="dialog" aria-modal="true" aria-labelledby="pair-title">
      <div class="dialog">
        <div class="halo">
          <i />
          <i />
          <Icon d={I.phone} class="ic ic-lg" />
        </div>
        <h2 id="pair-title">Allow this phone to control your PC?</h2>
        <p class="muted">Only approve a phone you own. You can remove it later.</p>
        <dl class="peer">
          <div>
            <dt>Device</dt>
            <dd>{props.peer.name}</dd>
          </div>
          <div>
            <dt>System</dt>
            <dd>{props.peer.os || "unknown"}</dd>
          </div>
          <Show when={props.peer.user}>
            <div>
              <dt>Tailscale user</dt>
              <dd>{props.peer.user}</dd>
            </div>
          </Show>
        </dl>
        <div class="row end">
          <button class="btn ghost" disabled={busy()} onClick={() => void act(false)}>
            Deny
          </button>
          <button class="btn" disabled={busy()} onClick={() => void act(true)} autofocus>
            Approve
          </button>
        </div>
      </div>
    </div>
  );
}

function Logs(): JSX.Element {
  const [lines, { refetch }] = createResource<LogLine[]>(api.logs, { initialValue: [] });
  let box!: HTMLDivElement;
  const timer = window.setInterval(() => void refetch(), 2500);
  onCleanup(() => clearInterval(timer));
  const scrollEnd = () => requestAnimationFrame(() => (box.scrollTop = box.scrollHeight));
  onMount(scrollEnd);
  return (
    <div class="logs" ref={box}>
      <Show when={lines().length > 0} fallback={<p class="muted">Nothing logged yet.</p>}>
        <For each={lines()}>
          {(l) => (
            <div class="log" data-level={l.level}>
              <time>{new Date(l.time).toLocaleTimeString()}</time>
              <b>{l.level}</b>
              <span>{l.message}</span>
              <code>{l.fields}</code>
            </div>
          )}
        </For>
      </Show>
    </div>
  );
}

export function App(): JSX.Element {
  const [state, { refetch }] = createResource<UiState>(api.state);
  const [copied, setCopied] = createSignal(false);
  const [showLogs, setShowLogs] = createSignal(false);
  const [view, setView] = createSignal<"home" | "editor">("home");
  const [update, setUpdate] = createSignal<UpdateInfo | null>(null);
  const [installing, setInstalling] = createSignal<string | null>(null);

  onMount(async () => {
    const un = await api.onHub(() => void refetch());
    const poll = window.setInterval(() => void refetch(), 4000);
    // Look for a new version shortly after start, then twice a day.
    const look = () => void api.checkUpdate().then(setUpdate).catch(() => {});
    const first = window.setTimeout(look, 15_000);
    const daily = window.setInterval(look, 12 * 3600_000);
    onCleanup(() => {
      un();
      clearInterval(poll);
      clearTimeout(first);
      clearInterval(daily);
    });
  });

  const copy = async (url: string) => {
    await api.copy(url);
    setCopied(true);
    setTimeout(() => setCopied(false), 1600);
  };

  return (
    <Show when={state()} fallback={<div class="boot" />}>
      {(s) => (
        <div class="app" classList={{ "is-editor": view() === "editor" }}>
          <header class="top">
            <div class="brand">
              <span class="mark" aria-hidden="true">
                <i />
                <i class="lit" />
                <i />
                <i />
              </span>
              <div>
                <h1>Stream Deck Mobile</h1>
                <span class="muted small">v{s().version}</span>
              </div>
            </div>
            <nav class="nav" role="tablist" aria-label="Sections">
              <button type="button" role="tab" aria-selected={view() === "home"} onClick={() => setView("home")}>
                Connect
              </button>
              <button type="button" role="tab" aria-selected={view() === "editor"} onClick={() => setView("editor")}>
                Deck editor
              </button>
            </nav>
            <StatusPill s={s().status} />
          </header>

          <Show when={update()}>
            {(u) => (
              <div class="banner info" role="status">
                <Icon d={I.download} />
                <span>
                  Version <b>{u().version}</b> is ready. {installing() ?? "It installs in a few seconds and the app restarts; your phone reconnects by itself."}
                </span>
                <button
                  type="button"
                  class="btn sm"
                  disabled={installing() === "Downloading…"}
                  onClick={() => {
                    setInstalling("Downloading…");
                    void api.installUpdate().catch((e) => setInstalling(`${String(e)} Try again.`));
                  }}
                >
                  Install and restart
                </button>
              </div>
            )}
          </Show>

          <Show when={!s().status.tailscaleVersionOk}>
            <div class="banner warn" role="alert">
              <Icon d={I.warn} />
              <span>
                Tailscale {s().status.tailscaleVersion} is out of date. Update to <b>1.104.4 or newer</b> on this PC and
                your phone: it fixes the October 2026 “Tailworm” security issues.
              </span>
            </div>
          </Show>

          <Show when={view() === "editor"}>
            <Editor />
          </Show>

          <main class="grid" hidden={view() !== "home"}>
            <section class="card connect">
              <Show
                when={s().status.state === "running" && s().status.url}
                fallback={
                  <div class="problem">
                    <Show
                      when={s().status.state === "error"}
                      fallback={
                        <>
                          <div class="qr-skeleton" />
                          <div>
                            <h2>Getting ready…</h2>
                            <p class="muted">Waiting for Tailscale and the HTTPS certificate.</p>
                          </div>
                        </>
                      }
                    >
                      <Icon d={I.warn} class="ic ic-lg danger" />
                      <div>
                        <h2>The deck is not reachable yet</h2>
                        <p>{s().status.message}</p>
                        <p class="muted small">It retries by itself every few seconds.</p>
                      </div>
                    </Show>
                  </div>
                }
              >
                {(url) => (
                  <>
                    <div class="qr" innerHTML={s().qrSvg ?? ""} aria-label="QR code for the phone link" role="img" />
                    <div class="connect-body">
                      <span class="eyebrow">Connect your phone</span>
                      <h2>Scan, install, tap.</h2>
                      <div class="url">
                        <code>{url()}</code>
                        <button class="icon-btn" onClick={() => void copy(url())} aria-label="Copy link">
                          <Icon d={copied() ? I.check : I.copy} />
                        </button>
                      </div>
                      <ol class="steps">
                        <li>
                          <b>Scan</b> the code with your Android camera (Tailscale must be on).
                        </li>
                        <li>
                          In Chrome, tap <b>⋮ → Install app</b> (or Add to Home screen).
                        </li>
                        <li>
                          <b>Approve</b> the phone here when it asks. That’s it.
                        </li>
                      </ol>
                    </div>
                  </>
                )}
              </Show>
            </section>

            <section class="card">
              <div class="card-head">
                <h3>Phones</h3>
                <span class="count">{s().clients} connected</span>
              </div>
              <Show
                when={s().devices.length > 0}
                fallback={
                  <div class="empty">
                    <Icon d={I.shield} class="ic ic-md" />
                    <p>No trusted phones yet. The first one to open the link asks for your approval.</p>
                  </div>
                }
              >
                <ul class="list">
                  <For each={s().devices}>
                    {(d) => (
                      <li>
                        <Icon d={I.phone} />
                        <div class="grow">
                          <b>{d.name}</b>
                          <span class="muted small">
                            {d.os} · since {new Date(d.approvedAt * 1000).toLocaleDateString()}
                          </span>
                        </div>
                        <button class="btn ghost sm" onClick={() => void api.revoke(d.nodeId).then(() => refetch())}>
                          Remove
                        </button>
                      </li>
                    )}
                  </For>
                </ul>
              </Show>
            </section>

            <section class="card">
              <div class="card-head">
                <h3>Modes</h3>
                <span class="muted small">Tap to switch the phone</span>
              </div>
              <ul class="modes">
                <For each={s().modes}>
                  {(m) => (
                    <li>
                      <button
                        class="mode"
                        aria-pressed={m.active}
                        style={{ "--accent": m.accent }}
                        onClick={() => void api.setMode(m.id).then(() => refetch())}
                      >
                        <i class="swatch" />
                        <span class="grow">{m.name}</span>
                        <span class="muted small">{m.keys} keys</span>
                      </button>
                    </li>
                  )}
                </For>
              </ul>
            </section>

            <section class="card wide">
              <div class="card-head">
                <h3>Layout</h3>
                <span class="muted small">Saved as readable JSON. Edits appear on the phone instantly.</span>
              </div>
              <div class="row wrap">
                <button class="btn" onClick={() => setView("editor")}>
                  <Icon d={I.file} /> Open the deck editor
                </button>
                <button class="btn ghost" onClick={() => void api.openConfig()}>
                  <Icon d={I.file} /> Edit the JSON file
                </button>
                <button class="btn ghost" onClick={() => void api.openFolder("config")}>
                  <Icon d={I.folder} /> Open folder
                </button>
                <button class="btn ghost" onClick={() => setShowLogs(!showLogs())} aria-expanded={showLogs()}>
                  <Icon d={I.list} /> Activity log
                </button>
                <span class="grow" />
                <label class="switch">
                  <input
                    type="checkbox"
                    checked={s().autostart}
                    onChange={(e) => void api.setAutostart(e.currentTarget.checked).then(() => refetch())}
                  />
                  <span class="track" aria-hidden="true">
                    <i />
                  </span>
                  Start with Windows
                </label>
              </div>
              <Show when={showLogs()}>
                <Logs />
              </Show>
            </section>
          </main>

          <Show when={s().pending[0]}>{(p) => <PairingDialog peer={p()} onDone={() => void refetch()} />}</Show>
        </div>
      )}
    </Show>
  );
}
