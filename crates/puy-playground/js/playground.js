// The glue of the Playground of Puy (docs/spec/playground.md): an ES module written by hand, put
// next to the glue of the browser runtime (`puy.js`), which runs the programs. It calls the
// entry points of the Playground's module (`puy_playground.wasm`): compiling, formatting,
// running and interrupting are separate calls, so that a notebook can call them cell by cell
// (docs/design/wasm.md 5.9). It also exports a project to a zip and imports one
// (docs/spec/playground.md 8) with a program of the Playground (`puy_compile_tool`), builds the
// program as `puy build --compress` does (`build`, 10), puts a folder in a zip (`zip`) and checks
// the paths of a project's files (`projectPathError`, 8.5) for the import and the page alike.

import { VERSION, fileRecord, start } from "./puy.js";

// The records of the input and the output of `puy_compile` / `puy_format` / `puy_project_files` /
// `puy_build` (crates/puy-playground/src/entry.rs)
// (the records of the files are written by `fileRecord` of puy.js, which `puy_files` reads too)
const IN_ENTRY = 1;
const IN_RELEASE = 3;
const IN_NAME = 4;
const IN_TARGET = 5;
const IN_RUNTIME = 6;
const OUT_DIAGNOSTICS = 1;
const OUT_MODULE = 2;
const OUT_TEXT = 3;
const OUT_FILE = 4;
const OUT_MESSAGE = 5;
// `puy_compile` / `puy_format`: the output has a module / the formatted text
const DONE = 0;
// The memory limit of the runs of the program that exports and imports: room for a zip of the
// page's largest (64 MiB) held about four times (the zip, the files extracted, the bytes read
// back and those of the answer) besides the runtime of `web/` (docs/spec/playground.md 8.1)
const TOOL_MEMORY_LIMIT = 512 * 1024 * 1024;

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8");

// The names of the devices of Windows, refused as a part of a path with or without an extension
// (the rule of System.Zip's extraction; docs/spec/stdlib/System.Zip/README.md 7)
const DEVICE_NAME = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i;

// Why `path` cannot be the path of a file of a project under `folder` ("src/" or "data/")
// beside the files `others` (the other paths of the project), or null when it can
// (docs/spec/playground.md 8.5). The import and the page check the paths with this one rule;
// the reason is written after the path in their messages (`"src/a.pas" <reason>`).
//
// The parts are refused as System.Zip's extraction refuses them, so that a project exported
// extracts the same on every system; two paths that differ only in the case are the same file
// (a unit's name ignores the case, and so do the file systems of Windows and macOS).
export function projectPathError(path, folder, others = []) {
  if (!path.startsWith(folder) || path.length === folder.length || path.endsWith("/")) {
    return `is not a file under ${folder}`;
  }
  if (/[\\:\u0000-\u001f\u007f]/.test(path)) {
    return 'has "\\", ":" or a control character';
  }
  const parts = path.split("/");
  if (parts.some((part) => part === "" || part === "." || part === "..")) {
    return 'has an empty, "." or ".." part';
  }
  if (parts.some((part) => part.endsWith(".") || part.endsWith(" "))) {
    return 'has a part that ends with "." or a space';
  }
  if (parts.some((part) => DEVICE_NAME.test(part))) {
    return "has a part that is a device name of Windows";
  }
  const key = path.toLowerCase();
  const known = others.map((other) => [other, other.toLowerCase()]);
  for (const [other, lower] of known) {
    if (lower === key) {
      return `has the same name as "${other}"`;
    }
  }
  for (const [other, lower] of known) {
    if (lower.startsWith(`${key}/`)) {
      return `is the folder of "${other}"`;
    }
  }
  for (const [other, lower] of known) {
    if (key.startsWith(`${lower}/`)) {
      return `is under the file "${other}"`;
    }
  }
  return null;
}

// Why the paths of a manifest read by the import cannot be those of a project, or null: each of
// `sources`, `data` and `web` checked against the ones before it, then `main` (8.4)
function manifestError({ main, sources, data, web }) {
  const seen = [];
  for (const [key, paths, folder] of [
    ["sources", sources, "src/"],
    ["data", data, "data/"],
    ["web", web, "web/"],
  ]) {
    for (const path of paths) {
      const error = projectPathError(path, folder, seen);
      if (error !== null) {
        return `"${path}" in "${key}" ${error}`;
      }
      seen.push(path);
    }
  }
  if (!sources.includes(main)) {
    return `"main" (${main}) is not in "sources"`;
  }
  return null;
}

