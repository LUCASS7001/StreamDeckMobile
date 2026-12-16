# Phone ↔ PC protocol

One WebSocket per phone at `wss://<pc>.<tailnet>.ts.net/ws` (port 443, or 8443 when 443 is taken). Every message is a JSON object with a `t` field naming its type. Field names are camelCase.

Source of truth: `crates/sdm-core/src/protocol.rs` (Rust) and `apps/phone/src/lib/protocol.ts` (TypeScript).

## Versioning

The current version is **1**. The phone sends it in `hello`; the PC answers with an `error` of code `protocol` when it cannot talk to that version.

Within a version, changes are additive only: new optional fields, new message types. Each side ignores message types and fields it does not know. A breaking change bumps the version on both sides at once.

## Phone → PC

| `t` | Fields | Meaning |
|---|---|---|
| `hello` | `protocol`, `client` (e.g. `pwa/0.1.0`), `lang?` | First message after connecting. |
| `press` | `req`, `button` | A key was tapped. `req` is echoed in `result`. |
| `hold` | `button`, `down` | A hold key (push-to-talk) went down or up. |
| `setMode` | `mode` | The user picked a mode. |
| `ping` | `ts` | Keep-alive every 10 s; `ts` is the phone's clock and may have decimals. |

## PC → phone

| `t` | Fields | Meaning |
|---|---|---|
| `hello` | `protocol`, `serverVersion`, `deviceName` | Reply to `hello`. |
| `pairing` | `state`: `pending` / `approved` / `denied` | The phone must be approved on the PC first. |
| `snapshot` | `rev`, `deck` | The whole deck. Sent on connect and after any change on the PC. |
| `result` | `req`, `ok`, `error?` | Outcome of a `press`. `error` is written for people. |
| `state` | `button`, `on` | A toggle key changed (e.g. the mic was muted elsewhere). |
| `mode` | `mode`, `auto?` | The active mode changed; `auto` is true when smart switching chose it. |
| `live` | `button`, `live?` | New live info for a key; missing `live` clears it. |
| `pong` | `ts` | Reply to `ping` with the same `ts`. |
| `error` | `code`, `message` | Something the phone should show. |

## The deck

`snapshot.deck` is a `DeckView`: settings the phone needs (`lang`, `haptics`, `clickSound`), `activeMode` and the `modes`. Each mode has `id`, `name`, `accent`, `grid {cols, rows}`, `pages` and `folders`, and each page has `buttons`:

```json
{
  "id": "stream-k3", "col": 3, "row": 0,
  "label": "Go live", "color": "#FF6B81",
  "icon": { "kind": "builtin", "name": "stream" },
  "live": { "text": "12:09", "sub": "6.2 Mb/s", "badge": "LIVE", "tone": "live", "active": true }
}
```

Optional fields are left out when they do not apply: `on` only on toggle keys, `hold: true` on push-to-talk keys, `tile: true` when the picture fills the key, `folder` on folder keys, `live` while a key has live info.

The phone renders this view only; it never sees actions, commands or paths.
