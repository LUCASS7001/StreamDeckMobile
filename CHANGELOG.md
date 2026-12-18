# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- App panels: tap an app key to open the app, long-press it for that app's main controls (Discord: push-to-talk, mute, deafen, volume; Spotify, OBS, VS Code, Cursor, Visual Studio, browsers, Steam and DaVinci Resolve have their own sets; any other app gets volume, mute and close). Keys with a panel show three small dots. In the editor, **Add panels to all app keys** gives an existing deck its panels in one click.
- OBS panel built from your own OBS: your scenes (tap to put one on air), Go live, Record, Save replay, and your mic and desktop audio sources with mute and volume −/+. **Refresh** in the editor rebuilds a panel, picking up new scenes.
- Live sound meters on OBS mute keys: a bar that fills green → amber → red with the sound and a glow that breathes with it, about 20 updates a second while a phone is connected (nothing is sent otherwise).

### Fixed
- Key labels no longer disappear on short keys (a phone in a browser tab): the icon shrinks instead.

## [0.1.0] - 2026-12-16

First public version.

### Added
- Phone app (installable PWA): physical-feeling keys with touch-down response, ripple, glow and haptics; success and error feedback confirmed by the PC; landscape fullscreen with wake lock; offline start from the last deck; English and Arabic with full right-to-left layout.
- PC tray app for Windows with pairing approval, QR code, live status and start with Windows.
- Server bound only to the PC's Tailscale addresses, with Tailscale identity checks and one-time approval per phone; automatic HTTPS certificate from the tailnet, falling back to port 8443 when 443 is taken.
- Deck editor: drag and drop with a live phone preview, undo and redo, keyboard shortcuts, search, folders, pages, grid sizes, colours, emoji and real app icons.
- Modes (Desktop, Stream, Dev, Gaming, Media and custom) with smart switching by focused app, running app or running game, which never overrides a mode picked by hand.
- Actions: hotkeys, hold keys (push-to-talk), media keys, mic and speaker mute, per-app volume, open/focus/close apps, URLs, folders, commands, multi-step actions, lock and sleep.
- OBS: scenes with live thumbnails, stream, record, replay buffer, Studio Mode, transitions, sources, filters, mutes and volume, with live state on the keys.
- Live keys: CPU, memory, GPU load, VRAM and temperature (NVIDIA), now playing, git status, Docker, scripts and dev servers.
- Discovery of installed apps, Steam and Epic games (with cover art tiles) and recent VS Code / Cursor projects.
- Example layout in `config/examples`.

### Fixed
- The phone no longer drops its connection every few seconds: the server now accepts the phone's fractional ping timestamps.

[Unreleased]: https://github.com/LUCASS7001/StreamDeckMobile/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/LUCASS7001/StreamDeckMobile/releases/tag/v0.1.0
