// Right panel: everything about the selected key (or the mode, when nothing is selected).
import { createEffect, createMemo, createSignal, on, For, Index, Match, Show, Switch as Pick, type JSX } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { Glyph, ICON_NAMES } from "../../../phone/src/components/Icons";
import {
  addPanel,
  addPanelsEverywhere,
  canHavePanel,
  deleteKey,
  deleteMode,
  duplicateKey,
  flash,
  folderName,
  moveMode,
  refreshPanel,
  removePanel,
  updateKey,
  updateMode,
  updateSettings,
} from "./ops";
import { iconUrl, KeyIcon } from "./Preview";
import { ed } from "./store";
import type { Action, ActionMeta, Button, Mode, ParamMeta } from "./types";
import { ColorPicker, Field, Ic, I, Segmented, Switch } from "./ui";

// ── helpers ──────────────────────────────────────────────────────────────────────────

const CHOICE_LABELS: Record<string, string> = {
  playPause: "Play / Pause",
  next: "Next",
  previous: "Previous",
  stop: "Stop",
  volumeUp: "Volume up",
  volumeDown: "Volume down",
  volumeMute: "Mute",
  mic: "Microphone",
  speakers: "Speakers",
  toggle: "Toggle",
  on: "Mute",
  off: "Unmute",
};
const pretty = (v: string) => CHOICE_LABELS[v] ?? v.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/^./, (c) => c.toUpperCase());

/** Params whose default is "on" when they are not in the file. */
const BOOL_DEFAULT_TRUE = new Set(["hidden"]);

function defaultsFor(meta: ActionMeta | undefined, type: string): Action {
  const a: Action = { type };
  for (const p of meta?.params ?? []) {
    if (p.kind.startsWith("choice:") && p.required) a[p.key] = p.kind.slice(7).split("|")[0];
    if (p.kind === "actions") a[p.key] = [];
  }
  return a;
}

/** Turns a keydown into our hotkey syntax ("Ctrl+Shift+M"). Modifier-only presses return "". */
export function chordFromEvent(e: KeyboardEvent): { text: string; done: boolean } {
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.shiftKey) mods.push("Shift");
  if (e.altKey) mods.push("Alt");
  if (e.metaKey) mods.push("Win");
  const code = e.code;
  let main = "";
  if (/^Key[A-Z]$/.test(code)) main = code.slice(3);
  else if (/^Digit\d$/.test(code)) main = code.slice(5);
  else if (/^Numpad\d$/.test(code)) main = code.slice(6);
  else if (/^F\d{1,2}$/.test(code)) main = code;
  else {
    const named: Record<string, string> = {
      ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right",
      Escape: "Escape", Enter: "Enter", NumpadEnter: "Enter", Tab: "Tab", Space: "Space",
      Backspace: "Backspace", Delete: "Delete", Insert: "Insert", Home: "Home", End: "End",
      PageUp: "PageUp", PageDown: "PageDown", PrintScreen: "PrintScreen",
      MediaPlayPause: "PlayPause", MediaTrackNext: "Next", MediaTrackPrevious: "Previous",
      AudioVolumeUp: "VolumeUp", AudioVolumeDown: "VolumeDown", AudioVolumeMute: "VolumeMute",
    };
    if (named[code]) main = named[code] ?? "";
    else if (!["Control", "Shift", "Alt", "Meta", "OS"].includes(e.key) && e.key.length === 1) main = e.key === "+" ? "Plus" : e.key.toUpperCase();
  }
  return { text: [...mods, main].filter(Boolean).join("+"), done: main !== "" };
}

