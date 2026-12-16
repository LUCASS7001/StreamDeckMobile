// One mechanical key. It reacts at touch-down (sink + glow flare + ripple + haptic), fires
// on release, springs back with a small overshoot, then shows the PC's verdict.
import { createSignal, Match, onCleanup, onMount, Show, Switch, type JSX } from "solid-js";
import { hold, meterOf, press, setButtonOn } from "../lib/connection";
import { click, haptic, reducedMotion, unlockAudio } from "../lib/feel";
import type { ButtonView } from "../lib/protocol";
import { t } from "../lib/i18n";
import { Glyph, ON_VARIANT } from "./Icons";
import { showToast } from "./Toast";

const MOVE_CANCEL_PX = 14;
const LONG_PRESS_MS = 480;
const DANGER = "#FF5468";

/** Stable pseudo-random offset per key so idle motion never looks synchronised. */
function phase(id: string, period: number): string {
  let h = 2166136261;
  for (let i = 0; i < id.length; i++) h = Math.imul(h ^ id.charCodeAt(i), 16777619);
  return `${-((h >>> 0) % (period * 1000)) / 1000}s`;
}

function cssVar(name: string, fallback: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

export function Key(props: { b: ButtonView; index: number; onOpenFolder?: (id: string) => void }): JSX.Element {
  let body!: HTMLSpanElement;
  let face!: HTMLSpanElement;
  let react!: HTMLSpanElement;
  const [down, setDown] = createSignal(false);
  const [verdict, setVerdict] = createSignal<"ok" | "err" | null>(null);
  const [preview, setPreview] = createSignal(false);
  let pointer: number | null = null;
  let origin = { x: 0, y: 0 };
  let longTimer: number | undefined;
  let verdictTimer: number | undefined;

  const [holding, setHolding] = createSignal(false);
  const isToggle = () => props.b.on !== undefined;
  /** Live sound level, 0 when silent. */
  const level = () => (props.b.meter ? (meterOf(props.b.id) ?? 0) : 0);
  const live = () => props.b.live;
  /** Full-bleed picture: game cover art, or a live OBS scene thumbnail. */
  const tileSrc = () => {
    const l = live()?.image;
    if (l) return l;
    const i = props.b.icon;
    return props.b.tile && i.kind === "image" ? i.src : null;
  };
  const color = () => (props.b.on ? DANGER : props.b.color);
  const iconName = () => {
    const i = props.b.icon;
    if (i.kind !== "builtin") return "";
    return props.b.on ? (ON_VARIANT[i.name] ?? i.name) : i.name;
  };

  onMount(() => {
    if (reducedMotion()) return;
    body.animate(
      [
        { opacity: 0, transform: "translateY(10px) scale(0.94)" },
        { opacity: 1, transform: "translateY(0) scale(1)" },
      ],
      {
        duration: parseInt(cssVar("--dur-spring-soft", "640"), 10) || 640,
        easing: cssVar("--ease-spring-soft", "cubic-bezier(0.34, 1.56, 0.64, 1)"),
        delay: Math.min(props.index * 24, 400),
        fill: "backwards",
      },
    );
  });

  onCleanup(() => {
    if (holding()) hold(props.b.id, false);
    clearTimeout(longTimer);
    clearTimeout(verdictTimer);
  });

  function ripple(e: PointerEvent) {
    if (reducedMotion()) return;
    const r = face.getBoundingClientRect();
    const size = Math.max(r.width, r.height) * 2.2;
    const dot = document.createElement("span");
    dot.className = "ripple";
    dot.style.width = dot.style.height = `${size}px`;
    dot.style.left = `${e.clientX - r.left - size / 2}px`;
    dot.style.top = `${e.clientY - r.top - size / 2}px`;
    face.appendChild(dot);
    dot
      .animate(
        [
          { transform: "scale(0)", opacity: 0.32 },
          { transform: "scale(1)", opacity: 0 },
        ],
        { duration: 620, easing: "cubic-bezier(0.16, 1, 0.3, 1)" },
      )
      .finished.finally(() => dot.remove());
  }

  function onDown(e: PointerEvent) {
    if (e.button > 0 || pointer !== null) return;
    unlockAudio();
    pointer = e.pointerId;
    origin = { x: e.clientX, y: e.clientY };
    setDown(true);
    haptic("down");
    click("down");
    ripple(e);
    if (props.b.hold) {
      // Push-to-talk: the PC holds the keys from now until the finger lifts.
      if (hold(props.b.id, true)) setHolding(true);
      else showToast(`${props.b.label}: ${t().failed}`);
      return;
    }
    longTimer = window.setTimeout(() => {
      if (props.b.panel) openPanel();
      else {
        setPreview(true);
        haptic("tick");
      }
    }, LONG_PRESS_MS);
  }

  function onMove(e: PointerEvent) {
    if (e.pointerId !== pointer || props.b.hold) return;
    if (Math.hypot(e.clientX - origin.x, e.clientY - origin.y) > MOVE_CANCEL_PX) release(false);
  }

  /** Long-press on an app key: its panel slides in and the app is left alone. */
  function openPanel() {
    const panel = props.b.panel;
    if (!panel) return;
    pointer = null;
    clearTimeout(longTimer);
    setDown(false);
    setPreview(false);
    haptic("success");
    props.onOpenFolder?.(panel);
  }

  function release(fire: boolean) {
    if (pointer === null) return;
    pointer = null;
    clearTimeout(longTimer);
    setDown(false);
    setPreview(false);
    if (holding()) {
      hold(props.b.id, false);
      setHolding(false);
      haptic("up");
      return;
    }
    if (!fire) return;
    haptic("up");
    click("up");
    run();
  }

  function run() {
    if (!reducedMotion()) {
      react.animate(
        [
          { transform: "scale(1) rotate(0)" },
          { transform: "scale(0.8) rotate(-9deg)", offset: 0.28 },
          { transform: "scale(1.1) rotate(4deg)", offset: 0.62 },
          { transform: "scale(1) rotate(0)" },
        ],
        { duration: 520, easing: "cubic-bezier(0.22, 1, 0.36, 1)" },
      );
    }
    if (props.b.folder) {
      // Folders open right here: no round trip to the PC.
      haptic("success");
      props.onOpenFolder?.(props.b.folder);
      return;
    }
    const before = props.b.on;
    if (isToggle()) {
      setButtonOn(props.b.id, !before); // optimistic; the PC's state message confirms
      haptic("toggle");
    }
    void press(props.b.id).then((outcome) => {
      clearTimeout(verdictTimer);
      if (outcome.ok) {
        setVerdict("ok");
        if (!isToggle()) haptic("success");
      } else {
        setVerdict("err");
        haptic("error");
        if (isToggle() && before !== undefined) setButtonOn(props.b.id, before);
        if (!reducedMotion()) {
          body.animate(
            [
              { transform: "translateX(0)" },
              { transform: "translateX(-6px)" },
              { transform: "translateX(5px)" },
              { transform: "translateX(-3px)" },
              { transform: "translateX(0)" },
            ],
            { duration: 360, easing: "ease-out" },
          );
        }
        showToast(`${props.b.label}: ${outcome.error ?? t().failed}`);
      }
      verdictTimer = window.setTimeout(() => setVerdict(null), 950);
    });
  }

  return (
    <button
      type="button"
      class="key"
      classList={{
        down: down(),
        on: !!props.b.on,
        ok: verdict() === "ok",
        err: verdict() === "err",
        "is-folder": !!props.b.folder,
        "has-panel": !!props.b.panel,
        "is-tile": !!tileSrc(),
        "is-live": !!live(),
        active: !!live()?.active,
        holding: holding(),
        "has-meter": !!props.b.meter,
      }}
      style={{
        "grid-column": `${props.b.col + 1}`,
        "grid-row": `${props.b.row + 1}`,
        "--c": color(),
        "--progress": `${live()?.progress ?? 0}`,
        "--level": props.b.meter ? `${level()}` : undefined,
        "--glow-delay": phase(props.b.id, 7),
        "--float-delay": phase(`${props.b.id}~`, 6),
      }}
      aria-label={[props.b.label, live()?.text, live()?.sub, live()?.badge].filter(Boolean).join(", ")}
      aria-description={props.b.panel ? t().holdForMore : undefined}
      aria-pressed={isToggle() ? !!props.b.on : undefined}
      onPointerDown={onDown}
      onPointerMove={onMove}
      onPointerUp={(e) => e.pointerId === pointer && release(true)}
      onPointerCancel={() => release(false)}
      onPointerLeave={(e) => e.pointerId === pointer && release(false)}
      onContextMenu={(e) => e.preventDefault()}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          run();
        } else if (props.b.panel && (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10"))) {
          e.preventDefault();
          openPanel();
        }
      }}
    >
      <span class="key-shadow" aria-hidden="true" />
      <span class="key-body" ref={body}>
        <span class="ring" aria-hidden="true">
          <span class="sweep" />
        </span>
        <span class="face" ref={face}>
          <Show when={tileSrc()}>
            {(src) => <img class="tile-img" src={src()} alt="" draggable={false} />}
          </Show>
          <span class="light" aria-hidden="true" />
          <span class="float" aria-hidden="true">
            <span class="react" ref={react}>
              <Switch>
                <Match when={props.b.icon.kind === "builtin"}>
                  <Glyph name={iconName()} class="glyph glyph-key" />
                </Match>
                <Match when={props.b.icon.kind === "emoji" && props.b.icon}>
                  {(i) => <span class="emoji">{(i() as { value: string }).value}</span>}
                </Match>
                <Match when={props.b.icon.kind === "image" && props.b.icon}>
                  {(i) => <img class="img-icon" src={(i() as { src: string }).src} alt="" draggable={false} />}
                </Match>
              </Switch>
            </span>
          </span>
          <Show
            when={live()?.text}
            fallback={
              <>
                <span class="label">{props.b.label}</span>
                <Show when={live()?.sub}>{(sub) => <span class="live-sub">{sub()}</span>}</Show>
              </>
            }
          >
            {(text) => (
              <>
                <span class="live-text">{text()}</span>
                <span class="live-sub">{live()?.sub ?? props.b.label}</span>
              </>
            )}
          </Show>
          <Show when={holding() ? t().holding : live()?.badge}>
            {(badge) => (
              <span class="live-badge" data-tone={holding() ? "live" : (live()?.tone ?? "info")}>
                <i aria-hidden="true" />
                {badge()}
              </span>
            )}
          </Show>
          <Show when={props.b.meter}>
            <span class="sound-glow" aria-hidden="true" />
            <span class="meter" aria-hidden="true">
              <span />
            </span>
          </Show>
          <Show when={live()?.progress !== undefined}>
            <span class="live-bar" aria-hidden="true">
              <span />
            </span>
          </Show>
          <Show when={props.b.panel}>
            <span class="panel-mark" aria-hidden="true">
              <i />
              <i />
              <i />
            </span>
          </Show>
          <span class="flash" aria-hidden="true" />
          <Show when={verdict()}>
            {(v) => (
              <span class="badge" classList={{ bad: v() === "err" }} aria-hidden="true">
                <Glyph name={v() === "ok" ? "check" : "x"} class="glyph" />
              </span>
            )}
          </Show>
        </span>
      </span>
      <Show when={preview()}>
        <span class="peek" aria-hidden="true">
          <Show when={props.b.icon.kind === "builtin"}>
            <Glyph name={iconName()} class="glyph" />
          </Show>
          <span>{props.b.label}</span>
        </span>
      </Show>
    </button>
  );
}
