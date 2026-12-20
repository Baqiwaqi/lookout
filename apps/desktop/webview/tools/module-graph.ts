import { posix } from "node:path";
import type { SourceTree } from "./source-tree.ts";

type ModuleImport = { readonly target: string; readonly names: readonly string[] };

const importFrom = /^(?:import|export)\s+([\w$\s{},*]*?)\s*from\s*["']([^"']+)["']/gmu;
const sideEffectImport = /^import\s*["']([^"']+)["']/gmu;
const dynamicImport = /\bimport\(\s*["']([^"']+)["']\s*\)/gu;
const declaration =
  /^export\s+(?:declare\s+)?(?:async\s+)?(?:function\*?|const|let|var|class|type|interface|enum)\s+([\w$]+)/gmu;
const exportList = /^export\s+(?:type\s+)?\{([^}]*)\}/gmu;
const candidates = ["", ".ts", ".tsx", ".css", "/index.ts", "/index.tsx"];

export function importsOf(file: string, tree: SourceTree): ModuleImport[] {
  const source = tree.get(file) ?? "";
  const requests = [
    ...[...source.matchAll(importFrom)].map(([, clause = "", id = ""]) => ({
      id,
      names: importedNames(clause),
    })),
    ...[...source.matchAll(sideEffectImport)].map(([, id = ""]) => ({ id, names: [] })),
    ...[...source.matchAll(dynamicImport)].map(([, id = ""]) => ({ id, names: ["*"] })),
  ];
  return requests.flatMap(({ id, names }) => {
    const target = resolveImport(file, id, tree);
    return target === null ? [] : [{ target, names }];
  });
}

export function exportsOf(source: string): string[] {
  const declared = [...source.matchAll(declaration)].map(([, name = ""]) => name);
  const listed = [...source.matchAll(exportList)].flatMap(([, list = ""]) =>
    specifiers(list).map((specifier) => specifier.split(/\s+as\s+/u).at(-1) ?? specifier),
  );
  const defaults = /^export\s+default\b/mu.test(source) ? ["default"] : [];
  return [...declared, ...listed, ...defaults];
}

function importedNames(clause: string) {
  if (clause.includes("*")) return ["*"];
  const named = specifiers(/\{([^}]*)\}/u.exec(clause)?.[1] ?? "").map(
    (specifier) => specifier.split(/\s+as\s+/u)[0] ?? specifier,
  );
  const outside = clause
    .replace(/\{[^}]*\}/u, "")
    .replaceAll(",", "")
    .trim()
    .replace(/^type\b/u, "")
    .trim();
  return outside === "" ? named : ["default", ...named];
}

function specifiers(list: string) {
  return list
    .split(",")
    .map((specifier) => specifier.trim().replace(/^type\s+/u, ""))
    .filter((specifier) => specifier !== "");
}

function resolveImport(file: string, id: string, tree: SourceTree) {
  if (!id.startsWith(".")) return null;
  const base = posix.join(posix.dirname(file), id.replace(/[?#].*$/u, ""));
  return candidates.map((suffix) => base + suffix).find((path) => tree.has(path)) ?? null;
}
