// Every non-deck state is designed: first run, pairing, declined, update needed, portrait.
import { For, Show, type JSX } from "solid-js";
import { deviceName, retryPairing } from "../lib/connection";
import { t } from "../lib/i18n";
import { StatusPill } from "./TopBar";
import { Glyph } from "./Icons";

/** First load with no cached deck: a skeleton of the real layout, never a spinner. */
export function Skeleton(): JSX.Element {
  return (
    <div class="screen skeleton" aria-busy="true">
      <header class="bar">
        <div class="modes">
          <For each={[64, 52, 40, 60, 52]}>{(w) => <span class="sk sk-tab" style={{ width: `${w}px` }} />}</For>
        </div>
        <StatusPill />
      </header>
      <div class="page sk-grid">
        <For each={Array.from({ length: 15 })}>{() => <span class="sk sk-key" />}</For>
      </div>
      <p class="sk-caption">
        <strong>{t().firstTitle}</strong> · {t().firstBody}
      </p>
    </div>
  );
}

function Notice(props: { icon: string; tone: "mint" | "danger" | "warning"; title: string; body: string; children?: JSX.Element }) {
  return (
    <div class="screen notice-screen">
      <div class="notice-top">
        <StatusPill />
      </div>
      <div class="notice" data-tone={props.tone}>
        <div class="halo" aria-hidden="true">
          <i />
          <i />
          <Glyph name={props.icon} class="glyph halo-icon" />
        </div>
        <h1>{props.title}</h1>
        <p>{props.body}</p>
        {props.children}
      </div>
    </div>
  );
}

export function Pairing(): JSX.Element {
  return (
    <Notice icon="shield" tone="mint" title={t().pairTitle} body={t().pairBody}>
      <Show when={deviceName()}>
        <span class="chip">
          <Glyph name="wifi" class="glyph" />
          {t().pairDevice}: <b>{deviceName()}</b>
        </span>
      </Show>
    </Notice>
  );
}

export function Denied(): JSX.Element {
  return (
    <Notice icon="x" tone="danger" title={t().deniedTitle} body={t().deniedBody}>
      <button type="button" class="btn" onClick={retryPairing}>
        {t().tryAgain}
      </button>
    </Notice>
  );
}

export function Fatal(props: { message: string }): JSX.Element {
  return (
    <Notice icon="download" tone="warning" title={t().updateTitle} body={props.message}>
      <button type="button" class="btn" onClick={() => location.reload()}>
        ↻
      </button>
    </Notice>
  );
}

export function RotateHint(): JSX.Element {
  return (
    <div class="rotate" role="alert">
      <Glyph name="rotate" class="glyph rotate-icon" />
      <p>{t().rotate}</p>
    </div>
  );
}
