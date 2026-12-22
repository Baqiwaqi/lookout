import assert from "node:assert/strict";
import { test } from "node:test";
import { lint } from "./lint-fixtures.ts";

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
