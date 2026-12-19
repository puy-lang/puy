// The glue of the browser runtime of Puy (docs/spec/web.md): an ES module written by hand, not
// generated. It loads the runtime (`.wasm`) and the program (`.puyc`), gives the runtime the
// imports of the module `puy` and drives its loop, yielding to the page between budgets.
//
// Only numbers and bytes of the linear memory cross to the runtime. A value of JavaScript stays
// in the table of values here, and the runtime holds its number (docs/design/wasm.md 4.1).
//
// The glue is split into sections, one per feature (core, fetch, websocket, call, sqlite, serve,
// sockets; docs/spec/web.md 2). A section is an object with `imports(rt)` and, if it needs them,
// `init(rt, options)`, `end(rt)`, `attach(rt, run)` (adds methods to the promise `start`
// returns) and `abandon(rt)` (the program did not start). An item adds lines only inside its
// own section, between its marks.

// The version of the runtime this glue goes with: a runtime of another version is refused.
export const VERSION = "0.2.0";

// The results of the export `puy_run` (crates/puy-runtime-web/src/entry.rs)
const RUN_MORE = -1;
const RUN_IDLE = -2;
const RUN_DONE = -3;

// How long one macrotask may run the program before it yields to the page (docs/design/wasm.md
// 4.2)
const SLICE_MS = 8;

// The tags of the records of the options of `puy_start` (crates/puy-runtime-web/src/config.rs)
const TAG_ARG = 1;
const TAG_ENV = 2;
const TAG_STDIN = 3;
const TAG_MEMORY_LIMIT = 4;
// The tag of a record of a file, which the embedder's export `puy_files` takes (docs/spec/web.md
// 6.1) and the Playground's `puy_compile` / `puy_format` too (crates/puy-playground/src/entry.rs)
const TAG_FILE = 2;
// `puy_files`: the files cannot be put in one file system
const FILES_REFUSED = 1;

// `crypto.getRandomValues` fills at most this many bytes at a time
const RANDOM_CHUNK = 65536;

// The magic number of a frame of Zstandard (RFC 8878), which the runtime and the program that
// `puy build --compress` wrote start with (docs/spec/web.md 4.7)
const ZSTD_MAGIC = [0x28, 0xb5, 0x2f, 0xfd];
// The most bytes the runtime or the program may unpack to, unless the option `unpackLimit` says
const UNPACK_LIMIT = 256 * 1024 * 1024;
// The results of `puy_unpack` of the unpacker (crates/puy-stub-web/src/lib.rs)
const UNPACKED = 0;
const UNPACK_TOO_LARGE = 2;

const encoder = new TextEncoder();

// The run ended with a fatal error of the runtime (F0001, F0003, or a trap): the instance cannot
// be used any more (docs/design/wasm.md 4.10).
export class PuyFatalError extends Error {
  constructor(message, exitCode = 101) {
    super(message);
    this.name = "PuyFatalError";
    this.exitCode = exitCode;
  }
}

// Runs a program and resolves with `{ exitCode, report }` when it ends (`report`: the reports of
// the end, also written to standard error). The options are in docs/spec/web.md 4. The sections
// may add methods to the promise returned (`attach`), which work while the program runs.
export function start(options = {}) {
  options = options ?? {};
  const rt = new Runtime(options);
  const run = (async () => {
    try {
      const unpack = unpacker(options);
      const [module, payload] = await Promise.all([
        compileRuntime(options.wasm, unpack),
        bytesOf(options.payload, "payload").then((bytes) => unpack(bytes, "payload")),
      ]);
      const instance = await WebAssembly.instantiate(module, { puy: rt.imports() });
      return rt.run(instance, payload);
    } catch (e) {
      // The program did not start (`rt.run` ends the runs that start)
      for (const section of SECTIONS) {
        section.abandon?.(rt);
      }
      throw e;
    }
  })();
  for (const section of SECTIONS) {
    section.attach?.(rt, run);
  }
  return run;
}

// The names of the imports the glue gives (`check-web` compares them with the runtime's).
export function importNames() {
  return Object.keys(new Runtime({}).imports()).sort();
}

// The description of the runtime (`puy_describe`; docs/spec/build.md 1.3), as the text of JSON.
// The releases write it next to the runtime (`describe.json`), so that `puy build --target web`
// can check a runtime it cannot run. Nothing of the program runs.
export async function describe(wasm) {
  const module = await compileRuntime(wasm);
  const rt = new Runtime({});
  const instance = await WebAssembly.instantiate(module, { puy: rt.imports() });
  rt.exports = instance.exports;
  // A custom runtime registers the application's extension crates first (docs/spec/web.md 3.1)
  instance.exports.puy_init?.();
  return rt.readCString(instance.exports.puy_describe());
}

// The bytes of `source` (the forms of the option `wasm`, but not a `WebAssembly.Module`), unpacked
// when they are compressed, as `start` unpacks its options (docs/spec/web.md 4.7): with the
// options `unpacker` and `unpackLimit` of `start`. The Playground's page that opens from file://
// unpacks its modules with it (docs/spec/playground.md 9.2).
export async function unpack(source, options = {}) {
  return unpacker(options ?? {})(await bytesOf(source, "source"), "source");
}

// The module of the runtime `source`, unpacked with `unpack` (if given) when it is compressed.
async function compileRuntime(source, unpack) {
  if (source instanceof WebAssembly.Module) {
    return source;
  }
  const bytes = await bytesOf(source, "wasm");
  return WebAssembly.compile(unpack ? await unpack(bytes, "wasm") : bytes);
}

// The unpacker of the options of `start` (docs/spec/web.md 4.7): a function that returns the
// bytes of the option `what` as they are, or unpacked when they are compressed (they start with
// the magic number of Zstandard). The unpacker (`puy-stub.wasm`; the option `unpacker`) is loaded
// once, when the first compressed bytes come.
function unpacker(options) {
  let limit = UNPACK_LIMIT;
  if (options.unpackLimit !== undefined && options.unpackLimit !== null) {
    limit = Number(options.unpackLimit);
    if (!Number.isSafeInteger(limit) || limit <= 0) {
      throw new RangeError(`puy: invalid unpackLimit: ${options.unpackLimit}`);
    }
  }
  let loading = null;
  return async (bytes, what) => {
    if (bytes.length < ZSTD_MAGIC.length || ZSTD_MAGIC.some((b, i) => bytes[i] !== b)) {
      return bytes;
    }
    loading ??= loadUnpacker(options.unpacker ?? new URL("puy-stub.wasm", import.meta.url));
    const exports = (await loading).exports;
    // The pointers and lengths of the unpacker are unsigned 32-bit numbers (`>>> 0`)
    let status;
    let unpacked;
    try {
      const ptr = exports.puy_alloc(bytes.length) >>> 0;
      new Uint8Array(exports.memory.buffer, ptr, bytes.length).set(bytes);
      // The limit is a 32-bit number of the unpacker, whose memory holds less than 4 GiB anyway
      status = exports.puy_unpack(ptr, bytes.length, Math.min(limit, 0xffffffff));
      if (status === UNPACKED) {
        const at = exports.puy_unpacked() >>> 0;
        unpacked = new Uint8Array(exports.memory.buffer, at, exports.puy_unpacked_len() >>> 0).slice();
        exports.puy_release();
      }
    } catch (e) {
      throw new Error(`puy: cannot unpack \`${what}\`: ${e?.message ?? e}`);
    }
    if (status === UNPACK_TOO_LARGE) {
      throw new Error(`puy: cannot unpack \`${what}\`: it unpacks to more than ${limit} bytes (unpackLimit)`);
    }
    if (status !== UNPACKED) {
      throw new Error(`puy: cannot unpack \`${what}\`: it is not valid Zstandard`);
    }
    return unpacked;
  };
}

// The instance of the unpacker `source` (a URL, a `Response`, bytes or a `WebAssembly.Module`).
async function loadUnpacker(source) {
  const module =
    source instanceof WebAssembly.Module ? source : await WebAssembly.compile(await bytesOf(source, "unpacker"));
  return WebAssembly.instantiate(module, {});
}

// The bytes of a URL (fetched), a `Response`, an `ArrayBuffer` or a view of one.
async function bytesOf(source, what) {
  if (source === undefined || source === null) {
    throw new TypeError(`puy: the option \`${what}\` is missing`);
  }
  if (typeof source === "string" || source instanceof URL) {
    source = await fetch(source);
  }
  if (typeof Response !== "undefined" && source instanceof Response) {
    if (!source.ok) {
      throw new Error(`puy: cannot load ${source.url}: ${source.status} ${source.statusText}`);
    }
    return new Uint8Array(await source.arrayBuffer());
  }
  if (source instanceof ArrayBuffer) {
    return new Uint8Array(source);
  }
  if (ArrayBuffer.isView(source)) {
    return new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
  }
  throw new TypeError(`puy: the option \`${what}\` is not a URL or bytes`);
}

