# Lookout desktop

## Run the window

Install stable Rust, Node.js 24 and the [Tauri prerequisites for Linux](https://v2.tauri.app/start/prerequisites/#linux).

Lookout picks one model at startup. Set `LOOKOUT_AGENT` to `chat`, `codex` or `local` to choose, or leave it unset:

- With [`LOOKOUT_MODEL` set](../../README.md#ask-a-question), Lookout uses that Chat Completions server.
- Otherwise, with `codex` on your `PATH`, Lookout uses Codex. Run `codex login` first.
  Lookout sends your questions and screenshots to OpenAI.
- Otherwise, Lookout points locally.

Start the app from the repository root.

```sh
cd apps/desktop/webview
npm ci --ignore-scripts
npm run prepare
npm run desktop
```

Run `npm run build` in `apps/desktop/webview` before Rust checks or after editing the webview.

## Local pointing

With Local, start a session, type a visible label and press Enter.

Install Tesseract with English data. For icons, set `LOOKOUT_LOCAL_PORT` to a Qwen3-VL-4B server on 127.0.0.1 and `LOOKOUT_LOCAL_KEY_FILE` if it requires a key.

## Ask a question

Start a session, then type a question or hold F8 to dictate. For dictation,
choose a speech model in Settings first. Press Escape to stop a reply and keep
your draft.

## Sessions on X11

Click **Start session** and confirm. Lookout captures your entire desktop
locally about once a second for up to 30 minutes.

With Codex, every question includes the latest screenshot. With a Chat
Completions server, Lookout sends the screenshot only if the model asks.

Click **End** to end the session.

## Tasks

In a session, ask for several steps at once, such as "Click Search, type Amsterdam, then press Enter". Lookout proposes one step at a time and you confirm each one. After each step it waits two seconds, reads the screen again and continues until the task is done or stuck, 25 steps have run, or you press Escape.

Each step opens its confirmation dialog by itself, also when another window has focus. In a text field that Lookout can read, Enter works only if the field has one line. In Chrome, Firefox and other known browsers, which expose no accessible field, Lookout clicks the marked spot and types or presses Enter with the keyboard after you confirm. Typed text must be whole words from your request.
