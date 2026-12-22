import assert from "node:assert/strict";
import { test } from "node:test";
import { readSourceTree } from "./source-tree.ts";
import { unusedExports } from "./unused-exports.ts";

await test("exports that another file imports by name, as a type, by default or by namespace are used", () => {
  const tree = new Map([
    [
      "src/main.tsx",
      [
        'import Panel, { title as heading, type Mode } from "./panel";',
        'import * as tools from "./tools";',
        'export { size } from "./size";',
      ].join("\n"),
    ],
    [
      "src/panel.tsx",
      "export default function Panel() {}\nexport const title = 1;\nexport type Mode = 1;",
    ],
    ["src/tools.ts", "export function first() {}\nexport function second() {}"],
    ["src/size.ts", "export const size = 2;"],
    ["src/main.generated.ts", "export type HostOnly = string;"],
  ]);
  assert.deepEqual(
    unusedExports(tree).filter((finding) => !finding.startsWith("src/main.tsx")),
    [],
  );
});

await test("an export that nothing imports is reported with its file and name", () => {
  const tree = new Map([
    ["src/main.tsx", 'import { used } from "./state";'],
    [
      "src/state.ts",
      [
        "export const used = 1;",
        "export function helper() {}",
        "export type Shape = { readonly size: number };",
        "const hidden = 2;",
        "export { hidden as alias };",
      ].join("\n"),
    ],
  ]);
  assert.deepEqual(unusedExports(tree), [
    "src/state.ts: helper",
    "src/state.ts: Shape",
    "src/state.ts: alias",
  ]);
});

await test("every export in src is imported by another file in src", () => {
  assert.deepEqual(unusedExports(readSourceTree()), []);
});
