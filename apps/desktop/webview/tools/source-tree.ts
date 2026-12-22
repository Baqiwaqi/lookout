import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";

export type SourceTree = ReadonlyMap<string, string>;

const webview = dirname(import.meta.dirname);
const sourceFile = /\.(?:tsx?|css)$/u;

export function readSourceTree(): SourceTree {
  const files = readdirSync(join(webview, "src"), { recursive: true, encoding: "utf8" });
  return new Map(
    files
      .filter((file) => sourceFile.test(file))
      .map((file) => [`src/${file}`, readFileSync(join(webview, "src", file), "utf8")]),
  );
}
