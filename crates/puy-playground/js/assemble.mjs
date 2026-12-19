// Writes the folder of the Playground's site (docs/spec/playground.md 6.1): the page
// (web/index.html, app.js, highlight.js, worker.js, examples.js, and the Service Worker of the
// preview preview-sw.js), the glues (playground.js and the browser
// runtime's puy.js), the module, the symbol of the logo (web/puy-symbol.svg), the
// files of the examples of web/examples.js under `examples/` (in their folders), and under `runtime/` the runtimes that
// pascal/runtimes.pas wrote (9.1): `web/` (the browser runtime compressed, its unpacker, glue and
// templates), a folder of each native target with its runtime and `puy-stub` compressed, and the
// manifest `runtimes.json`, which must be of the version of the glue.
//
// Usage: node crates/puy-playground/js/assemble.mjs <puy_playground.wasm> <runtimes> <folder>
//
// The folder is made if missing; the files of the same names are replaced, others are kept, but
// `runtime/` is made again from `<runtimes>` (no target of another version is left there).

import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const [wasm, runtimes, out] = process.argv.slice(2);
if (!wasm || !runtimes || !out) {
  console.error("usage: node crates/puy-playground/js/assemble.mjs <puy_playground.wasm> <runtimes> <folder>");
  process.exit(2);
}
const web = join(here, "../web");
const { EXAMPLES, exampleFiles } = await import(pathToFileURL(join(web, "examples.js")).href);
const glue = join(here, "../../puy-runtime-web/js/puy.js");
const { VERSION } = await import(pathToFileURL(glue).href);

// The runtimes: not inside the folder's `runtime/` (which is made again), of the form and the
// glue's version, with the files of `web/` and those runtimes.json names
const fromRuntime = relative(resolve(out, "runtime"), resolve(runtimes));
if (fromRuntime !== ".." && !fromRuntime.startsWith(`..${sep}`) && !isAbsolute(fromRuntime)) {
  console.error(`assemble.mjs: the runtimes ${runtimes} are in the folder's runtime/, which is made again`);
  process.exit(1);
}
const manifest = JSON.parse(readFileSync(join(runtimes, "runtimes.json"), "utf8"));
if (manifest.format !== 1) {
  console.error(`assemble.mjs: the runtimes have a manifest of the format ${manifest.format}, not 1`);
  process.exit(1);
}
if (manifest.version !== VERSION) {
  console.error(`assemble.mjs: the runtimes are of the version ${manifest.version}, not ${VERSION}`);
  process.exit(1);
}
const files = ["puy-runtime.wasm", "puy-stub.wasm", "puy.js", "index.html", "standalone.html", "THIRD-PARTY-NOTICES"].map(
  (name) => `web/${name}`,
);
for (const [target, { runtime, stub }] of Object.entries(manifest.targets)) {
  files.push(runtime.path, stub.path, `${target}/THIRD-PARTY-NOTICES`);
}
for (const file of files) {
  if (!existsSync(join(runtimes, file))) {
    console.error(`assemble.mjs: the runtimes have no ${file}`);
    process.exit(1);
  }
}

mkdirSync(join(out, "examples"), { recursive: true });
for (const name of ["index.html", "app.js", "highlight.js", "worker.js", "examples.js", "preview-sw.js"]) {
  copyFileSync(join(web, name), join(out, name));
}
copyFileSync(join(here, "playground.js"), join(out, "playground.js"));
copyFileSync(glue, join(out, "puy.js"));
copyFileSync(wasm, join(out, "puy_playground.wasm"));
// The symbol of the logo: the page's logo and icon. A copy of the one under docs/assets/logo/,
// which the public repository does not have
copyFileSync(join(web, "puy-symbol.svg"), join(out, "puy-symbol.svg"));
rmSync(join(out, "runtime"), { recursive: true, force: true });
cpSync(runtimes, join(out, "runtime"), { recursive: true });
// Each file of the examples, those of a package's folder included
for (const [file] of EXAMPLES.flatMap(exampleFiles)) {
  mkdirSync(dirname(join(out, "examples", file)), { recursive: true });
  copyFileSync(join(here, "../../../examples", file), join(out, "examples", file));
}
const targets = Object.keys(manifest.targets);
console.log(
  `assemble.mjs: wrote the Playground to ${out} (${EXAMPLES.length} examples; runtimes of web${targets.map((t) => `, ${t}`).join("")})`,
);