// The records of the options of `puy_start`.
function encodeOptions(options) {
  const records = [];
  const add = (tag, bytes) => {
    const head = new Uint8Array(5);
    head[0] = tag;
    new DataView(head.buffer).setUint32(1, bytes.length, true);
    records.push(head, bytes);
  };
  for (const arg of options.args ?? []) {
    add(TAG_ARG, encoder.encode(String(arg)));
  }
  for (const [name, value] of Object.entries(options.env ?? {})) {
    if (name === "" || name.includes("=") || name.includes("\0")) {
      throw new TypeError(`puy: invalid name of an environment variable: ${JSON.stringify(name)}`);
    }
    add(TAG_ENV, encoder.encode(`${name}=${value}`));
  }
  if (options.stdin !== undefined && options.stdin !== null) {
    add(TAG_STDIN, typeof options.stdin === "string" ? encoder.encode(options.stdin) : bytesView(options.stdin));
  }
  if (options.memoryLimit !== undefined && options.memoryLimit !== null) {
    const limit = Number(options.memoryLimit);
    if (!Number.isSafeInteger(limit) || limit <= 0) {
      throw new RangeError(`puy: invalid memoryLimit: ${options.memoryLimit}`);
    }
    const bytes = new Uint8Array(8);
    new DataView(bytes.buffer).setBigUint64(0, BigInt(limit), true);
    add(TAG_MEMORY_LIMIT, bytes);
  }
  const all = new Uint8Array(records.reduce((n, r) => n + r.length, 0));
  let at = 0;
  for (const r of records) {
    all.set(r, at);
    at += r.length;
  }
  return all;
}

// The record of a file (a string or bytes) at `path`: the tag, the length, then the length of the
// path (4 bytes, little-endian), the path and the bytes. The option `files` and the Playground's
// glue (playground.js) write files with it (docs/spec/web.md 3.1).
export function fileRecord(path, source) {
  const name = encoder.encode(path);
  const bytes = typeof source === "string" ? encoder.encode(source) : bytesView(source, "a file");
  const record = new Uint8Array(9 + name.length + bytes.length);
  const view = new DataView(record.buffer);
  record[0] = TAG_FILE;
  view.setUint32(1, 4 + name.length + bytes.length, true);
  view.setUint32(5, name.length, true);
  record.set(name, 9);
  record.set(bytes, 9 + name.length);
  return record;
}

// The records of the option `files` (path -> a string or bytes) for the export `puy_files`.
function encodeFiles(files) {
  const parts = Object.entries(files).map(([path, source]) => fileRecord(path, source));
  const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.length;
  }
  return all;
}

function bytesView(v, what = "stdin") {
  if (v instanceof ArrayBuffer) {
    return new Uint8Array(v);
  }
  if (ArrayBuffer.isView(v)) {
    return new Uint8Array(v.buffer, v.byteOffset, v.byteLength);
  }
  throw new TypeError(`puy: ${what} is not a string or bytes`);
}

// The output of one stream: the bytes the runtime writes, as text handed to `sink` line by line
// (each line with its "\n"), and the rest of a line when a write ends without one (a `Flush`, or
// the end of the program; docs/spec/web.md 4.1).
class Output {
  constructor(sink) {
    this.sink = sink;
    this.decoder = new TextDecoder("utf-8");
  }

  write(bytes) {
    this.emit(this.decoder.decode(bytes, { stream: true }));
  }

  // The end of the run: a sequence cut at the end of the last write.
  close() {
    this.emit(this.decoder.decode());
  }

  emit(text) {
    let from = 0;
    for (;;) {
      const nl = text.indexOf("\n", from);
      if (nl < 0) {
        break;
      }
      this.sink(text.slice(from, nl + 1));
      from = nl + 1;
    }
    if (from < text.length) {
      this.sink(text.slice(from));
    }
  }
}

// The default sinks: one call of the console per line, without the "\n".
function consoleSink(log) {
  return (text) => log(text.endsWith("\n") ? text.slice(0, -1) : text);
}

const now = () => (typeof performance !== "undefined" ? performance.now() : Date.now());

class Runtime {
  constructor(options) {
    this.options = options;
    this.instance = null;
    this.exports = null;
    // The table of values (docs/design/wasm.md 4.1): number -> value
    this.values = new Map();
    this.nextValue = 1;
    // The operations started for the runtime and not completed: number -> what stops it
    this.operations = new Map();
    this.stdout = new Output(options.onStdout ?? consoleSink(console.log));
    this.stderr = new Output(options.onStderr ?? consoleSink(console.error));
    this.result = null;
    this.fatalText = null;
    this.settled = false;
    this.timer = null;
    this.scheduled = false;
    this.channel = null;
    // The program runs (`puy_start` started it), and `run.interrupt()` came before that
    this.started = false;
    this.interruptPending = false;
    // The option `network` with its defaults (the section core checks it; docs/spec/web.md 4.10)
    this.network = null;
    // What the sections listen to of each other (`on`, `emit`): event -> functions
    this.listeners = new Map();
  }

  imports() {
    const all = {};
    for (const section of SECTIONS) {
      Object.assign(all, section.imports(this));
    }
    return all;
  }

  run(instance, payload) {
    this.instance = instance;
    this.exports = instance.exports;
    const version = this.readCString(this.exports.puy_version());
    if (version !== VERSION) {
      throw new Error(`puy: the glue ${VERSION} cannot run a runtime of version ${version}`);
    }
    // A custom runtime registers the application's extension crates first (docs/spec/web.md 3.1)
    this.exports.puy_init?.();
    // The files of the embedder's file system (docs/spec/web.md 6.1): only a runtime with the
    // export `puy_files` (the Playground's) takes them
    let files = null;
    if (this.options.files !== undefined && this.options.files !== null) {
      if (typeof this.exports.puy_files !== "function") {
        throw new Error("puy: the runtime has no file system for `files`");
      }
      files = encodeFiles(this.options.files);
    }
    for (const section of SECTIONS) {
      section.init?.(this, this.options);
    }
    return new Promise((resolve, reject) => {
      this.resolve = resolve;
      this.reject = reject;
      const options = encodeOptions(this.options);
      // A trap of `puy_alloc` ends the run like one of the other exports
      const code = this.call(() => {
        if (files !== null && this.exports.puy_files(this.copyIn(files), files.length) === FILES_REFUSED) {
          return FILES_REFUSED;
        }
        const p = this.copyIn(payload);
        const o = this.copyIn(options);
        return this.exports.puy_start(p, payload.length, o, options.length);
      });
      if (code === FILES_REFUSED) {
        // The program did not start: the files are the caller's mistake, not a fatal error
        this.stdout.close();
        this.stderr.close();
        this.settle();
        reject(new Error("puy: cannot put `files` in a file system: a path is empty, or a file is where a directory must be"));
      } else if (code === RUN_DONE) {
        this.finish();
      } else if (code !== undefined) {
        this.started = true;
        if (this.interruptPending) {
          this.interrupt();
        }
        this.schedule();
      }
    });
  }

  // `run.interrupt()` (docs/spec/web.md 4.8): the program ends as SIGINT ends it on the other
  // targets. Before the program starts, it is interrupted as soon as it does. The export is
  // called from a microtask, as `interrupt()` may be called from a sink of the output, inside
  // an import (3.1).
  interrupt() {
    if (!this.started) {
      this.interruptPending = true;
      return;
    }
    queueMicrotask(() => {
      if (!this.settled) {
        this.call(() => this.exports.puy_interrupt());
      }
    });
  }

  // Calls an export; a trap ends the run as a fatal error (undefined is returned then).
  call(f) {
    try {
      return f();
    } catch (e) {
      this.fail(e);
      return undefined;
    }
  }

  // Runs the program for up to `SLICE_MS`, then yields (docs/design/wasm.md 4.2).
  pump() {
    // A macrotask posted before the run settled may still come
    if (this.settled) {
      return;
    }
    this.scheduled = false;
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    const until = now() + SLICE_MS;
    for (;;) {
      const code = this.call(() => this.exports.puy_run());
      if (code === undefined) {
        return;
      }
      if (code === RUN_DONE) {
        this.finish();
        return;
      }
      if (code === RUN_MORE) {
        if (now() < until) {
          continue;
        }
        this.schedule();
        return;
      }
      if (code >= 0 && !this.scheduled) {
        this.timer = setTimeout(() => {
          this.timer = null;
          this.pump();
        }, code);
      }
      // RUN_IDLE: `puy_schedule` asks for the next run
      return;
    }
  }

  // Runs the program again in the next macrotask (a `MessageChannel`: `setTimeout(0)` is
  // rounded up to 4ms when nested).
  schedule() {
    if (this.scheduled || this.settled) {
      return;
    }
    this.scheduled = true;
    if (this.channel === null) {
      this.channel = new MessageChannel();
      this.channel.port1.onmessage = () => this.pump();
    }
    this.channel.port2.postMessage(null);
  }