function HotkeyInput(props: { value: string; onChange: (v: string) => void; id?: string }): JSX.Element {
  const [recording, setRecording] = createSignal(false);
  const [partial, setPartial] = createSignal("");
  let input!: HTMLInputElement;
  return (
    <div class="hotkey" classList={{ recording: recording() }}>
      <input
        ref={input}
        id={props.id}
        class="input mono"
        value={recording() ? partial() || "Press the keys…" : props.value}
        readOnly={recording()}
        placeholder="e.g. Ctrl+Shift+M"
        spellcheck={false}
        onInput={(e) => props.onChange(e.currentTarget.value)}
        onBlur={() => setRecording(false)}
        onKeyDown={(e) => {
          if (!recording()) return;
          e.preventDefault();
          e.stopPropagation();
          const c = chordFromEvent(e);
          setPartial(c.text);
          if (c.done) {
            props.onChange(c.text);
            setRecording(false);
          }
        }}
      />
      <button
        type="button"
        class="btn ghost sm"
        onClick={() => {
          setPartial("");
          setRecording(!recording());
          input.focus();
        }}
      >
        <Ic d={I.keyboard} /> {recording() ? "Cancel" : "Record"}
      </button>
    </div>
  );
}

function ParamField(props: { meta: ParamMeta; action: Action; set: (key: string, value: unknown, coalesce?: string) => void; keyId: string; compact?: boolean }): JSX.Element {
  const p = () => props.meta;
  const val = () => props.action[p().key];
  const str = () => (typeof val() === "string" ? (val() as string) : "");
  const fid = () => `p-${props.keyId}-${p().key}`;
  const placeholder = () =>
    ({ url: "https://…", path: "C:\\… or %USERPROFILE%\\…", text: "" })[p().kind as "url" | "path" | "text"] ?? "";
  return (
    <Pick
      fallback={
        <Field label={p().label + (p().required ? "" : " (optional)")} for={fid()}>
          <input
            id={fid()}
            class="input"
            classList={{ mono: p().kind === "path" || p().kind === "url" }}
            value={str()}
            placeholder={placeholder()}
            spellcheck={false}
            onInput={(e) => props.set(p().key, e.currentTarget.value, `${props.keyId}-${p().key}`)}
          />
        </Field>
      }
    >
      <Match when={p().kind === "keys"}>
        <Field label={p().label} hint={props.compact ? undefined : "Click Record and press the combination, or type it. Type shortcuts that use the Win key: Windows keeps that key for itself."} for={fid()}>
          <HotkeyInput id={fid()} value={str()} onChange={(v) => props.set(p().key, v, `${props.keyId}-${p().key}`)} />
        </Field>
      </Match>
      <Match when={p().kind.startsWith("choice:")}>
        <Field label={p().label}>
          <Segmented
            label={p().label}
            value={str() || (p().required ? "" : "toggle")}
            options={p().kind.slice(7).split("|").map((o) => ({ value: o, label: pretty(o) }))}
            onChange={(v) => props.set(p().key, v)}
          />
        </Field>
      </Match>
      <Match when={p().kind === "bool"}>
        <Switch
          checked={typeof val() === "boolean" ? (val() as boolean) : BOOL_DEFAULT_TRUE.has(p().key)}
          onChange={(v) => props.set(p().key, v)}
          label={p().label}
        />
      </Match>
      <Match when={p().kind === "folder"}>
        <Field label={p().label} hint="Folders are listed in the pages bar under the phone.">
          <select class="input" value={str()} onChange={(e) => props.set(p().key, e.currentTarget.value)}>
            <For each={ed.mode()?.folders ?? []}>{(f) => <option value={f.id}>{(ed.mode() && folderName(ed.mode()!, f.id)) || f.id}</option>}</For>
          </select>
        </Field>
      </Match>
      <Match when={p().kind === "mode"}>
        <Field label={p().label}>
          <select class="input" value={str()} onChange={(e) => props.set(p().key, e.currentTarget.value)}>
            <For each={ed.cfg.modes}>{(m) => <option value={m.id}>{m.name}</option>}</For>
          </select>
        </Field>
      </Match>
      <Match when={p().kind === "actions"}>
        <Steps value={(val() as Step[] | undefined) ?? []} onChange={(v, c) => props.set(p().key, v, c)} keyId={props.keyId} />
      </Match>
    </Pick>
  );
}

interface Step {
  delayMs?: number;
  action: Action;
}

