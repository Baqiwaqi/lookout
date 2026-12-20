import assert from "node:assert/strict";
import { test } from "node:test";
import { readSourceTree } from "./source-tree.ts";
import { unusedClasses } from "./unused-css-classes.ts";

await test("classes that a component sets as a literal or in an expression are used", () => {
  const tree = new Map([
    [
      "src/app.css",
      [
        "@media (min-height: 360px) {",
        "  .wide .panel:not(.hidden) > p { opacity: 0.5; }",
        "}",
        "/* .commented {} */",
        ".panel { background: url(image.svg); }",
      ].join("\n"),
    ],
    [
      "src/App.tsx",
      'export const App = <main className={wide ? "wide" : `narrow`}><div className="panel hidden" /></main>;',
    ],
  ]);
  assert.deepEqual(unusedClasses(tree), []);
});

await test("a class selector that no component sets is reported with its file", () => {
  const tree = new Map([
    ["src/app.css", ".panel, .legacy {}\n.panel .old-row { color: red; }"],
    ["src/App.tsx", 'export const App = <div className="panel">legacy</div>;'],
    ["src/state.ts", 'export const name = "old-row";'],
  ]);
  assert.deepEqual(unusedClasses(tree), ["src/app.css: .legacy", "src/app.css: .old-row"]);
});

await test("every class selector in src/**/*.css is used by a component", () => {
  assert.deepEqual(unusedClasses(readSourceTree()), []);
});