  finish() {
    this.stdout.close();
    this.stderr.close();
    this.settle();
    this.resolve(this.result ?? { exitCode: 101, report: "" });
  }

  fail(e) {
    if (this.settled) {
      return;
    }
    let text = this.fatalText;
    if (text === null) {
      text = `fatal[F0001]: internal error: ${e?.message ?? e}\n`;
      this.stderr.write(encoder.encode(text));
    }
    this.stdout.close();
    this.stderr.close();
    this.settle();
    this.reject(new PuyFatalError(text));
  }

  settle() {
    this.settled = true;
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    if (this.channel !== null) {
      this.channel.port1.close();
      this.channel.port2.close();
      this.channel = null;
    }
    for (const stop of this.operations.values()) {
      stop?.();
    }
    this.operations.clear();
    this.values.clear();
    for (const section of SECTIONS) {
      section.end?.(this);
    }
  }

  // --- Helpers for the sections ---

  // The linear memory as bytes (a new view each time: the memory may have grown).
  bytes() {
    return new Uint8Array(this.exports.memory.buffer);
  }

  // A copy of `len` bytes at `ptr`.
  readBytes(ptr, len) {
    return this.bytes().slice(ptr, ptr + len);
  }

  readText(ptr, len) {
    return new TextDecoder("utf-8").decode(this.bytes().subarray(ptr, ptr + len));
  }

  readCString(ptr) {
    const mem = this.bytes();
    let end = ptr;
    while (mem[end] !== 0) {
      end++;
    }
    return this.readText(ptr, end - ptr);
  }

  // `bytes` in a buffer of the runtime (`puy_alloc`), which an export takes over.
  copyIn(bytes) {
    const ptr = this.exports.puy_alloc(bytes.length);
    this.bytes().set(bytes, ptr);
    return ptr;
  }

  // Writes `text` into the buffer `ptr` of `cap` bytes if it fits, and returns its whole length
  // (the runtime asks again with room for it).
  writeTextInto(ptr, cap, text) {
    const bytes = encoder.encode(text);
    if (bytes.length <= cap) {
      this.bytes().set(bytes, ptr);
    }
    return bytes.length;
  }

  // Puts a value in the table: its number for the runtime.
  put(value) {
    const handle = this.nextValue++;
    this.values.set(handle, value);
    return handle;
  }

  get(handle) {
    return this.values.get(handle);
  }

  // Calls `f(...args)` whenever a section emits `event` (`emit`): how a section tells another of
  // what changed, without knowing its state (the section serve tells sockets of its queues).
  on(event, f) {
    const fs = this.listeners.get(event) ?? [];
    fs.push(f);
    this.listeners.set(event, fs);
  }

  emit(event, ...args) {
    for (const f of this.listeners.get(event) ?? []) {
      f(...args);
    }
  }

  // Starts the operation `op` the runtime asked for: when `promise` settles, the runtime gets
  // `onResult(value)` or `onError(error)`, each `[status, bytes]`. `stop` is called if the
  // runtime drops the operation first (`puy_cancel`). Never completes inside an import.
  begin(op, promise, onResult, onError, stop) {
    this.operations.set(op, stop);
    promise.then(
      (v) => this.complete(op, ...onResult(v)),
      (e) => this.complete(op, ...onError(e)),
    );
  }

  // Hands the result of `op` to the runtime (`puy_complete`), unless it was dropped.
  complete(op, status, bytes) {
    if (this.settled || !this.operations.has(op)) {
      return;
    }
    this.operations.delete(op);
    const len = bytes?.length ?? 0;
    // A trap of `puy_alloc` ends the run like one of the other exports
    this.call(() => this.exports.puy_complete(op, status, len === 0 ? 0 : this.copyIn(bytes), len));
  }
}

// ---- core ----
const core = {
  imports(rt) {
    return {
      puy_write(stream, ptr, len) {
        const bytes = rt.bytes().subarray(ptr, ptr + len);
        (stream === 2 ? rt.stderr : rt.stdout).write(bytes);
      },
      puy_exit(code, ptr, len) {
        rt.result = { exitCode: code, report: rt.readText(ptr, len) };
      },
      puy_fatal(ptr, len) {
        rt.fatalText = rt.readText(ptr, len);
        rt.stderr.write(encoder.encode(rt.fatalText));
      },
      puy_schedule() {
        rt.schedule();
      },
      puy_cancel(op) {
        const stop = rt.operations.get(op);
        rt.operations.delete(op);
        stop?.();
      },
      puy_release(handle) {
        rt.values.delete(handle);
      },
      puy_clock_wall() {
        return Date.now();
      },
      puy_clock_monotonic() {
        return now();
      },
      puy_random_fill(ptr, len) {
        try {
          for (let at = 0; at < len; at += RANDOM_CHUNK) {
            crypto.getRandomValues(rt.bytes().subarray(ptr + at, ptr + Math.min(len, at + RANDOM_CHUNK)));
          }
          return 0;
        } catch {
          return 1;
        }
      },
      puy_time_zone(ptr, cap) {
        let zone = "";
        try {
          zone = Intl.DateTimeFormat().resolvedOptions().timeZone ?? "";
        } catch {
          // No `Intl`: the zone is unknown (UTC)
        }
        return rt.writeTextInto(ptr, cap, zone);
      },
      puy_languages(ptr, cap) {
        const nav = typeof navigator !== "undefined" ? navigator : undefined;
        const languages = nav?.languages ?? (nav?.language ? [nav.language] : []);
        return rt.writeTextInto(ptr, cap, languages.join("\n"));
      },
    };
  },
  // The option `network` (M6-109)
  init(rt, options) {
    rt.network = networkOptions(options.network);
  },
  // `run.interrupt()` (M6-68), and `run.network`, to which the sections serve and sockets add
  // (M6-109)
  attach(rt, run) {
    run.interrupt = () => rt.interrupt();
    run.network = {};
  },
};

// The next piece of a stream of bytes (the reader `reader`) that is not empty, or none at its end:
// how the sections read a body or a connection. A chunk that is not a `Uint8Array` (a stream of
// `network.connect` may give anything) fails the read instead of being lost.
async function readPiece(reader) {
  for (;;) {
    const { done, value } = await reader.read();
    if (done) {
      return new Uint8Array(0);
    }
    if (!(value instanceof Uint8Array)) {
      throw new TypeError("the stream gave a chunk that is not a Uint8Array");
    }
    if (value.length > 0) {
      return value;
    }
  }
}

// Refuses a port of `run.network` that is not one (docs/spec/web.md 4.9, 4.10).
function checkPort(port) {
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    throw new RangeError(`puy: invalid port: ${port}`);
  }
}

// The functions of the option `network` (docs/spec/web.md 4.10)
const NETWORK_FUNCTIONS = ["fetch", "webSocket", "resolve", "connect", "onListeners"];

// The option `network` with its defaults: `loopback` false, `fetch` and `webSocket` the host's,
// none of the others. A function is called without a `this`. An item that is not a function
// refuses the start.
function networkOptions(network) {
  const n = {
    loopback: false,
    fetch: (request) => fetch(request),
    fetchOverridden: false,
    webSocket: (url, protocols) => new WebSocket(url, protocols),
    resolve: null,
    connect: null,
    onListeners: null,
  };
  if (network === undefined || network === null) {
    return n;
  }
  if (typeof network !== "object") {
    throw new TypeError("puy: `network` is not an object");
  }
  n.loopback = Boolean(network.loopback);
  for (const name of NETWORK_FUNCTIONS) {
    const f = network[name];
    if (f === undefined || f === null) {
      continue;
    }
    if (typeof f !== "function") {
      throw new TypeError(`puy: \`network.${name}\` is not a function`);
    }
    if (name === "fetch") {
      n.fetchOverridden = true;
    }
    n[name] = (...args) => Reflect.apply(f, undefined, args);
  }
  return n;
}
// ---- end core ----

// ---- fetch (M6-55) ----
// The sender of the requests of `THTTPClient` (docs/design/wasm.md 4.6, crates/puy-runtime-web/src/fetch.rs).

// The flags of a request (`encode_request` of fetch.rs)
const FETCH_FOLLOW_REDIRECTS = 1;
const FETCH_WITH_COOKIES = 2;
const FETCH_HAS_BODY = 4;

// The status of a completion that failed: the bytes are the text of the failure
const FETCH_FAILED = 1;

// The headers a page cannot set (the forbidden request headers of the Fetch standard, and
// `User-Agent`, which browsers keep as their own): left out here, so that every host of the glue
// sends the same headers (docs/spec/stdlib/Puy.Net.HttpClient/Browser.md).
const FORBIDDEN_HEADERS = new Set([
  "accept-charset", "accept-encoding", "access-control-request-headers",
  "access-control-request-method", "connection", "content-length", "cookie", "cookie2", "date",
  "dnt", "expect", "host", "keep-alive", "origin", "referer", "set-cookie", "te", "trailer",
  "transfer-encoding", "upgrade", "user-agent", "via",
]);

