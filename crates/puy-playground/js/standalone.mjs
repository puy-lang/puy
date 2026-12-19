// Writes the template of the Playground's page that opens from file:// (`playground.html` of the
// Playground's zip; docs/spec/playground.md 9.2) from the folder of the site that assemble.mjs
// wrote. The page is the site's index.html with, in place of its module script:
//
// - the elements of Base64 of the modules, holding the marks `{{puy-playground-wasm}}`,
//   `{{puy-runtime-wasm}}` and `{{puy-unpacker}}`, which pascal/release.pas fills (with the
//   Playground's module and the runtime's compressed with Zstandard, and the unpacker, of the
//   folder's `runtime/web/`);
// - the element `#puy-embedded` (JSON): the Worker's script (worker.js with playground.js and
//   puy.js, as one classic script: Chromium makes no module Worker from a Blob URL on a page of
//   file://), the examples (file -> text) and the glue and the templates of the browser runtime
//   that the export puts in `web/` (`runtime/web/` of the site);
// - one module script with puy.js, playground.js (the page checks the paths of the files with
//   its projectPathError), examples.js, highlight.js and app.js.
//
// The logo is put in the page as a data URL. The modules are joined by a small bundler that
// knows only the forms of import and export these files use (and fails on another import or
// export at the start of a line, and on `import(`). The modules must not await at their top level
// (each becomes a function that is not async).
//
// Usage: node crates/puy-playground/js/standalone.mjs <folder> <template>

import { readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join, sep } from "node:path";

const [folder, out] = process.argv.slice(2);
if (!folder || !out) {
  console.error("usage: node crates/puy-playground/js/standalone.mjs <folder> <template>");
  process.exit(2);
}

// The marks that pascal/release.pas fills: each is in the template once
const MARKS = ["{{puy-playground-wasm}}", "{{puy-runtime-wasm}}", "{{puy-unpacker}}"];
const text = (...path) => readFileSync(join(folder, ...path), "utf8");

// Joins the modules `files` ([name, source], each after the modules it imports) into one script.
// Each module is a function of its own, which returns its exports; an import of `./<name>` takes
// them. With `classic`, `import.meta.url` is the script's location (a Worker's script).
function bundle(files, { classic }) {
  // The modules are strict, as ES modules are (a classic script is not by itself)
  const parts = ['"use strict";', "const __modules = {};"];
  for (const [name, source] of files) {
    const exported = [];
    let code = source.replace(/^import \{([^}]*)\} from "\.\/([\w.-]+)";$/gm, (_, names, from) => {
      if (!files.some(([n]) => n === from)) {
        throw new Error(`${name}: ${from} is not one of the modules bundled`);
      }
      return `const {${names}} = __modules[${JSON.stringify(from)}];`;
    });
    code = code.replace(/^export (async function|function|class|const|let) (\w+)/gm, (_, kind, id) => {
      exported.push(id);
      return `${kind} ${id}`;
    });
    if (/^\s*(import|export)\b/m.test(code) || /\bimport\(/.test(code)) {
      throw new Error(`${name}: an import or export the bundler does not know`);
    }
    if (classic) {
      code = code.replaceAll("import.meta.url", "self.location.href");
      if (code.includes("import.meta")) {
        throw new Error(`${name}: import.meta in a classic script`);
      }
    }
    parts.push(`__modules[${JSON.stringify(name)}] = (() => {\n${code}\nreturn { ${exported.join(", ")} };\n})();`);
  }
  return parts.join("\n");
}

// JSON for the inside of a <script> element: no `<` (so no `</script` nor `<!--`)
const scriptJson = (value) => JSON.stringify(value).replaceAll("<", "\\u003c");

const modules = {
  "puy.js": text("puy.js"),
  "playground.js": text("playground.js"),
  "examples.js": text("examples.js"),
  "worker.js": text("worker.js"),
  "highlight.js": text("highlight.js"),
  "app.js": text("app.js"),
};
const pick = (...names) => names.map((name) => [name, modules[name]]);
const worker = bundle(pick("puy.js", "playground.js", "worker.js"), { classic: true });
const page = bundle(pick("puy.js", "playground.js", "examples.js", "highlight.js", "app.js"), { classic: false });
// The page's script is put as it is: it must read as the text of one script element
for (const bad of ["</script", "<!--", "<script"]) {
  if (page.toLowerCase().includes(bad)) {
    throw new Error(`the page's script has ${bad}`);
  }
}

const examples = {};
// The examples by their paths under `examples/` (those of web/examples.js), folders included
for (const file of readdirSync(join(folder, "examples"), { recursive: true }).sort()) {
  const path = file.split(sep).join("/");
  if (statSync(join(folder, "examples", file)).isFile()) {
    examples[path] = text("examples", ...path.split("/"));
  }
}
const embedded = {
  worker,
  examples,
  runtime: {
    glue: text("runtime", "web", "puy.js"),
    page: text("runtime", "web", "index.html"),
    standalone: text("runtime", "web", "standalone.html"),
  },
};

const logo = `data:image/svg+xml;base64,${readFileSync(join(folder, "puy-symbol.svg")).toString("base64")}`;
let html = text("index.html");
const replace = (from, to) => {
  if (html.split(from).length !== 2) {
    throw new Error(`index.html does not have ${from} once`);
  }
  html = html.replace(from, () => to);
};
replace('href="puy-symbol.svg"', `href="${logo}"`);
replace('src="puy-symbol.svg"', `src="${logo}"`);
replace(
  '<script type="module" src="app.js"></script>',
  [
    "<!-- The Playground in one page (docs/spec/playground.md 9.2): the modules in Base64 (the Playground's",
    "     and the runtime's compressed with Zstandard), the Worker's script, the examples and the files of",
    "     the browser runtime, then the page's script -->",
    `<script type="application/octet-stream" id="puy-playground-wasm">${MARKS[0]}</script>`,
    `<script type="application/octet-stream" id="puy-runtime-wasm">${MARKS[1]}</script>`,
    `<script type="application/octet-stream" id="puy-unpacker">${MARKS[2]}</script>`,
    `<script type="application/json" id="puy-embedded">${scriptJson(embedded)}</script>`,
    `<script type="module">\n${page}\n</script>`,
  ].join("\n"),
);
for (const mark of MARKS) {
  if (html.split(mark).length !== 2) {
    throw new Error(`the template does not have ${mark} once`);
  }
}
writeFileSync(out, html);
console.log(`standalone.mjs: wrote the template of playground.html to ${out} (${html.length} characters)`);