// Loads the Playground's module from `wasm` (a URL, a `Response`, bytes or a
// `WebAssembly.Module`), compiled once for every call.
export async function load(wasm) {
  let module = wasm;
  if (!(wasm instanceof WebAssembly.Module)) {
    if (typeof wasm === "string" || wasm instanceof URL) {
      wasm = await fetch(wasm);
    }
    if (typeof Response !== "undefined" && wasm instanceof Response) {
      if (!wasm.ok) {
        throw new Error(`puy: cannot load ${wasm.url}: ${wasm.status} ${wasm.statusText}`);
      }
      wasm = await wasm.arrayBuffer();
    }
    module = await WebAssembly.compile(wasm);
  }
  return new Playground(module);
}

export class Playground {
  // The promise of the compiled program that exports and imports the projects
  #tool = null;

  constructor(module) {
    this.module = module;
  }

  // Compiles the program `entry` of `files` (an object, path -> source as a string or bytes;
  // `/` between the parts of a path) to run it: a promise of `{ ok, diagnostics, module }`, the
  // diagnostics as the object `puy.diagnostics/1` and the module (`.puyc` bytes) when `ok`.
  // `options.release` (the name of the project) compiles in release with the build information,
  // as `puy build --target web` does (docs/spec/playground.md 8.3).
  async compile(files, entry = "main.pas", options = {}) {
    const input = [record(IN_ENTRY, encoder.encode(entry))];
    for (const [path, source] of Object.entries(files)) {
      input.push(fileRecord(path, source));
    }
    if (options.release !== undefined && options.release !== null) {
      input.push(record(IN_RELEASE, encoder.encode(String(options.release))));
    }
    return compiled(await this.#call("puy_compile", concat(input)));
  }

  // Exports the project to a zip (docs/spec/playground.md 8.2): a promise of
  // `{ zip, dist, standalone, diagnostics, distError }`, `zip` the bytes of the zip, `dist` whether
  // it has `dist/` (the output of `web`), `standalone` whether it has `dist/standalone.html`,
  // `diagnostics` those of the compilation for `dist/` (null without `options.web`) and
  // `distError` why a program that compiled has no `dist/` (null otherwise).
  //
  // `project`: `{ name, main, sources, data, web, created }`, `sources`, `data` and `web` objects
  // of path -> a string or bytes (paths under `src/`, `data/` and `web/`: the pages), `main` the
  // path of the program in `sources`, `created` the time (a `Date`; now if left out).
  // `options.web`: the files of the browser runtime for `dist/`, `{ runtime, unpacker, glue,
  // page, standalone }` (bytes or strings: `puy-runtime.wasm` compressed, `puy-stub.wasm`,
  // `puy.js`, `index.html`, `standalone.html` of `runtime/web/` of the site). Without it, or when
  // the program does not compile, the zip has no `dist/`; a project with pages has no
  // `dist/standalone.html`. A program that cannot be compressed, or a page with the name of a file
  // of the output, gives a zip without `dist/` and the reason in `distError` (`puy: cannot compress
  // the program ...`, as `build` words it), so that the project can be saved all the same.
  async exportProject(project, options = {}) {
    const { name, main } = project;
    const sources = Object.entries(project.sources).map(([path, source]) => [path, bytesOf(source)]);
    const data = Object.entries(project.data ?? {}).map(([path, bytes]) => [path, bytesOf(bytes)]);
    const pages = Object.entries(project.web ?? {}).map(([path, bytes]) => [path, bytesOf(bytes)]);
    const input = [record(IN_NAME, encoder.encode(name)), record(IN_ENTRY, encoder.encode(main))];
    let diagnostics = null;
    let distError = null;
    const base = input.slice();
    if (options.web) {
      const result = await this.compile(
        // The same files as a run of the page compiles with (a `{$I}` may read the data)
        Object.fromEntries([["puy.toml", ""], ...sources, ...data, ...pages]),
        main,
        { release: name },
      );
      diagnostics = result.diagnostics;
      if (result.ok) {
        const { runtime, unpacker, glue, page, standalone } = options.web;
        input.push(...pages.map(([path, bytes]) => fileRecord(path, bytes)));
        input.push(
          fileRecord("puy-runtime.wasm", bytesOf(runtime)),
          fileRecord("puy-stub.wasm", bytesOf(unpacker)),
          fileRecord("puy.js", bytesOf(glue)),
          fileRecord("index.html", bytesOf(page)),
          fileRecord("standalone.html", bytesOf(standalone)),
          fileRecord("program.puyc", result.module),
        );
      }
    }
    let files;
    try {
      files = made(await this.#call("puy_project_files", concat(input)));
    } catch (e) {
      // Only what `made` refuses (the program not compressed, a page's name taken); an internal
      // error of the Playground fails the export
      if (input.length === base.length || !String(e?.message).startsWith("puy: ")) {
        throw e;
      }
      distError = e.message;
      files = made(await this.#call("puy_project_files", concat(base)));
    }
    const dist = files.filter(([path]) => path.startsWith("dist/"));
    const zip = await this.#runTool("export", {
      puy: VERSION,
      name,
      main,
      created: (project.created ?? new Date()).toISOString().replace(/\.\d+Z$/, "Z"),
      puyToml: files.find(([path]) => path === "puy.toml")[1],
      sources,
      data,
      web: pages,
      dist: dist.length > 0 ? dist : null,
    });
    return { zip, dist: dist.length > 0, standalone: dist.some(([path]) => path === "dist/standalone.html"), diagnostics, distError };
  }

  // Builds the program `entry` of the project `name` for `target` as `puy build --compress`
  // does (docs/spec/playground.md 10): a promise of `{ ok, diagnostics, files }`, the diagnostics
  // of the compilation in release and, when `ok`, `files` the files built as a list of
  // [name, bytes]: the folder of `web` (`<program>.wasm`, `<program>.puyc`, `puy.js`,
  // `index.html`, `puy-stub.wasm`, then the pages: the files of `files` under `web/`, copied by the
  // rule of `puy build`, their `index.html` instead of the template's), the one page of
  // `web-standalone` that opens from `file://` (`<program>.html`, as the `dist/standalone.html`
  // of an exported zip; it takes no pages), or the one executable of a native target
  // (`<program>`, with `.exe` for Windows). `files` are the sources, the data and the pages, as
  // for `compile`. A page with the name of a file of the output is refused with an `Error`.
  //
  // `runtime`: for `web`, `{ runtime, unpacker, glue, page }` (bytes or strings: `puy-runtime.wasm`
  // compressed, `puy-stub.wasm`, `puy.js` and `index.html` of `runtime/web/` of the site), with
  // `standalone` (`standalone.html`) for `web-standalone`; for a
  // native target, `{ runtime, length, sha256, stub }`: `puy-runtime.zst` of `runtime/<target>/`,
  // the length and the SHA-256 (64 hexadecimal digits) of the runtime unpacked, as `runtimes.json`
  // has them, and `puy-stub` unpacked. `runtime` may also be a function that answers it (or a
  // promise of it): it is called only once the program compiled, so that a page fetches no runtime
  // for a program that does not compile. A target that is not one of `puy build --compress` or a
  // stub that is not an executable of it is refused with an `Error`.
  async build(files, entry, { name, target, runtime: given }) {
    const compiled = await this.compile(files, entry, { release: name });
    if (!compiled.ok) {
      return { ok: false, diagnostics: compiled.diagnostics, files: null };
    }
    const runtime = typeof given === "function" ? await given() : given;
    const input = [
      record(IN_NAME, encoder.encode(name)),
      record(IN_ENTRY, encoder.encode(entry)),
      record(IN_TARGET, encoder.encode(target)),
      fileRecord("program.puyc", compiled.module),
    ];
    if (target === "web" || target === "web-standalone") {
      input.push(
        fileRecord("puy-runtime.wasm", bytesOf(runtime.runtime)),
        fileRecord("puy-stub.wasm", bytesOf(runtime.unpacker)),
        fileRecord("puy.js", bytesOf(runtime.glue)),
        fileRecord("index.html", bytesOf(runtime.page)),
      );
      if (target === "web") {
        for (const [path, bytes] of Object.entries(files)) {
          if (path.startsWith("web/")) {
            input.push(fileRecord(path, bytes));
          }
        }
      }
      if (target === "web-standalone") {
        input.push(fileRecord("standalone.html", bytesOf(runtime.standalone)));
      }
    } else {
      const digest = /^[0-9a-f]{64}$/i.test(runtime.sha256 ?? "") ? hexBytes(runtime.sha256) : null;
      if (!Number.isSafeInteger(runtime.length) || runtime.length < 0 || digest === null) {
        throw new TypeError("puy: the runtime needs its length and SHA-256 (64 hexadecimal digits)");
      }
      const head = new Uint8Array(8);
      new DataView(head.buffer).setBigUint64(0, BigInt(runtime.length), true);
      input.push(
        record(IN_RUNTIME, concat([head, digest])),
        fileRecord("puy-runtime.zst", bytesOf(runtime.runtime)),
        fileRecord("puy-stub", bytesOf(runtime.stub)),
      );
    }
    const built = made(await this.#call("puy_build", concat(input)));
    return { ok: true, diagnostics: compiled.diagnostics, files: built };
  }

  // The zip of `files`, a list of [path, bytes] (bytes or strings), in that order: a promise of
  // its bytes. Made by the program that exports (DEFLATE, the time of now; docs/spec/playground.md
  // 8.2), in a run of its own. The page puts the folder of a Build of `web` in one (10).
  async zip(files) {
    return this.#runTool("zip", files.map(([path, bytes]) => [path, bytesOf(bytes)]));
  }

  // Imports the project of the zip `bytes` (docs/spec/playground.md 8.4): a promise of
  // `{ format, puy, name, main, created, sources, data, web, skipped }`, `sources`, `data` and
  // `web` objects of path -> bytes (`web` empty for a zip of format 1), `skipped` the number of the files of the zip that were not read. A zip
  // that cannot be read is refused with the exception of the program (`PuyCallError`; its
  // `className` is `EZipException`, for example), and a manifest whose paths break the rule of
  // `projectPathError` with an `Error` (`invalid playground.json: "<path>" in "sources" …`).
  async importProject(bytes) {
    return this.#withTool(async (run) => {
      // The manifest first: the paths are checked before a file is extracted
      const project = await run.call("import", bytesOf(bytes));
      // The program waits for restore or stop: it is ended whatever is thrown before restore
      let error;
      try {
        error = manifestError(project);
      } catch (e) {
        await run.call("stop", null).catch(() => {});
        throw e;
      }
      if (error !== null) {
        await run.call("stop", null);
        throw new Error(`invalid playground.json: ${error}`);
      }
      const { sources, data, web } = await run.call("restore", null);
      project.sources = Object.fromEntries(sources);
      project.data = Object.fromEntries(data);
      project.web = Object.fromEntries(web);
      return project;
    });
  }