function forbiddenHeader(name) {
  const n = name.toLowerCase();
  return FORBIDDEN_HEADERS.has(n) || n.startsWith("proxy-") || n.startsWith("sec-");
}

// The request of the bytes of `puy_fetch_send`.
function decodeFetchRequest(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 0;
  const len = () => {
    const n = view.getUint32(at, true);
    at += 4;
    return n;
  };
  const part = () => {
    const n = len();
    const b = bytes.subarray(at, at + n);
    at += n;
    return b;
  };
  const decoder = new TextDecoder("utf-8");
  const text = () => decoder.decode(part());
  const flags = bytes[at++];
  const method = text();
  const url = text();
  const headers = [];
  for (let i = len(); i > 0; i--) {
    headers.push([text(), text()]);
  }
  const body = flags & FETCH_HAS_BODY ? part().slice() : undefined;
  return {
    method,
    url,
    headers,
    body,
    followRedirects: (flags & FETCH_FOLLOW_REDIRECTS) !== 0,
    withCookies: (flags & FETCH_WITH_COOKIES) !== 0,
  };
}

// The redirect statuses `redirect: 'manual'` hides from a page (the Fetch standard)
const FETCH_REDIRECTS = new Set([301, 302, 303, 307, 308]);

// Whether `response` is a redirect a page does not see: the browser's opaque one, or the same
// redirect a host that shows it (Node) gives, so that every host of the glue answers alike.
function hiddenRedirect(response, followRedirects) {
  return (
    response.type === "opaqueredirect" ||
    (!followRedirects && FETCH_REDIRECTS.has(response.status) && response.headers.has("location"))
  );
}

// A byte string of `bytes` (one character each), built in pieces so that a long value does not
// overflow the arguments of a call.
function byteString(bytes) {
  let text = "";
  for (let at = 0; at < bytes.length; at += 8192) {
    text += String.fromCharCode(...bytes.subarray(at, at + 8192));
  }
  return text;
}

// The bytes of the head of a response (`decode_response` of fetch.rs). `Set-Cookie` is left
// out: a page does not see it, and the browser keeps the cookies.
function encodeFetchHead(body, response, hidden) {
  const parts = [];
  const u32 = (n) => {
    const b = new Uint8Array(4);
    new DataView(b.buffer).setUint32(0, n, true);
    parts.push(b);
  };
  const text = (t) => {
    const b = encoder.encode(t);
    u32(b.length);
    parts.push(b);
  };
  u32(body);
  // A redirect `redirect: 'manual'` does not show is status 0
  const status = new Uint8Array(2);
  new DataView(status.buffer).setUint16(0, hidden ? 0 : response.status, true);
  parts.push(status);
  text(response.statusText ?? "");
  const headers = [...response.headers].filter(([name]) => name.toLowerCase() !== "set-cookie");
  u32(headers.length);
  for (const [name, value] of headers) {
    text(name);
    // A header value is a byte string: its bytes, which the runtime reads as UTF-8
    const bytes = Uint8Array.from(value, (c) => c.charCodeAt(0) & 0xff);
    u32(bytes.length);
    parts.push(bytes);
  }
  const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.length;
  }
  return all;
}

const FETCH_CORS_NOTE =
  " (the browser does not say why: the network, or a response that CORS does not allow)";
// What `network.fetch` gave when it is not a `Response`: the failure of the request.
const FETCH_NOT_RESPONSE = "network.fetch did not give a Response";

// The text of a failure of `fetch`, with its cause when the host gives one (Node does).
function fetchFailure(e, note = "") {
  let text = String(e?.message ?? e);
  const cause = e?.cause?.message ?? e?.cause?.code;
  if (cause) {
    text += ` (${cause})`;
  }
  return [FETCH_FAILED, encoder.encode(text + note)];
}

const fetchSection = {
  init(rt) {
    // The readers of the bodies not read to their end, canceled when the run ends
    rt.fetchReaders = new Set();
  },
  end(rt) {
    for (const reader of rt.fetchReaders) {
      reader.cancel().catch(() => {});
    }
    rt.fetchReaders.clear();
  },
  imports(rt) {
    const cancel = (reader) => {
      if (rt.fetchReaders.delete(reader)) {
        reader.cancel().catch(() => {});
      }
    };
    return {
      puy_fetch_send(op, ptr, len) {
        const request = decodeFetchRequest(rt.readBytes(ptr, len));
        const headers = new Headers();
        let promise;
        const controller = new AbortController();
        try {
          for (const [name, value] of request.headers) {
            if (!forbiddenHeader(name)) {
              // A header value is a byte string: the UTF-8 bytes, one character each
              headers.append(name, byteString(encoder.encode(value)));
            }
          }
          const sent = new Request(request.url, {
            method: request.method,
            headers,
            body: request.body,
            redirect: request.followRedirects ? "follow" : "manual",
            credentials: request.withCookies ? "same-origin" : "omit",
            signal: controller.signal,
          });
          // `network.fetch` (the host's `fetch` by default; docs/spec/web.md 4.10)
          promise = Promise.resolve(rt.network.fetch(sent)).then((response) => {
            if (typeof Response === "undefined" || !(response instanceof Response)) {
              throw new TypeError(FETCH_NOT_RESPONSE);
            }
            return response;
          });
        } catch (e) {
          promise = Promise.reject(e);
        }
        rt.begin(
          op,
          promise,
          (response) => {
            let body = 0;
            const hidden = hiddenRedirect(response, request.followRedirects);
            // A run that dropped the operation meanwhile does not take the body, nor does a
            // redirect it does not see
            if (response.body !== null && rt.operations.has(op) && !hidden) {
              const reader = response.body.getReader();
              rt.fetchReaders.add(reader);
              body = rt.put(reader);
            } else if (response.body !== null) {
              response.body.cancel().catch(() => {});
            }
            return [0, encodeFetchHead(body, response, hidden)];
          },
          (e) => fetchFailure(e, rt.network.fetchOverridden ? "" : FETCH_CORS_NOTE),
          () => controller.abort(),
        );
      },
      puy_fetch_read(op, body) {
        const reader = rt.get(body);
        rt.begin(
          op,
          readPiece(reader),
          (piece) => {
            if (piece.length === 0) {
              rt.fetchReaders.delete(reader);
            }
            return [0, piece];
          },
          fetchFailure,
          () => cancel(reader),
        );
      },
      puy_fetch_close(body) {
        cancel(rt.get(body));
      },
    };
  },
};
// ---- end fetch ----

// ---- websocket (M6-56) ----
// The browser's `WebSocket` (docs/design/wasm.md 4.7, docs/spec/web.md 3.5). Each connection is
// a value of the table: the socket, the events that came and were not received yet, and the task
// waiting for the next one.

// The statuses of the completions (crates/puy-runtime-web/src/websocket.rs)
const WS_CONNECTED = 0;
const WS_REFUSED = 1;
const WS_FAILED = 2;
const WS_SENT = 0;
const WS_NOT_SENT = 1;
const WS_TEXT = 0;
const WS_BINARY = 1;
const WS_CLOSED = 2;
const WS_TOO_BIG = 3;
// The code of `puy_ws_close` that gives the connection up
const WS_ABORT = 0xffffffff;
// How often a send that waits for the buffer to drain looks again
const WS_DRAIN_MS = 10;
// The values of `readyState` (those of the WebSocket standard: the value `network.webSocket`
// gives need not be the host's `WebSocket`)
const WS_OPEN = 1;
const WS_CLOSING = 2;
const WS_CLOSED_STATE = 3;
// What `network.webSocket` gave when it is not a socket
const WS_NOT_SOCKET = "network.webSocket did not give a WebSocket";

class WsConnection {
  constructor(socket, max) {
    this.socket = socket;
    this.max = max;
    // [status, bytes] of the events not received yet
    this.events = [];
    // The end, given again to every receive after it
    this.end = null;
    // The receive waiting for the next event: its resolve
    this.waiter = null;
    this.tooBig = false;
    socket.binaryType = "arraybuffer";
    socket.addEventListener("message", (e) => this.message(e.data));
    socket.addEventListener("close", (e) => this.closed(e));
  }

  message(data) {
    if (this.tooBig || this.end !== null) {
      return;
    }
    const text = typeof data === "string";
    const bytes = text ? encoder.encode(data) : new Uint8Array(data);
    if (bytes.length > this.max) {
      // The browser cannot send 1009: the close frame goes without a code
      this.tooBig = true;
      const size = new Uint8Array(8);
      new DataView(size.buffer).setBigUint64(0, BigInt(bytes.length), true);
      this.push([WS_TOO_BIG, size]);
      this.close(0, "");
      return;
    }
    this.push([text ? WS_TEXT : WS_BINARY, bytes]);
  }

