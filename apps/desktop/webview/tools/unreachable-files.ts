import { importsOf } from "./module-graph.ts";
import type { SourceTree } from "./source-tree.ts";

export function unreachableFiles(tree: SourceTree, entry = "src/main.tsx") {
  const reached = new Set([entry]);
  for (const file of reached) {
    for (const { target } of importsOf(file, tree)) reached.add(target);
  }
  return [...tree.keys()].filter((file) => !reached.has(file));
}
