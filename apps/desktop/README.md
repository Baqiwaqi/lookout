# Lookout desktop

## Run the window

For Codex, run `codex login` and set `LOOKOUT_AGENT=codex`. Lookout sends
questions and approved screenshots to OpenAI. For a Chat Completions server,
[set LOOKOUT_MODEL](../../README.md#ask-a-question) instead.
Enter sends text only. **Ask with screen** asks permission to share one
full desktop screenshot via `gnome-screenshot` if the model requests it.

Install stable Rust, Node 24 and the [Tauri prerequisites for Linux](https://v2.tauri.app/start/prerequisites/#linux).
From the repository root, run

```sh
cd apps/desktop/webview
npm ci --ignore-scripts
npm run prepare
npm run desktop
```

The host embeds the built webview. Run `npm run build` in the same directory
before workspace Rust checks or after changing the webview.

## Planned conversation flow

Lookout opens with the cursor in a compact text field. The latest answer
appears above the field, ready for a follow-up. Expand the window to read
the full conversation. The left sidebar lists chats, with New chat at the
top and Settings at the bottom.

### What survives a change of view

Expanding and collapsing resize one window. The same conversation stays
mounted, including its draft, cursor position and any pending reply. Opening
Settings leaves the conversation running.

For example, ask “How do I save this page as a PDF?” and expand while Lookout
is answering. The answer should appear once. Collapse the panel halfway
through typing “Where does it go?” The draft should survive and the follow-up
should still refer to the PDF.

### Asking a question

- Enter sends a nonblank question. Shift+Enter inserts a line break.
- While waiting, the field shows the submitted text and Send becomes Stop.
  Escape also requests cancellation.
- On success, show the exchange and clear the field. On cancellation or
  failure, restore the editable draft. Show errors beside the field.
- New chat starts a separate session. Switching chats restores that chat's
  draft and exchanges. A pending reply belongs to the chat that requested it.

The host runs one turn at a time per conversation. Each request identifies
the chat and turn. Stop targets that pair. The original request reports the
outcome, so a late Stop cannot cancel the next question. If the answer
arrived first, show it.

## Proposed directory structure

Add files with the behavior they implement. Keep the two window sizes in
one layout so both use the same conversation controls.

```text
apps/desktop/
├── src-tauri/
│   ├── capabilities/main.json
│   └── src/
│       ├── main.rs
│       ├── conversation.rs
│       └── conversation_ipc.rs
└── webview/src/
    ├── main.tsx
    ├── Lookout.tsx
    ├── lookout.css
    ├── window.ipc.ts
    ├── conversation/
    │   ├── Conversation.tsx
    │   ├── ConversationList.tsx
    │   ├── conversationState.ts
    │   ├── conversation.ipc.ts
    │   └── conversation.generated.ts
    └── settings/
        └── Settings.tsx
```

The [native host](src-tauri/AGENTS.md) opens the window in `main.rs`.
`conversation.rs` owns each chat's session and active turn. It calls
[`Session::ask`](../../crates/assistant/src/session.rs) with screen access only for the approved question.
The [Rust architecture check](../../tools/architecture/desktop.rs) keeps
Tauri commands and IPC references out of this module. Define commands and
payloads in `conversation_ipc.rs` and generate `conversation.generated.ts`
from those payloads.

In the [webview](webview/AGENTS.md), `Lookout.tsx` brings together the
conversation, chat list and settings. `conversationState.ts` tracks drafts,
pending turns and visible exchanges by chat. When a reply arrives, match
its chat and turn IDs even if the user has switched chats.

[Oxlint](webview/tools/webview-imports.ts) restricts Tauri imports to
`*.ipc.ts`, keeps React and IPC imports out of `conversationState.ts` and
blocks imports from `settings/` into `conversation/`.

The first conversation runs in memory. Whether to save chats across restarts
remains open.
