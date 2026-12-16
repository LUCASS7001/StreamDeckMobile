# Contributing

Thanks for helping. Bug reports, new actions, translations, layouts and platform support are all welcome.

## Getting started

```powershell
npm ci --prefix apps/phone
npm ci --prefix apps/desktop
cargo test --workspace
```

Fastest loop for the phone app and the server, with no Tailscale and no real key presses:

```powershell
npm --prefix apps/phone run build
cargo run -p sdm-headless -- --local 8799 --dry-run --approve-all
# open http://127.0.0.1:8799/ (use the browser's device toolbar in landscape)
```

The desktop app with its editor: `cd apps/desktop` then `npx tauri dev`.

## Before you open a pull request

CI runs these, so run them first:

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --prefix apps/phone run typecheck
npm --prefix apps/desktop run build
```

## Ground rules

- **No `unwrap()` or `expect()` outside tests.** Clippy denies `unwrap_used`. Return an error the user can act on: messages are shown on the phone, so write them for people ("OBS is not running"), not for developers.
- **No machine-specific values.** No user names, absolute paths, IPs or tailnet names in code or example layouts. Use `%USERPROFILE%`-style variables in paths (`expand_path` handles them).
- **Keep the phone light.** The phone bundle is small on purpose (about 50 kB of JavaScript gzipped). Avoid new runtime dependencies there.
- **Animate only `transform` and `opacity`,** respect `prefers-reduced-motion`, and use the design tokens in `packages/design-tokens/tokens.css` instead of one-off values.
- **Protocol changes** must stay compatible within a protocol version: new fields are optional and new messages are ignored by older peers. Breaking changes bump `PROTOCOL_VERSION` in `crates/sdm-core/src/protocol.rs` and `apps/phone/src/lib/protocol.ts` together. See [docs/protocol.md](docs/protocol.md).
- **Idle cost matters.** Live keys are only polled while a phone shows them. New background work must follow the same rule.

## Adding an action

See [docs/plugins.md](docs/plugins.md). In short: implement the `Action` trait, register it, add a test against the fake platform.

## Translations

Phone strings live in `apps/phone/src/lib/i18n.ts`. Each language is one object with the same keys as English; TypeScript tells you if one is missing. Arabic is right-to-left, and the layout flips automatically; check your change in both directions.

## Releases

Maintainers tag `vX.Y.Z` on `main`. The release workflow builds the Windows installers, signs them when the signing secrets are present, and publishes the update feed the app checks. Update `CHANGELOG.md` in the same pull request as the change.
