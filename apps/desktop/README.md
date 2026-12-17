# Lookout desktop

## Run the window

Install stable Rust, Node 24 and the [Tauri prerequisites for Linux](https://v2.tauri.app/start/prerequisites/#linux).
For Codex, run `codex login` and `export LOOKOUT_AGENT=codex`. Lookout sends
questions and approved screenshots to OpenAI. To use a Chat Completions
server instead, [set LOOKOUT_MODEL](../../README.md#ask-a-question).

Run these commands in the repository root.

```sh
cd apps/desktop/webview
npm ci --ignore-scripts
npm run prepare
npm run desktop
```

Run `npm run build` in the same directory before Rust checks or after editing the webview.

## Ask a question

Type a question or hold F8 to dictate after you choose a speech model in Settings.
By default, Enter sends text only. **Ask with screen** lets the model request one screenshot
of your entire desktop. Lookout asks for permission first and uses `gnome-screenshot`.
Press Escape to stop a reply and keep your draft.

On X11, **Live screen** refreshes a local image of your entire desktop about once
a second for up to 10 minutes. Enter lets the model request the latest image.
Ctrl+Enter sends text only. Click **Stop** to end sharing.
