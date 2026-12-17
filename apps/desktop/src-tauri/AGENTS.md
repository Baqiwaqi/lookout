# Native desktop host

This directory is reserved for Tauri. Register the host in the root Cargo workspace when adding its manifest. Keep window lifecycle, command handling and per-window capabilities here.

Define IPC payloads in Rust and generate the webview's TypeScript bindings from them. Expose only the data the receiving window needs. A grant to call a command is separate from the user's consent to share an image for a turn.
