# Writing your own actions

Everything a key can do is an **action type**: a small Rust type that implements the `Action` trait from `sdm-actions`. The built-in actions, OBS (`sdm-obs`) and the live keys (`sdm-live`) are all written this way, so they are the best examples.

Actions are compiled into the app (there is no runtime plugin loading yet). To add one, put it in its own crate or module and register it next to the others in `apps/desktop/src-tauri/src/lib.rs` and `apps/headless/src/main.rs`.

## The smallest action

```rust
use sdm_actions::{str_param, Action, ActionError, ActionMeta, Ctx, ParamMeta, Params};

pub struct Say;

impl Action for Say {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "demo.say",              // unique id; use your own prefix
            name: "Say something",         // shown in the editor
            category: "Demo",              // editor library group
            description: "Types a phrase into the app in front.",
            params: vec![ParamMeta { key: "text", label: "Text", kind: "text", required: true }],
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let text = str_param(p, "text")?;
        ctx.platform.shell_open(&format!("https://www.google.com/search?q={text}"), None, None)
    }
}
```

Register it:

```rust
let mut registry = sdm_actions::Registry::with_builtins();
registry.register(Say);
```

The editor picks it up automatically: it appears in the library under its category, with a form built from `params`.

## Parameters

`ParamMeta.kind` decides the editor field:

| kind | Field |
|---|---|
| `text` | Single line |
| `keys` | Hotkey recorder (`Ctrl+Shift+M`) |
| `path` / `folder` | File or folder picker |
| `url` | URL |
| `bool` | Switch |
| `choice:a\|b\|c` | Segmented choice; the first option is the default |
| `mode` | Mode picker |
| `actions` | List of steps (used by multi-actions) |

Read them with `str_param` (required) and `opt_str` (optional). Return `ActionError::BadParams` with a clear message when one is wrong: it is shown on the phone.

## Optional abilities

Override these trait methods when they apply, and say so in `meta()`:

- **Toggle state** (`toggle: true` + `fn state`): the key shows on/off, like the mic key. Polled while a phone is connected.
- **Live info** (`live_ms: 1000` + `fn live`): return a `Live` with `text`, `sub`, `badge`, `tone`, `progress` (0..1), `image` or `active`. Called on a blocking thread every `live_ms` while a phone shows the key, never otherwise. `LiveCtx` gives you the platform plus a shared process list, so checking "is X running" is free.
- **Hold** (`hold: true` + `fn hold`): called with `down = true` when the finger lands and `false` when it lifts, for push-to-talk style keys. The PC releases held keys if the phone disconnects.

## Rules

- `execute`, `state`, `live` and `hold` run on a blocking thread: plain blocking code is fine, but keep it fast (a press should finish in milliseconds) and put a time limit on anything that talks to other programs.
- Never `unwrap()`. Return errors written for the person holding the phone.
- Go through `ctx.platform` for anything OS-specific so the action can be tested with a fake platform (see `crates/sdm-actions/src/tests.rs`).
- Use `%VAR%` placeholders in example paths; `expand_path` resolves them.

## Testing

```rust
#[test]
fn say_opens_a_search() {
    let mut r = Registry::empty();
    r.register(Say);
    let fake = Fake::default();           // records calls instead of acting
    r.execute(&spec(json!({"type": "demo.say", "text": "hi"})), &fake).unwrap();
    assert_eq!(fake.log(), vec!["open https://www.google.com/search?q=hi"]);
}
```