  closed(e) {
    if (this.end !== null) {
      // Given up before (abort): its end stays
      return;
    }
    const reason = encoder.encode(e.reason ?? "");
    const bytes = new Uint8Array(3 + reason.length);
    new DataView(bytes.buffer).setUint16(0, e.code || 1005, true);
    bytes[2] = e.wasClean ? 1 : 0;
    bytes.set(reason, 3);
    this.end = [WS_CLOSED, bytes];
    // A receive waits only when no event is queued
    this.wake(this.end);
  }

  push(event) {
    if (!this.wake(event)) {
      this.events.push(event);
    }
  }

  // Gives `event` to the receive that waits, if one does.
  wake(event) {
    if (this.waiter === null) {
      return false;
    }
    const resolve = this.waiter;
    this.waiter = null;
    resolve(event);
    return true;
  }

  // The next event for the receive `call`, whose `taken` holds a message taken off the queue
  // until the runtime has it: the runtime gets it in a microtask, and a receive given up before
  // that puts it back (`giveBack`).
  next(call) {
    if (this.events.length > 0) {
      call.taken = this.events.shift();
      return Promise.resolve(call.taken);
    }
    if (this.end !== null) {
      return Promise.resolve(this.end);
    }
    return new Promise((resolve) => {
      this.waiter = (event) => {
        if (event !== this.end) {
          call.taken = event;
        }
        resolve(event);
      };
    });
  }

  // The receive `call` was given up: its message stays for the next receive.
  giveBack(call) {
    this.waiter = null;
    if (call.taken !== null) {
      this.events.unshift(call.taken);
      call.taken = null;
    }
  }

  // Gives the connection up: closes it, and its end (1006) comes at once, also to the receive
  // that waits (the runtime dropped it, or ended it at CloseTimeout).
  abort() {
    this.close(0, "");
    if (this.end === null) {
      this.end = [WS_CLOSED, new Uint8Array([0xee, 0x03, 0])];
      this.wake(this.end);
    }
  }

  // Closes with `code` (0: without one). The browser sends only 1000 and 3000-4999.
  close(code, reason) {
    const state = this.socket.readyState;
    if (state === WS_CLOSING || state === WS_CLOSED_STATE) {
      return;
    }
    try {
      if (code === 1000 || (code >= 3000 && code <= 4999)) {
        this.socket.close(code, reason);
      } else {
        this.socket.close();
      }
    } catch {
      this.socket.close();
    }
  }
}

// The connections of each run not ended yet, closed when the run ends (the table of values is
// empty by then)
const wsLive = new WeakMap();

// `[status, bytes]` of a completion with a text.
const wsText = (status, text) => [status, encoder.encode(String(text))];

const websocketSection = {
  imports(rt) {
    return {
      puy_ws_connect(op, urlPtr, urlLen, protocolsPtr, protocolsLen, max) {
        const url = rt.readText(urlPtr, urlLen);
        const list = rt.readText(protocolsPtr, protocolsLen);
        const protocols = list === "" ? [] : list.split("\n");
        let socket;
        try {
          // `network.webSocket` (the host's `WebSocket` by default; docs/spec/web.md 4.10)
          socket = rt.network.webSocket(url, protocols);
          if (!["addEventListener", "send", "close"].every((m) => typeof socket?.[m] === "function")) {
            throw new TypeError(WS_NOT_SOCKET);
          }
        } catch (e) {
          rt.begin(op, Promise.resolve(wsText(WS_REFUSED, e?.message ?? e)), (r) => r, (r) => r);
          return;
        }
        const conn = new WsConnection(socket, max);
        const live = wsLive.get(rt) ?? new Set();
        wsLive.set(rt, live);
        live.add(conn);
        socket.addEventListener("close", () => live.delete(conn));
        const opened = new Promise((resolve, reject) => {
          socket.addEventListener("open", () => resolve(conn), { once: true });
          // Node fires only `error` when the server refuses the handshake; browsers also `close`
          socket.addEventListener("error", () => reject(new Error("failed")), { once: true });
          socket.addEventListener("close", () => reject(new Error("closed")), { once: true });
        });
        rt.begin(
          op,
          opened,
          (c) => {
            const protocol = encoder.encode(c.socket.protocol ?? "");
            const bytes = new Uint8Array(4 + protocol.length);
            new DataView(bytes.buffer).setUint32(0, rt.put(c), true);
            bytes.set(protocol, 4);
            return [WS_CONNECTED, bytes];
          },
          () => [WS_FAILED, null],
          () => conn.close(0, ""),
        );
      },
      puy_ws_send(op, handle, text, ptr, len) {
        const conn = rt.get(handle);
        // Copied now: the runtime's buffer is gone when the send goes later
        const bytes = rt.readBytes(ptr, len);
        let stopped = false;
        const sent = (async () => {
          for (;;) {
            if (stopped || conn?.socket.readyState !== WS_OPEN) {
              return WS_NOT_SENT;
            }
            if (conn.socket.bufferedAmount <= conn.max) {
              break;
            }
            await new Promise((resolve) => setTimeout(resolve, WS_DRAIN_MS));
          }
          conn.socket.send(text === 1 ? new TextDecoder("utf-8").decode(bytes) : bytes);
          return WS_SENT;
        })();
        rt.begin(
          op,
          sent,
          (status) => [status, null],
          () => [WS_NOT_SENT, null],
          () => {
            stopped = true;
          },
        );
      },
      puy_ws_receive(op, handle) {
        const conn = rt.get(handle);
        if (conn === undefined) {
          rt.begin(op, Promise.resolve([WS_CLOSED, new Uint8Array([0xee, 0x03, 0])]), (r) => r, (r) => r);
          return;
        }
        const call = { taken: null };
        rt.begin(
          op,
          conn.next(call),
          (event) => event,
          () => [WS_CLOSED, new Uint8Array([0xee, 0x03, 0])],
          () => conn.giveBack(call),
        );
      },
      puy_ws_close(handle, code, ptr, len) {
        const conn = rt.get(handle);
        if (code >>> 0 === WS_ABORT) {
          conn?.abort();
        } else {
          conn?.close(code, rt.readText(ptr, len));
        }
      },
    };
  },
  end(rt) {
    for (const conn of wsLive.get(rt) ?? []) {
      conn.close(0, "");
    }
    wsLive.delete(rt);
  },
};
// ---- end websocket ----

// ---- call (M6-57) ----
// The calls of Pascal functions from JavaScript (docs/design/wasm.md 4.8,
// crates/puy-runtime-web/src/call.rs): `run.call(name, ...args)` on the promise `start` returns.
// The calls wait in a queue until `TBrowser.Run` takes them, then until their answer.

// The statuses of `puy_call_reply`
const CALL_VALUE = 0;
const CALL_ERROR = 1;

// The only key of the object that stands for a byte array in the JSON of a call or an answer
// (its value: the index of the byte array)
const BYTES_KEY = "\0";

// A Pascal function called from JavaScript raised an exception: its class name and message.
export class PuyCallError extends Error {
  constructor(className, message) {
    super(message);
    this.name = "PuyCallError";
    this.className = className;
  }
}

// The text of JSON of `value`, each `Uint8Array` in it put in `blobs` and replaced by an object
// with the only key BYTES_KEY.
function encodeCallValue(value, blobs) {
  return JSON.stringify(value, function (key, v) {
    // The value before its `toJSON` (Node's Buffer has one)
    const raw = this[key];
    if (raw instanceof Uint8Array) {
      blobs.push(raw);
      return { [BYTES_KEY]: blobs.length - 1 };
    }
    if (
      raw instanceof ArrayBuffer ||
      (typeof SharedArrayBuffer !== "undefined" && raw instanceof SharedArrayBuffer) ||
      ArrayBuffer.isView(raw)
    ) {
      throw new TypeError("puy: a byte array is passed as a Uint8Array");
    }
    if (v !== null && typeof v === "object" && Object.hasOwn(v, BYTES_KEY)) {
      throw new TypeError('puy: the key "\\u0000" of an object cannot be passed');
    }
    return v;
  });
}

// The value of the JSON `text` of an answer (undefined for none), its byte arrays from `blobs`.
function decodeCallValue(text, blobs) {
  if (text === "") {
    return undefined;
  }
  return JSON.parse(text, function (key, v) {
    if (v !== null && typeof v === "object" && !Array.isArray(v)) {
      const keys = Object.keys(v);
      if (keys.length === 1 && keys[0] === BYTES_KEY) {
        return blobs[v[BYTES_KEY]];
      }
    }
    return v;
  });
}

// The bytes of a call for `puy_call_take` (`decode_call` of call.rs): the number, the name, the
// JSON of the arguments and the byte arrays, each with its length (4 bytes, little-endian).
function encodeCall(id, name, args) {
  const blobs = [];
  const parts = [encoder.encode(name), encoder.encode(encodeCallValue(args, blobs))];
  const size = 4 + parts.reduce((n, p) => n + 4 + p.length, 0) + 4 + blobs.reduce((n, b) => n + 4 + b.length, 0);
  const bytes = new Uint8Array(size);
  const view = new DataView(bytes.buffer);
  let at = 0;
  const putLen = (n) => {
    view.setUint32(at, n, true);
    at += 4;
  };
  const put = (b) => {
    putLen(b.length);
    bytes.set(b, at);
    at += b.length;
  };
  putLen(id);
  parts.forEach(put);
  putLen(blobs.length);
  blobs.forEach(put);
  return bytes;
}

