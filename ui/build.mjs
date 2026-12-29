import { build } from "esbuild";
import fs from "node:fs";
import path from "node:path";

const outDir = path.resolve("../crates/d50-app/assets/dist");
fs.mkdirSync(outDir, { recursive: true });

await build({
  entryPoints: ["src/main.ts"],
  bundle: true,
  minify: true,
  format: "iife",
  target: ["es2022"],
  outfile: path.join(outDir, "app.js"),
});

await build({
  entryPoints: ["src/styles.css"],
  bundle: true,
  minify: true,
  outfile: path.join(outDir, "app.css"),
});

fs.copyFileSync("index.html", path.join(outDir, "index.html"));

const stats = ["index.html", "app.js", "app.css"].map((f) => {
  const sz = fs.statSync(path.join(outDir, f)).size;
  return `${f}: ${(sz / 1024).toFixed(1)} KB`;
});
console.log("UI bundled ->", stats.join(" | "));