/** The step list of a multi-action. Nested multi-actions are not allowed. */
function Steps(props: { value: Step[]; onChange: (v: Step[], coalesce?: string) => void; keyId: string }): JSX.Element {
  const types = () => ed.catalog().filter((a) => a.kind !== "multi" && !a.kind.startsWith("deck."));
  const meta = (t: string) => ed.catalog().find((a) => a.kind === t);
  const copy = () => JSON.parse(JSON.stringify(props.value)) as Step[];
  const change = (fn: (s: Step[]) => void, c?: string) => {
    const s = copy();
    fn(s);
    props.onChange(s, c);
  };
  return (
    <div class="steps-editor">
      <span class="field-label">Steps, run in order</span>
      <Index each={props.value}>
        {(step, i) => (
          <div class="step">
            <div class="step-head">
              <span class="step-n">{i + 1}</span>
              <select
                class="input"
                value={step().action.type}
                onChange={(e) => change((s) => s[i] && (s[i].action = defaultsFor(meta(e.currentTarget.value), e.currentTarget.value)))}
              >
                <For each={types()}>{(t) => <option value={t.kind}>{t.name}</option>}</For>
              </select>
              <button type="button" class="icon-btn" aria-label="Move up" disabled={i === 0} onClick={() => change((s) => s.splice(i - 1, 0, ...s.splice(i, 1)))}>
                <Ic d={I.arrowUp} />
              </button>
              <button type="button" class="icon-btn" aria-label="Remove step" onClick={() => change((s) => s.splice(i, 1))}>
                <Ic d={I.x} />
              </button>
            </div>
            <div class="step-body">
              <For each={meta(step().action.type)?.params ?? []}>
                {(pm) => (
                  <ParamField
                    meta={pm}
                    action={step().action}
                    keyId={`${props.keyId}-s${i}`}
                    compact
                    set={(k, v, c) => change((s) => s[i] && (s[i].action[k] = v), c)}
                  />
                )}
              </For>
              <Field label="Wait before this step (ms)">
                <input
                  class="input"
                  type="number"
                  min="0"
                  max="60000"
                  step="50"
                  value={step().delayMs ?? 0}
                  onInput={(e) => change((s) => s[i] && (s[i].delayMs = Math.max(0, Number(e.currentTarget.value) || 0)), `${props.keyId}-d${i}`)}
                />
              </Field>
            </div>
          </div>
        )}
      </Index>
      <button
        type="button"
        class="btn ghost sm"
        disabled={props.value.length >= 64}
        onClick={() => change((s) => s.push({ delayMs: s.length ? 150 : 0, action: defaultsFor(meta("keys.hotkey"), "keys.hotkey") }))}
      >
        <Ic d={I.plus} /> Add step
      </button>
    </div>
  );
}

// ── icon picker ──────────────────────────────────────────────────────────────────────

