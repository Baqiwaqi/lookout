# Lookout

Use the [module map](README.md#find-the-right-module) to place new code. Name files after their job, as in `gnome_capture.rs`.

- The host selects adapters, checks consent for each turn and displays the reply.
- `Session::ask` calls `run_turn` and saves only the text of successful exchanges.
- `run_turn` allows at most one observation per turn and validates replies.
- Keep provider formats in `inference` and image handling in `observation`.

Review the dependency direction before editing the [allowlist](tools/architecture/dependencies.rs). Run `cargo test --locked -p lookout-architecture` after dependency changes.

Test with fake adapters, generated images and a loopback server. Run the relevant [checks](README.md#checks) before submitting changes.

Keep README edits brief and limit them to changes in setup or usage.
