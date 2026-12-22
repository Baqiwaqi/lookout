import assert from "node:assert/strict";
import { test } from "node:test";
import { lint } from "./lint-fixtures.ts";

function expectRejectedImports(file: string, imports: readonly string[]) {
  const result = lint({ [file]: imports.join("\n") });
  assert.equal(result.status, 1, result.output);
  const violations = result.output
    .split("\n")
    .filter((line) => line.includes("lookout(webview-imports)"));
  for (const index of imports.keys()) {
    assert.ok(
      violations.some((line) => line.includes(`${file}:${index + 1}:`)),
      result.output,
    );
  }
}

await test("the window can compose settings and conversations using local IPC and generated types", () => {
  const result = lint({
    "src/Lookout.tsx": `
      import { question } from "./conversation/Conversation";
      import { settings } from "./settings/Settings";
      export const windowContent = { question, settings };
    `,
    "src/settings/Settings.tsx": 'export { settings } from "./settings.ipc";',
    "src/settings/settings.ipc.ts": "export const settings = true;",
    "tauri.d.ts":
      'declare module "@tauri-apps/api/core" { export function invoke(): Promise<string>; }',
    "src/conversation/conversation.ipc.ts": `
      import { invoke } from "@tauri-apps/api/core";
      export const ask = () => invoke();
    `,
    "src/conversation/conversation.generated.ts": "export type Reply = string;",
    "src/conversation/conversationState.ts": `
      import type { Reply } from "./conversation.generated";
      export type PendingReply = Promise<Reply>;
    `,
    "src/conversation/Conversation.tsx": `
      import { ask } from "./conversation.ipc";
      import type { PendingReply } from "./conversationState";
      export const question: PendingReply = ask();
      export const options = { chat: true } satisfies { chat: boolean };
    `,
  });
  assert.equal(result.status, 0, result.output);
});

await test("conversation state cannot use React or IPC", () => {
  expectRejectedImports("src/conversation/conversationState.ts", [
    'import { useState } from "react";',
    'import type { Root } from "react-dom/client";',
    'export * from "react/jsx-runtime";',
    'import("@tauri-apps/api/core");',
    'import("./conversation.ipc");',
    'require("../window.ipc.ts");',
    'export * from "./conversation.ipc.js?raw";',
  ]);
});

await test("settings cannot import conversation internals", () => {
  expectRejectedImports("src/settings/panels/appearance.ts", [
    'import type { ChatId } from "../../conversation/conversation.generated";',
    'export * from "../../conversation";',
    'type Draft = import("../../conversation/./conversationState").Draft;',
    'import("../../conversation/conversation.ipc");',
  ]);
});

await test("UI code cannot import Tauri, even for types", () => {
  const result = lint({
    "Chat.tsx": 'import { invoke } from "@tauri-apps/api/core";',
    "Types.ts": 'import type { Event } from "@tauri-apps/api/event";',
  });
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, /Chat\.tsx:.*lookout\(webview-imports\)/u);
  assert.match(result.output, /Types\.ts:.*lookout\(webview-imports\)/u);
});

await test("IPC modules cannot import native sources or Node APIs", () => {
  expectRejectedImports("assistant.ipc.ts", [
    'import type { Reply } from "../../src-tauri/reply";',
    'export * from "../../src-tauri/types";',
    'type Reply = import("../../src-tauri/types").Reply;',
    'import("../../src-tauri/commands");',
    'import type { Options } from "../../../cli/options";',
    'import "../tools/webview-imports";',
    "import(nativeModule);",
    'import { readFile } from "node:fs";',
    'require("../../src-tauri/commands");',
  ]);
});