function IconPicker(props: { b: Button }): JSX.Element {
  const [tab, setTab] = createSignal<"builtin" | "emoji" | "image">(props.b.icon.kind === "none" ? "builtin" : props.b.icon.kind);
  const [q, setQ] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const names = createMemo(() => ICON_NAMES.filter((n) => !["check", "x", "rotate", "micoff", "mute"].includes(n) && n.includes(q().toLowerCase())));
  const set = (icon: Button["icon"]) => updateKey(props.b.id, (b) => (b.icon = icon));
  const target = () => {
    const a = props.b.action;
    return (typeof a.target === "string" && a.target) || (typeof a.path === "string" && a.path) || "";
  };
  let file!: HTMLInputElement;

  async function fromApp() {
    setBusy(true);
    try {
      const src = await invoke<string>("icon_from_target", { target: target(), name: props.b.label || "icon" });
      set({ kind: "image", src });
    } catch (e) {
      flash(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function fromFile(f: File) {
    setBusy(true);
    try {
      const bytes = Array.from(new Uint8Array(await f.arrayBuffer()));
      const src = await invoke<string>("icon_from_picture", { bytes, name: props.b.label || f.name });
      set({ kind: "image", src });
    } catch (e) {
      flash(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div class="icon-picker">
      <Segmented
        label="Icon type"
        value={tab()}
        onChange={setTab}
        options={[
          { value: "builtin", label: "Symbol" },
          { value: "emoji", label: "Emoji" },
          { value: "image", label: "Picture" },
        ]}
      />
      <Pick>
        <Match when={tab() === "builtin"}>
          <input class="input" placeholder="Search symbols" value={q()} onInput={(e) => setQ(e.currentTarget.value)} />
          <div class="glyph-grid">
            <For each={names()}>
              {(n) => (
                <button
                  type="button"
                  class="glyph-btn"
                  title={n}
                  aria-label={n}
                  aria-pressed={props.b.icon.kind === "builtin" && props.b.icon.name === n}
                  onClick={() => set({ kind: "builtin", name: n })}
                >
                  <Glyph name={n} class="glyph" />
                </button>
              )}
            </For>
          </div>
        </Match>
        <Match when={tab() === "emoji"}>
          <input
            class="input emoji-input"
            placeholder="Type or paste one emoji (Win + . opens the picker)"
            value={props.b.icon.kind === "emoji" ? props.b.icon.value : ""}
            onInput={(e) => {
              const first = [...new Intl.Segmenter().segment(e.currentTarget.value.trim())][0]?.segment ?? "";
              if (first) set({ kind: "emoji", value: first });
            }}
          />
        </Match>
        <Match when={tab() === "image"}>
          <div class="image-pick">
            <Show when={props.b.icon.kind === "image" && props.b.icon} keyed>
              {(i) => <img class="image-current" src={iconUrl((i as { src: string }).src)} alt="Current icon" />}
            </Show>
            <div class="image-actions">
              <Show when={target()}>
                <button type="button" class="btn ghost sm" disabled={busy()} onClick={() => void fromApp()}>
                  <Ic d={I.bolt} /> Use the app’s own icon
                </button>
              </Show>
              <button type="button" class="btn ghost sm" disabled={busy()} onClick={() => file.click()}>
                <Ic d={I.image} /> Choose a picture…
              </button>
              <span class="field-hint">PNG, JPG, WebP or GIF, up to 8 MB. Transparent edges are trimmed.</span>
            </div>
            <input
              ref={file}
              type="file"
              accept="image/png,image/jpeg,image/webp,image/gif,image/bmp"
              hidden
              onChange={(e) => {
                const f = e.currentTarget.files?.[0];
                if (f) void fromFile(f);
                e.currentTarget.value = "";
              }}
            />
          </div>
        </Match>
      </Pick>
    </div>
  );
}

// ── panels ───────────────────────────────────────────────────────────────────────────

function KeyPanel(props: { b: Button; mode: Mode }): JSX.Element {
  const meta = () => ed.catalog().find((a) => a.kind === props.b.action.type);
  const [testing, setTesting] = createSignal<"idle" | "busy" | "ok" | "err">("idle");
  const grouped = createMemo(() => {
    const g = new Map<string, ActionMeta[]>();
    for (const a of ed.catalog()) {
      if (a.kind === "deck.folder" && props.b.action.type !== "deck.folder") continue;
      g.set(a.category, [...(g.get(a.category) ?? []), a]);
    }
    return [...g.entries()];
  });
  const setParam = (key: string, value: unknown, coalesce?: string) => updateKey(props.b.id, (b) => (b.action[key] = value), coalesce);

  async function test() {
    setTesting("busy");
    // Let a pending auto-save land first so the PC runs what you see.
    await new Promise((r) => setTimeout(r, 420));
    try {
      await invoke("test_key", { button: props.b.id });
      setTesting("ok");
    } catch (e) {
      setTesting("err");
      flash(String(e));
    }
    setTimeout(() => setTesting("idle"), 1400);
  }

  return (
    <>
      <div class="insp-hero" style={{ "--c": props.b.color || props.mode.accent }}>
        <div class="insp-key">
          <span class="insp-key-face">
            <KeyIcon icon={props.b.icon} />
          </span>
        </div>
        <div class="insp-hero-text">
          <span class="eyebrow">{meta()?.name ?? props.b.action.type}</span>
          <span class="insp-desc">{meta()?.description ?? "This action type is not installed."}</span>
        </div>
        <Show when={props.b.action.type !== "deck.folder"}>
          <button type="button" class="btn sm" classList={{ ok: testing() === "ok", err: testing() === "err" }} disabled={testing() === "busy"} onClick={() => void test()}>
            <Ic d={testing() === "ok" ? I.check : testing() === "err" ? I.x : I.play} />
            {testing() === "busy" ? "Running" : "Test"}
          </button>
        </Show>
      </div>

      <div class="insp-group">
        <Field label="Label" for="k-label">
          <input
            id="k-label"
            class="input"
            value={props.b.label}
            maxLength={40}
            onInput={(e) => updateKey(props.b.id, (b) => (b.label = e.currentTarget.value), `label-${props.b.id}`)}
          />
        </Field>
        <Field label="Label in Arabic (optional)" for="k-ar">
          <input
            id="k-ar"
            class="input"
            dir="rtl"
            lang="ar"
            value={props.b.i18n?.ar ?? ""}
            maxLength={40}
            onInput={(e) => {
              const v = e.currentTarget.value;
              updateKey(props.b.id, (b) => (b.i18n = v ? { ar: v } : {}), `ar-${props.b.id}`);
            }}
          />
        </Field>
      </div>

      <div class="insp-group">
        <span class="group-title">Icon</span>
        <IconPicker b={props.b} />
        <Show when={props.b.icon.kind === "image"}>
          <Switch
            checked={!!props.b.tile}
            onChange={(v) => updateKey(props.b.id, (b) => (v ? (b.tile = true) : delete b.tile))}
            label="Fill the key with the picture"
            hint="For game covers and artwork. The label sits on top."
          />
        </Show>
      </div>

      <div class="insp-group">
        <span class="group-title">Colour</span>
        <ColorPicker allowAuto value={props.b.color} fallback={props.mode.accent} onChange={(c) => updateKey(props.b.id, (b) => (b.color = c))} />
      </div>

      <div class="insp-group">
        <span class="group-title">Action</span>
        <Field label="What the key does">
          <select
            class="input"
            value={props.b.action.type}
            onChange={(e) => {
              const t = e.currentTarget.value;
              updateKey(props.b.id, (b) => (b.action = defaultsFor(ed.catalog().find((a) => a.kind === t), t)));
            }}
          >
            <For each={grouped()}>
              {([cat, list]) => (
                <optgroup label={cat}>
                  <For each={list}>{(a) => <option value={a.kind}>{a.name}</option>}</For>
                </optgroup>
              )}
            </For>
          </select>
        </Field>
        <For each={meta()?.params ?? []}>{(pm) => <ParamField meta={pm} action={props.b.action} set={setParam} keyId={props.b.id} />}</For>
        <Show when={props.b.action.type === "deck.folder"}>
          <button type="button" class="btn ghost sm" onClick={() => ed.setPageRef({ kind: "folder", id: String(props.b.action.folder ?? "") })}>
            <Glyph name="folder" class="glyph tab-glyph" /> Open this folder
          </button>
        </Show>
      </div>

      <Show when={canHavePanel(props.b) || props.b.panel}>
        <div class="insp-group">
          <span class="group-title">Long-press panel</span>
          <Show
            when={props.b.panel}
            fallback={
              <>
                <p class="insp-note">A tap opens the app. Add a panel and a long-press on the phone shows {props.b.label}’s main controls instead.</p>
                <button type="button" class="btn sm" onClick={() => void addPanel(props.b.id)}>
                  <Glyph name="layers" class="glyph tab-glyph" /> Add panel
                </button>
              </>
            }
          >
            {(panel) => (
              <>
                <p class="insp-note">
                  A tap opens the app. A long-press on the phone opens its panel. <b>Refresh</b> rebuilds it with the app’s current controls: for OBS, your current scenes.
                </p>
                <div class="insp-row">
                  <button type="button" class="btn sm" onClick={() => ed.setPageRef({ kind: "folder", id: panel() })}>
                    <Glyph name="layers" class="glyph tab-glyph" /> Edit panel
                  </button>
                  <button type="button" class="btn ghost sm" onClick={() => void refreshPanel(props.b.id)}>
                    <Glyph name="refresh" class="glyph tab-glyph" /> Refresh
                  </button>
                  <button type="button" class="btn ghost sm danger" onClick={() => removePanel(props.b.id)}>
                    Remove panel
                  </button>
                </div>
              </>
            )}
          </Show>
        </div>
      </Show>

      <div class="insp-footer">
        <button type="button" class="btn ghost sm" onClick={() => duplicateKey(props.b.id)} title="Ctrl+D">
          <Ic d={I.copyKey} /> Duplicate
        </button>
        <button type="button" class="btn ghost sm danger" onClick={() => deleteKey(props.b.id)} title="Delete">
          <Ic d={I.trash} /> Delete
        </button>
      </div>
    </>
  );
}

function ModePanel(props: { mode: Mode }): JSX.Element {
  const [app, setApp] = createSignal("");
  const auto = () => props.mode.auto ?? { enabled: false, apps: [], games: false, trigger: "focus" as const };
  const setAuto = (fn: (a: NonNullable<Mode["auto"]>) => void) =>
    updateMode((m) => {
      m.auto ??= { enabled: true, apps: [], games: false, trigger: "focus" };
      fn(m.auto);
    });
  const index = () => ed.cfg.modes.findIndex((m) => m.id === props.mode.id);
  const isLive = () => ed.cfg.activeMode === props.mode.id;

  function addApp() {
    let v = app().trim();
    if (!v) return;
    if (!/\.exe$/i.test(v)) v += ".exe";
    setAuto((a) => {
      if (!a.apps.some((x) => x.toLowerCase() === v.toLowerCase())) a.apps.push(v);
    });
    setApp("");
  }

  return (
    <>
      <div class="insp-hero" style={{ "--c": props.mode.accent }}>
        <div class="insp-key mode-badge">
          <span class="insp-key-face">
            <Glyph name="layers" class="glyph glyph-key" />
          </span>
        </div>
        <div class="insp-hero-text">
          <span class="eyebrow">Mode</span>
          <span class="insp-desc">Select a key to edit it. Drag keys and actions onto the phone.</span>
        </div>
        <button type="button" class="btn sm" disabled={isLive()} onClick={() => void invoke("set_mode", { mode: props.mode.id })}>
          <Ic d={isLive() ? I.check : I.phone} />
          {isLive() ? "On phone" : "Show on phone"}
        </button>
      </div>

      <div class="insp-group">
        <Field label="Name" for="m-name">
          <input id="m-name" class="input" value={props.mode.name} maxLength={24} onInput={(e) => updateMode((m) => (m.name = e.currentTarget.value), `mname-${props.mode.id}`)} />
        </Field>
        <Field label="Name in Arabic (optional)" for="m-ar">
          <input
            id="m-ar"
            class="input"
            dir="rtl"
            lang="ar"
            value={props.mode.i18n?.ar ?? ""}
            maxLength={24}
            onInput={(e) => {
              const v = e.currentTarget.value;
              updateMode((m) => (m.i18n = v ? { ar: v } : {}), `mar-${props.mode.id}`);
            }}
          />
        </Field>
      </div>

      <div class="insp-group">
        <span class="group-title">Accent &amp; glow</span>
        <ColorPicker value={props.mode.accent} fallback={props.mode.accent} onChange={(c) => c && updateMode((m) => (m.accent = c))} />
      </div>

      <div class="insp-group">
        <span class="group-title">App panels</span>
        <p class="insp-note">Give every app key a long-press panel with that app’s main controls (Discord: push-to-talk, mute, deafen). A tap still opens the app.</p>
        <button type="button" class="btn sm" onClick={() => void addPanelsEverywhere()}>
          <Glyph name="layers" class="glyph tab-glyph" /> Add panels to all app keys
        </button>
      </div>

      <div class="insp-group">
        <span class="group-title">Smart switching</span>
        <Switch
          checked={ed.cfg.settings.smartSwitch}
          onChange={(v) => updateSettings((s) => (s.smartSwitch = v))}
          label="Smart switching (all modes)"
          hint="The deck follows what you do: a game starts, OBS opens, you focus your code editor."
        />
        <Show when={ed.cfg.settings.smartSwitch}>
          <Field label="When nothing matches, go back to">
            <select
              class="input"
              value={ed.cfg.settings.homeMode ?? ""}
              onChange={(e) => updateSettings((s) => (s.homeMode = e.currentTarget.value || null))}
            >
              <option value="">Stay on the current mode</option>
              <For each={ed.cfg.modes}>{(m) => <option value={m.id}>{m.name}</option>}</For>
            </select>
          </Field>
        </Show>
        <Switch
          checked={!!props.mode.auto?.enabled}
          onChange={(v) => setAuto((a) => (a.enabled = v))}
          label="Switch to this mode by itself"
          hint={ed.cfg.settings.smartSwitch ? undefined : "Turn on smart switching above first."}
        />
        <Show when={props.mode.auto?.enabled}>
          <Segmented
            label="When"
            value={auto().trigger}
            onChange={(v) => setAuto((a) => (a.trigger = v))}
            options={[
              { value: "focus", label: "While one is in front" },
              { value: "running", label: "While one is running" },
            ]}
          />
          <div class="chips">
            <For each={auto().apps}>
              {(a) => (
                <span class="chip">
                  {a}
                  <button type="button" aria-label={`Remove ${a}`} onClick={() => setAuto((x) => (x.apps = x.apps.filter((y) => y !== a)))}>
                    <Ic d={I.x} />
                  </button>
                </span>
              )}
            </For>
            <Show when={!auto().apps.length && !auto().games}>
              <span class="muted small">No apps yet.</span>
            </Show>
          </div>
          <div class="row">
            <input
              class="input mono"
              placeholder="Program, e.g. obs64.exe"
              value={app()}
              onInput={(e) => setApp(e.currentTarget.value)}
              onKeyDown={(e) => e.key === "Enter" && addApp()}
            />
            <button type="button" class="btn ghost sm" onClick={addApp}>
              <Ic d={I.plus} /> Add
            </button>
          </div>
          <Switch checked={!!auto().games} onChange={(v) => setAuto((a) => (a.games = v))} label="Any game from Steam and other launchers" />
        </Show>
      </div>

      <div class="insp-footer">
        <button type="button" class="icon-btn" aria-label="Move mode left" disabled={index() <= 0} onClick={() => moveMode(props.mode.id, -1)}>
          <Ic d={I.arrowUp} class="ic rot-left" />
        </button>
        <button type="button" class="icon-btn" aria-label="Move mode right" disabled={index() >= ed.cfg.modes.length - 1} onClick={() => moveMode(props.mode.id, 1)}>
          <Ic d={I.arrowDown} class="ic rot-left" />
        </button>
        <span class="grow" />
        <button type="button" class="btn ghost sm danger" disabled={ed.cfg.modes.length <= 1} onClick={() => deleteMode(props.mode.id)}>
          <Ic d={I.trash} /> Delete mode
        </button>
      </div>
    </>
  );
}

export function Inspector(): JSX.Element {
  let panel!: HTMLElement;
  createEffect(on(ed.selected, () => panel?.scrollTo({ top: 0 }), { defer: true }));
  const sel = () => {
    const id = ed.selected();
    return id ? ed.findButton(id) : undefined;
  };
  return (
    <aside ref={panel} class="inspector" aria-label="Inspector">
      <Show
        when={sel()}
        keyed
        fallback={<Show when={ed.mode()} keyed>{(m) => <ModePanel mode={m} />}</Show>}
      >
        {(s) => <KeyPanel b={s.button} mode={s.mode} />}
      </Show>
    </aside>
  );
}
