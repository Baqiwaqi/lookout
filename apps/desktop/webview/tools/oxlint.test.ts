import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";

function lint(files: Readonly<Record<string, string>>) {
  const directory = mkdtempSync("fixtures-");
  try {
    for (const [file, contents] of Object.entries(files)) {
      const path = join(directory, file);
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, contents);
    }
    const result = spawnSync(
      process.execPath,
      [
        "node_modules/oxlint/bin/oxlint",
        "--config",
        ".oxlintrc.json",
        "--format",
        "unix",
        directory,
      ],
      { encoding: "utf8" },
    );
    assert.ifError(result.error);
    return { status: result.status, output: result.stdout + result.stderr };
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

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

await test("the strict preset rejects explicit any, unhandled promises and type errors", () => {
  const result = lint({
    "unsafe.ts":
      "export type Unsafe = any; Promise.resolve(1); export const title: string = false;",
  });
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, /typescript\(no-explicit-any\)/u);
  assert.match(result.output, /typescript\(no-floating-promises\)/u);
  assert.match(result.output, /typescript\(TS2322\)/u);
});

await test("TypeScript casts fail in both syntaxes and in double assertions", () => {
  const result = lint({
    "cast.tsx": "export const message = 'hello' as string;",
    "angle.ts": "export const count = <number>1;",
    "double.ts": "export const count = '1' as unknown as number;",
  });
  assert.equal(result.status, 1, result.output);
  const violations = result.output
    .split("\n")
    .filter((line) => line.includes("typescript(consistent-type-assertions)"));
  assert.equal(violations.length, 4, result.output);
});

await test("inline directives cannot silence the cast or comment rules", () => {
  const result = lint({
    "blanket.ts": "/* oxlint-disable */\nexport const message = 'hello' as string;",
    "targeted.ts": [
      "// oxlint-disable-next-line typescript/consistent-type-assertions",
      "export const message = 'hello' as string;",
    ].join("\n"),
    "comments.ts": "/* oxlint-disable lookout/no-comments */\n// hidden\nexport const value = 1;",
  });
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, /blanket\.ts:.*no-abusive-eslint-disable/u);
  assert.match(result.output, /targeted\.ts:.*no-warning-comments/u);
  assert.match(result.output, /comments\.ts:.*no-warning-comments/u);
});

await test("line, block, documentation and JSX comments fail lint", () => {
  const files = {
    "only.ts": "// standalone",
    "inline.ts": "export const value = 1; // trailing",
    "block.ts": "export const value = /* first\nsecond */ 1;",
    "docs.ts": "/** description */\nexport const value = 1;",
    "fragment.tsx": "export const view = <>{/* hidden */}</>;",
  };
  const result = lint(files);
  assert.equal(result.status, 1, result.output);
  const violations = result.output
    .split("\n")
    .filter((line) => line.includes("lookout(no-comments)"));
  for (const file of Object.keys(files)) {
    assert.ok(
      violations.some((line) => line.includes(file)),
      result.output,
    );
  }
  assert.doesNotMatch(result.output, /eslint\(no-inline-comments\)/u);
});

await test("comment markers inside strings, templates and regular expressions are data", () => {
  const result = lint({
    "literals.ts": [
      'export const url = "https://example.org";',
      "export const sample = `/* example */`;",
      "export const pattern = /[/*]/u;",
    ].join("\n"),
  });
  assert.equal(result.status, 0, result.output);
});
