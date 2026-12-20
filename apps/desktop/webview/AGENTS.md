# Desktop webview

Keep presentation and user interaction here. Route Tauri calls through `*.ipc.ts` modules. Consume IPC types from local `*.generated.ts` bindings and change their Rust definitions to regenerate them.

Run `npm run lint` and `npm test` here. Oxlint uses the [strict preset](oxlint.strict.json) and checks TypeScript types. When changing the [import rule](tools/webview-imports.ts), add allowed and rejected examples in [its tests](tools/webview-imports.test.ts).
