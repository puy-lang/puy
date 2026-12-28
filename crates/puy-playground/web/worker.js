// The Worker of the Playground (docs/spec/playground.md 6.3): it compiles, formats and runs the
// programs with the Playground's glue, off the page's thread, and posts their output to the page.
// It also exports the project to a zip and imports one (8), and builds the program as
// `puy build --compress` does (10), fetching the runtime of a native target the first time and
// keeping it in the Cache API (10.1). The page ends it and makes another when a program does not
// stop (6.4) or a fatal error left the runtime unusable.
//
// A project is `{ name, main, sources, data, web }`: `sources`, `data` and `web` objects of path
// -> a string (a source) or bytes, under `src/`, `data/` and `web/` (the pages), and `main` the
// path of the program. It also compiles the program for the Web app preview (6.11): the folder
// of `web` with the pages, which the page serves to the preview's frame.
//
// Messages from the page:
//   { type: "init", module, embedded }   the compiled `puy_playground.wasm`, or null to load it;
//                                        `embedded`, on the page of file:// (9.2), the modules
//                                        in the page: `{ playground, unpacker, runtime }`, the
//                                        Playground's (compressed; null with `module`), the
//                                        unpacker and the files
//                                        of the browser runtime (RUNTIME_FILES; `runtime`
//                                        compressed), or null on the page served
//   { type: "run", project, memoryLimit } compiles the program and runs it if it compiles
//   { type: "format", source, path }
//   { type: "interrupt" }                ends the program as SIGINT does (web.md 4.8)
//   { type: "end" }                      ends the program and its children at once, before the page
//                                        ends the Worker (6.12)
//   { type: "signal", pid, signal }      sends the signal to a process of the program (6.12)
//   { type: "export", project }          the zip of the project
//   { type: "import", zip }              the project of a zip (bytes)
//   { type: "build", project, target }   the program built for `target` (10.1)
//   { type: "preview", project, memoryLimit } the folder of `web` of the program for the Web app
//                                        preview (6.11)
//   { type: "clear-runtimes" }           deletes the runtimes kept in the Cache API (10.1)
//   { type: "request", ... }             a request of the preview to the server of the program,
//                                        with the MessagePort to answer it on (6.10; the messages
//                                        of preview-sw.js, which the page relays)
// Messages to the page:
//   { type: "ready", module }            the module, which the page keeps for the next Worker
//   { type: "diagnostics", diagnostics } of the compilation (puy.diagnostics/1)
//   { type: "output", kind, text }       a line of the program's output (kind: stdout, stderr)
//   { type: "exit", exitCode }           the program ended (130 when an interrupt ended it)
//   { type: "ports", ports }             the ports whose server a request of the preview reaches,
//                                        in ascending order, whenever they change (6.10)
//   { type: "processes", processes }     the processes of the program (itself among them), as
//                                        `run.processes.list` gives them, whenever they change (6.12)
//   { type: "fatal", message }           a fatal error of the runtime (F0001, F0003): the page
//                                        makes another Worker
//   { type: "formatted", ok, text, diagnostics }
//   { type: "exported", ok, zip, dist, standalone, diagnostics, distError, message }
//   { type: "imported", ok, project, message } (the project with `format`, `puy`, `skipped`)
//   { type: "fetching", loaded, total }  the bytes of the runtimes fetched for a Build so far, of
//                                        `total` (none when they were all in the cache)
//   { type: "built", ok, target, name, file, diagnostics, message, pages } the file built (bytes)
//                                        and its name; `file` is null when the program does not
//                                        compile (`diagnostics`); `message` when it could not be
//                                        built; `pages`: whether the project's pages were left out
//                                        (web-standalone)
//   { type: "previewed", ok, files, diagnostics, message } the folder of `web` (a list of [path,
//                                        bytes]), null when the program does not compile;
//                                        `message` when it could not be made
//   { type: "cleared", ok, count, message } the number of the caches deleted
//   { type: "ending" }                   the answer to "end": the program and its children end now
//   { type: "failed", message }          a call of the Playground failed

import { load } from "./playground.js";
import { VERSION, describe, unpack, workerProcesses } from "./puy.js";

