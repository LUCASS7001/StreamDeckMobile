import { createEffect, createMemo, createSignal, Match, onMount, Show, Switch, type JSX } from "solid-js";
import { Deck } from "./components/Deck";
import { IconSprite } from "./components/Icons";
import { Denied, Fatal, Pairing, RotateHint, Skeleton } from "./components/Screens";
import { Toast } from "./components/Toast";
import { TopBar } from "./components/TopBar";
import { connect, deck, fatal, hasDeck, pairing } from "./lib/connection";
import { isArabic, t } from "./lib/i18n";
import { canInstall, install } from "./lib/system";

const BANNER_KEY = "sdm.installBanner.dismissed";

export function App(): JSX.Element {
  const [portrait, setPortrait] = createSignal(false);
  const [bannerDismissed, setBannerDismissed] = createSignal(localStorage.getItem(BANNER_KEY) === "1");
  const mode = createMemo(() => deck.modes.find((m) => m.id === deck.activeMode) ?? deck.modes[0]);

  onMount(() => {
    const mq = matchMedia("(orientation: portrait)");
    setPortrait(mq.matches);
    mq.addEventListener("change", (e) => setPortrait(e.matches));
    connect();
  });

  createEffect(() => {
    const ar = isArabic();
    document.documentElement.lang = ar ? "ar" : "en";
    document.documentElement.dir = ar ? "rtl" : "ltr";
  });

  createEffect(() => {
    const accent = mode()?.accent;
    if (accent) document.documentElement.style.setProperty("--accent", accent);
  });

  return (
    <>
      <IconSprite />
      <Switch fallback={<Skeleton />}>
        <Match when={fatal()}>{(m) => <Fatal message={m()} />}</Match>
        <Match when={pairing() === "denied"}>
          <Denied />
        </Match>
        <Match when={pairing() === "pending"}>
          <Pairing />
        </Match>
        <Match when={hasDeck() && mode()}>
          {(m) => (
            <main class="screen app">
              <TopBar />
              <Show when={m()} keyed>
                {(current) => <Deck mode={current} />}
              </Show>
            </main>
          )}
        </Match>
      </Switch>
      <Show when={canInstall() && !bannerDismissed()}>
        <aside class="install">
          <div>
            <strong>{t().install}</strong>
            <span>{t().installBody}</span>
          </div>
          <button type="button" class="btn btn-ghost" onClick={() => (localStorage.setItem(BANNER_KEY, "1"), setBannerDismissed(true))}>
            {t().later}
          </button>
          <button type="button" class="btn" onClick={() => void install()}>
            {t().installCta}
          </button>
        </aside>
      </Show>
      <Show when={portrait()}>
        <RotateHint />
      </Show>
      <Toast />
    </>
  );
}