// Reads the answer of `puy_call_reply` (`encode_reply` of call.rs): settles the promise of `call`.
function settleCall(call, status, bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 0;
  const take = () => {
    const n = view.getUint32(at, true);
    at += 4;
    const b = bytes.subarray(at, at + n);
    at += n;
    return b;
  };
  const text = () => new TextDecoder("utf-8").decode(take());
  if (status === CALL_ERROR) {
    const className = text();
    call.reject(new PuyCallError(className, text()));
    return;
  }
  const json = text();
  const count = view.getUint32(at, true);
  at += 4;
  const blobs = [];
  for (let i = 0; i < count; i++) {
    blobs.push(take().slice());
  }
  call.resolve(decodeCallValue(json, blobs));
}

const callSection = {
  imports(rt) {
    return {
      puy_call_wait(op) {
        const calls = rt.calls;
        const ready = new Promise((resolve) => {
          calls.waiting.set(op, resolve);
        });
        if (calls.queue.length > 0) {
          calls.wake();
        }
        rt.begin(op, ready, () => [0, null], () => [0, null], () => {
          calls.waiting.delete(op);
        });
      },
      puy_call_take(ptr, cap) {
        const calls = rt.calls;
        const head = calls.queue[0];
        if (head === undefined) {
          return 0;
        }
        const len = head.bytes.length;
        if (len <= cap) {
          rt.bytes().set(head.bytes, ptr);
          calls.queue.shift();
          head.bytes = null;
          calls.taken.set(head.id, head);
        }
        return len;
      },
      puy_call_reply(id, status, ptr, len) {
        const calls = rt.calls;
        const call = calls.taken.get(id);
        if (call === undefined) {
          return;
        }
        calls.taken.delete(id);
        try {
          settleCall(call, status, rt.readBytes(ptr, len));
        } catch (e) {
          call.reject(e);
        }
      },
    };
  },
  // The queue of the calls, and `run.call`
  attach(rt, run) {
    const calls = {
      // Not taken by the runtime yet: { id, bytes, resolve, reject }
      queue: [],
      // Taken, not answered: number -> the call
      taken: new Map(),
      nextId: 1,
      closed: false,
      // The operations `puy_call_wait` that wait (one for each isolate in `TBrowser.Run`):
      // number -> resolve
      waiting: new Map(),
      // Wakes every waiting receive: the first to run takes the call
      wake() {
        const all = [...this.waiting.values()];
        this.waiting.clear();
        for (const resolve of all) {
          resolve();
        }
      },
      // The program ended: the calls not answered are rejected
      close() {
        this.closed = true;
        const error = () => new Error("puy: the program ended before it answered the call");
        for (const call of [...this.queue, ...this.taken.values()]) {
          call.reject(error());
        }
        this.queue = [];
        this.taken.clear();
      },
    };
    rt.calls = calls;
    run.call = (name, ...args) => {
      if (typeof name !== "string") {
        return Promise.reject(new TypeError("puy: the name of the function is not a string"));
      }
      if (calls.closed || rt.settled) {
        return Promise.reject(new Error("puy: the program has ended"));
      }
      const id = calls.nextId;
      // The numbers are 32 bits in the bytes of a call (0 is not used)
      calls.nextId = (calls.nextId % 0xffffffff) + 1;
      let bytes;
      try {
        bytes = encodeCall(id, name, args);
      } catch (e) {
        return Promise.reject(e);
      }
      return new Promise((resolve, reject) => {
        calls.queue.push({ id, bytes, resolve, reject });
        calls.wake();
      });
    };
  },
  end(rt) {
    rt.calls?.close();
  },
  abandon(rt) {
    rt.calls?.close();
  },
};
// ---- end call ----

// ---- sqlite (M6-59) ----
const sqliteSection = {
  imports(rt) {
    return {};
  },
};
// ---- end sqlite ----

// ---- serve (M6-109) ----
// The receiver of the requests of the page (docs/design/wasm.md 4.13.4, crates/puy-runtime-web/src/serve.rs):
// `run.network.fetch(port, request)` hands a request to the server of the program that listens on
// the port of the network inside the page (`THttpServer.Run` opens a queue for each port) and
// resolves with its `Response`. The section sockets is told the ports with a queue (the event
// "serve").

// The flag of a request that has a body (`decode_head` of serve/receiver.rs)
const SERVE_HAS_BODY = 1;
// The status of a completion that failed: the bytes are the text of the failure
const SERVE_FAILED = 1;
// The status of `puy_serve_wait` when the queue ended
const SERVE_CLOSED = 1;
// The statuses of a response without a body (the null body statuses of the Fetch standard)
const SERVE_NULL_BODY = new Set([101, 103, 204, 205, 304]);

// The answer to a request no server takes: no program listens on the port, the server stopped
// taking requests, or the program ended (docs/design/wasm.md 5.12.4).
function serveUnserved(port) {
  return new Response(`No server listens on port ${port}: run the program first.\n`, {
    status: 503,
    headers: { "Content-Type": "text/plain; charset=utf-8" },
  });
}

// The bytes of a request for `puy_serve_take` (`decode_head` of serve/receiver.rs): the
// number, the flags, the method, the scheme, the authority, the path with the query and the
// headers, each text with its length (4 bytes, little-endian).
function encodeServeRequest(handle, request) {
  const url = new URL(request.url);
  const parts = [];
  const u32 = (n) => {
    const b = new Uint8Array(4);
    new DataView(b.buffer).setUint32(0, n, true);
    parts.push(b);
  };
  const put = (b) => {
    u32(b.length);
    parts.push(b);
  };
  u32(handle);
  parts.push(Uint8Array.of(request.body !== null ? SERVE_HAS_BODY : 0));
  put(encoder.encode(request.method));
  put(encoder.encode(url.protocol.slice(0, -1)));
  put(encoder.encode(url.host));
  put(encoder.encode(url.pathname + url.search));
  const headers = [...request.headers];
  u32(headers.length);
  for (const [name, value] of headers) {
    put(encoder.encode(name));
    // A header value is a byte string: its bytes, which the runtime reads as UTF-8
    put(Uint8Array.from(value, (c) => c.charCodeAt(0) & 0xff));
  }
  const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.length;
  }
  return all;
}

// The headers of `puy_serve_respond` (`encode_headers` of serve/receiver.rs), each value as
// the byte string of its UTF-8 bytes.
function decodeServeHeaders(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 0;
  const len = () => {
    const n = view.getUint32(at, true);
    at += 4;
    return n;
  };
  const part = () => {
    const n = len();
    const b = bytes.subarray(at, at + n);
    at += n;
    return b;
  };
  const headers = new Headers();
  for (let i = len(); i > 0; i--) {
    const name = new TextDecoder("utf-8").decode(part());
    let value = "";
    for (const byte of part()) {
      value += String.fromCharCode(byte);
    }
    headers.append(name, value);
  }
  return headers;
}

// One request of `run.network.fetch`, from its queue to the end of its response.
class ServeExchange {
  constructor(port, request, resolve, reject) {
    this.port = port;
    this.request = request;
    this.resolve = resolve;
    this.reject = reject;
    // The bytes of `puy_serve_take`, made once the runtime asks for them
    this.bytes = null;
    this.reader = null;
    this.answered = false;
    this.done = false;
    // The body of the response (none for a status without one)
    this.controller = null;
    this.gone = false;
    // What waits for the client to take more (`puy_serve_write`) or to go away
    // (`puy_serve_closed`)
    this.pulls = [];
    this.goneWaiters = [];
  }

  // The client took a piece: the waiting write may go on.
  pulled() {
    const pulls = this.pulls;
    this.pulls = [];
    pulls.forEach((resolve) => resolve());
  }

  // The client canceled the body of the response.
  goAway() {
    this.gone = true;
    this.pulled();
    const waiters = this.goneWaiters;
    this.goneWaiters = [];
    waiters.forEach((resolve) => resolve());
  }

  // The request ends: the rest of its body is not read.
  end() {
    this.done = true;
    const body = this.reader ?? this.request.body;
    if (body !== null && !(body instanceof ReadableStream && body.locked)) {
      body.cancel().catch(() => {});
    }
  }

  // Unanswered, the request fails with `message`; answered, the body of the response does.
  fail(message) {
    if (this.done) {
      return;
    }
    this.end();
    if (!this.answered) {
      this.reject(new Error(message));
    } else if (this.controller !== null) {
      try {
        this.controller.error(new Error(message));
      } catch {
        // The client canceled the body already
      }
    }
    this.goAway();
  }
}