  // Calls the function `name` of the program that exports and imports with `arg`, in a run of
  // its own (docs/design/wasm.md 5.10.7), and answers what it answered; the program ends then.
  #runTool(name, arg) {
    return this.#withTool((run) => run.call(name, arg));
  }

  // Runs the program that exports and imports and answers what `use(run)` answers once the
  // program ended: `use` calls its functions, the last of which ends it.
  async #withTool(use) {
    this.#tool ??= this.#call("puy_compile_tool", null).then((result) => {
      const { ok, diagnostics, module } = compiled(result);
      if (!ok) {
        throw new Error(`puy: the program of the Playground does not compile: ${JSON.stringify(diagnostics)}`);
      }
      return module;
    });
    const stderr = [];
    const run = this.run(await this.#tool, {
      files: {},
      memoryLimit: TOOL_MEMORY_LIMIT,
      onOutput: (kind, text) => kind === "stderr" && stderr.push(text),
    });
    const [answer, ended] = await Promise.allSettled([use(run), run]);
    // A fatal error of the runtime explains a call left without an answer
    if (ended.status === "rejected") {
      throw ended.reason;
    }
    if (answer.status === "rejected") {
      throw answer.reason;
    }
    if (ended.value.exitCode !== 0) {
      throw new Error(`puy: the program of the Playground ended with ${ended.value.exitCode}: ${stderr.join("")}`);
    }
    return answer.value;
  }

  // Formats `source` (a string or bytes), shown as `path` in the diagnostics: a promise of
  // `{ ok, diagnostics, text }`, the formatted text when `ok`.
  async format(source, path = "main.pas") {
    const { code, output } = await this.#call("puy_format", fileRecord(path, source));
    const text = output.get(OUT_TEXT);
    return {
      ok: code === DONE,
      diagnostics: JSON.parse(decoder.decode(output.get(OUT_DIAGNOSTICS))),
      text: text === undefined ? null : decoder.decode(text),
    };
  }

  // Runs the module `module` (from `compile`) with the browser runtime of the Playground: the
  // promise of `start` (docs/spec/web.md 4), which resolves with `{ exitCode, report }` and has
  // `interrupt()` and `signal(name)` (4.8). The output goes to `onOutput(kind, text)`, line by
  // line, with `kind` "stdout" or "stderr" (more kinds may come: docs/design/wasm.md 5.9). `options` takes the other
  // options of `start` (`stdin`, `args`, `env`, `memoryLimit`, `network`, `process`, and `files`: the files
  // of the program's file system in memory, made anew for the run; docs/spec/playground.md 3.3).
  // The promise has `network` too (docs/spec/web.md 4.9, 4.10).
  run(module, options = {}) {
    const { onOutput, ...rest } = options;
    const sink = onOutput ?? (() => {});
    return start({
      ...rest,
      wasm: this.module,
      payload: module,
      onStdout: (text) => sink("stdout", text),
      onStderr: (text) => sink("stderr", text),
    });
  }

  // Calls the export `name` of a new instance with `input` (none when null): its result and the
  // records of its output. Compiling and formatting call no import of the runtime but `puy_fatal` (a panic);
  // the instance is dropped after the call. The instance is made asynchronously: a browser may
  // refuse to make one of a large module synchronously on the main thread.
  async #call(name, input) {
    let fatal = null;
    const imports = {};
    for (const { module, name: imported } of WebAssembly.Module.imports(this.module)) {
      imports[module] ??= {};
      imports[module][imported] = () => {
        throw new Error(`puy: the import \`${imported}\` is not available while compiling`);
      };
    }
    let exports = null;
    const text = (ptr, len) => decoder.decode(new Uint8Array(exports.memory.buffer, ptr >>> 0, len >>> 0));
    imports.puy.puy_fatal = (ptr, len) => {
      fatal = text(ptr, len);
    };
    exports = (await WebAssembly.instantiate(this.module, imports)).exports;
    try {
      let code;
      if (input === null) {
        code = exports[name]();
      } else {
        const ptr = exports.puy_alloc(input.length) >>> 0;
        new Uint8Array(exports.memory.buffer, ptr, input.length).set(input);
        code = exports[name](ptr, input.length);
      }
      const at = exports.puy_output() >>> 0;
      const bytes = new Uint8Array(exports.memory.buffer, at, exports.puy_output_len() >>> 0).slice();
      exports.puy_output_free();
      return { code, output: records(bytes) };
    } catch (e) {
      throw new Error(fatal ?? `fatal[F0001]: internal error: ${e?.message ?? e}\n`);
    }
  }
}

