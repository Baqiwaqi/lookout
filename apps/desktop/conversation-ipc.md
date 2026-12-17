# First conversation IPC contract

The first desktop version supports one text conversation in the main window.
Both the opening question and follow-ups use the same proposed interface in
`conversation.ipc.ts`.

```ts
export declare function askQuestion(question: string): Promise<AskOutcome>;
```

## Request and reply

Each call invokes `ask_question` once. The command accepts one argument,
`request`. Rust requires a string field named `question` and rejects unknown
fields inside `request`.

```json
{ "request": { "question": "How do I save this page as a PDF?" } }
```

The command resolves with one tagged outcome. Render answer text as plain text.

```json
{ "kind": "answer", "text": "Open the print dialog and choose Save as PDF." }
```

A follow-up sends only the new question, even after expanding the window.

```json
{ "request": { "question": "Where does it go?" } }
```

The host calls [`Session::ask`](../../crates/assistant/src/session.rs) with
image access disabled. Rust supplies bounded history to the model. The webview
keeps the visible transcript and displays the returned answer even if the
exchange exceeds the session's history limit.

## Waiting and recovery

Keep the submitted draft visible and read-only while the call is pending.
Disable Send and show “Thinking…”. Resizing leaves that call in flight.
On success, append the exchange once, clear the field and return focus.

Expected failures also resolve as data. The webview chooses the wording.

```json
{ "kind": "error", "code": "request_failed" }
```

| Code | Host behavior |
| --- | --- |
| `empty_question` | Reject blank input before calling the model. |
| `busy` | Reject an overlapping call immediately. Leave the first call running. |
| `model_not_configured` | Report missing or invalid model configuration. |
| `request_failed` | Report a failed model call or an invalid reply. |

These failures leave history unchanged. Restore the editable draft and show
the error inline.

If the invocation rejects or the response is malformed, `askQuestion` rejects
with a local error. Rust may already have recorded the exchange. Keep the
draft, report that the answer could not be confirmed and never resend automatically.

## Ownership and permissions

- `conversation.rs` owns the session and admits one question at a time. The
  window identifies the chat and the pending call identifies its reply. Add
  a turn ID when Stop needs one and a chat ID when users can switch chats.
- `conversation_ipc.rs` defines `AskRequest`, `AskOutcome` and `AskErrorCode`
  in Rust. The host reads the [CLI's model settings](../../README.md#ask-a-question)
  from the environment. Keep credentials, configuration and raw errors there.
- In [build.rs](src-tauri/build.rs), list `ask_question` in
  [`AppManifest::commands`](https://v2.tauri.app/security/capabilities/).
  Grant `allow-ask-question` only to the [main window](src-tauri/capabilities/main.json).
- Generate `conversation.generated.ts` from the Rust declarations with
  [ts-rs](https://docs.rs/ts-rs/latest/ts_rs/trait.TS.html#method.decl).
  Check it in and compare it with freshly generated declarations in a Rust
  test. The webview can then build before Rust embeds it.
- `conversation.ipc.ts` checks the request with `satisfies AskRequest` and
  narrows the returned `unknown` before passing the outcome to the UI.
  `conversationState.ts` handles pending, success and recovery in both layouts.
