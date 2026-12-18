<p align="center">
  <img src="docs/media/hero.png" alt="Stream Deck Mobile: a deck of glowing keys on a phone in landscape" width="100%">
</p>

<p align="center">
  <b>Your Android phone is the button panel. Your PC does the work.</b><br>
  An open-source Stream Deck alternative that runs over your own Tailscale network.
</p>

<p align="center">
  <a href="https://github.com/LUCASS7001/StreamDeckMobile/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/LUCASS7001/StreamDeckMobile/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://github.com/LUCASS7001/StreamDeckMobile/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/LUCASS7001/StreamDeckMobile?color=5EF2B5&label=download"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-5EF2B5"></a>
</p>

<p align="center">
  <img src="docs/media/demo.gif" alt="The deck switching between its Desktop, Stream, Dev, Gaming and Media modes" width="720">
</p>

## What it does

- **Keys that feel physical.** Each key sinks on touch-down with a ripple, a glow and a crisp vibration, then confirms with a check or shakes on error once the PC answers. Presses take a few milliseconds on a local tailnet.
- **Modes that follow you.** Desktop, Stream, Dev, Gaming and Media out of the box, plus your own. With smart switching on, the deck moves to Gaming when a game starts, to Stream when OBS opens and to Dev when your editor is in front, and tells you it did.
- **App panels.** Tap an app's key to open it; long-press it for the controls that matter. Discord gets push-to-talk, mute and deafen; Spotify, OBS, VS Code, browsers and Steam get their own; every other app gets volume, mute and close.
- **Live keys.** CPU, memory, GPU load and temperature, what's playing, a repo's branch and changes, Docker containers, a dev server that shows *running → listening :3000*, OBS stream time and bitrate, *Running* badges on apps and games.
- **OBS built in.** Scenes with live thumbnails, stream, record, replay buffer, Studio Mode, transitions, sources, filters, mutes and volume. It reads OBS's own WebSocket settings, so there is nothing to configure.
- **A real editor on the PC.** Drag keys around a live phone preview, with undo, keyboard shortcuts, search, folders, any grid size and icons pulled straight from your apps. Changes show on the phone instantly.
- **Your games as tiles.** Steam and Epic games are found automatically and shown with their cover art, most recently played first.
- **English and Arabic,** with a full right-to-left layout.
- **Private by design.** The PC only listens on its Tailscale address, every phone has to be approved once on the PC, and nothing goes through a cloud service.

<table>
  <tr>
    <td><img src="docs/media/mode-stream.jpg" alt="Stream mode: OBS scenes, go live, record, mutes"></td>
    <td><img src="docs/media/mode-dev.jpg" alt="Dev mode: git branch, dev server, tests, Docker"></td>
  </tr>
  <tr>
    <td><img src="docs/media/mode-gaming.jpg" alt="Gaming mode: push-to-talk, clips, GPU stats"></td>
    <td><img src="docs/media/mode-media.jpg" alt="Media mode: playback and per-app volume"></td>
  </tr>
</table>

## Set up (about five minutes)

