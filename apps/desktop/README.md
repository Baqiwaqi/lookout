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

Choose **Local**, type a visible label and press Enter. Confirm the screenshot or start **Live screen** first.
Switch back to **Codex** for reasoning. Switching ends live capture.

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

## Tasks

With **Live screen** on, ask for several steps at once, such as "Click Search, type Amsterdam, then press Enter". Lookout proposes one step at a time and you confirm each one. After each step it waits two seconds, reads the screen again and continues until the task is done or stuck, 25 steps have run, or you press Escape. With **Ask with screen**, Lookout stops after one step.

If another window covers Lookout after a click, bring Lookout back and click the step's button. In a text field that Lookout can read, Enter works only if the field has one line. In Chrome, Firefox and other known browsers, which expose no accessible field, Lookout clicks the marked spot and types or presses Enter with the keyboard after you confirm. Typed text must be whole words from your request.
