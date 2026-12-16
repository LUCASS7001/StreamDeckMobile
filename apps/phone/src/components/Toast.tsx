import { createSignal, Show, type JSX } from "solid-js";

const [message, setMessage] = createSignal<{ text: string; id: number } | null>(null);
let timer: number | undefined;
let seq = 0;

export function showToast(text: string) {
  clearTimeout(timer);
  setMessage({ text, id: ++seq });
  timer = window.setTimeout(() => setMessage(null), 2800);
}

export function Toast(): JSX.Element {
  return (
    <div class="toast-slot" role="status" aria-live="polite">
      <Show when={message()} keyed>
        {(m) => <div class="toast">{m.text}</div>}
      </Show>
    </div>
  );
}
