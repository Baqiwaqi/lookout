import { isBuiltin } from "node:module";
import { basename, dirname, resolve, sep } from "node:path";
import { defineRule, type Context, type ESTree } from "@oxlint/plugins";

const root = dirname(import.meta.dirname) + sep;

function inFeature(path: string, feature: string) {
  return (path + sep).includes(`${sep}src${sep}${feature}${sep}`);
}

function createImportCheck(context: Context) {
  const directory = dirname(context.filename);
  const ipc = context.filename.endsWith(".ipc.ts");
  const state = /^conversationState\.[jt]sx?$/u.test(basename(context.filename));
  const settings = inFeature(directory, "settings");

  return function check(node: ESTree.Node | null | undefined) {
    if (node === null || node === undefined) return;
    if (node.type !== "Literal" || typeof node.value !== "string") {
      context.report({ node, message: "Use a literal import path so Oxlint can verify it." });
      return;
    }

    const id = node.value.replace(/[?#].*$/u, "");
    if (id.startsWith("@tauri-apps/") && !ipc) {
      context.report({ node, message: "Call Tauri from a *.ipc.ts module." });
    }
    if (state && (/^react(?:-dom)?(?:\/|$)/u.test(id) || /\.ipc(?:\.[jt]s)?$/u.test(id))) {
      context.report({ node, message: "Keep React and IPC out of conversation state." });
    }
    const path = resolve(directory, id);
    if (settings && inFeature(path, "conversation")) {
      context.report({ node, message: "Compose settings and conversations in Lookout.tsx." });
    }
    const outside =
      id.startsWith(".") && (!path.startsWith(root) || path.startsWith(import.meta.dirname + sep));
    if (
      outside ||
      isBuiltin(id) ||
      /^(file:|\/)/u.test(id) ||
      id.split("/").includes("src-tauri")
    ) {
      context.report({
        node,
        message: "Keep native code outside the webview. Use the IPC contract.",
      });
    }
  };
}

export const webviewImports = defineRule({
  create(context) {
    const check = createImportCheck(context);
    return {
      ImportDeclaration(node) {
        check(node.source);
      },
      ExportAllDeclaration(node) {
        check(node.source);
      },
      ExportNamedDeclaration(node) {
        check(node.source);
      },
      ImportExpression(node) {
        check(node.source);
      },
      TSImportType(node) {
        check(node.source);
      },
      TSExternalModuleReference(node) {
        check(node.expression);
      },
      CallExpression(node) {
        if (node.callee.type === "Identifier" && node.callee.name === "require") {
          check(node.arguments[0]);
        }
      },
    };
  },
});
