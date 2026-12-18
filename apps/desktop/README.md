# Lookout desktop

## Run the window

Install stable Rust, Node.js 24 and the [Tauri prerequisites for Linux](https://v2.tauri.app/start/prerequisites/#linux).

- For Codex, run `codex login` and `export LOOKOUT_AGENT=codex`.
  Lookout sends your questions and any screenshots you share to OpenAI.
- For a Chat Completions server, [set `LOOKOUT_MODEL`](../../README.md#ask-a-question).

Start the app from the repository root.

```sh
cd apps/desktop/webview
npm ci --ignore-scripts
npm run prepare
npm run desktop
```

Run `npm run build` in `apps/desktop/webview` before Rust checks or after editing the webview.

## Local pointing

**Auto** points locally for requests like "Find the Save button" and sends other questions to Codex or your configured model.
Check the provider above your draft. Choosing **Local** or **Codex** stops Live screen and keeps your draft.
In Auto, choose **Keep images local** or **Allow on request** when you start Live screen.

Install Tesseract with English data. For icons, set `LOOKOUT_LOCAL_PORT` to a Qwen3-VL-4B server on 127.0.0.1 and `LOOKOUT_LOCAL_KEY_FILE` if it requires a key.

## Ask a question

Type a question or hold F8 to dictate. For dictation, choose a speech model
in Settings first. By default, Enter sends text only. Press Escape to stop
a reply and keep your draft.

To share your desktop for one question, click **Ask with screen** and confirm
with **Share once**. If the model requests a screenshot, Lookout captures your
entire desktop with `gnome-screenshot`.

## Live screen on X11

Click **Live screen** and confirm sharing. Lookout captures your entire desktop
locally about once a second for up to 10 minutes.

With Codex, choose when to share the latest screenshot.

- **On request** sends it only if Codex asks.
- **Send with Enter** attaches it to every question you send with Enter or the arrow button.

With a Chat Completions server, Lookout sends the screenshot only if the model asks.

Press Ctrl+Enter to send text only. Click **Stop** to end sharing.
