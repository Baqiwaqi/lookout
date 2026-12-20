import { exportsOf, importsOf } from "./module-graph.ts";
import type { SourceTree } from "./source-tree.ts";

export function unusedExports(tree: SourceTree) {
  const used = usedNames(tree);
  return [...tree]
    .filter(([file]) => !file.endsWith(".generated.ts"))
    .flatMap(([file, source]) => {
      const names = used.get(file) ?? new Set();
      if (names.has("*")) return [];
      return exportsOf(source)
        .filter((name) => !names.has(name))
        .map((name) => `${file}: ${name}`);
    });
}

function usedNames(tree: SourceTree) {
  const used = new Map<string, Set<string>>();
  for (const file of tree.keys()) {
    for (const { target, names } of importsOf(file, tree)) {
      const known = used.get(target) ?? new Set<string>();
      for (const name of names) known.add(name);
      used.set(target, known);
    }
  }
  return used;
}
