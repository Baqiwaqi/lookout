# Lookout

Lookout answers questions about your Linux desktop in the terminal. Share a screenshot and it can point out a button or explain an error. It cannot click or type.

## Ask a question

Use stable Rust with edition 2024 support. Run `cargo run -- --help` to see the options.

Choose a model server that supports OpenAI Chat Completions and JSON object responses. For screenshots, the model must accept PNG data URLs.

Lookout sends every question to `http://127.0.0.1:11434/v1` by default. Set `LOOKOUT_BASE_URL` to change the server. Set `LOOKOUT_API_KEY` if it requires a key.

Use `--image` to share a specific PNG. **`--screen` can share your whole desktop**, including other windows and notifications. It requires a session that supports `gnome-screenshot`.

```sh
export LOOKOUT_MODEL='your-model-name'
cargo run -- 'What is a desktop portal?'
cargo run -- --image example.png --output marked.png 'Where is the search button?'
cargo run -- --screen 'What does the error dialog say?'
```

## Follow-up questions

Start a conversation with `cargo run -- --chat`. Enter one question per line. Type `/help` for commands.

```text
/image "export menu.png" Which option saves a PDF?
/screen I opened that option. Where do I set the page size?
What does "fit to page" mean?
```

Permission lasts one question. Lookout sends an image only if the model requests it. The third question uses text only.

- `/image` shares the PNG you choose. Quote paths that contain spaces.
- `/screen` allows one fresh desktop capture. Lookout uses a private temporary directory.
- `/clear` clears local history. Use `/quit` or Ctrl+D to exit. Ctrl+C cancels the current request and exits.

Lookout rejects `/screen` and `/image` in piped input. The flags `--screen`, `--image` and `--output` apply to the opening question on the command line.

```sh
cargo run -- --chat --progress --image example.png 'Where is the search button?'
printf 'What is a desktop portal?\nGive me an example.\n' | cargo run -- --chat
```

Lookout skips blank lines. Answers go to standard output. Add `--progress` to see turn progress on standard error.

## Images and history

Lookout scales images to fit 1920 × 1080 pixels. Coordinates refer to the scaled image. If the model points to a location, `--output` saves a marked copy. Choose a new filename and check the suggested location.

Each request includes up to eight recent question and answer pairs. Lookout keeps at most 16 KiB of this text in memory and drops the oldest pairs first. If one pair exceeds the limit, Lookout displays the answer and clears history. Failed and cancelled turns leave history unchanged.

History excludes images and coordinates. A reply or highlight label may contain sensitive text from an image. Clearing history, cancelling or exiting cannot erase data the server already received.

## Find the right module

| Module | What it does |
| --- | --- |
| [crates/assistant](crates/assistant/src/lib.rs) | Enforces [turn rules](crates/assistant/src/turn.rs) and keeps [session history](crates/assistant/src/session.rs). |
| [crates/inference](crates/inference/src/openai_chat.rs) | Builds prompts, calls the model and parses its decisions. |
| [crates/observation](crates/observation/src/lib.rs) | [Captures the desktop](crates/observation/src/gnome_capture.rs) and [reads and marks images](crates/observation/src/png.rs). |
| [apps/cli](apps/cli/src/main.rs) | Handles flags, [chat commands](apps/cli/src/chat_input.rs), consent and terminal output. |
| [apps/desktop/webview](apps/desktop/webview/.oxlintrc.json) | Oxlint restricts Tauri imports to `*.ipc.ts` files. |
| [apps/desktop/src-tauri](apps/desktop/src-tauri/AGENTS.md) | The native desktop host will go here. |

The [workspace test](tools/architecture/dependencies.rs) checks direct dependencies. The [architecture decision](docs/adr/0001-independent-assistant.md) explains why both adapters depend on the assistant.

## Extend the assistant

Call `ask` once or use `Session::ask` for a conversation. The host supplies a capture source for each turn or passes `None` to disable observation.

Each turn allows at most two model calls and one observation. Both calls receive the same history. Only `View::Observed` carries a frame.

The callback receives `Started`, `AskingModel` before each request and `Capturing` before capture. The last event is `Completed`, `Failed` or `Cancelled`. Drop the pending future to cancel. Events carry no conversation content.

Draw `Reply::Highlight` on its own frame. Screen input uses a separate coordinate system. Any future support for clicks or typing needs user approval, a fresh check of the target and cancellation tests.

## Checks

The Rust tests use fake adapters, generated images and a loopback server. They run offline once Cargo has fetched the dependencies. Run `cargo test --locked -p lookout-assistant` for the assistant alone.

```sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
```

Clippy rejects Rust `as` casts. The webview uses Node 24 and npm. Oxlint runs the [strict preset](apps/desktop/webview/oxlint.strict.json), checks TypeScript types and rejects casts. Warnings fail the build.

```sh
cd apps/desktop/webview
npm ci --ignore-scripts
npm run lint
npm test
```
