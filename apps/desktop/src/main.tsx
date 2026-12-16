import { render } from "solid-js/web";
import { App } from "./App";
import "../../../packages/design-tokens/tokens.css";
import "../../phone/src/fonts.css";
import "../../phone/src/key.css";
import "./styles.css";
import { installMotionTokens } from "../../phone/src/lib/motion";

installMotionTokens();

const root = document.getElementById("root");
if (root) render(() => <App />, root);
