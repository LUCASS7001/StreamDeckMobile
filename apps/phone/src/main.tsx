import { render } from "solid-js/web";
import { App } from "./App";
import { installMotionTokens } from "./lib/feel";
import { initSystem } from "./lib/system";
import "../../../packages/design-tokens/tokens.css";
import "./fonts.css";
import "./key.css";
import "./styles.css";

installMotionTokens();
initSystem();

const root = document.getElementById("root");
if (root) render(() => <App />, root);