You need a Windows 10/11 PC and an Android phone. Both must be on the same [Tailscale](https://tailscale.com) network (free for personal use).

1. **Install Tailscale** on the PC and on the phone, and sign in to the same account on both. Use Tailscale **1.104.4 or newer**: older versions have known security issues and the app warns about them.
2. **Turn on HTTPS for your tailnet.** In the [Tailscale admin console → DNS](https://login.tailscale.com/admin/dns), make sure **MagicDNS** is on and click **Enable HTTPS**. The phone app needs a real certificate to work fullscreen and offline.
3. **Install Stream Deck Mobile on the PC** from the [latest release](https://github.com/LUCASS7001/StreamDeckMobile/releases/latest) and start it. It scans your PC, builds a first deck from the apps and games it finds, and shows a QR code.
4. **On the phone, scan the QR code** (or type the address shown, like `https://your-pc.your-tailnet.ts.net`). Chrome opens the deck.
5. **Approve the phone on the PC.** A request pops up in the app; approve it once and the phone stays trusted.
6. **Add it to your home screen.** In Chrome's menu choose **Install app** (or **Add to Home screen**). From then on it opens fullscreen in landscape with no browser bar, and keeps the screen on while you use it.

To change the keys, open **Deck editor** in the PC app. The phone updates as you edit.

### OBS

In OBS, open **Tools → WebSocket Server Settings** and tick **Enable WebSocket server**. That's all: Stream Deck Mobile reads the port and password from OBS's own settings on the same PC.

### Troubleshooting

| What you see | What to do |
|---|---|
| Xiaomi, Redmi or POCO: the home-screen icon does nothing when tapped | MIUI/HyperOS blocks Chrome from opening installed web apps. Go to **Settings → Apps → Manage apps → Chrome → Other permissions** and allow **Open new windows while running in the background** (older versions: *Display pop-up windows while running in the background*) and **Home screen shortcuts**. |
| The phone keeps saying *Connecting* | Check that Tailscale is on in the phone's notification shade and that the PC app is running (tray icon). |
| *HTTPS certificates are off for your tailnet* in the PC app | Enable MagicDNS and HTTPS in the Tailscale admin console (step 2), then restart the app (tray icon → **Quit**, then open it again). |
| Address ends in `:8443` | Something else (often Tailscale Serve) already uses port 443 on the PC, so the deck moved to 8443. It works the same. |
| A hotkey does nothing in one app | Windows blocks key presses into apps running as administrator unless Stream Deck Mobile also runs as administrator. |
| OBS keys say *Turn on OBS WebSocket* | See [OBS](#obs) above. |

## How it works

```
 Android phone (PWA)                          Windows PC
┌──────────────────┐   WebSocket over HTTPS   ┌──────────────────────────────────────┐
│ Solid + Vite      │◀──────── tailnet ───────▶│ Axum server (Tailscale IP only)      │
│ keys, haptics,    │   press · hold · mode    │  ├─ pairing via Tailscale identity   │
│ live values       │   snapshot · live        │  ├─ hub: config, modes, live poller  │
└──────────────────┘                           │  ├─ actions: keys, apps, audio, OBS, │
                                               │  │  stats, git, docker, scripts…     │
                                               │  └─ smart mode switching             │
                                               │ Tauri v2 tray app + deck editor      │
                                               └──────────────────────────────────────┘
```

| Folder | What's inside |
|---|---|
| `crates/sdm-core` | Config model, WebSocket protocol (versioned), the view the phone renders |
| `crates/sdm-actions` | The action engine: `Action` trait, registry and the built-in actions, plus the Windows platform layer |
| `crates/sdm-obs` | OBS control over obs-websocket v5 |
| `crates/sdm-live` | Live keys: PC stats, now playing, git, Docker, scripts |
| `crates/sdm-discovery` | Finds apps, Steam and Epic games, recent projects and icons; builds the first deck |
| `crates/sdm-tailscale` | Tailscale status, identity (whois), certificates, version checks |
| `crates/sdm-server` | HTTPS and WebSocket server, pairing, the hub, smart switching |
| `apps/phone` | The phone app (PWA) |
| `apps/desktop` | The Windows tray app and deck editor (Tauri v2) |
| `apps/headless` | The same server without a window, for development and testing |
| `config/examples` | Shareable layouts |

More detail: [writing your own actions](docs/plugins.md) · [protocol](docs/protocol.md) · [security model](SECURITY.md) · [contributing](CONTRIBUTING.md) · [changelog](CHANGELOG.md).

## Build from source

You need Rust (stable), Node.js 20+ and, on Windows, the WebView2 runtime (already on Windows 11).

```powershell
npm ci --prefix apps/phone
npm ci --prefix apps/desktop
cd apps/desktop
npx tauri build          # installer in target/release/bundle/nsis
```

For development, `cargo run -p sdm-headless -- --local 8799 --dry-run --approve-all` serves the phone app on `http://127.0.0.1:8799/` without touching Tailscale or pressing real keys. `cargo test --workspace` runs the tests.

## Status

Windows is fully supported. The server and phone app build on macOS and Linux, but most PC actions (hotkeys, audio, app focus) are Windows-only for now; contributions for other platforms are very welcome, see `crates/sdm-actions/src/platform`.

## License

[MIT](LICENSE). Not affiliated with Elgato or Corsair; "Stream Deck" here describes what the app does.