// A record: the tag (1 byte), the length of the bytes (4 bytes, little-endian), the bytes.
function record(tag, bytes) {
  const head = new Uint8Array(5);
  head[0] = tag;
  new DataView(head.buffer).setUint32(1, bytes.length, true);
  return concat([head, bytes]);
}

// The records of `bytes` as a map, tag -> bytes, with the files (OUT_FILE) as a list of
// [path, bytes] in `files`.
function records(bytes) {
  const out = new Map();
  out.files = [];
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 0;
  while (at < bytes.length) {
    const tag = bytes[at];
    const len = view.getUint32(at + 1, true);
    const data = bytes.subarray(at + 5, at + 5 + len);
    if (tag === OUT_FILE) {
      const pathLen = new DataView(data.buffer, data.byteOffset, data.byteLength).getUint32(0, true);
      out.files.push([decoder.decode(data.subarray(4, 4 + pathLen)), data.subarray(4 + pathLen)]);
    } else {
      out.set(tag, data);
    }
    at += 5 + len;
  }
  return out;
}

// The files of the output of `puy_project_files` / `puy_build` as a list of [path, bytes], or
// an `Error` with why they could not be made.
function made({ code, output }) {
  if (code !== DONE) {
    throw new Error(`puy: ${decoder.decode(output.get(OUT_MESSAGE))}`);
  }
  return output.files;
}

// The bytes of the hexadecimal digits `hex`.
function hexBytes(hex) {
  return Uint8Array.from(hex.match(/../g), (pair) => parseInt(pair, 16));
}

// The result of `puy_compile` / `puy_compile_tool`.
function compiled({ code, output }) {
  return {
    ok: code === DONE,
    diagnostics: JSON.parse(decoder.decode(output.get(OUT_DIAGNOSTICS))),
    module: output.get(OUT_MODULE) ?? null,
  };
}

// The bytes of a string (UTF-8), an ArrayBuffer or a view of one.
function bytesOf(v) {
  if (typeof v === "string") {
    return encoder.encode(v);
  }
  if (v instanceof ArrayBuffer) {
    return new Uint8Array(v);
  }
  if (ArrayBuffer.isView(v)) {
    return new Uint8Array(v.buffer, v.byteOffset, v.byteLength);
  }
  throw new TypeError("puy: a file is not a string or bytes");
}

function concat(parts) {
  const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.length;
  }
  return all;
}
