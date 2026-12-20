import assert from "node:assert/strict";
import { test } from "node:test";
import { lint } from "./lint-fixtures.ts";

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
