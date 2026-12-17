const webview = "npm --prefix apps/desktop/webview run";

export default {
  "apps/desktop/webview/**/*": [`${webview} format:staged --`, () => `${webview} lint`],
  "{*.rs,Cargo.toml,Cargo.lock}": () => [
    `${webview} build`,
    "cargo clippy --workspace --locked --all-targets -- -D warnings",
  ],
};
