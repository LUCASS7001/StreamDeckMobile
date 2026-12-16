# Example layouts

Ready-made decks you can start from. Each file is a complete `config.json`.

| File | What's in it |
|---|---|
| [`starter.json`](starter.json) | Five modes (Desktop, Stream, Dev, Gaming, Media) with media keys, mic and speaker toggles, live PC stats, now playing, OBS scenes and stream controls, git and dev-server keys, push-to-talk, and smart switching rules. |

## Use one

1. Quit Stream Deck Mobile (tray icon → Quit).
2. Open the config folder: in the app, **Layout → Open folder**.
3. Replace `config.json` with the example (keep a copy of yours).
4. Start the app. Your phone updates by itself.

Paths use `%USERPROFILE%` and other environment variables, so a layout works on any PC. Change the Dev keys' folder (`%USERPROFILE%\code\my-app`) to one of your projects in the editor.

## Share yours

Layouts are plain JSON with no personal data unless you add it. Send a pull request with your file and a line in the table above. `cargo test -p sdm-headless` checks that every example loads and only uses action types that exist.