// The queues of the ports and the requests being answered, for a run: created when `start`
// attaches `run.network.fetch`.
function serveOf(rt) {
  rt.serve ??= {
    // number -> { port, queue, waiting (op -> resolve), wake() }
    lanes: new Map(),
    // port -> the lane that takes its requests
    ports: new Map(),
    nextLane: 1,
    // The exchanges the runtime took and did not end
    active: new Set(),
    ended: false,
  };
  return rt.serve;
}

// Tells the other sections whether a request to `port` reaches a server (the port has a queue).
function tellServed(rt, port) {
  rt.emit("serve", port, serveOf(rt).ports.has(port));
}

// Answers the requests of `lane` that no server took (503).
function closeServeLane(lane) {
  for (const exchange of lane.queue) {
    exchange.end();
    exchange.resolve(serveUnserved(lane.port));
  }
  lane.queue = [];
}

// The run ended: every request is answered 503 or failed.
function endServe(rt) {
  const serve = serveOf(rt);
  serve.ended = true;
  for (const lane of serve.lanes.values()) {
    closeServeLane(lane);
  }
  serve.lanes.clear();
  const ports = [...serve.ports.keys()];
  serve.ports.clear();
  for (const port of ports) {
    tellServed(rt, port);
  }
  for (const exchange of serve.active) {
    exchange.fail(
      exchange.answered
        ? "puy: the program ended before its response did"
        : "puy: the program ended before it answered the request",
    );
  }
  serve.active.clear();
}

const serveSection = {
  imports(rt) {
    const serve = () => serveOf(rt);
    const exchange = (handle) => rt.get(handle);
    return {
      puy_serve_open(port) {
        const p = serve();
        const id = p.nextLane++;
        const lane = {
          port,
          queue: [],
          waiting: new Map(),
          // Wakes every waiting take (`closed`: the queue ended): the first to run takes the
          // request
          wake(closed = false) {
            const all = [...this.waiting.values()];
            this.waiting.clear();
            all.forEach((resolve) => resolve(closed));
          },
        };
        p.lanes.set(id, lane);
        const served = p.ports.has(port);
        p.ports.set(port, lane);
        if (!served) {
          tellServed(rt, port);
        }
        return id;
      },
      puy_serve_close(id) {
        const p = serve();
        const lane = p.lanes.get(id);
        if (lane === undefined) {
          return;
        }
        p.lanes.delete(id);
        const served = p.ports.get(lane.port) === lane;
        if (served) {
          p.ports.delete(lane.port);
        }
        closeServeLane(lane);
        lane.wake(true);
        if (served) {
          tellServed(rt, lane.port);
        }
      },
      puy_serve_wait(op, id) {
        const lane = serve().lanes.get(id);
        // A queue that ended (or never was) has no request to come: status 1
        const ready =
          lane === undefined
            ? Promise.resolve(true)
            : new Promise((resolve) => {
                lane.waiting.set(op, resolve);
              });
        if (lane !== undefined && lane.queue.length > 0) {
          lane.wake();
        }
        rt.begin(op, ready, (closed) => [closed ? SERVE_CLOSED : 0, null], () => [0, null], () => {
          lane?.waiting.delete(op);
        });
      },
      puy_serve_take(id, ptr, cap) {
        const p = serve();
        const head = p.lanes.get(id)?.queue[0];
        if (head === undefined) {
          return 0;
        }
        head.bytes ??= encodeServeRequest(rt.put(head), head.request);
        const len = head.bytes.length;
        if (len <= cap) {
          rt.bytes().set(head.bytes, ptr);
          p.lanes.get(id).queue.shift();
          head.bytes = null;
          p.active.add(head);
        }
        return len;
      },
      puy_serve_read(op, handle) {
        const e = exchange(handle);
        let piece;
        if (e.request.body === null) {
          piece = Promise.resolve(new Uint8Array(0));
        } else {
          e.reader ??= e.request.body.getReader();
          piece = readPiece(e.reader);
        }
        rt.begin(
          op,
          piece,
          (bytes) => [0, bytes],
          (err) => [SERVE_FAILED, encoder.encode(String(err?.message ?? err))],
          () => {},
        );
      },
      puy_serve_respond(handle, status, ptr, len) {
        const e = exchange(handle);
        e.answered = true;
        let response;
        try {
          const headers = decodeServeHeaders(rt.readBytes(ptr, len));
          let body = null;
          if (!SERVE_NULL_BODY.has(status)) {
            body = new ReadableStream({
              start(controller) {
                e.controller = controller;
              },
              pull() {
                e.pulled();
              },
              cancel() {
                e.goAway();
              },
            });
          }
          response = new Response(body, { status, headers });
        } catch (err) {
          // A head the Fetch API does not take (a status out of its range): the request fails
          e.end();
          e.goAway();
          e.reject(err);
          serve().active.delete(e);
          return;
        }
        e.resolve(response);
      },
      puy_serve_write(op, handle, ptr, len) {
        const e = exchange(handle);
        let taken = Promise.resolve();
        if (!e.gone && !e.done && e.controller !== null) {
          e.controller.enqueue(rt.readBytes(ptr, len));
          if (e.controller.desiredSize <= 0) {
            taken = new Promise((resolve) => e.pulls.push(resolve));
          }
        }
        const result = () =>
          e.gone ? [SERVE_FAILED, encoder.encode("the client of the page went away")] : [0, null];
        rt.begin(op, taken, result, result, () => {});
      },
      puy_serve_finish(handle) {
        const e = exchange(handle);
        if (e.done) {
          return;
        }
        e.end();
        serve().active.delete(e);
        try {
          e.controller?.close();
        } catch {
          // The client canceled the body already
        }
      },
      puy_serve_closed(op, handle) {
        const e = exchange(handle);
        const gone = e.gone ? Promise.resolve() : new Promise((resolve) => e.goneWaiters.push(resolve));
        rt.begin(op, gone, () => [0, null], () => [0, null], () => {});
      },
      puy_serve_abandon(handle) {
        const e = exchange(handle);
        if (e === undefined) {
          return;
        }
        serve().active.delete(e);
        e.fail(e.answered ? "puy: the server cut the response short" : "puy: the server ended the request without an answer");
      },
    };
  },
  // `run.network.fetch(port, request)`: `request` is a `Request`, or the arguments of
  // `new Request`
  attach(rt, run) {
    const serve = serveOf(rt);
    run.network.fetch = (port, input, init) => {
      let request;
      try {
        checkPort(port);
        request = input instanceof Request && init === undefined ? input : new Request(input, init);
      } catch (e) {
        return Promise.reject(e);
      }
      const lane = serve.ended || rt.settled ? undefined : serve.ports.get(port);
      if (lane === undefined) {
        request.body?.cancel().catch(() => {});
        return Promise.resolve(serveUnserved(port));
      }
      return new Promise((resolve, reject) => {
        lane.queue.push(new ServeExchange(port, request, resolve, reject));
        lane.wake();
      });
    };
  },
  end(rt) {
    endServe(rt);
  },
  abandon(rt) {
    endServe(rt);
  },
};
// ---- end serve ----

// ---- sockets (M6-109) ----
// TCP and the resolution of names (docs/design/wasm.md 4.13.5, crates/puy-runtime-web/src/sockets.rs):
// the options `network.loopback` (the network inside the page, in the runtime), `network.connect`
// and `network.resolve` go to the runtime as the bits of the export `puy_network`. A connection of
// `network.connect` and one of `run.network.connect(port)` are a pair of byte streams in the table
// of values. The listeners of the page and the ports with a queue of the section serve are told to
// `network.onListeners`.

// The bits of `puy_network` (crates/puy-runtime-web/src/sockets.rs)
const NET_LOOPBACK = 1;
const NET_CONNECT = 2;
const NET_RESOLVE = 4;
// The statuses of the completions
const SOCK_FAILED = 1;
const SOCK_NOT_STREAMS = 2;
const SOCK_NOT_ADDRESSES = 2;
// The bytes a stream of `run.network.connect` holds each way before a write waits for the reader
const SOCK_BUFFER = 65536;

// What `network.connect` / `network.resolve` gave that is not what they give.
class SockNotGiven extends Error {}

// A pair of byte streams: what is read a piece at a time, and what is written.
class SockStreams {
  constructor(readable, writable) {
    this.reader = readable.getReader();
    this.writer = writable.getWriter();
    // The read not taken by the runtime yet (a read it gave up waits for the next one)
    this.reading = null;
    // The writing ended (`shutdown`), and the streams closed
    this.ended = false;
    this.closed = false;
  }

  read() {
    this.reading ??= readPiece(this.reader);
    return this.reading;
  }

  async write(bytes) {
    await this.writer.ready;
    await this.writer.write(bytes);
  }

  // The peer reads the end once it read what was written.
  shutdown() {
    if (!this.ended) {
      this.ended = true;
      this.writer.close().catch(() => {});
    }
  }

  // Closes as TCP does: the rest is not read, and the peer reads the end of what was written.
  close() {
    if (this.closed) {
      return;
    }
    this.closed = true;
    this.reader.cancel().catch(() => {});
    this.shutdown();
  }
}

