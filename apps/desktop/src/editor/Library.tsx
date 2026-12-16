// Left panel: everything that can become a key. Drag an item onto the phone, or click it
// to drop it into the first free cell.
import { createMemo, createResource, createSignal, For, Show, type JSX } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { Glyph } from "../../../phone/src/components/Icons";
import { beginDrag, type DropTarget, type Payload } from "./drag";
import { addKey, type KeyDraft, updateKey } from "./ops";
import { ed } from "./store";
import { iconUrl } from "./Preview";
import type { ActionMeta, Capabilities, InstalledApp } from "./types";
import { Ic, I } from "./ui";

interface Item {
  id: string;
  name: string;
  hint: string;
  glyph: string;
  /** Picture instead of the glyph (game cover). */
  img?: string | null;
  draft: () => KeyDraft;
  after?: (id: string) => void;
}

const key = (label: string, icon: string, action: KeyDraft["action"]): KeyDraft => ({ label, icon: { kind: "builtin", name: icon }, action });
const hotkey = (label: string, icon: string, keys: string) => key(label, icon, { type: "keys.hotkey", keys });
const media = (label: string, icon: string, k: string) => key(label, icon, { type: "media.key", key: k });

const QUICK: { name: string; glyph: string; hint: string; draft: KeyDraft }[] = [
  { name: "Play / Pause", glyph: "play", hint: "Media", draft: media("Play / Pause", "play", "playPause") },
  { name: "Next track", glyph: "next", hint: "Media", draft: media("Next", "next", "next") },
  { name: "Previous track", glyph: "prev", hint: "Media", draft: media("Previous", "prev", "previous") },
  { name: "Volume up", glyph: "volup", hint: "Media", draft: media("Volume +", "volup", "volumeUp") },
  { name: "Volume down", glyph: "voldown", hint: "Media", draft: media("Volume −", "voldown", "volumeDown") },
  { name: "Mute mic", glyph: "mic", hint: "Toggle · shows live state", draft: key("Mic", "mic", { type: "audio.mute", device: "mic" }) },
  { name: "Mute speakers", glyph: "spk", hint: "Toggle · shows live state", draft: key("Speakers", "spk", { type: "audio.mute", device: "speakers" }) },
  { name: "Screenshot", glyph: "shot", hint: "Win+Shift+S", draft: hotkey("Screenshot", "shot", "Win+Shift+S") },
  { name: "Lock PC", glyph: "lock", hint: "System", draft: key("Lock", "lock", { type: "system.lock" }) },
  { name: "Sleep PC", glyph: "moon", hint: "System", draft: key("Sleep", "moon", { type: "system.sleep" }) },
  { name: "Show desktop", glyph: "window", hint: "Win+D", draft: hotkey("Desktop", "window", "Win+D") },
  { name: "Task Manager", glyph: "cpu", hint: "Ctrl+Shift+Esc", draft: hotkey("Task Manager", "cpu", "Ctrl+Shift+Escape") },
  { name: "Game Bar", glyph: "pad", hint: "Win+G", draft: hotkey("Game Bar", "pad", "Win+G") },
  { name: "Save replay", glyph: "replay", hint: "Alt+F10", draft: hotkey("Save replay", "replay", "Alt+F10") },
  { name: "Copy", glyph: "clip", hint: "Ctrl+C", draft: hotkey("Copy", "clip", "Ctrl+C") },
  { name: "Paste", glyph: "clip", hint: "Ctrl+V", draft: hotkey("Paste", "clip", "Ctrl+V") },
  { name: "Downloads", glyph: "download", hint: "Opens the folder", draft: key("Downloads", "download", { type: "open.path", path: "%USERPROFILE%\\Downloads" }) },
  { name: "Terminal", glyph: "terminal", hint: "Windows Terminal", draft: key("Terminal", "terminal", { type: "app.open", target: "wt.exe" }) },
];

const CATEGORY_GLYPH: Record<string, string> = {
  Media: "music",
  Keyboard: "apps",
  Apps: "window",
  Web: "globe",
  Files: "folder",
  System: "power",
  Audio: "mic",
  Advanced: "bolt",
  Deck: "layers",
  OBS: "rec",
  Developer: "code",
};

const OBS_HELP: Record<Capabilities["obs"], string> = {
  connected: "Connected: OBS keys work and show live state.",
  serverOff: "In OBS: Tools → WebSocket Server Settings → tick Enable. The deck connects by itself.",
  offline: "OBS is closed. OBS keys come alive when you open it.",
  notInstalled: "OBS Studio was not found on this PC.",
  authFailed: "OBS refused the WebSocket password from its own settings.",
};

const quote = (p: string) => (/\s/.test(p) ? `"${p}"` : p);

function defaults(meta: ActionMeta): KeyDraft["action"] {
  const action: KeyDraft["action"] = { type: meta.kind };
  for (const p of meta.params) {
    if (p.kind.startsWith("choice:") && p.required) action[p.key] = p.kind.slice(7).split("|")[0];
    if (p.kind === "actions") action[p.key] = [];
    if (p.kind === "mode") action[p.key] = ed.cfg.modes.find((m) => m.id !== ed.modeId())?.id ?? ed.modeId();
  }
  return action;
}

