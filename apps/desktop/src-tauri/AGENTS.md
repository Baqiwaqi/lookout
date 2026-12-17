# Native desktop host

Keep window lifecycle, command handling and per-window capabilities here. Build the [webview](../README.md#run-the-window) before compiling the host.

Define IPC payloads in Rust and generate the webview's TypeScript bindings from them. Expose only the data the receiving window needs. A grant to call a command is separate from the user's consent to share an image for a turn.