// The files of the browser runtime that the `web/` of an exported zip is made of, in the folder
// `runtime/web/` of the site (docs/spec/playground.md 8.3, 9.1). `web/` has the runtime compressed,
// as the site has it, with the unpacker next to it.
const RUNTIME_FILES = {
  runtime: "puy-runtime.wasm",
  unpacker: "puy-stub.wasm",
  glue: "puy.js",
  page: "index.html",
  standalone: "standalone.html",
};

// The runtimes of the native targets (docs/spec/playground.md 10.1): the manifest of the site
// (9.1), the newest format of it this Playground reads, and the caches of the Cache API, one per
// version (`puy-runtimes-<version>`), keyed by the URLs of the files.
const MANIFEST_PATH = "runtime/runtimes.json";
const MANIFEST_FORMAT = 1;
const CACHE_PREFIX = "puy-runtimes-";
const CACHE_NAME = `${CACHE_PREFIX}${VERSION}`;

// The most child processes a program may have at once, those under its children counted too, in a
// run (6.12) and in the template's page of the Web app preview (6.11)
const CHILD_LIMIT = 4;

let playground = null;
// What the page of file:// gave (the message `init`), or null
let embedded = null;
let current = null;
// The promises of the files of the browser runtime (RUNTIME_FILES' keys), each fetched once
const runtimeFiles = new Map();
// The promise of the manifest of the runtimes, fetched at the first Build of a native target
let runtimesManifest = null;

self.onmessage = async ({ data, ports }) => {
  try {
    switch (data.type) {
      case "init":
        embedded = data.embedded ?? null;
        playground = await load(data.module ?? (await playgroundModule()));
        self.postMessage({ type: "ready", module: playground.module });
        break;
      case "run":
        await run(data);
        break;
      case "format": {
        const { ok, text, diagnostics } = await playground.format(data.source, data.path);
        self.postMessage({ type: "formatted", ok, text, diagnostics });
        break;
      }
      case "interrupt":
        current?.interrupt();
        break;
      case "end":
        current?.signal("SIGKILL");
        self.postMessage({ type: "ending" });
        break;
      case "signal":
        // It may have ended meanwhile: nothing is sent then
        current?.processes.kill(data.pid, data.signal);
        break;
      case "request":
        serve(data, ports[0]);
        break;
      case "export":
        await exportProject(data.project);
        break;
      case "import":
        await importProject(data.zip);
        break;
      case "build":
        await build(data);
        break;
      case "preview":
        await preview(data);
        break;
      case "clear-runtimes":
        await clearRuntimes();
        break;
    }
  } catch (e) {
    self.postMessage({ type: "failed", message: String(e?.message ?? e) });
  }
};

// The files of the compilation and of the run: the sources, the data and the pages (`web/`), and
// `puy.toml` at the root, so that the units are read from `src/` (docs/spec/playground.md 3.1,
// 6.10)
function filesOf(project) {
  return { "puy.toml": "", ...project.sources, ...project.data, ...project.web };
}

// The option `process` of the runs (docs/spec/playground.md 6.12): each child is a Worker, which
// needs `puy.js` as a file with a URL. The page of file:// has none, and says so.
function childProcesses() {
  if (embedded !== null) {
    return { unavailable: "the Playground opened from a file cannot start processes (use the one of a web server)" };
  }
  return {
    ...workerProcesses({ limit: CHILD_LIMIT }),
    onProcesses: (processes) => self.postMessage({ type: "processes", processes }),
  };
}

async function run({ project, memoryLimit }) {
  const files = filesOf(project);
  const compiled = await playground.compile(files, project.main);
  self.postMessage({ type: "diagnostics", diagnostics: compiled.diagnostics });
  if (!compiled.ok) {
    self.postMessage({ type: "exit", exitCode: null });
    return;
  }
  // Each run gets a new file system with the sources and the data (docs/design/wasm.md 5.2), and a
  // new network inside the page, whose ports with a server the page is told when they change
  // (docs/spec/web.md 4.10, 6.2)
  let told = "";
  current = playground.run(compiled.module, {
    files,
    memoryLimit,
    process: childProcesses(),
    onOutput: (kind, text) => self.postMessage({ type: "output", kind, text }),
    network: {
      loopback: true,
      onListeners: (listeners) => {
        const ports = listeners.filter((l) => l.http).map((l) => l.port);
        if (ports.join() !== told) {
          told = ports.join();
          self.postMessage({ type: "ports", ports });
        }
      },
    },
  });
  try {
    const { exitCode } = await current;
    self.postMessage({ type: "exit", exitCode });
  } catch (e) {
    // The glue wrote the text of a fatal error to standard error already (web.md 4.4)
    if (e?.name === "PuyFatalError") {
      self.postMessage({ type: "fatal", message: e.message });
    } else {
      throw e;
    }
  } finally {
    current = null;
  }
}

