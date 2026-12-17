import { isBuiltin } from "node:module";
import { dirname, resolve, sep } from "node:path";
import { definePlugin, defineRule, type ESTree } from "@oxlint/plugins";

const root = dirname(import.meta.dirname) + sep;

const webviewImports = defineRule({
  create(context) {
    const directory = dirname(context.filename);
    const ipc = context.filename.endsWith(".ipc.ts");

    function check(node: ESTree.Node | null | undefined) {
      if (node === null || node === undefined) return;
      if (node.type !== "Literal" || typeof node.value !== "string") {
        context.report({ node, message: "Use a literal import path so Oxlint can verify it." });
        return;
      }

      const id = node.value;
      if (id.startsWith("@tauri-apps/") && !ipc) {
        context.report({ node, message: "Call Tauri from a *.ipc.ts module." });
      }
      const path = resolve(directory, id);
      const outside = id.startsWith(".") &&
        (!path.startsWith(root) || path.startsWith(import.meta.dirname + sep));
      if (outside || isBuiltin(id) || /^(file:|\/)/u.test(id) || id.split("/").includes("src-tauri")) {
        context.report({ node, message: "Keep native code outside the webview. Use the IPC contract." });
      }
    }

    return {
      ImportDeclaration(node) { check(node.source); },
      ExportAllDeclaration(node) { check(node.source); },
      ExportNamedDeclaration(node) { check(node.source); },
      ImportExpression(node) { check(node.source); },
      TSImportType(node) { check(node.source); },
      TSExternalModuleReference(node) { check(node.expression); },
      CallExpression(node) {
        if (node.callee.type === "Identifier" && node.callee.name === "require") {
          check(node.arguments[0]);
        }
      },
    };
  },
});

export default definePlugin({
  meta: { name: "lookout" },
  rules: { "webview-imports": webviewImports },
});