// The streams of `value` given by `network.connect`.
function sockStreamsOf(value) {
  if (typeof value?.readable?.getReader !== "function" || typeof value?.writable?.getWriter !== "function") {
    throw new SockNotGiven("network.connect did not give { readable, writable }");
  }
  return new SockStreams(value.readable, value.writable);
}

// The table of the listeners, the connections waiting for them and the streams in use, for a run.
function socketsOf(rt) {
  rt.sockets ??= {
    // The ports of the listeners of the page
    listening: new Set(),
    // The ports whose server takes the requests of `run.network.fetch` (the section serve)
    http: new Set(),
    // port -> the streams of `run.network.connect` the runtime has not taken
    queues: new Map(),
    // port -> the operations `puy_sock_wait` that wait (op -> resolve)
    waiting: new Map(),
    // The streams of the run not closed, closed when it ends
    live: new Set(),
    ended: false,
    // What `onListeners` was told last, and whether a microtask will tell it
    told: "[]",
    telling: false,
  };
  return rt.sockets;
}

// Tells `network.onListeners` the listeners of the page, `{ port, http }` in ascending order,
// when they differ from what it was told last. It is called from a microtask, out of the import
// that changed them, so that it may call `run.network` or throw.
function tellListeners(rt) {
  const s = socketsOf(rt);
  if (!rt.network?.onListeners || s.telling) {
    return;
  }
  s.telling = true;
  queueMicrotask(() => {
    s.telling = false;
    const ports = [...new Set([...s.listening, ...s.http])].sort((a, b) => a - b);
    const listeners = ports.map((port) => ({ port, http: s.http.has(port) }));
    const text = JSON.stringify(listeners);
    if (text !== s.told) {
      s.told = text;
      rt.network.onListeners(listeners);
    }
  });
}

// Wakes the operations that wait for a connection to `port`.
function wakeSockWaiters(s, port) {
  const waiting = s.waiting.get(port);
  if (waiting === undefined) {
    return;
  }
  s.waiting.delete(port);
  for (const resolve of waiting.values()) {
    resolve();
  }
}

// Fails the connections to `port` the runtime has not taken.
function dropSockQueue(s, port) {
  for (const streams of s.queues.get(port) ?? []) {
    streams.close();
  }
  s.queues.delete(port);
}

// The run ended: the streams close, and the listeners are gone.
function endSockets(rt) {
  const s = socketsOf(rt);
  s.ended = true;
  for (const port of [...s.queues.keys()]) {
    dropSockQueue(s, port);
  }
  for (const streams of s.live) {
    streams.close();
  }
  s.live.clear();
  s.listening.clear();
  s.http.clear();
  tellListeners(rt);
}

const socketsSection = {
  // Gives the runtime the network of `network` (the export `puy_network`), before the `HostSet` of
  // the run is made
  init(rt) {
    const n = rt.network;
    const flags = (n.loopback ? NET_LOOPBACK : 0) | (n.connect ? NET_CONNECT : 0) | (n.resolve ? NET_RESOLVE : 0);
    if (flags !== 0) {
      if (typeof rt.exports.puy_network !== "function") {
        throw new Error("puy: the runtime has no network for `network`");
      }
      rt.exports.puy_network(flags);
    }
    rt.on("serve", (port, served) => {
      const s = socketsOf(rt);
      if (served) {
        s.http.add(port);
      } else {
        s.http.delete(port);
      }
      tellListeners(rt);
    });
  },
  imports(rt) {
    const streams = (handle) => rt.get(handle);
    return {
      puy_sock_listen(port) {
        socketsOf(rt).listening.add(port);
        tellListeners(rt);
      },
      puy_sock_unlisten(port) {
        const s = socketsOf(rt);
        s.listening.delete(port);
        dropSockQueue(s, port);
        tellListeners(rt);
      },
      puy_sock_wait(op, port) {
        const s = socketsOf(rt);
        const waiting = s.waiting.get(port) ?? new Map();
        s.waiting.set(port, waiting);
        const ready = new Promise((resolve) => {
          waiting.set(op, resolve);
        });
        if ((s.queues.get(port)?.length ?? 0) > 0) {
          wakeSockWaiters(s, port);
        }
        rt.begin(op, ready, () => [0, null], () => [0, null], () => {
          s.waiting.get(port)?.delete(op);
        });
      },
      puy_sock_take(port) {
        const s = socketsOf(rt);
        const queue = s.queues.get(port);
        const first = queue?.shift();
        if (first === undefined) {
          return 0;
        }
        if (queue.length === 0) {
          s.queues.delete(port);
        }
        s.live.add(first);
        return rt.put(first);
      },
      puy_sock_connect(op, ptr, len, port) {
        const address = rt.readText(ptr, len);
        let promise;
        try {
          promise = Promise.resolve(rt.network.connect({ address, port }));
        } catch (e) {
          promise = Promise.reject(e);
        }
        rt.begin(
          op,
          promise.then(sockStreamsOf),
          (pair) => {
            // Given up meanwhile, or the run ended: the streams are closed
            if (!rt.operations.has(op) || rt.settled) {
              pair.close();
              return [0, null];
            }
            socketsOf(rt).live.add(pair);
            const bytes = new Uint8Array(4);
            new DataView(bytes.buffer).setUint32(0, rt.put(pair), true);
            return [0, bytes];
          },
          (e) => (e instanceof SockNotGiven ? [SOCK_NOT_STREAMS, encoder.encode(e.message)] : [SOCK_FAILED, null]),
          () => {},
        );
      },
      puy_sock_resolve(op, ptr, len) {
        const name = rt.readText(ptr, len);
        let promise;
        try {
          promise = Promise.resolve(rt.network.resolve(name));
        } catch (e) {
          promise = Promise.reject(e);
        }
        rt.begin(
          op,
          promise.then((addresses) => {
            // Each address crosses as a line of its own
            if (!Array.isArray(addresses) || !addresses.every((a) => typeof a === "string" && a !== "" && !a.includes("\n"))) {
              throw new SockNotGiven("network.resolve did not give an array of addresses");
            }
            return addresses;
          }),
          (addresses) => [0, encoder.encode(addresses.join("\n"))],
          (e) => (e instanceof SockNotGiven ? [SOCK_NOT_ADDRESSES, encoder.encode(e.message)] : [SOCK_FAILED, null]),
          () => {},
        );
      },
      puy_sock_read(op, handle) {
        const pair = streams(handle);
        rt.begin(
          op,
          pair.read(),
          (piece) => {
            // The runtime takes the piece only if it still waits: else it stays for the next read
            if (rt.operations.has(op)) {
              pair.reading = null;
            }
            return [0, piece];
          },
          (e) => {
            if (rt.operations.has(op)) {
              pair.reading = null;
            }
            return [SOCK_FAILED, encoder.encode(String(e?.message ?? e))];
          },
          () => {},
        );
      },
      puy_sock_write(op, handle, ptr, len) {
        const pair = streams(handle);
        // Copied now: the runtime's buffer is gone when the write goes later
        const bytes = rt.readBytes(ptr, len);
        rt.begin(op, pair.write(bytes), () => [0, null], (e) => [SOCK_FAILED, encoder.encode(String(e?.message ?? e))], () => {});
      },
      puy_sock_shutdown(handle) {
        streams(handle)?.shutdown();
      },
      puy_sock_close(handle) {
        const pair = streams(handle);
        if (pair !== undefined) {
          pair.close();
          socketsOf(rt).live.delete(pair);
        }
      },
    };
  },
  // `run.network.connect(port)`: a connection from JavaScript to the listener of the page on
  // `port`, resolved with its streams `{ readable, writable }` as soon as it waits for the
  // listener
  attach(rt, run) {
    run.network.connect = (port) => {
      try {
        checkPort(port);
      } catch (e) {
        return Promise.reject(e);
      }
      const s = socketsOf(rt);
      if (s.ended || rt.settled || !s.listening.has(port)) {
        return Promise.reject(new Error(`puy: no listener of the page is on port ${port}`));
      }
      const strategy = () => new ByteLengthQueuingStrategy({ highWaterMark: SOCK_BUFFER });
      // What JavaScript writes, which the program reads, and the other way
      const toPage = new TransformStream({}, strategy(), strategy());
      const fromPage = new TransformStream({}, strategy(), strategy());
      const queue = s.queues.get(port) ?? [];
      s.queues.set(port, queue);
      queue.push(new SockStreams(toPage.readable, fromPage.writable));
      wakeSockWaiters(s, port);
      return Promise.resolve({ readable: fromPage.readable, writable: toPage.writable });
    };
  },
  end(rt) {
    endSockets(rt);
  },
  abandon(rt) {
    endSockets(rt);
  },
};
// ---- end sockets ----

const SECTIONS = [core, fetchSection, websocketSection, callSection, sqliteSection, serveSection, socketsSection];