// Answers on `reply` the request of the preview `request` (the message of preview-sw.js) with the
// server of the program that runs (docs/spec/playground.md 6.10): its head, then a piece of its
// body for each "pull", until it ends or the browser cancels it.
async function serve({ port, url, method, headers, body }, reply) {
  const run = current;
  if (run === null) {
    reply.postMessage({ type: "unserved" });
    reply.close();
    return;
  }
  let response;
  try {
    response = await run.network.fetch(port, url, { method, headers, body });
  } catch (e) {
    reply.postMessage({ type: "failed", message: String(e?.message ?? e) });
    reply.close();
    return;
  }
  const reader = response.body?.getReader() ?? null;
  reply.onmessage = async ({ data }) => {
    if (data.type === "cancel") {
      reply.close();
      reader?.cancel().catch(() => {});
      return;
    }
    try {
      const { done, value } = reader === null ? { done: true } : await reader.read();
      reply.postMessage(done ? { type: "end" } : { type: "chunk", bytes: value });
      if (done) {
        reply.close();
      }
    } catch (e) {
      reply.postMessage({ type: "error", message: String(e?.message ?? e) });
      reply.close();
    }
  };
  reply.postMessage({ type: "head", status: response.status, statusText: response.statusText, headers: [...response.headers] });
}

// The source of `puy_playground.wasm`: its URL next to this script, or its bytes unpacked on the
// page of file://
async function playgroundModule() {
  if (embedded === null) {
    return new URL("puy_playground.wasm", import.meta.url);
  }
  return unpack(embedded.playground, { unpacker: embedded.unpacker });
}

// The bytes of the file `key` of the browser runtime (RUNTIME_FILES), fetched once.
function runtimeFile(key) {
  if (embedded !== null) {
    return Promise.resolve(key === "unpacker" ? embedded.unpacker : embedded.runtime[key]);
  }
  let file = runtimeFiles.get(key);
  if (file === undefined) {
    const path = `runtime/web/${RUNTIME_FILES[key]}`;
    file = fetch(new URL(path, import.meta.url)).then(async (response) => {
      if (!response.ok) {
        throw new Error(`cannot load ${path}: ${response.status} ${response.statusText}`);
      }
      return new Uint8Array(await response.arrayBuffer());
    });
    runtimeFiles.set(key, file);
    // A failure is not kept: the next export or Build tries again
    file.catch(() => runtimeFiles.delete(key));
  }
  return file;
}

// The files `keys` of the browser runtime as an object, key -> bytes.
async function runtimeFilesOf(keys) {
  return Object.fromEntries(await Promise.all(keys.map(async (key) => [key, await runtimeFile(key)])));
}

async function exportProject(project) {
  try {
    const web = await runtimeFilesOf(Object.keys(RUNTIME_FILES));
    const { zip, dist, standalone, diagnostics, distError } = await playground.exportProject(project, { web });
    self.postMessage({ type: "exported", ok: true, zip, dist, standalone, diagnostics, distError }, [zip.buffer]);
  } catch (e) {
    self.postMessage({ type: "exported", ok: false, message: String(e?.message ?? e) });
  }
}

async function importProject(zip) {
  try {
    const project = await playground.importProject(zip);
    self.postMessage({ type: "imported", ok: true, project });
  } catch (e) {
    self.postMessage({ type: "imported", ok: false, message: String(e?.message ?? e) });
  }
}

