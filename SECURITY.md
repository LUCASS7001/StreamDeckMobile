# Security

Stream Deck Mobile can press keys and run commands on your PC, so it is built to be reachable only by your own devices.

## Model

- **Tailscale only.** The server binds to the PC's Tailscale addresses, never to your LAN or the internet. Your tailnet's access controls decide which devices can even reach it.
- **Identity, then approval.** Each connection is identified with Tailscale's `whois` (which machine and user it comes from). A phone must be approved once on the PC before it can do anything, and can be removed at any time from the PC app.
- **HTTPS.** The phone talks to the PC over HTTPS with the tailnet's own certificate (`*.ts.net`), so the connection is encrypted and the phone app can be installed.
- **No cloud.** Nothing is sent to any server run by this project. The PC app reads local files only: its own config, OBS's WebSocket settings, Steam/Epic manifests and editor history (for the capabilities panel).
- **Layouts are code-adjacent.** A layout can contain commands that run on your PC. Only import layouts you have read, the same way you would treat a script.
- **Tailscale version.** Versions before 1.104.4 have known security issues; the app warns when it finds one.

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's **Report a vulnerability** button on the repository's Security tab (private advisory). You'll get an answer within a week.
