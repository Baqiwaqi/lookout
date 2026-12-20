import assert from "node:assert/strict";
import { test } from "node:test";
import { lint } from "./lint-fixtures.ts";

function statements(count: number, separator = "\n") {
  return Array.from({ length: count }, (_, index) => `  total += ${index};`).join(separator);
}

function functionWith(count: number, separator = "\n") {
  return `export function sum() {\n  let total = 0;\n${statements(count, separator)}\n  return total;\n}\n`;
}

function constants(count: number, separator = "\n") {
  return Array.from({ length: count }, (_, index) => `export const value${index} = ${index};`).join(
    separator,
  );
}

await test("functions of up to 40 lines pass and blank lines are not counted", () => {
  const result = lint({ "short.ts": functionWith(36, "\n\n") });
  assert.equal(result.status, 0, result.output);
});

await test("a function over 40 lines fails lint", () => {
  const result = lint({ "long.ts": functionWith(37) });
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, /long\.ts:.*eslint\(max-lines-per-function\)/u);
});

await test("files of up to 150 lines pass and blank lines are not counted", () => {
  const result = lint({ "short.ts": constants(150, "\n\n") });
  assert.equal(result.status, 0, result.output);
});

await test("a file over 150 lines fails lint", () => {
  const result = lint({ "long.ts": constants(151) });
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, /long\.ts:.*eslint\(max-lines\)/u);
});