// Builds the program of `project` for `target` (docs/spec/playground.md 10.1): the page of
// `web-standalone` (`<program>.html`), the zip of the folder of `web` (`<program>-web.zip`, the
// folder `<program>/` in it) or the executable of a native target. The runtime is fetched only
// once the program compiled.
async function build({ project, target }) {
  try {
    // `web` needs no template of the page that opens from file://
    const web = ["runtime", "unpacker", "glue", "page"];
    const runtime =
      target === "web"
        ? () => runtimeFilesOf(web)
        : target === "web-standalone"
          ? () => runtimeFilesOf([...web, "standalone"])
          : () => nativeRuntime(target);
    const built = await playground.build(filesOf(project), project.main, { name: project.name, target, runtime });
    if (!built.ok) {
      self.postMessage({ type: "built", ok: true, target, name: null, file: null, diagnostics: built.diagnostics });
      return;
    }
    let name;
    let file;
    if (target === "web") {
      // The name of the program is that of its files (`<program>.puyc`)
      const program = built.files.find(([path]) => path.endsWith(".puyc"))[0].slice(0, -".puyc".length);
      name = `${program}-web.zip`;
      file = await playground.zip(built.files.map(([path, bytes]) => [`${program}/${path}`, bytes]));
    } else {
      [[name, file]] = built.files;
      file = file.slice();
    }
    // The one page of web-standalone cannot read the pages: they are left out, as `puy build`
    // leaves them out (docs/spec/build.md 2.10)
    const pages = target === "web-standalone" && Object.keys(project.web ?? {}).length > 0;
    self.postMessage({ type: "built", ok: true, target, name, file, diagnostics: built.diagnostics, pages }, [file.buffer]);
  } catch (e) {
    self.postMessage({ type: "built", ok: false, target, message: String(e?.message ?? e) });
  }
}

// The options of the page of the template's `index.html`, which the preview gives the memory
// limit of the page, and the limit of the child processes of a run (docs/spec/playground.md 6.11):
// the element as the template has it
const TEMPLATE_OPTIONS = '<script type="application/json" id="puy-options">{}</script>';

// Compiles the program of `project` in release as the Build of `web` does and posts the folder
// for the Web app preview (docs/spec/playground.md 6.11). The page of the template (when `web/`
// has no `index.html`) gets `memoryLimit` and the limit of the children in its options; a page of
// the project is not changed.
async function preview({ project, memoryLimit }) {
  try {
    const runtime = () => runtimeFilesOf(["runtime", "unpacker", "glue", "page"]);
    const built = await playground.build(filesOf(project), project.main, { name: project.name, target: "web", runtime });
    if (!built.ok) {
      self.postMessage({ type: "previewed", ok: true, files: null, diagnostics: built.diagnostics });
      return;
    }
    const own = Object.hasOwn(project.web ?? {}, "web/index.html");
    const files = built.files.map(([path, bytes]) => {
      if (path !== "index.html" || own) {
        return [path, bytes.slice()];
      }
      const page = new TextDecoder().decode(bytes);
      // The template must have the element the preview fills in: a page without it would run
      // without the limit, unnoticed
      if (!page.includes(TEMPLATE_OPTIONS)) {
        throw new Error("puy: the template index.html has no puy-options to give the memory limit");
      }
      const options = `<script type="application/json" id="puy-options">${JSON.stringify({ memoryLimit, process: { limit: CHILD_LIMIT } })}</script>`;
      return [path, new TextEncoder().encode(page.replace(TEMPLATE_OPTIONS, options))];
    });
    self.postMessage(
      { type: "previewed", ok: true, files, diagnostics: built.diagnostics },
      files.map(([, bytes]) => bytes.buffer),
    );
  } catch (e) {
    self.postMessage({ type: "previewed", ok: false, message: String(e?.message ?? e) });
  }
}

// What `playground.build` takes of the runtime of the native `target`: its runtime compressed and
// `puy-stub` unpacked, from the cache or fetched and checked with the manifest's SHA-256, and the
// length and the SHA-256 of the runtime unpacked, from the manifest (docs/spec/playground.md 10.1).
async function nativeRuntime(target) {
  if (embedded !== null) {
    // The page of file:// has no Cache API and fetches nothing (docs/design/wasm.md 5.11.4)
    throw new Error(`${target} is built on the Playground of the site, or with puy build --compress`);
  }
  const manifest = await runtimes();
  const entry = Object.hasOwn(manifest.targets ?? {}, target) ? manifest.targets[target] : null;
  if (entry === null) {
    throw new Error(`the site has no runtime for ${target} (${MANIFEST_PATH})`);
  }
  try {
    const [runtime, packedStub] = await cachedFiles([entry.runtime, entry.stub]);
    const stub = await unpack(packedStub, { unpacker: await runtimeFile("unpacker") });
    if (stub.length !== entry.stub.unpackedLength || (await sha256(stub)) !== entry.stub.unpackedSha256) {
      throw new Error(`runtime/${entry.stub.path} does not unpack to what ${MANIFEST_PATH} says`);
    }
    return { runtime, length: entry.runtime.unpackedLength, sha256: entry.runtime.unpackedSha256, stub };
  } catch (e) {
    // The site may have been updated since the manifest was fetched: the next Build fetches it
    // again, and refuses a manifest of another version
    runtimesManifest = null;
    throw e;
  }
}

