import type { SourceTree } from "./source-tree.ts";

const classSelector = /\.(-?[_a-zA-Z][\w-]*)/gu;
const stringLiteral = /"([^"]*)"|'([^']*)'|`([^`$]*)`/gu;

export function unusedClasses(tree: SourceTree) {
  const used = new Set(
    [...tree].filter(([file]) => file.endsWith(".tsx")).flatMap(([, source]) => classNames(source)),
  );
  return [...tree]
    .filter(([file]) => file.endsWith(".css"))
    .flatMap(([file, css]) =>
      [...new Set(selectorClasses(css))]
        .filter((name) => !used.has(name))
        .map((name) => `${file}: .${name}`),
    );
}

function selectorClasses(css: string) {
  return css
    .replaceAll(/\/\*[\s\S]*?\*\//gu, "")
    .split("{")
    .slice(0, -1)
    .map((chunk) => chunk.split(/[;}]/u).at(-1) ?? "")
    .filter((prelude) => !prelude.trim().startsWith("@"))
    .flatMap((prelude) => [...prelude.matchAll(classSelector)].map(([, name = ""]) => name));
}

function classNames(source: string) {
  return [...source.matchAll(/\bclassName=/gu)].flatMap((match) =>
    [...attributeValue(source, match.index + match[0].length).matchAll(stringLiteral)].flatMap(
      ([, double, single, template]) => (double ?? single ?? template ?? "").split(/\s+/u),
    ),
  );
}

function attributeValue(source: string, start: number) {
  if (source[start] !== "{") return /^"[^"]*"/u.exec(source.slice(start))?.[0] ?? "";
  let depth = 0;
  for (let end = start; end < source.length; end += 1) {
    if (source[end] === "{") depth += 1;
    if (source[end] === "}") depth -= 1;
    if (depth === 0) return source.slice(start, end + 1);
  }
  return source.slice(start);
}
