// Small shared building blocks for the PC window: stroke icons and form controls.
import { For, type JSX } from "solid-js";

export function Ic(props: { d: string; class?: string }): JSX.Element {
  return (
    <svg class={props.class ?? "ic"} viewBox="0 0 24 24" aria-hidden="true">
      <path d={props.d} />
    </svg>
  );
}

export const I = {
  copy: "M9 9h10v10H9zM5 15V5h10",
  check: "M5 12.5l4.5 4.5L19 7.5",
  phone: "M8 3h8a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM11 18h2",
  shield: "M12 3l7.5 3v5.5c0 4.5-3.2 8-7.5 9.5-4.3-1.5-7.5-5-7.5-9.5V6zM9 12l2 2 4-4",
  file: "M7 3h7l5 5v13H7zM14 3v5h5",
  folder: "M3.5 7.5A1.5 1.5 0 0 1 5 6h4.2l2 2H19a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z",
  list: "M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01",
  warn: "M12 4l9 16H3zM12 10v4M12 17h.01",
  x: "M6.5 6.5l11 11M17.5 6.5l-11 11",
  plus: "M12 5v14M5 12h14",
  minus: "M5 12h14",
  trash: "M4.5 7h15M10 11v6M14 11v6M6.5 7l1 12.5h9L17.5 7M9.5 7V4.5h5V7",
  undo: "M9 14L4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 0 11H11",
  redo: "M15 14l5-5-5-5M20 9H9.5a5.5 5.5 0 0 0 0 11H13",
  search: "M10.5 4.5a6 6 0 1 0 0 12 6 6 0 0 0 0-12zM15 15l5.5 5.5",
  grid: "M4 4h6.5v6.5H4zM13.5 4H20v6.5h-6.5zM4 13.5h6.5V20H4zM13.5 13.5H20V20h-6.5z",
  qr: "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h2v2h-2zM18 18h2v2h-2zM14 18h2M18 14h2",
  gear: "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM19.4 13.5l1.6 1.2-2 3.4-1.9-.7a7 7 0 0 1-1.8 1l-.3 2h-4l-.3-2a7 7 0 0 1-1.8-1l-1.9.7-2-3.4 1.6-1.2a7 7 0 0 1 0-3L3 9.3l2-3.4 1.9.7a7 7 0 0 1 1.8-1l.3-2h4l.3 2a7 7 0 0 1 1.8 1l1.9-.7 2 3.4-1.6 1.2a7 7 0 0 1 0 3z",
  chevron: "M9.5 6l6 6-6 6",
  play: "M7 5v14l11-7z",
  copyKey: "M8 8h11v11H8zM5 16V5h11",
  bolt: "M13 3L5 13.5h6L10 21l8-10.5h-6z",
  image: "M4 5h16v14H4zM4 15l4.5-4.5 4 4 2.5-2.5L20 17M15.5 9a1 1 0 1 0 0 .01",
  smile: "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17zM8.5 14a4 4 0 0 0 7 0M9 9.5h.01M15 9.5h.01",
  arrowUp: "M12 19V5M6 11l6-6 6 6",
  arrowDown: "M12 5v14M6 13l6 6 6-6",
  keyboard: "M3.5 6.5h17v11h-17zM7 10h.01M10 10h.01M13 10h.01M16 10h.01M8 14h8",
};

export function Switch(props: { checked: boolean; onChange: (v: boolean) => void; label: JSX.Element; hint?: string }): JSX.Element {
  return (
    <label class="switch">
      <input type="checkbox" checked={props.checked} onChange={(e) => props.onChange(e.currentTarget.checked)} />
      <span class="track" aria-hidden="true">
        <i />
      </span>
      <span class="switch-text">
        {props.label}
        {props.hint && <span class="muted small">{props.hint}</span>}
      </span>
    </label>
  );
}

export function Segmented<T extends string>(props: {
  value: T;
  options: { value: T; label: string }[];
  onChange: (v: T) => void;
  label: string;
}): JSX.Element {
  return (
    <div class="segmented" role="radiogroup" aria-label={props.label}>
      <For each={props.options}>
        {(o) => (
          <button type="button" role="radio" aria-checked={props.value === o.value} onClick={() => props.onChange(o.value)}>
            {o.label}
          </button>
        )}
      </For>
    </div>
  );
}

export function Field(props: { label: string; hint?: string; children: JSX.Element; for?: string }): JSX.Element {
  return (
    <div class="field">
      <label class="field-label" for={props.for}>
        {props.label}
      </label>
      {props.children}
      {props.hint && <span class="field-hint">{props.hint}</span>}
    </div>
  );
}

export const SWATCHES = ["#5EF2B5", "#4FD1E8", "#7AA2FF", "#B794FF", "#E8A0FF", "#FF6B81", "#FF8A5B", "#FFB547", "#FFE066", "#C7CDD6"];

export function ColorPicker(props: { value: string | null | undefined; fallback: string; onChange: (v: string | null) => void; allowAuto?: boolean }): JSX.Element {
  const current = () => (props.value ?? props.fallback).toUpperCase();
  return (
    <div class="colors">
      {props.allowAuto && (
        <button
          type="button"
          class="swatch-btn auto"
          aria-label="Use the mode colour"
          aria-pressed={!props.value}
          style={{ "--sw": props.fallback }}
          onClick={() => props.onChange(null)}
          title="Mode colour"
        />
      )}
      <For each={SWATCHES}>
        {(c) => (
          <button
            type="button"
            class="swatch-btn"
            aria-label={c}
            aria-pressed={!!props.value && current() === c}
            style={{ "--sw": c }}
            onClick={() => props.onChange(c)}
          />
        )}
      </For>
      <label class="swatch-btn custom" title="Custom colour" style={{ "--sw": current() }}>
        <input type="color" value={current().toLowerCase()} onInput={(e) => props.onChange(e.currentTarget.value.toUpperCase())} aria-label="Custom colour" />
      </label>
    </div>
  );
}