// The manifest of the runtimes, fetched once (a failure is not kept), refused unless it is of this
// Playground's version and set of extensions (docs/spec/playground.md 10.1).
function runtimes() {
  runtimesManifest ??= (async () => {
    const response = await fetch(new URL(MANIFEST_PATH, import.meta.url), { cache: "no-cache" });
    if (!response.ok) {
      throw new Error(`cannot load ${MANIFEST_PATH}: ${response.status} ${response.statusText}`);
    }
    const manifest = await response.json();
    if (manifest?.format !== MANIFEST_FORMAT) {
      throw new Error(`${MANIFEST_PATH} is of format ${manifest?.format}; this Playground reads format ${MANIFEST_FORMAT}`);
    }
    const { fingerprint } = JSON.parse(await describe(playground.module));
    if (manifest.version !== VERSION || manifest.fingerprint !== fingerprint) {
      throw new Error(
        `the runtimes of the site are of Puy ${manifest.version} (extensions ${manifest.fingerprint}), ` +
          `not of this Playground's Puy ${VERSION} (extensions ${fingerprint}): reload the page`,
      );
    }
    return manifest;
  })();
  runtimesManifest.catch(() => {
    runtimesManifest = null;
  });
  return runtimesManifest;
}

// The bytes of the files of the manifest's `entries` (`{ path, length, sha256 }`): those in the
// cache of this version whose length and SHA-256 are the manifest's, and the others fetched, the
// bytes fetched posted as they come, and kept in the cache once their length and SHA-256 are the
// manifest's. The caches of other versions are
// deleted; without the Cache API the files are fetched every time.
async function cachedFiles(entries) {
  const cache = await openCache();
  const urls = entries.map((entry) => new URL(`runtime/${entry.path}`, import.meta.url).href);
  const files = await Promise.all(
    urls.map(async (url, i) => {
      const response = await cache?.match(url).catch(() => undefined);
      const bytes = response ? new Uint8Array(await response.arrayBuffer()) : null;
      // A file the cache lost part of, or of another build of the same version, is fetched again
      return bytes !== null && (await matches(bytes, entries[i])) ? bytes : null;
    }),
  );
  const total = entries.reduce((sum, entry, i) => sum + (files[i] === null ? entry.length : 0), 0);
  if (total === 0) {
    return files;
  }
  let loaded = 0;
  self.postMessage({ type: "fetching", loaded, total });
  for (const [i, entry] of entries.entries()) {
    if (files[i] !== null) {
      continue;
    }
    const bytes = await fetchBytes(`runtime/${entry.path}`, urls[i], (n) => {
      loaded += n;
      self.postMessage({ type: "fetching", loaded, total });
    });
    if (!(await matches(bytes, entry))) {
      throw new Error(
        `runtime/${entry.path} is not what ${MANIFEST_PATH} says (its length or SHA-256): it was not kept; try again`,
      );
    }
    try {
      await cache?.put(urls[i], new Response(bytes));
    } catch {
      // Out of room, or refused: fetched again the next time
    }
    files[i] = bytes;
  }
  return files;
}

// The cache of this version's runtimes, once those of the other versions are deleted, or null
// without the Cache API (an origin that is not secure, a private window that refuses it).
async function openCache() {
  try {
    if (typeof caches === "undefined") {
      return null;
    }
    // The site has the runtimes of its newest version only: the others have no use
    for (const name of await caches.keys()) {
      if (name.startsWith(CACHE_PREFIX) && name !== CACHE_NAME) {
        await caches.delete(name);
      }
    }
    return await caches.open(CACHE_NAME);
  } catch {
    return null;
  }
}

