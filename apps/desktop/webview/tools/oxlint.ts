import { definePlugin } from "@oxlint/plugins";
import { noComments } from "./no-comments.ts";
import { webviewImports } from "./webview-imports.ts";

export default definePlugin({
  meta: { name: "lookout" },
  rules: {
    "no-comments": noComments,
    "webview-imports": webviewImports,
  },
});