function Section(props: { title: string; count: number; children: JSX.Element; open?: boolean }): JSX.Element {
  const [open, setOpen] = createSignal(props.open ?? true);
  return (
    <section class="lib-section" classList={{ closed: !open() }}>
      <button type="button" class="lib-head" aria-expanded={open()} onClick={() => setOpen(!open())}>
        <Ic d={I.chevron} class="ic lib-chevron" />
        <span>{props.title}</span>
        <span class="lib-count">{props.count}</span>
      </button>
      <Show when={open()}>
        <div class="lib-items">{props.children}</div>
      </Show>
    </section>
  );
}

export function Library(props: { onDrop: (p: Payload, t: DropTarget) => void; search: () => string; setSearch: (s: string) => void }): JSX.Element {
  const match = (text: string) => text.toLowerCase().includes(props.search().trim().toLowerCase());

  const quick = createMemo<Item[]>(() =>
    QUICK.filter((q) => match(`${q.name} ${q.hint}`)).map((q) => ({ id: `q-${q.name}`, name: q.name, hint: q.hint, glyph: q.glyph, draft: () => q.draft })),
  );

  const actions = createMemo(() => {
    const groups = new Map<string, Item[]>();
    for (const a of ed.catalog()) {
      if (a.kind === "deck.folder") continue; // folders are made from the pages bar
      if (!match(`${a.name} ${a.description} ${a.category}`)) continue;
      const list = groups.get(a.category) ?? [];
      list.push({
        id: `a-${a.kind}`,
        name: a.name,
        hint: a.description,
        glyph: CATEGORY_GLYPH[a.category] ?? "bolt",
        draft: () => ({ label: a.name, icon: { kind: "builtin", name: CATEGORY_GLYPH[a.category] ?? "bolt" }, action: defaults(a) }),
      });
      groups.set(a.category, list);
    }
    return [...groups.entries()];
  });

  const apps = createMemo<Item[]>(() =>
    ed
      .apps()
      .filter((a) => match(a.name))
      .slice(0, props.search().trim() ? 200 : 400)
      .map((a: InstalledApp) => ({
        id: `app-${a.target}`,
        name: a.name,
        hint: "Opens, or brings it to the front",
        glyph: "window",
        draft: () => ({ label: a.name, icon: { kind: "builtin", name: "window" }, action: { type: "app.open", target: a.target } }),
        after: (id: string) => {
          void invoke<string>("icon_from_target", { target: a.target, name: a.name })
            .then((src) => updateKey(id, (b) => (b.icon = { kind: "image", src }), `add-${id}`))
            .catch(() => {});
        },
      })),
  );

  // What this PC can do: games with covers, recent projects with their scripts, live stats.
  const [caps] = createResource(() => invoke<Capabilities>("capabilities").catch(() => null));

  const live = createMemo<Item[]>(() => {
    const c = caps();
    const stat = (metric: string, name: string, glyph: string): Item => ({
      id: `cap-stat-${metric}`,
      name,
      hint: "Live reading",
      glyph,
      draft: () => key(name, glyph, { type: "system.stats", metric }),
    });
    const list: Item[] = [
      stat("cpu", "CPU", "cpu"),
      stat("ram", "Memory", "cpu"),
      stat("gpu", "GPU", "cpu"),
      stat("gputemp", "GPU temperature", "cpu"),
      { id: "cap-now", name: "Now playing", hint: "Song or video, with progress", glyph: "music", draft: () => key("Now playing", "music", { type: "media.now", press: "playPause" }) },
      { id: "cap-ptt", name: "Push-to-talk", hint: "Holds a key while you hold the button", glyph: "mic", draft: () => key("Push to talk", "mic", { type: "keys.hold", keys: "F13" }) },
    ];
    if (c?.tools.some((t) => t.id === "docker" && t.found))
      list.push({ id: "cap-docker", name: "Docker", hint: "Running containers", glyph: "layers", draft: () => key("Docker", "layers", { type: "dev.docker" }) });
    return list.filter((i) => match(`${i.name} ${i.hint}`));
  });

  const games = createMemo<Item[]>(() =>
    (caps()?.games ?? [])
      .filter((g) => match(`${g.name} ${g.store}`))
      .map((g) => ({
        id: `cap-game-${g.id}`,
        name: g.name,
        hint: `${g.store === "steam" ? "Steam" : "Epic Games"} · shows when running`,
        glyph: "pad",
        img: g.cover,
        draft: () => ({
          label: g.name,
          icon: g.cover ? { kind: "image", src: g.cover } : { kind: "builtin", name: "pad" },
          ...(g.cover ? { tile: true } : {}),
          action: { type: "app.open", target: g.url, ...(g.process ? { process: g.process } : {}) },
        }),
      })),
  );

  const projects = createMemo<Item[]>(() =>
    (caps()?.projects ?? []).flatMap((p) => {
      if (!match(`${p.name} ${p.scripts.join(" ")}`)) return [];
      const items: Item[] = [
        {
          id: `cap-open-${p.path}`,
          name: p.name,
          hint: `Open in ${p.editor === "cursor" ? "Cursor" : "VS Code"}`,
          glyph: "code",
          draft: () => key(p.name, "code", { type: "system.command", command: `${p.editor} ${quote(p.path)}`, hidden: true }),
        },
      ];
      if (p.git)
        items.push({ id: `cap-git-${p.path}`, name: `${p.name} · git`, hint: "Branch and changes, live", glyph: "git", draft: () => key(p.name, "git", { type: "dev.git", path: p.path, press: "open" }) });
      const runner = p.cargo ? [["cargo run", "cargo run"], ["cargo test", "cargo test"]] : p.scripts.slice(0, 6).map((s) => [`npm run ${s}`, s]);
      for (const [cmd, label] of runner)
        items.push({
          id: `cap-run-${p.path}-${cmd}`,
          name: `${p.name} · ${label}`,
          hint: "Runs it and shows the result; press again to stop",
          glyph: "terminal",
          draft: () => key(label ?? cmd ?? "", "terminal", { type: "dev.script", command: cmd, cwd: p.path, ...(/dev|start|serve|preview/.test(label ?? "") ? { port: "3000" } : {}) }),
        });
      return items;
    }),
  );

  function Row(p: { item: Item }): JSX.Element {
    let el!: HTMLDivElement;
    const payload = (): Payload => ({ kind: "new", draft: p.item.draft(), after: p.item.after });
    return (
      <div
        ref={el}
        class="lib-item"
        role="button"
        tabindex="0"
        title={`${p.item.name}: drag onto the phone, or click to add`}
        onPointerDown={(e) => beginDrag(e, payload(), el, props.onDrop, () => add())}
        onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), add())}
      >
        <span class="lib-glyph" classList={{ "has-img": !!p.item.img }}>
          <Show when={p.item.img} fallback={<Glyph name={p.item.glyph} class="glyph" />}>
            {(src) => <img src={iconUrl(src())} alt="" draggable={false} />}
          </Show>
        </span>
        <span class="lib-text">
          <span class="lib-name">{p.item.name}</span>
          <span class="lib-hint">{p.item.hint}</span>
        </span>
      </div>
    );
    function add() {
      const id = addKey(p.item.draft());
      if (id) p.item.after?.(id);
    }
  }

  return (
    <aside class="library" aria-label="Keys you can add">
      <div class="search">
        <Ic d={I.search} />
        <input
          id="library-search"
          type="search"
          placeholder="Search apps and actions"
          value={props.search()}
          onInput={(e) => props.setSearch(e.currentTarget.value)}
          spellcheck={false}
          autocomplete="off"
        />
        <kbd>Ctrl F</kbd>
      </div>
      <div class="lib-scroll">
        <Show when={caps()}>
          {(c) => (
            <Section title="This PC" count={c().tools.filter((t) => t.found).length + (c().obs === "connected" ? 1 : 0)} open={!props.search().trim()}>
              <div class="caps">
                <div class="cap-line" classList={{ ok: c().obs === "connected" }}>
                  <i />
                  <span>
                    <b>OBS</b> {OBS_HELP[c().obs]}
                  </span>
                </div>
                <div class="cap-tools">
                  <For each={c().tools}>{(t) => <span class="cap-tool" classList={{ found: t.found }}>{t.name}</span>}</For>
                </div>
              </div>
            </Section>
          )}
        </Show>
        <Show when={live().length}>
          <Section title="Live keys" count={live().length}>
            <For each={live()}>{(i) => <Row item={i} />}</For>
          </Section>
        </Show>
        <Show when={games().length}>
          <Section title="Games" count={games().length}>
            <For each={games()}>{(i) => <Row item={i} />}</For>
          </Section>
        </Show>
        <Show when={projects().length}>
          <Section title="Recent projects" count={projects().length} open={!!props.search().trim()}>
            <For each={projects()}>{(i) => <Row item={i} />}</For>
          </Section>
        </Show>
        <Show when={quick().length}>
          <Section title="Quick keys" count={quick().length}>
            <For each={quick()}>{(i) => <Row item={i} />}</For>
          </Section>
        </Show>
        <For each={actions()}>
          {([cat, items]) => (
            <Section title={cat} count={items.length}>
              <For each={items}>{(i) => <Row item={i} />}</For>
            </Section>
          )}
        </For>
        <Show when={apps().length}>
          <Section title="Installed apps" count={apps().length} open={!!props.search().trim()}>
            <For each={apps()}>{(i) => <Row item={i} />}</For>
          </Section>
        </Show>
        <Show when={!quick().length && !actions().length && !apps().length && !games().length && !projects().length && !live().length}>
          <p class="lib-empty">Nothing matches “{props.search()}”.</p>
        </Show>
      </div>
    </aside>
  );
}