// The bytes of `url` (shown as `path`), `progress(n)` told of each n bytes received.
async function fetchBytes(path, url, progress) {
  const response = await fetch(url, { cache: "no-cache" });
  if (!response.ok) {
    throw new Error(`cannot load ${path}: ${response.status} ${response.statusText}`);
  }
  if (response.body === null) {
    const bytes = new Uint8Array(await response.arrayBuffer());
    progress(bytes.length);
    return bytes;
  }
  const chunks = [];
  const reader = response.body.getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) {
      break;
    }
    chunks.push(value);
    progress(value.length);
  }
  const bytes = new Uint8Array(chunks.reduce((n, chunk) => n + chunk.length, 0));
  let at = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, at);
    at += chunk.length;
  }
  return bytes;
}

// Whether `bytes` have the length and the SHA-256 of the manifest's `entry`.
async function matches(bytes, entry) {
  return bytes.length === entry.length && (await sha256(bytes)) === entry.sha256;
}

// The SHA-256 of `bytes`, in lowercase hexadecimal digits (as the manifest has them): with
// `crypto.subtle`, or, on an origin that is not secure (a phone opening the folder from a PC on
// the LAN), with `sha256Js`.
async function sha256(bytes) {
  const digest =
    globalThis.crypto?.subtle === undefined
      ? sha256Js(bytes)
      : new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return Array.from(digest, (b) => b.toString(16).padStart(2, "0")).join("");
}

// The round constants of SHA-256 (FIPS 180-4 4.2.2), written out: computing them with Math.cbrt
// could differ in the last bit between engines, which the specification allows
const SHA256_K = Uint32Array.of(
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
);

// The SHA-256 of `bytes` (FIPS 180-4 6.2), as 32 bytes.
function sha256Js(bytes) {
  const bits = bytes.length * 8;
  // The message, a bit 1, zeros, and its length in bits (64 bits, big-endian), in blocks of 64 bytes
  const padded = new Uint8Array(Math.ceil((bytes.length + 9) / 64) * 64);
  padded.set(bytes);
  padded[bytes.length] = 0x80;
  const view = new DataView(padded.buffer);
  view.setUint32(padded.length - 8, Math.floor(bits / 2 ** 32));
  view.setUint32(padded.length - 4, bits >>> 0);
  const h = Uint32Array.of(0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19);
  const w = new Uint32Array(64);
  const rotr = (x, n) => (x >>> n) | (x << (32 - n));
  for (let at = 0; at < padded.length; at += 64) {
    for (let t = 0; t < 16; t++) {
      w[t] = view.getUint32(at + t * 4);
    }
    for (let t = 16; t < 64; t++) {
      const s0 = rotr(w[t - 15], 7) ^ rotr(w[t - 15], 18) ^ (w[t - 15] >>> 3);
      const s1 = rotr(w[t - 2], 17) ^ rotr(w[t - 2], 19) ^ (w[t - 2] >>> 10);
      w[t] = w[t - 16] + s0 + w[t - 7] + s1;
    }
    let [a, b, c, d, e, f, g, k] = h;
    for (let t = 0; t < 64; t++) {
      const t1 = k + (rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25)) + ((e & f) ^ (~e & g)) + SHA256_K[t] + w[t];
      const t2 = (rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22)) + ((a & b) ^ (a & c) ^ (b & c));
      k = g;
      g = f;
      f = e;
      e = (d + t1) >>> 0;
      d = c;
      c = b;
      b = a;
      a = (t1 + t2) >>> 0;
    }
    h[0] += a;
    h[1] += b;
    h[2] += c;
    h[3] += d;
    h[4] += e;
    h[5] += f;
    h[6] += g;
    h[7] += k;
  }
  const digest = new Uint8Array(32);
  const out = new DataView(digest.buffer);
  h.forEach((word, i) => out.setUint32(i * 4, word));
  return digest;
}

// Deletes the caches of the runtimes of every version (the setting of the page; 10.1).
async function clearRuntimes() {
  try {
    let count = 0;
    if (typeof caches !== "undefined") {
      for (const name of await caches.keys()) {
        if (name.startsWith(CACHE_PREFIX) && (await caches.delete(name))) {
          count++;
        }
      }
    }
    self.postMessage({ type: "cleared", ok: true, count });
  } catch (e) {
    self.postMessage({ type: "cleared", ok: false, message: String(e?.message ?? e) });
  }
}
