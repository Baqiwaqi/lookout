import assert from "node:assert/strict";
import { test } from "node:test";
import { readSourceTree } from "./source-tree.ts";
import { unreachableFiles } from "./unreachable-files.ts";

await test("files imported directly, through other files, for styles or for types are reachable", () => {
  const tree = new Map([
    ["src/main.tsx", 'import { App } from "./App";\nimport "./app.css";'],
    ["src/App.tsx", 'import type { Shape } from "./feature/shape";\nexport const App = 1;'],
    ["src/feature/shape.ts", 'export * from "../shared/index";'],
    ["src/shared/index.ts", "export type Shape = 1;"],
    ["src/app.css", ".app {}"],
  ]);
  assert.deepEqual(unreachableFiles(tree), []);
});

await test("files that nothing reaches from src/main.tsx are reported", () => {
  const tree = new Map([
    ["src/main.tsx", 'import { App } from "./App";'],
    ["src/App.tsx", "export const App = 1;"],
    ["src/Old.tsx", 'import { App } from "./App";\nexport const Old = App;'],
    ["src/old.css", ".old {}"],
  ]);
  assert.deepEqual(unreachableFiles(tree), ["src/Old.tsx", "src/old.css"]);
});

await test("every file in src is reachable from src/main.tsx", () => {
  assert.deepEqual(unreachableFiles(readSourceTree()), []);
});
