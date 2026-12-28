// The glue of the browser runtime of Puy (docs/spec/web.md): an ES module written by hand, not
// generated. It loads the runtime (`.wasm`) and the program (`.puyc`), gives the runtime the
// imports of the module `puy` and drives its loop, yielding to the page between budgets.
//
// Only numbers and bytes of the linear memory cross to the runtime. A value of JavaScript stays
// in the table of values here, and the runtime holds its number (docs/design/wasm.md 4.1).
//
// The glue is split into sections, one per feature (core, fetch, websocket, call, sqlite, serve,
// sockets, clock, stdin, signals, process, listeners, pipes, canvas; docs/spec/web.md 2). A section is an
// object with `imports(rt)` and, if it needs them, `init(rt, options)`, `end(rt)`, `attach(rt, run)`
// (adds methods to the promise `start` returns), `flush(rt)` (after `end`: a promise the end of the
// run waits for, or null), `record(rt, tag, data, request)` (a record of the request of a child
// that the section process does not read) and `abandon(rt)` (the program did not start). An item adds lines only
// inside its own section, between its marks. The part `workers` is not a section of a run: it holds
// the Workers that run children (`workerProcesses`), whose script is this file too.

// The version of the runtime this glue goes with: a runtime of another version is refused.
export const VERSION = "0.4.0";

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

// Runs a program and resolves with `{ exitCode, signal, report }` when it ends (`signal`: the name
// of the signal that ended it, or null; `report`: the reports of the end, also written to standard
// error). The options are in docs/spec/web.md 4. The sections
// may add methods to the promise returned (`attach`), which work while the program runs.
export function start(options = {}) {
  refuseInWorkerRole();
  return launch(options ?? {}).run;
}

// `start`, with the state of the run too.
function launch(options) {
  const rt = new Runtime(options);
  const run = (async () => {
    try {
      const unpack = unpacker(options);
      const [module, payload] = await Promise.all([
        compileRuntime(options.wasm, unpack),
        bytesOf(options.payload, "payload").then((bytes) => unpack(bytes, "payload")),
      ]);
      // The section process starts the same program again with them
      rt.module = module;
      rt.payload = payload;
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
  return { rt, run };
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
  // A pipe (`stdin: { pipe: true }`) is the section stdin's (M7-9)
  if (options.stdin !== undefined && options.stdin !== null && !isStdinPipe(options.stdin)) {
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
    // The module and the program `start` loaded
    this.module = null;
    this.payload = null;
    // Settles the promise of `start`, while the last output is still being taken (`flushThen`)
    this.whenFlushed = null;
    this.timer = null;
    this.scheduled = false;
    this.channel = null;
    // The program runs (`puy_start` started it)
    this.started = false;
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
    // Before the sections start: options that are not ones refuse the start, which then
    // abandons the sections (`start`)
    const options = encodeOptions(this.options);
    for (const section of SECTIONS) {
      section.init?.(this, this.options);
    }
    return new Promise((resolve, reject) => {
      this.resolve = resolve;
      this.reject = reject;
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
        releaseOutputs(this);
        reject(new Error("puy: cannot put `files` in a file system: a path is empty, or a file is where a directory must be"));
      } else if (code === RUN_DONE) {
        this.finish();
      } else if (code !== undefined) {
        this.started = true;
        // The section signals sends what came before (M7-43)
        this.emit("started");
        this.schedule();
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
      // The section clock follows whether the run waits (M7-8)
      this.emit("run", code);
      if (this.settled) {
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
    this.flushThen(() => this.resolve(this.result ?? { exitCode: 101, signal: null, report: "" }));
  }

  // The signal `number` ends the run at once: nothing of the program runs any more, and what it
  // wrote and nobody has taken is not waited for.
  endBy(number) {
    this.result = { exitCode: 128 + number, signal: SIGNAL_NAMES[number], report: "" };
    if (!this.settled) {
      this.finish();
    }
    this.flushed();
  }

  // Calls `done` once the sections have handed on the last output (at once when none waits).
  flushThen(done) {
    this.whenFlushed = done;
    const waits = SECTIONS.map((section) => section.flush?.(this) ?? null).filter((wait) => wait !== null);
    if (waits.length === 0) {
      this.flushed();
    } else {
      Promise.all(waits).then(() => this.flushed());
    }
  }

  flushed() {
    const done = this.whenFlushed;
    this.whenFlushed = null;
    done?.();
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
    // Not kept from the page by a stream nobody reads, which closes once it has taken the rest
    this.flushThen(() => {});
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
      puy_exit(code, signal, ptr, len) {
        rt.result = { exitCode: code, signal: SIGNAL_NAMES[signal] ?? null, report: rt.readText(ptr, len) };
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
  // `run.network`, to which the sections serve and sockets add (M6-109)
  attach(rt, run) {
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

// Hands `request` to the server of this run on `port`, and resolves with its response: 503 when
// there is none. `request` is a `Request`, or has the parts of one that are used.
function serveRequest(rt, port, request) {
  const serve = serveOf(rt);
  const lane = serve.ended || rt.settled ? undefined : serve.ports.get(port);
  if (lane === undefined) {
    request.body?.cancel().catch(() => {});
    return Promise.resolve(serveUnserved(port));
  }
  return new Promise((resolve, reject) => {
    lane.queue.push(new ServeExchange(port, request, resolve, reject));
    lane.wake();
  });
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
      if (!serve.ports.has(port) && !serve.ended && !rt.settled && treeOf(rt) !== null) {
        // The server may be in another process of the tree
        return fetchInTree(rt, port, request);
      }
      return serveRequest(rt, port, request);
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
// `network.onListeners`. The listeners themselves are those of the section listeners.

// The bits of `puy_network` (crates/puy-runtime-web/src/sockets.rs)
const NET_LOOPBACK = 1;
const NET_CONNECT = 2;
const NET_RESOLVE = 4;
const NET_TREE = 8;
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

  // The runtime takes what the promise `reading` of `read` gave; false when another read has.
  take(reading) {
    if (this.reading !== reading) {
      return false;
    }
    this.reading = null;
    return true;
  }

  async write(bytes) {
    await this.writer.ready;
    await this.writer.write(bytes);
  }

  // Calls `f` once what is written has nowhere to go.
  onBroken(f) {
    this.writer.closed.catch(f);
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

// The ports listened on and the streams in use, for a run.
function socketsOf(rt) {
  rt.sockets ??= {
    // The ports of the listeners of the page, and those whose server takes the requests of
    // `run.network.fetch` (the section serve). In a tree of processes, its first run is told
    // those of every process, and the others none
    listening: new Set(),
    http: new Set(),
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

// The run ended: the streams close, and the listeners are gone.
function endSockets(rt) {
  const s = socketsOf(rt);
  s.ended = true;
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
    // The processes of a tree have one network, that of the first one
    const tree = treeOf(rt);
    const flags =
      ((tree ? tree.loopback : n.loopback) ? NET_LOOPBACK : 0) |
      (n.connect ? NET_CONNECT : 0) |
      (n.resolve ? NET_RESOLVE : 0) |
      (tree ? NET_TREE : 0);
    if (flags !== 0) {
      if (typeof rt.exports.puy_network !== "function") {
        throw new Error("puy: the runtime has no network for `network`");
      }
      rt.exports.puy_network(flags);
    }
    rt.on("serve", (port, served) => {
      if (tree) {
        tellTree(rt, { do: "serve", pid: processOf(rt).pid, port, served });
        return;
      }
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
        const s = socketsOf(rt);
        s.listening.add(port);
        tellListeners(rt);
        return addListener(
          rt,
          `tcp:${port}`,
          new PageListener("", () => {
            s.listening.delete(port);
            tellListeners(rt);
          }),
        );
      },
      puy_sock_unlisten(number) {
        listenersOf(rt).numbers.get(number)?.release();
      },
      puy_sock_accept(op, number) {
        const listener = listenersOf(rt).numbers.get(number);
        let stop;
        const next = new Promise((resolve) => {
          stop = listener.wait(resolve);
        });
        rt.begin(
          op,
          next,
          (conn) => {
            if (conn === null) {
              return [SOCK_FAILED, null];
            }
            // Given up meanwhile: the next accept takes it
            if (!rt.operations.has(op)) {
              listener.putBack(conn);
              return [0, null];
            }
            const streams = new AcceptedStreams(rt, conn, listener);
            socketsOf(rt).live.add(streams);
            const handle = procWords(rt.put(streams));
            return [0, Uint8Array.of(...handle, ...encoder.encode(conn.ends))];
          },
          () => [SOCK_FAILED, null],
          stop,
        );
      },
      puy_sock_return(_number, handle) {
        const streams = rt.get(handle);
        socketsOf(rt).live.delete(streams);
        // The listener may be closed meanwhile, and its number gone
        streams.listener.putBack(streams.conn);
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
        // The runtime takes the piece only if it still waits: else it stays for the next read. Of
        // several reads that wait for it, one takes it and the others wait for the next
        const next = async () => {
          for (;;) {
            const reading = pair.read();
            const piece = await reading;
            if (!rt.operations.has(op) || pair.take(reading)) {
              return piece;
            }
          }
        };
        rt.begin(
          op,
          next(),
          (piece) => [0, piece],
          (e) => [SOCK_FAILED, encoder.encode(String(e?.message ?? e))],
          () => {},
        );
      },
      puy_sock_write(op, handle, ptr, len) {
        const pair = streams(handle);
        // Copied now: the runtime's buffer is gone when the write goes later
        const bytes = rt.readBytes(ptr, len);
        // An end of a pipe inside the page writes no more of it once the runtime gave it up
        const turn = { over: false };
        const stop = () => {
          turn.over = true;
        };
        rt.begin(op, pair.write(bytes, turn), () => [0, null], (e) => [SOCK_FAILED, encoder.encode(String(e?.message ?? e))], stop);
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
      const refused = () => new Error(`puy: no listener of the page is on port ${port}`);
      const over = s.ended || rt.settled;
      if (!over && treeOf(rt)?.loopback) {
        return connectInTree(rt, `tcp:${port}`, "").then((conn) => {
          if (conn === null) {
            throw refused();
          }
          return openConnection(rt, conn);
        });
      }
      const listener = listenersOf(rt).keys.get(`tcp:${port}`);
      if (over || listener === undefined) {
        return Promise.reject(refused());
      }
      const strategy = () => new ByteLengthQueuingStrategy({ highWaterMark: SOCK_BUFFER });
      // What JavaScript writes, which the program reads, and the other way
      const toPage = new TransformStream({}, strategy(), strategy());
      const fromPage = new TransformStream({}, strategy(), strategy());
      listener.give({ streams: new SockStreams(toPage.readable, fromPage.writable), ends: "" });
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

// ---- clock (M7-8) ----
// The clock of a run that JavaScript moves on by hand (docs/spec/web.md 4.11): the option `clock`
// and `run.clock`. The runtime keeps the clock (crates/puy-runtime-web/src/clock.rs); the glue
// keeps a copy of its times for `now()`, and of the program's next timer for `nextTimer()`,
// which it asks for after each run of the loop. The moves go one after another: each first lets
// the program run until it waits (or ends), then moves the clock to an absolute time, and an
// advance lets the program run until it waits again.

// The results of the exports `puy_clock_*`
const CLOCK_DONE = 0;
const CLOCK_OUT_OF_RANGE = 1;

const CLOCK_NOT_MANUAL = "puy: the clock is not manual: start with the option clock";

// Milliseconds since the UNIX epoch of `value` (a number of milliseconds or a `Date`), or NaN.
function clockMillis(value) {
  if (value instanceof Date) {
    return value.getTime();
  }
  return typeof value === "number" ? value : NaN;
}

// `ms` rounded to the nanosecond as the runtime rounds it (crates/puy-runtime-web/src/clock.rs):
// the whole milliseconds and the fraction apart, so that a large time keeps its digits.
function clockRound(ms) {
  const whole = Math.trunc(ms);
  return whole + Math.round((ms - whole) * 1e6) / 1e6;
}

// The state of the run's clock, made when `start` is called.
function clockOf(rt) {
  if (rt.manualClock === undefined) {
    const option = rt.options.clock;
    const c = {
      manual: option !== undefined && option !== null,
      error: null,
      wall: 0,
      monotonic: 0,
      nextTimer: null,
      // The last run of the loop left the program waiting (not `RUN_MORE`)
      waiting: false,
      // What waits for the program to wait (`untilWaiting`)
      waiters: [],
      // The moves, one after another
      chain: Promise.resolve(),
      ended: false,
    };
    if (c.manual) {
      if (typeof option !== "object") {
        c.error = new TypeError("puy: `clock` is not an object");
      } else {
        c.wall = option.wall === undefined || option.wall === null ? Date.now() : clockMillis(option.wall);
        if (!Number.isFinite(c.wall)) {
          c.error = new RangeError(`puy: invalid clock.wall: ${option.wall}`);
        }
      }
    }
    rt.manualClock = c;
  }
  return rt.manualClock;
}

// Resolves when the program waits (the last run of the loop was not `RUN_MORE` and none is
// scheduled), or at once when it has ended.
function untilWaiting(rt, c) {
  if (c.ended || rt.settled || (rt.started && c.waiting && !rt.scheduled)) {
    return Promise.resolve();
  }
  return new Promise((resolve) => c.waiters.push(resolve));
}

function wakeClockWaiters(c) {
  const waiters = c.waiters;
  c.waiters = [];
  for (const resolve of waiters) {
    resolve();
  }
}

// Queues the move `move(c)` after the earlier ones: it runs once the program waits, and not
// after the program ended. A failure rejects this move only.
function queueClockMove(rt, c, move) {
  const done = c.chain.then(async () => {
    await untilWaiting(rt, c);
    if (c.ended || rt.settled) {
      return;
    }
    await move();
  });
  c.chain = done.catch(() => {});
  return done;
}

// Moves the clock on to the monotonic time `target` (milliseconds), then lets the program run
// until it waits again.
async function advanceClockTo(rt, c, ms) {
  const target = clockRound(ms);
  if (target > c.monotonic) {
    const code = rt.call(() => rt.exports.puy_clock_advance_to(target));
    if (code === undefined) {
      return;
    }
    if (code !== CLOCK_DONE) {
      throw new RangeError(`puy: the clock cannot be moved past its range (to ${target})`);
    }
    c.wall += target - c.monotonic;
    c.monotonic = target;
  }
  c.waiting = false;
  rt.schedule();
  await untilWaiting(rt, c);
}

// A promise rejected with the error of the move, or none when the clock can take it.
function refusedClockMove(c, valid, what) {
  if (!c.manual) {
    return Promise.reject(new Error(CLOCK_NOT_MANUAL));
  }
  // An option `clock` that is not one refused the start: the methods give its error
  if (c.error !== null) {
    return Promise.reject(c.error);
  }
  if (!valid) {
    return Promise.reject(new RangeError(`puy: invalid ${what}`));
  }
  return null;
}

// Throws what `now()` and `nextTimer()` throw when the clock has no times to give.
function clockReadable(c) {
  if (!c.manual) {
    throw new Error(CLOCK_NOT_MANUAL);
  }
  if (c.error !== null) {
    throw c.error;
  }
}

const clockSection = {
  imports(rt) {
    return {};
  },
  init(rt, options) {
    const c = clockOf(rt);
    if (!c.manual) {
      return;
    }
    if (c.error !== null) {
      throw c.error;
    }
    c.wall = clockRound(c.wall);
    if (rt.exports.puy_clock_manual(c.wall) !== CLOCK_DONE) {
      throw new RangeError(`puy: invalid clock.wall: ${options.clock.wall}`);
    }
    rt.on("run", (code) => {
      c.waiting = code !== RUN_MORE;
      // A trap ends the run (`rt.call`); `pump` then sees the run settled
      const next = rt.call(() => rt.exports.puy_clock_next_timer());
      if (next === undefined) {
        return;
      }
      c.nextTimer = next < 0 ? null : next;
      if (c.waiting && !rt.scheduled) {
        wakeClockWaiters(c);
      }
    });
  },
  attach(rt, run) {
    const c = clockOf(rt);
    const valid = (ms) => typeof ms === "number" && Number.isFinite(ms) && ms >= 0;
    run.clock = {
      advance(ms) {
        return (
          refusedClockMove(c, valid(ms), `time to advance the clock by: ${ms}`) ??
          queueClockMove(rt, c, () => advanceClockTo(rt, c, c.monotonic + ms))
        );
      },
      advanceTo(monotonic) {
        const isNull = monotonic === null;
        return (
          refusedClockMove(c, isNull || valid(monotonic), `monotonic time to advance the clock to: ${monotonic}`) ??
          queueClockMove(rt, c, () => advanceClockTo(rt, c, isNull ? c.monotonic : monotonic))
        );
      },
      setWall(wall) {
        const ms = clockMillis(wall);
        return (
          refusedClockMove(c, Number.isFinite(ms), `wall time: ${wall}`) ??
          queueClockMove(rt, c, async () => {
            const code = rt.call(() => rt.exports.puy_clock_set_wall(ms));
            if (code === undefined) {
              return;
            }
            if (code !== CLOCK_DONE) {
              throw new RangeError(`puy: the clock cannot be set past its range (to ${wall})`);
            }
            c.wall = clockRound(ms);
          })
        );
      },
      now() {
        clockReadable(c);
        return { wall: c.wall, monotonic: c.monotonic };
      },
      nextTimer() {
        clockReadable(c);
        return c.nextTimer;
      },
    };
  },
  end(rt) {
    const c = clockOf(rt);
    c.ended = true;
    c.nextTimer = null;
    wakeClockWaiters(c);
  },
  abandon(rt) {
    clockSection.end(rt);
  },
};
// ---- end clock ----

// ---- stdin (M7-9) ----
// The standard input that JavaScript writes to while the program runs (docs/spec/web.md 4.2):
// the option `stdin: { pipe: true, limit }` and `run.stdin`. The runtime keeps the pipe and its
// limit (crates/puy-runtime-web/src/stdin.rs); the glue keeps the writes in order, hands each to
// the pipe as far as it takes (`puy_stdin_write`), and goes on with the rest when the runtime
// tells it there is room (`puy_stdin_space`). The exports are called from microtasks, never
// inside an import (3.1).

// The limit of unread bytes of the pipe by default (the capacity of a pipe of Linux)
const STDIN_LIMIT = 65536;
// The most bytes handed to `puy_stdin_write` at once (the VM reads 64 KiB at a time)
const STDIN_PIECE = 65536;
// The results of the exports `puy_stdin_*`
const STDIN_DONE = 0;
const STDIN_REFUSED = -1;

const STDIN_NOT_PIPE = "puy: the standard input is not a pipe: start with stdin: { pipe: true }";
const STDIN_CLOSED = "puy: the standard input is closed";
const STDIN_ENDED = "puy: the program has ended";

// Whether the option `stdin` asks for a pipe: an object that is not bytes (the section checks it).
function isStdinPipe(option) {
  return typeof option === "object" && !(option instanceof ArrayBuffer) && !ArrayBuffer.isView(option);
}

// The state of the run's standard input, made when `start` is called.
function stdinOf(rt) {
  if (rt.stdinPipe === undefined) {
    const option = rt.options.stdin;
    const s = {
      pipe: option !== undefined && option !== null && isStdinPipe(option),
      error: null,
      limit: STDIN_LIMIT,
      // The writes and the close not done yet, in the order called: { bytes, at, resolve,
      // reject } or { close: true, resolve }
      queue: [],
      // The runtime has the pipe (`puy_stdin_pipe`)
      open: false,
      // `close()` was called
      closed: false,
      ended: false,
      // A microtask that writes is queued
      queued: false,
      // The pipe took fewer than all: the runtime tells when it takes more
      full: false,
      writable: null,
    };
    if (s.pipe) {
      const unknown = Object.keys(option).filter((k) => k !== "pipe" && k !== "limit");
      if (option.pipe !== true) {
        s.error = new TypeError("puy: `stdin` is not a string, bytes or { pipe: true }");
      } else if (unknown.length > 0) {
        s.error = new TypeError(`puy: unknown item of \`stdin\`: ${unknown[0]}`);
      } else if (option.limit !== undefined && option.limit !== null) {
        if (!Number.isSafeInteger(option.limit) || option.limit <= 0) {
          s.error = new RangeError(`puy: invalid stdin.limit: ${option.limit}`);
        } else {
          s.limit = option.limit;
        }
      }
    }
    rt.stdinPipe = s;
  }
  return rt.stdinPipe;
}

// Writes the queue to the pipe from a microtask (once the runtime has the pipe).
function queueStdin(rt, s) {
  if (s.queued || !s.open || s.ended) {
    return;
  }
  s.queued = true;
  queueMicrotask(() => {
    s.queued = false;
    writeStdin(rt, s);
  });
}

// Hands the queue to the pipe in order until the pipe is full or the queue is empty.
function writeStdin(rt, s) {
  while (s.queue.length > 0 && !s.full && !s.ended && !rt.settled) {
    const item = s.queue[0];
    if (item.close) {
      if (rt.call(() => rt.exports.puy_stdin_close()) === undefined) {
        return;
      }
      s.queue.shift();
      item.resolve();
      continue;
    }
    if (item.at < item.bytes.length) {
      const piece = item.bytes.subarray(item.at, item.at + Math.min(STDIN_PIECE, s.limit));
      // Full until the pipe has taken the whole piece: a `puy_stdin_space` that comes inside the
      // call (the pipe had room again at once) clears it, and is not lost
      s.full = true;
      const n = rt.call(() => rt.exports.puy_stdin_write(rt.copyIn(piece), piece.length));
      if (n === undefined) {
        return;
      }
      if (n === STDIN_REFUSED || n === piece.length) {
        s.full = false;
      }
      if (n === STDIN_REFUSED) {
        // The pipe takes nothing any more (the program is ending)
        s.queue.shift();
        item.reject(new Error(STDIN_ENDED));
        continue;
      }
      item.at += n;
      if (n < piece.length) {
        // `puy_stdin_space` writes on (it may already have queued that)
        return;
      }
      if (item.at < item.bytes.length) {
        continue;
      }
    }
    s.queue.shift();
    item.resolve();
  }
}

// Rejects what waits in the queue: the program ended (or never started).
function endStdin(rt) {
  const s = stdinOf(rt);
  s.ended = true;
  const queue = s.queue;
  s.queue = [];
  for (const item of queue) {
    if (item.close) {
      item.resolve();
    } else {
      item.reject(new Error(STDIN_ENDED));
    }
  }
}

// `run.stdin.write(data)`: resolves once the pipe has taken all of `data`.
function writeStdinData(rt, s, data) {
  if (!s.pipe) {
    return Promise.reject(new Error(STDIN_NOT_PIPE));
  }
  if (s.error !== null) {
    return Promise.reject(s.error);
  }
  let bytes;
  if (typeof data === "string") {
    bytes = encoder.encode(data);
  } else if (data instanceof Uint8Array) {
    bytes = data.slice();
  } else {
    return Promise.reject(new TypeError("puy: what is written to the standard input is not a string or a Uint8Array"));
  }
  if (s.ended) {
    return Promise.reject(new Error(STDIN_ENDED));
  }
  if (s.closed) {
    return Promise.reject(new Error(STDIN_CLOSED));
  }
  return new Promise((resolve, reject) => {
    s.queue.push({ bytes, at: 0, resolve, reject });
    queueStdin(rt, s);
  });
}

// `run.stdin.close()`: resolves once the pipe is closed after the writes before it.
function closeStdin(rt, s) {
  if (s.pipe && s.error !== null) {
    return Promise.reject(s.error);
  }
  if (!s.pipe || s.closed || s.ended) {
    return Promise.resolve();
  }
  s.closed = true;
  return new Promise((resolve) => {
    s.queue.push({ close: true, resolve });
    queueStdin(rt, s);
  });
}

const stdinSection = {
  imports(rt) {
    return {
      puy_stdin_space() {
        const s = stdinOf(rt);
        s.full = false;
        queueStdin(rt, s);
      },
    };
  },
  init(rt, options) {
    const s = stdinOf(rt);
    if (!s.pipe) {
      return;
    }
    if (s.error !== null) {
      throw s.error;
    }
    if (typeof rt.exports.puy_stdin_pipe !== "function") {
      throw new Error("puy: the runtime has no pipe for `stdin`");
    }
    if (rt.exports.puy_stdin_pipe(s.limit) !== STDIN_DONE) {
      throw new RangeError(`puy: invalid stdin.limit: ${s.limit}`);
    }
    s.open = true;
    // The writes before the start go in once the program has started (`puy_start` comes right
    // after the sections' `init`, before the microtask)
    queueStdin(rt, s);
  },
  attach(rt, run) {
    const s = stdinOf(rt);
    run.stdin = {
      write(data) {
        return writeStdinData(rt, s, data);
      },
      close() {
        return closeStdin(rt, s);
      },
      // The same input as a stream: a write waits as `write` does (the writer's `ready`), and
      // closing or aborting it closes the input
      get writable() {
        s.writable ??= new WritableStream({
          write: (chunk) => writeStdinData(rt, s, chunk),
          close: () => closeStdin(rt, s),
          abort: () => closeStdin(rt, s),
        });
        return s.writable;
      },
    };
  },
  end(rt) {
    endStdin(rt);
  },
  abandon(rt) {
    endStdin(rt);
  },
};
// ---- end stdin ----

// ---- signals (M7-43) ----
// The signals the page sends the program: `run.interrupt()` and `run.signal(name)`
// (docs/spec/web.md 4.8).

// The signals `run.signal` sends: the names of POSIX and the numbers of Linux
// (crates/puy-runtime-web/src/signals.rs)
const SIGNAL_NUMBERS = {
  SIGHUP: 1,
  SIGINT: 2,
  SIGQUIT: 3,
  SIGKILL: 9,
  SIGUSR1: 10,
  SIGUSR2: 12,
  SIGTERM: 15,
  SIGCHLD: 17,
  SIGWINCH: 28,
};

const SIGNAL_NAMES = Object.fromEntries(Object.entries(SIGNAL_NUMBERS).map(([name, number]) => [number, name]));

// `puy_signal`, `puy_interrupt`: the signal ends the program at once, which is the glue's to do
const SIGNAL_ENDS = 2;

// The signals that do nothing without a watcher, also while the last output waits (the same ones
// as in `puy_signal` of entry.rs)
const SIGNALS_IGNORED = new Set([SIGNAL_NUMBERS.SIGCHLD, SIGNAL_NUMBERS.SIGWINCH]);

// Refuses the name of a signal that cannot be sent.
function checkSignal(name) {
  if (!Object.hasOwn(SIGNAL_NUMBERS, name)) {
    throw new TypeError(`puy: not a signal that can be sent: ${String(name)}`);
  }
}

// Sends the signal `number` with `send` (an export's result) once the program runs, in the order
// of the calls; not at all once the run has ended. It is sent from a microtask, as the page may
// send a signal from a sink of the output, inside an import (3.1).
function sendWhenRunning(rt, number, send) {
  const queue = () =>
    queueMicrotask(() => {
      if (!rt.settled) {
        if (rt.call(send) === SIGNAL_ENDS) {
          rt.endBy(number);
        }
      } else if (rt.whenFlushed !== null && !SIGNALS_IGNORED.has(number)) {
        // Only the last output of the program waits to be taken
        rt.endBy(number);
      }
    });
  if (rt.started) {
    queue();
  } else {
    rt.on("started", queue);
  }
}

const signalsSection = {
  imports() {
    return {};
  },
  attach(rt, run) {
    run.interrupt = () => sendWhenRunning(rt, SIGNAL_NUMBERS.SIGINT, () => rt.exports.puy_interrupt());
    run.signal = (name) => {
      checkSignal(name);
      const number = SIGNAL_NUMBERS[name];
      sendWhenRunning(rt, number, () => rt.exports.puy_signal(number));
    };
  },
};
// ---- end signals ----

// ---- process (M7-78) ----
// The processes of a run (docs/spec/web.md 4.12, crates/puy-runtime-web/src/process.rs): the option
// `process: { spawn, limit, onProcesses }`, whose `spawn(request)` starts a child and gives its
// streams, its end and how to signal it, and whose `onProcesses(list)` is told the processes when
// they change; `run.processes`; and the options `stdout` and `stderr`, the streams of a
// run whose output is a pipe. The glue joins the streams of a child to the parent as the request
// says, so that `spawn` gives those it has and need not look. How a child runs (a Worker) is not
// here: this section only calls `spawn` (that of `workerProcesses` is in the part `workers`).

// The bits of `puy_process`
const PROC_SPAWN = 1;
const PROC_STDOUT = 2;
const PROC_STDERR = 4;
const PROC_FULL_BUFFERING = 8;
// The program of `TCommand.CreateSelf`
const PROC_SELF = "puy:self";
// The PID of the first process: not 1, which a program takes for the init of a container
const PROC_FIRST_PID = 2;
// The most processes under the first one, unless the option `limit` says
const PROC_LIMIT = 16;
// The tags of the records of a request (`encode` of process.rs); those from PROC_TAG_SECTIONS on
// are of the sections `listeners` and `pipes`, which read them with `record(rt, tag, data, request)`
const PROC_TAG_PROGRAM = 1;
const PROC_TAG_ARG = 2;
const PROC_TAG_ENV = 3;
const PROC_TAG_DIR = 4;
const PROC_TAG_STDIO = 5;
const PROC_TAG_FLAGS = 6;
const PROC_TAG_SECTIONS = 16;
// What a standard stream of a request is, by its byte
// (4, the end of a pipe handed over, is a pipe to what starts the child: the section pipes joins it)
const PROC_STDIO = ["inherit", "null", "pipe", "stdout", "pipe"];
const PROC_NEW_GROUP = 1;
const PROC_KILL_ON_PARENT_EXIT = 2;
// The statuses of `puy_proc_spawn`, by the name of the error `spawn` failed with
const PROC_NOT_STARTED = 1;
const PROC_REFUSALS = { NotAllowedError: 2, NotSupportedError: 2, NotFoundError: 3 };
// The statuses of `puy_proc_wait`
const PROC_EXITED = 0;
const PROC_SIGNALED = 1;
const PROC_END_UNKNOWN = 2;

// What a process of the table is doing: `spawn` has not given it yet, or it runs
const PROC_STARTING = "starting";
const PROC_RUNNING = "running";

const PROC_NOTHING = new Uint8Array(0);

// The processes of a tree, in the one table its first run makes. The run of a child reaches the
// same table with the option `process.table`: an object with these methods, or one that relays
// them (each may give a promise).
class ProcessTable {
  // `onChange` (null for none) is told the list when it changed
  constructor(limit, onChange) {
    this.limit = limit;
    this.onChange = onChange;
    this.telling = false;
    this.next = PROC_FIRST_PID;
    // pid -> { pid, ppid, group, args, state, started, send }
    this.entries = new Map();
    // The network of the tree (the section listeners), forgotten with the processes
    this.network = null;
  }

  // Takes a PID for a new process; `send(name)` sends it a signal, and tells whether it could.
  register({ ppid, newGroup, args, send }) {
    // The first process does not count
    if (this.entries.size > this.limit) {
      throw new Error(`the limit of ${this.limit} processes is reached`);
    }
    const pid = this.next++;
    const group = newGroup ? pid : (this.entries.get(ppid)?.group ?? pid);
    this.entries.set(pid, { pid, ppid, group, args, state: PROC_STARTING, started: Date.now(), send });
    this.changed();
    return pid;
  }

  // The process runs. It may have ended meanwhile (the message of a child's table comes late).
  running(pid) {
    const entry = this.entries.get(pid);
    if (entry !== undefined) {
      entry.state = PROC_RUNNING;
      this.changed();
    }
  }

  // The process ended, and with it those it started.
  remove(pid) {
    if (this.entries.delete(pid)) {
      this.changed();
    }
    this.network?.forget(pid);
    for (const e of [...this.entries.values()]) {
      if (e.ppid === pid) {
        this.remove(e.pid);
      }
    }
  }

  // Sends the signal `name`; false when there is no such process or it cannot be sent.
  signal(pid, name) {
    return this.entries.get(pid)?.send(name) ?? false;
  }

  signalGroup(group, name) {
    for (const e of [...this.entries.values()]) {
      if (e.group === group) {
        e.send(name);
      }
    }
  }

  list() {
    return [...this.entries.values()].map(({ send, args, ...entry }) => ({ ...entry, args: [...args] }));
  }

  // Tells `onChange` the list from a microtask, once for the changes made together: out of the
  // import that made them, so that it may call `run.processes` or throw.
  changed() {
    if (this.onChange === null || this.telling) {
      return;
    }
    this.telling = true;
    queueMicrotask(() => {
      this.telling = false;
      this.onChange(this.list());
    });
  }
}

// The state of the processes of a run, made when `start` is called.
function processOf(rt) {
  rt.processes ??= {
    // The option `spawn`, called without a `this`
    spawn: null,
    // The table of the tree and the PID in it; none without the option `process`
    table: null,
    pid: 0,
    // The children that have not ended, stopped when the run ends
    live: new Set(),
    ended: false,
    // The writers of the options `stdout` and `stderr`
    writers: [],
  };
  return rt.processes;
}

// Takes the process `pid` out of the table. A table that relays may fail, when what it relays to is
// gone: the end of a child does not depend on it.
async function forgetProcess(s, pid) {
  try {
    await s.table.remove(pid);
  } catch {
    // Nothing is left to do for the process
  }
}

// Checks the option `process`: how the run starts children, or why it cannot (`unavailable`).
function readProcessOption(rt, option) {
  const s = processOf(rt);
  if (typeof option !== "object") {
    throw new TypeError("puy: `process` is not an object");
  }
  const { onProcesses } = option;
  if (onProcesses !== undefined && onProcesses !== null && typeof onProcesses !== "function") {
    throw new TypeError("puy: `process.onProcesses` is not a function");
  }
  if (option.unavailable !== undefined) {
    if (typeof option.unavailable !== "string" || option.unavailable === "" || option.spawn !== undefined) {
      throw new TypeError("puy: `process.unavailable` is not a text alone");
    }
    return;
  }
  const { spawn, limit, table, pid } = option;
  if (typeof spawn !== "function") {
    throw new TypeError("puy: `process.spawn` is not a function");
  }
  if (limit !== undefined && limit !== null && (!Number.isSafeInteger(limit) || limit <= 0)) {
    throw new RangeError(`puy: invalid process.limit: ${limit}`);
  }
  if (table !== undefined && table !== null) {
    if (typeof table.register !== "function" || !Number.isSafeInteger(pid) || pid <= 0) {
      throw new TypeError("puy: `process.table` and `process.pid` are not those of a request");
    }
  }
  const { listeners } = option;
  if (listeners !== undefined && (!Array.isArray(listeners) || !listeners.every((l) => l?.calls instanceof MessagePort))) {
    throw new TypeError("puy: `process.listeners` are not those of a request");
  }
  s.spawn = (request) => Reflect.apply(spawn, undefined, [request]);
}

// The writer of the option `name` (`stdout` or `stderr`), whose stream takes the place of the sink.
function takeOutputStream(rt, name, sink) {
  const stream = rt.options[name];
  if (stream === undefined || stream === null) {
    return null;
  }
  if (typeof stream.getWriter !== "function") {
    throw new TypeError(`puy: \`${name}\` is not a WritableStream`);
  }
  if (rt.options[sink] !== undefined && rt.options[sink] !== null) {
    throw new TypeError(`puy: \`${name}\` and \`${sink}\` cannot be given together`);
  }
  const writer = stream.getWriter();
  // The program sees a failure when it writes
  writer.closed.catch(() => {});
  processOf(rt).writers.push(writer);
  return writer;
}

// The program did not start: the streams of its output are the caller's again.
function releaseOutputs(rt) {
  for (const writer of processOf(rt).writers.splice(0)) {
    writer.releaseLock();
  }
}

// The output of a run to the stream of `writer`, in place of an `Output`: what the runtime writes
// without waiting (the reports of the end, the log). The writes of the program itself wait
// (`puy_proc_output`).
class StreamOutput {
  constructor(writer) {
    this.writer = writer;
  }

  write(bytes) {
    this.writer.write(bytes.slice()).catch(() => {});
  }

  // The stream is closed once the run has ended (`flush`)
  close() {}
}

// Where the output a child inherits goes: the run's own standard output (1) or error (2), as
// pieces of bytes. The text of each child is decoded apart.
function inheritedOutput(rt, number) {
  const own = number === 2 ? rt.stderr : rt.stdout;
  if (own instanceof StreamOutput) {
    return { write: (piece) => own.writer.write(piece), close() {} };
  }
  const output = new Output((text) => {
    if (!rt.settled) {
      own.sink(text);
    }
  });
  return output;
}

// Hands every piece of `readable` to `write` until its end. A failure of either ends it, and so
// does what `onStop` is given, when it is called.
async function pumpBytes(readable, write, onStop = () => {}) {
  const reader = readable.getReader();
  onStop(() => reader.cancel().catch(() => {}));
  try {
    for (;;) {
      const piece = await readPiece(reader);
      if (piece.length === 0) {
        return;
      }
      await write(piece);
    }
  } catch (e) {
    reader.cancel(e).catch(() => {});
  }
}

// The streams of a child as the parent uses them. They end with the child even if what started it
// leaves them open: writes to its input fail once it has ended, and its output ends once it was
// stopped by force (a Worker cut off closes nothing). A child that ended by itself closes its
// output, however late the rest of it comes.
class ChildStreams {
  constructor() {
    this.over = false;
    this.forced = false;
    // Called when the child ends: the reads and the writes that wait
    this.waiting = new Set();
  }

  end(forced) {
    this.over = true;
    this.forced ||= forced;
    const waiting = [...this.waiting];
    this.waiting.clear();
    waiting.forEach((f) => f());
  }

  // Calls `f` when the child ends.
  onEnd(f) {
    if (this.over) {
      f();
    } else {
      this.waiting.add(f);
    }
  }

  // Settles as `promise` does, or as `onEnd(resolve, reject)` says when the child ends first.
  untilEnd(promise, onEnd) {
    return new Promise((resolve, reject) => {
      const ended = () => onEnd(resolve, reject);
      this.onEnd(ended);
      const settle = (f) => (value) => {
        this.waiting.delete(ended);
        f(value);
      };
      promise.then(settle(resolve), settle(reject));
    });
  }

  output(readable) {
    const reader = readable.getReader();
    return new ReadableStream(
      {
        pull: async (controller) => {
          const next = readPiece(reader).catch((e) => {
            if (this.forced) {
              return PROC_NOTHING;
            }
            throw e;
          });
          const piece = await this.untilEnd(next, (resolve) => {
            if (this.forced) {
              // The pieces already there come first
              setTimeout(() => resolve(PROC_NOTHING), 0);
            }
          });
          if (piece.length > 0) {
            controller.enqueue(piece);
          } else {
            controller.close();
            reader.cancel().catch(() => {});
          }
        },
        cancel: (reason) => reader.cancel(reason),
      },
      { highWaterMark: 0 },
    );
  }

  input(writable) {
    const writer = writable.getWriter();
    return new WritableStream({
      // Known before the next write to one who relays to it (the section pipes)
      start: (controller) => {
        const broken = () => controller.error(new Error("the child takes no more input"));
        writer.closed.catch(broken);
        this.onEnd(broken);
      },
      write: (piece) => this.untilEnd(writer.write(piece), (_, reject) => reject(new Error("the child has ended"))),
      close: () => (this.over ? undefined : writer.close()),
      abort: (reason) => writer.abort(reason),
    });
  }
}

const noInput = () => new WritableStream();
const noOutput = () => new ReadableStream({ start: (controller) => controller.close() });

// Joins the streams of `child` to the parent as `request` says. Returns the numbers of the
// parent's ends of the standard input, output and error (0: none), and the promises of the output
// shown as the parent's own.
function joinChildStreams(rt, request, child) {
  const { given, streams } = child;
  const parentEnd = (readable, writable) => {
    const pair = new SockStreams(readable, writable);
    socketsOf(rt).live.add(pair);
    return rt.put(pair);
  };
  const handles = [0, 0, 0];
  const shown = [];
  const output = (stream) => (stream ? [streams.output(stream)] : []);
  const outputs = [
    [1, request.stdout, output(given.stdout)],
    [2, request.stderr, output(given.stderr)],
  ];
  // A stream that cannot be used fails up to here, with the ends handed over still to be closed
  const input = request.stdin === "pipe" && given.stdin ? streams.input(given.stdin) : noInput();
  const handed = takeHanded(rt, request);
  if (handed[0] !== undefined) {
    feedChild(rt, handed[0], streams, input);
  } else if (request.stdin === "pipe") {
    handles[0] = parentEnd(noOutput(), input);
  } else {
    // The child reads the end: the input of the parent is not shared
    given.stdin?.close().catch(() => {});
  }
  if (request.stderr === "stdout") {
    // Both in the order the pieces come
    outputs[0][2].push(...outputs.pop()[2]);
  }
  for (const [number, mode, sources] of outputs) {
    if (handed[number] !== undefined) {
      drainChild(rt, handed[number], sources);
      continue;
    }
    const pump = (write) => Promise.all(sources.map((source) => pumpBytes(source, write)));
    if (mode !== "pipe") {
      const own = mode === "inherit" ? inheritedOutput(rt, number) : null;
      const done = pump((piece) => own?.write(piece)).then(() => own?.close());
      if (own !== null) {
        // A sink that throws does not hide the end of the child
        shown.push(done.catch(() => {}));
      }
    } else if (sources.length < 2) {
      handles[number] = parentEnd(sources[0] ?? noOutput(), noInput());
    } else {
      const strategy = () => new ByteLengthQueuingStrategy({ highWaterMark: SOCK_BUFFER });
      const both = new TransformStream({}, strategy(), strategy());
      const writer = both.writable.getWriter();
      pump((piece) => writer.write(piece)).then(() => writer.close().catch(() => {}));
      handles[number] = parentEnd(both.readable, noInput());
    }
  }
  return { handles, shown };
}

// Sends the signal `name` with the `kill` of what `spawn` gave; false when it cannot be sent.
function signalChild(given, name) {
  if (typeof given?.kill !== "function") {
    return false;
  }
  try {
    Promise.resolve(given.kill(name)).catch(() => {});
    return true;
  } catch {
    return false;
  }
}

// The numbers of the signals that may end a child but cannot be sent (Linux's; those that can are
// `SIGNAL_NUMBERS`): a real process may end by any of them
const PROC_END_SIGNALS = {
  ...SIGNAL_NUMBERS,
  SIGILL: 4,
  SIGTRAP: 5,
  SIGABRT: 6,
  SIGBUS: 7,
  SIGFPE: 8,
  SIGSEGV: 11,
  SIGPIPE: 13,
  SIGALRM: 14,
  SIGCONT: 18,
  SIGSTOP: 19,
  SIGTSTP: 20,
  SIGTTIN: 21,
  SIGTTOU: 22,
};

// The end of a child as `[status, bytes]` of `puy_proc_wait`, from what `exited` resolved with.
function childEnd(end) {
  const number = PROC_END_SIGNALS[end?.signal] ?? end?.signal;
  if (Number.isInteger(number) && number > 0) {
    return [PROC_SIGNALED, procWords(number)];
  }
  if (Number.isInteger(end?.code) && end.code >= 0 && end.code <= 0xffffffff) {
    return [PROC_EXITED, procWords(end.code)];
  }
  const text = "process.spawn: `exited` gave neither an exit code nor a known signal";
  return [PROC_END_UNKNOWN, encoder.encode(text)];
}

// Numbers of 4 bytes, little-endian.
function procWords(...numbers) {
  const bytes = new Uint8Array(4 * numbers.length);
  const view = new DataView(bytes.buffer);
  numbers.forEach((n, i) => view.setUint32(4 * i, n, true));
  return bytes;
}

// The request of `spawn` from the records of the runtime (`encode` of process.rs).
function readProcRequest(rt, bytes) {
  const view = new DataView(bytes.buffer);
  const decoder = new TextDecoder("utf-8", { ignoreBOM: true });
  const env = [];
  const request = {
    program: "",
    self: false,
    args: [],
    env: {},
    cwd: null,
    stdin: "inherit",
    stdout: "inherit",
    stderr: "inherit",
    newProcessGroup: false,
    killOnParentExit: false,
    // What starts the program of this run again
    image: { wasm: rt.module, payload: rt.payload },
    memoryLimit: rt.options.memoryLimit ?? null,
    // As the run got them: a child has a file system of its own, without what this one wrote
    files: rt.options.files ?? null,
    listeners: [],
    pid: 0,
    table: null,
  };
  for (let at = 0; at < bytes.length; ) {
    const tag = bytes[at];
    const data = bytes.subarray(at + 5, at + 5 + view.getUint32(at + 1, true));
    at += 5 + data.length;
    if (tag >= PROC_TAG_SECTIONS) {
      for (const section of SECTIONS) {
        section.record?.(rt, tag, data, request);
      }
    } else if (tag === PROC_TAG_PROGRAM) {
      request.program = decoder.decode(data);
      request.self = request.program === PROC_SELF;
    } else if (tag === PROC_TAG_ARG) {
      request.args.push(decoder.decode(data));
    } else if (tag === PROC_TAG_ENV) {
      const pair = decoder.decode(data);
      const eq = pair.indexOf("=");
      env.push([pair.slice(0, eq), pair.slice(eq + 1)]);
    } else if (tag === PROC_TAG_DIR) {
      request.cwd = decoder.decode(data);
    } else if (tag === PROC_TAG_STDIO) {
      [request.stdin, request.stdout, request.stderr] = [...data].map((mode) => PROC_STDIO[mode]);
    } else if (tag === PROC_TAG_FLAGS) {
      request.newProcessGroup = (data[0] & PROC_NEW_GROUP) !== 0;
      request.killOnParentExit = (data[0] & PROC_KILL_ON_PARENT_EXIT) !== 0;
    }
  }
  request.env = Object.fromEntries(env);
  return request;
}

// Checks what `spawn` gave.
function checkGiven(given) {
  if (typeof given?.exited?.then !== "function") {
    throw new TypeError("process.spawn did not give a child with `exited`");
  }
  for (const [name, method] of [["stdin", "getWriter"], ["stdout", "getReader"], ["stderr", "getReader"]]) {
    const stream = given[name];
    if (stream !== undefined && stream !== null && typeof stream[method] !== "function") {
      throw new TypeError(`process.spawn gave a \`${name}\` that is not a stream`);
    }
  }
}

// Tells the table that the process `pid` runs. A table of the embedder's own may have no `running`,
// and one that relays may fail, as in `forgetProcess`.
async function markRunning(s, pid) {
  try {
    await s.table.running?.(pid);
  } catch {
    // Only the list shows it
  }
}

// Starts the child of `request`: `{ child, handles }`, once `spawn` gave it and its streams are
// joined. Fails with what `spawn` failed with; nothing of the child is then left.
async function startChild(rt, request) {
  const s = processOf(rt);
  if (clockOf(rt).manual) {
    throw new DOMException("a run with the option clock cannot start processes", "NotSupportedError");
  }
  const child = { request, pid: 0, given: null, streams: new ChildStreams(), over: false, ended: null };
  // The signals that come before `spawn` gave the child reach it then
  const early = [];
  const send = (name) => {
    if (child.over) {
      return false;
    }
    return child.given === null ? early.push(name) > 0 : signalChild(child.given, name);
  };
  child.pid = await s.table.register({ ppid: s.pid, newGroup: request.newProcessGroup, args: request.args, send });
  request.pid = child.pid;
  request.table = s.table;
  let given = null;
  let joined;
  // The run may end at each wait
  const checkRunning = () => {
    if (s.ended) {
      throw new Error("puy: the program has ended");
    }
  };
  try {
    checkRunning();
    given = await s.spawn(request);
    // Also when the child is refused below, and nobody waits for its end
    Promise.resolve(given?.exited).catch(() => {});
    checkRunning();
    checkGiven(given);
    child.given = given;
    joined = joinChildStreams(rt, request, child);
  } catch (e) {
    child.over = true;
    child.streams.end(true);
    signalChild(given, "SIGKILL");
    await forgetProcess(s, child.pid);
    throw e;
  }
  s.live.add(child);
  markRunning(s, child.pid);
  child.ended = Promise.resolve(given.exited)
    .then(childEnd, (e) => [PROC_END_UNKNOWN, encoder.encode(String(e?.message ?? e))])
    .then(async (end) => {
      child.over = true;
      child.streams.end(end[0] !== PROC_EXITED);
      s.live.delete(child);
      rt.emit("childOver", request);
      await forgetProcess(s, child.pid);
      // What it wrote as the parent's output comes before its end
      await Promise.all(joined.shown);
      return end;
    });
  early.forEach(send);
  return { child, handles: joined.handles };
}

// The run ended (or never started): its children are stopped, whatever they were started with.
function endProcesses(rt) {
  const s = processOf(rt);
  s.ended = true;
  for (const child of s.live) {
    signalChild(child.given, "SIGKILL");
    child.over = true;
    child.streams.end(true);
    forgetProcess(s, child.pid);
  }
  s.live.clear();
  if (s.table instanceof ProcessTable && s.pid === PROC_FIRST_PID) {
    s.table.remove(s.pid);
  }
}

const processSection = {
  imports(rt) {
    return {
      puy_proc_spawn(op, ptr, len) {
        const request = readProcRequest(rt, rt.readBytes(ptr, len));
        rt.begin(
          op,
          startChild(rt, request).catch((e) => {
            rt.emit("childOver", request);
            throw e;
          }),
          ({ child, handles }) => {
            // Given up meanwhile: nobody could stop it
            if (!rt.operations.has(op)) {
              signalChild(child.given, "SIGKILL");
              return [PROC_NOT_STARTED, null];
            }
            return [0, procWords(rt.put(child), child.pid, ...handles)];
          },
          (e) => [PROC_REFUSALS[e?.name] ?? PROC_NOT_STARTED, encoder.encode(String(e?.message ?? e))],
          () => {},
        );
      },
      puy_proc_wait(op, handle) {
        const { ended } = rt.get(handle);
        rt.begin(op, ended, (end) => end, () => [PROC_END_UNKNOWN, null], () => {});
        // After the end itself, so that a program that SIGCHLD wakes finds the child ended
        ended.then(() => {
          if (!rt.settled) {
            rt.call(() => rt.exports.puy_signal(SIGNAL_NUMBERS.SIGCHLD));
          }
        });
      },
      puy_proc_kill(handle, number, group) {
        const child = rt.get(handle);
        const name = SIGNAL_NAMES[number];
        if (child.over) {
          return 0;
        }
        if (name === undefined || typeof child.given.kill !== "function") {
          return 1;
        }
        if (group === 1) {
          Promise.resolve(processOf(rt).table.signalGroup(child.pid, name)).catch(() => {});
          return 0;
        }
        return signalChild(child.given, name) ? 0 : 1;
      },
      puy_proc_output(op, stream, ptr, len) {
        const { writer } = stream === 2 ? rt.stderr : rt.stdout;
        rt.begin(op, writer.write(rt.readBytes(ptr, len)), () => [0, null], () => [1, null], () => {});
      },
      puy_proc_cpus() {
        return Math.max(1, (typeof navigator !== "undefined" && navigator.hardwareConcurrency) || 1);
      },
    };
  },
  init(rt, options) {
    const s = processOf(rt);
    let flags = 0;
    if (options.process !== undefined && options.process !== null) {
      readProcessOption(rt, options.process);
      if (s.spawn !== null) {
        flags |= PROC_SPAWN;
      } else if (typeof rt.exports.puy_process_unavailable === "function") {
        const reason = encoder.encode(options.process.unavailable);
        rt.exports.puy_process_unavailable(rt.copyIn(reason), reason.length);
      }
    }
    const buffering = options.stdoutBuffering ?? null;
    if (buffering !== null && buffering !== "line" && buffering !== "full") {
      throw new TypeError('puy: `stdoutBuffering` is not "line" or "full"');
    }
    const stdout = takeOutputStream(rt, "stdout", "onStdout");
    if (stdout !== null) {
      rt.stdout = new StreamOutput(stdout);
      flags |= PROC_STDOUT;
    }
    const stderr = takeOutputStream(rt, "stderr", "onStderr");
    if (stderr !== null) {
      rt.stderr = new StreamOutput(stderr);
      flags |= PROC_STDERR;
    }
    if (buffering === "full" || (buffering === null && stdout !== null)) {
      flags |= PROC_FULL_BUFFERING;
    }
    if (flags !== 0) {
      if (typeof rt.exports.puy_process !== "function") {
        throw new Error("puy: the runtime has no processes for `process`, `stdout` or `stderr`");
      }
      rt.exports.puy_process(flags, s.pid);
    }
  },
  // `run.processes`: the processes of the tree, this run among them
  attach(rt, run) {
    const s = processOf(rt);
    const option = rt.options.process;
    if (typeof option === "object" && option !== null && option.unavailable === undefined) {
      if (option.table) {
        s.table = option.table;
        s.pid = option.pid;
      } else {
        const { onProcesses } = option;
        // Called without a `this`, as `spawn` is
        const onChange = typeof onProcesses === "function" ? (list) => onProcesses(list) : null;
        s.table = new ProcessTable(option.limit ?? PROC_LIMIT, onChange);
        const send = (name) => {
          run.signal(name);
          return true;
        };
        s.pid = s.table.register({ ppid: 0, newGroup: true, args: Array.from(rt.options.args ?? [], String), send });
        rt.on("started", () => s.table.running(s.pid));
      }
    }
    run.processes = {
      list: () => s.table?.list() ?? [],
      kill(pid, name = "SIGTERM") {
        checkSignal(name);
        return s.table?.signal(pid, name) ?? false;
      },
    };
  },
  end(rt) {
    endProcesses(rt);
  },
  // The streams of the output close; resolved once they have taken everything
  flush(rt) {
    const { writers } = processOf(rt);
    return writers.length === 0 ? null : Promise.all(writers.map((writer) => writer.close().catch(() => {})));
  },
  abandon(rt) {
    endProcesses(rt);
    releaseOutputs(rt);
  },
};
// ---- end process ----

// ---- listeners (M7-80) ----
// The listeners of a run and the connections that wait for them; and, for a tree of processes, the
// one table of the ports and the names of pipes, the connections between processes, the listeners
// passed to a child, and the requests of `run.network.fetch` to the server of a child
// (docs/spec/web.md 3.11, 6.2, crates/puy-runtime-web/src/listeners.rs).
//
// A **connection** on its way to a listener is `{ ends, streams }` within a run without a tree, or
// `{ ends, ports, pid }`: the ports of the accepted end (to read and to write), which can go to
// another thread, and the process of the connecting end. `ends` are the addresses of the connecting
// and the accepted end, one per line (none for a connection of JavaScript).

// The tag of the record of a listener passed to a child (`TAG_FIRST` of listeners.rs)
const TAG_LISTENER = 16;
// The ports chosen for port 0, as in sockets/page.rs
const FIRST_DYNAMIC_PORT = 49152;
const LAST_PORT = 65535;
// How long the last pieces of a process that is gone may take to come by another port than the news
const LAST_PIECES_MS = 20;

// The network of a tree of processes, in the table of the first one. The processes send it messages
// (`request`), and it sends them others (what they gave `join`):
//
// - `{ do: "listen", pid, key }` (the key listened on, or null when it is in use), "unlisten",
//   and `{ do: "serve", pid, port, served }`: whether a server of the process takes requests;
// - `{ do: "connect", key, conn }` and `{ do: "fetch", port, head, ports }`: handed on to the process
//   that listens or serves, whose PID is the answer (null: there is none);
// - `{ do: "ended", pid }` to every process, when one has ended.
class TreeNetwork {
  // `loopback`: the tree has the network inside the page, not only the names of pipes. `onChange`
  // is called when the listeners of the ports change
  constructor(loopback, onChange) {
    this.loopback = loopback;
    this.onChange = onChange;
    // key -> the PID of the process whose glue has the queue of the listener
    this.owners = new Map();
    // port -> the PIDs of the processes with a server on it, the next to get a request first
    this.servers = new Map();
    // pid -> what sends it a message
    this.members = new Map();
    this.gone = new Set();
  }

  // The process `pid` takes messages with `post`. Gives the processes that have ended.
  join(pid, post) {
    this.members.set(pid, post);
    return [...this.gone];
  }

  request(m) {
    switch (m.do) {
      case "listen":
        return this.listen(m);
      case "unlisten":
        if (this.owners.get(m.key) === m.pid) {
          this.owners.delete(m.key);
        }
        break;
      case "serve": {
        const others = (this.servers.get(m.port) ?? []).filter((pid) => pid !== m.pid);
        this.serve(m.port, m.served ? [...others, m.pid] : others);
        break;
      }
      case "connect":
        return this.handOn(this.owners.get(m.key), m);
      case "fetch": {
        const pids = this.servers.get(m.port) ?? [];
        // In turn
        pids.push(...pids.splice(0, 1));
        return this.handOn(pids.at(-1), m);
      }
    }
    this.onChange();
    return null;
  }

  listen({ pid, key }) {
    let chosen = key;
    if (key === "tcp:0") {
      let port = FIRST_DYNAMIC_PORT;
      while (this.owners.has(`tcp:${port}`)) {
        port++;
      }
      chosen = port > LAST_PORT ? null : `tcp:${port}`;
    }
    if (chosen === null || this.owners.has(chosen) || this.gone.has(pid)) {
      return null;
    }
    this.owners.set(chosen, pid);
    this.onChange();
    return chosen;
  }

  serve(port, pids) {
    if (pids.length === 0) {
      this.servers.delete(port);
    } else {
      this.servers.set(port, pids);
    }
  }

  handOn(pid, message) {
    const post = this.members.get(pid);
    post?.(message);
    return post === undefined ? null : pid;
  }

  // The process ended: what it had is free, and the others learn that its connections are over.
  forget(pid) {
    if (this.gone.has(pid)) {
      return;
    }
    this.gone.add(pid);
    this.members.delete(pid);
    for (const [key, owner] of [...this.owners]) {
      if (owner === pid) {
        this.owners.delete(key);
      }
    }
    for (const [port, pids] of [...this.servers]) {
      this.serve(port, pids.filter((other) => other !== pid));
    }
    for (const post of [...this.members.values()]) {
      post({ do: "ended", pid });
    }
    this.onChange();
  }

  // The ports listened on, and those with a server.
  ports() {
    const listening = [...this.owners.keys()].filter((key) => key.startsWith("tcp:"));
    return { listening: listening.map((key) => Number(key.slice(4))), http: [...this.servers.keys()] };
  }
}

// The ports that go along with a message of the network.
const portsOf = (message) => message?.ports ?? message?.conn?.ports ?? [];

// The network of the tree the run is a process of, or null.
const treeOf = (rt) => rt.processes?.table?.network ?? null;

// The state of the listeners of a run.
function listenersOf(rt) {
  rt.pageListeners ??= {
    // The listeners by the number the runtime has, and by the key they are on
    numbers: new Map(),
    keys: new Map(),
    next: 1,
    // The lines of `puy_net_passed`
    passed: "",
    // The request of a child -> what ends the holds of the listeners passed to it
    lent: new Map(),
    // What depends on another process of the tree: { pid, cut() }, called when that has ended
    links: new Set(),
    gone: new Set(),
  };
  return rt.pageListeners;
}

// Sends the network of the tree a message whose answer nobody waits for.
function tellTree(rt, message) {
  // It may fail when what relays it is gone, and the tree with it
  Promise.resolve(treeOf(rt).request(message)).catch(() => {});
}

// Puts `listener` in the table of the run, and returns its number.
function addListener(rt, key, listener) {
  const s = listenersOf(rt);
  const number = s.next++;
  s.numbers.set(number, listener);
  if (key !== null) {
    s.keys.set(key, listener);
  }
  const { onClose } = listener;
  listener.onClose = () => {
    s.numbers.delete(number);
    if (key !== null) {
      s.keys.delete(key);
    }
    onClose();
  };
  return number;
}

// The queue of the connections to a listener. A connection goes to the one that has waited longest:
// an accept of this process, or of a child the listener was passed to.
class PageListener {
  constructor(address, onClose) {
    // What a child it is passed to shows as its address
    this.address = address;
    this.onClose = onClose;
    // The listener of the runtime, and one for each child that has it
    this.holds = 1;
    this.queue = [];
    this.waiting = new Set();
    this.closed = false;
  }

  give(conn) {
    if (!this.handOver(conn)) {
      this.queue.push(conn);
    }
  }

  // Takes back a connection that nobody has used.
  putBack(conn) {
    if (!this.handOver(conn)) {
      this.queue.unshift(conn);
    }
  }

  // Whether `conn` needs no place in the queue: one that waits took it, or it was refused.
  handOver(conn) {
    if (this.closed) {
      refuseConnection(conn);
      return true;
    }
    const [first] = this.waiting;
    if (first === undefined) {
      return false;
    }
    this.waiting.delete(first);
    first(conn);
    return true;
  }

  // Calls `take` with the next connection, or with null when the listener closes. Returns what gives
  // the wait up.
  wait(take) {
    if (this.closed) {
      take(null);
    } else if (this.queue.length > 0) {
      take(this.queue.shift());
    } else {
      this.waiting.add(take);
    }
    return () => this.waiting.delete(take);
  }

  release() {
    this.holds--;
    if (this.holds === 0) {
      this.close();
    }
  }

  close() {
    if (this.closed) {
      return;
    }
    this.closed = true;
    this.queue.splice(0).forEach(refuseConnection);
    const waiting = [...this.waiting];
    this.waiting.clear();
    waiting.forEach((take) => take(null));
    this.onClose();
  }
}

// A listener the parent passed: its queue is in the process that made it, and `calls` is the port to
// the parent. This end posts `{ accept }` for each accept that waits, `{ giveUp }` for one that no
// longer does, `{ back }` with a connection nobody took and `{ close }`; the parent posts
// `{ conn }`. The queue here stays empty. The parent answers `{ close }` with `{ closed }`: the
// connections on their way come before that and go back, and then this end posts `{ over }`.
class PassedListener extends PageListener {
  constructor({ address, calls }) {
    super(address, () => calls.postMessage({ close: true }));
    this.calls = calls;
    // The parent takes nothing back any more
    this.over = false;
    calls.onmessage = ({ data: m }) => {
      if (m.closed) {
        this.over = true;
        calls.postMessage({ over: true });
        calls.close();
      } else {
        this.arrive(m.conn);
      }
    };
  }

  arrive(conn) {
    if (this.over) {
      refuseConnection(conn);
    } else if (this.closed || !this.handOver(conn)) {
      // Given up while it was on its way: others may have the listener
      this.calls.postMessage({ back: conn }, conn.ports);
    }
  }

  putBack(conn) {
    if (this.waiting.size > 0) {
      // Taken by one whose own accept would bring another
      this.calls.postMessage({ giveUp: true });
    }
    this.arrive(conn);
  }

  wait(take) {
    const giveUp = super.wait(take);
    if (this.waiting.has(take)) {
      this.calls.postMessage({ accept: true });
    }
    return () => {
      if (giveUp()) {
        this.calls.postMessage({ giveUp: true });
      }
    };
  }
}

// Passes `listener` to the child of `request`: what the request has for it. The connections go to
// the child as it asks for them (`PassedListener`).
function lendListener(rt, listener, request) {
  const { port1, port2 } = new MessageChannel();
  const s = listenersOf(rt);
  // What gives up the accepts of the child that wait, in their order
  const accepts = [];
  const giveUpAll = () => accepts.splice(0).forEach((accept) => accept.giveUp());
  listener.holds++;
  let lent = true;
  const end = () => {
    if (lent) {
      lent = false;
      giveUpAll();
      listener.release();
      // What a child that is gone gave back may come after the news
      setTimeout(() => port1.close(), LAST_PIECES_MS);
    }
  };
  port1.onmessage = ({ data: m }) => {
    if (m.back) {
      tellHolder(m.back, processOf(rt).pid);
      listener.putBack(m.back);
    } else if (!lent) {
      // The child is gone
    } else if (m.accept) {
      const accept = { giveUp: () => {} };
      accepts.push(accept);
      accept.giveUp = listener.wait((conn) => {
        accepts.splice(accepts.indexOf(accept), 1);
        // null: the listener closes with the run, and the child with it
        if (conn !== null) {
          tellHolder(conn, request.pid);
          port1.postMessage({ conn: { ...conn, gone: isGone(rt, conn) } }, conn.ports);
        }
      });
    } else if (m.giveUp) {
      accepts.shift()?.giveUp();
    } else if (m.close) {
      giveUpAll();
      port1.postMessage({ closed: true });
    } else {
      end();
    }
  };
  s.lent.set(request, [...(s.lent.get(request) ?? []), end]);
  return { address: listener.address, calls: port2 };
}

// Tells the connecting end which process has the accepted one now.
function tellHolder(conn, pid) {
  conn.ports[1].postMessage({ holder: pid });
}

// Whether the process of the connecting end has ended.
const isGone = (rt, conn) => Boolean(conn.gone) || listenersOf(rt).gone.has(conn.pid);

// Ends a connection nobody takes: the peer reads the end, and its writes fail.
function refuseConnection(conn) {
  if (conn.streams) {
    conn.streams.close();
    return;
  }
  const [input, output] = conn.ports;
  output.postMessage({ end: true });
  input.postMessage({ closed: true });
  output.close();
  input.close();
}

// Calls `cut` once the process `pid` has ended. Returns the link: `follow(pid)` watches another
// process instead, `cut()` ends it whatever the process does, and `over()` ends the watch.
function linkTo(rt, pid, cut) {
  const s = listenersOf(rt);
  const link = {
    pid,
    cut: () => {
      s.links.delete(link);
      setTimeout(cut, LAST_PIECES_MS);
    },
    // Cuts if the process is gone, and another has not taken its place when the last pieces came
    check() {
      if (s.gone.has(link.pid)) {
        setTimeout(() => {
          if (s.gone.has(link.pid) && s.links.delete(link)) {
            cut();
          }
        }, LAST_PIECES_MS);
      }
    },
    follow(other) {
      link.pid = other;
      link.check();
    },
    over: () => s.links.delete(link),
  };
  s.links.add(link);
  link.follow(pid);
  return link;
}

// The streams `{ readable, writable }` of an end of a connection of the tree: `ports` to read and to
// write, and `pid` the process of the other end. They end when that process does.
function openConnection(rt, { ports: [input, output], pid, gone }) {
  let open = 2;
  const over = () => {
    open--;
    if (open === 0) {
      link.over();
    }
  };
  const { readable, whole } = pipeReader(input);
  whole.then(over);
  let written = false;
  const writable = pipeWriter(output, () => {
    if (!written) {
      written = true;
      over();
    }
  });
  // As if the process had closed its end
  const link = linkTo(rt, pid, () => {
    input.onmessage({ data: { end: true } });
    output.onmessage({ data: { closed: true } });
  });
  const take = input.onmessage;
  input.onmessage = (e) => {
    if (e.data.holder === undefined) {
      take(e);
    } else {
      link.follow(e.data.holder);
    }
  };
  if (gone) {
    link.cut();
  }
  return { readable, writable };
}

// The streams of an accepted connection, opened when they are first used: until then it can go back
// to the listener.
class AcceptedStreams {
  constructor(rt, conn, listener) {
    this.rt = rt;
    this.conn = conn;
    this.listener = listener;
    this.pair = conn.streams ?? null;
  }

  open() {
    if (this.pair === null) {
      const { readable, writable } = openConnection(this.rt, this.conn);
      this.pair = new SockStreams(readable, writable);
    }
    return this.pair;
  }

  read() {
    return this.open().read();
  }

  take(reading) {
    return this.pair.take(reading);
  }

  write(bytes) {
    return this.open().write(bytes);
  }

  shutdown() {
    this.open().shutdown();
  }

  close() {
    if (this.pair === null) {
      refuseConnection(this.conn);
    } else {
      this.pair.close();
    }
  }
}

// A new connection of the process: `conn`, the accepted end to hand on, and `ports`, those of the
// connecting end.
function newConnection(rt, ends) {
  const [there, back] = [new MessageChannel(), new MessageChannel()];
  return {
    conn: { ends, ports: [there.port2, back.port1], pid: processOf(rt).pid },
    ports: [back.port2, there.port1],
  };
}

// Connects to the listener of the tree on `key`: the connecting end for `openConnection`, or null
// when none listens.
async function connectInTree(rt, key, ends) {
  const { conn, ports } = newConnection(rt, ends);
  const pid = await treeOf(rt).request({ do: "connect", key, conn });
  if (pid === null) {
    ports.forEach((port) => port.close());
    return null;
  }
  return { ports, pid };
}

// ---- The requests to the server of another process ----
//
// A request goes with three ports: one for the head of the answer, `{ status, headers, body }`, or
// why there is none, `{ failed }`; and the pipes of the two bodies. `{ cut }` on the first one says
// to either side that the body it reads did not come to its end.

// Writes `body` to the pipe at `port`, until its end or until nobody reads it. A failure of the body
// is told on `replies`.
async function sendBody(body, port, replies) {
  const writer = pipeWriter(port).getWriter();
  const reader = body.getReader();
  // Also while no piece comes: the rest is not wanted
  writer.closed.catch((e) => reader.cancel(e).catch(() => {}));
  for (;;) {
    let piece;
    try {
      piece = await readPiece(reader);
    } catch (e) {
      replies.postMessage({ cut: String(e?.message ?? e) });
      return;
    }
    try {
      await (piece.length > 0 ? writer.write(piece) : writer.close());
    } catch {
      return;
    }
    if (piece.length === 0) {
      return;
    }
  }
}

// The body that comes through the pipe at `port`. `cut` rejects when it does not come to its end.
function receiveBody(port, cut) {
  const reader = pipeReader(port).readable.getReader();
  // The rest is lost, and the pipe closes
  cut.catch((e) => reader.cancel(e).catch(() => {}));
  return new ReadableStream(
    {
      async pull(controller) {
        const piece = await Promise.race([readPiece(reader), cut]);
        if (piece.length > 0) {
          controller.enqueue(piece);
        } else {
          controller.close();
        }
      },
      cancel: (reason) => reader.cancel(reason),
    },
    { highWaterMark: 0 },
  );
}

// `run.network.fetch(port, request)` to the server of another process of the tree.
async function fetchInTree(rt, port, request) {
  const [reply, asked, answered] = [new MessageChannel(), new MessageChannel(), new MessageChannel()];
  const head = {
    method: request.method,
    url: request.url,
    headers: [...request.headers],
    body: request.body !== null,
  };
  const ports = [reply.port2, asked.port2, answered.port1];
  const pid = await treeOf(rt).request({ do: "fetch", port, head, ports });
  const replies = reply.port1;
  if (pid === null) {
    [replies, asked.port1, answered.port2].forEach((p) => p.close());
    request.body?.cancel().catch(() => {});
    return serveUnserved(port);
  }
  const answer = deferred();
  const cut = deferred();
  // Nobody may wait for the rest of the body
  cut.promise.catch(() => {});
  const link = linkTo(rt, pid, () => {
    answer.reject(new Error("puy: the program ended before it answered the request"));
    cut.reject(new Error("puy: the program ended before its response did"));
    closeAll();
  });
  const closeAll = () => {
    // Nobody reads the rest of the body of the request any more
    asked.port1.onmessage?.({ data: { closed: true } });
    [replies, asked.port1].forEach((p) => p.close());
  };
  replies.onmessage = ({ data: m }) => {
    if (m.failed !== undefined) {
      answer.reject(new Error(m.failed));
    } else if (m.cut !== undefined) {
      cut.reject(new Error(m.cut));
    } else if (m.done) {
      link.over();
      closeAll();
    } else {
      answer.resolve(m);
    }
  };
  if (request.body !== null) {
    sendBody(request.body, asked.port1, replies);
  }
  const { status, headers, body } = await answer.promise.catch((e) => {
    answered.port2.close();
    throw e;
  });
  if (!body) {
    answered.port2.close();
  }
  return new Response(body ? receiveBody(answered.port2, cut.promise) : null, { status, headers });
}

// Answers a request of `fetchInTree` that the network handed to this process.
async function answerFetch(rt, { port, head, ports: [replies, asked, answered] }) {
  const cut = deferred();
  cut.promise.catch(() => {});
  replies.onmessage = ({ data: m }) => cut.reject(new Error(m.cut));
  const request = {
    method: head.method,
    url: head.url,
    headers: new Headers(head.headers),
    body: head.body ? receiveBody(asked, cut.promise) : null,
  };
  try {
    const { status, headers, body } = await serveRequest(rt, port, request);
    replies.postMessage({ status, headers: [...headers], body: body !== null });
    if (body !== null) {
      await sendBody(body, answered, replies);
    }
  } catch (e) {
    replies.postMessage({ failed: String(e?.message ?? e) });
  }
  replies.postMessage({ done: true });
}

// A message of the network of the tree to this process.
function takeTreeMessage(rt, m) {
  const s = listenersOf(rt);
  if (m.do === "ended") {
    s.gone.add(m.pid);
    for (const link of [...s.links]) {
      if (link.pid === m.pid) {
        link.check();
      }
    }
  } else if (m.do === "connect") {
    const listener = s.keys.get(m.key);
    if (listener === undefined) {
      // Closed meanwhile
      refuseConnection(m.conn);
    } else {
      listener.give(m.conn);
    }
  } else {
    answerFetch(rt, m);
  }
}

const listenersSection = {
  imports(rt) {
    // The streams of the connecting end of a connection
    const connecting = (conn) => {
      const { readable, writable } = openConnection(rt, conn);
      const pair = new SockStreams(readable, writable);
      socketsOf(rt).live.add(pair);
      return pair;
    };
    return {
      puy_net_listen(op, ptr, len, at, atLen) {
        const { pid } = processOf(rt);
        const key = rt.readText(ptr, len);
        const address = rt.readText(at, atLen);
        const opened = (chosen) => {
          if (chosen === null) {
            return null;
          }
          const port = chosen.startsWith("tcp:") ? Number(chosen.slice(4)) : 0;
          const listener = new PageListener(address.replace(/\d+$/, port), () =>
            tellTree(rt, { do: "unlisten", pid, key: chosen }),
          );
          return { listener, port, number: addListener(rt, chosen, listener) };
        };
        // In the thread of the table the listener is there with its key: a connection may come
        // before any promise settles
        const chosen = treeOf(rt).request({ do: "listen", pid, key });
        const made = chosen instanceof Promise ? chosen.then(opened) : Promise.resolve(opened(chosen));
        rt.begin(
          op,
          made,
          (made) => {
            if (made === null) {
              return [SOCK_FAILED, null];
            }
            if (!rt.operations.has(op)) {
              // Given up meanwhile
              made.listener.release();
            }
            return [0, procWords(made.number, made.port)];
          },
          () => [SOCK_FAILED, null],
          () => {},
        );
      },
      puy_net_connect(op, ptr, len, ends, endsLen) {
        rt.begin(
          op,
          connectInTree(rt, rt.readText(ptr, len), rt.readText(ends, endsLen)),
          (conn) => {
            if (conn === null) {
              return [SOCK_FAILED, null];
            }
            if (!rt.operations.has(op)) {
              // Given up meanwhile
              refuseConnection(conn);
              return [SOCK_FAILED, null];
            }
            return [0, procWords(rt.put(connecting(conn)))];
          },
          () => [SOCK_FAILED, null],
          () => {},
        );
      },
      puy_net_dial(number, ends, endsLen, ptr, len) {
        const { conn, ports } = newConnection(rt, rt.readText(ends, endsLen));
        const pair = connecting({ ports, pid: conn.pid });
        if (len > 0) {
          pair.writer.write(rt.readBytes(ptr, len)).catch(() => {});
        }
        listenersOf(rt).numbers.get(number).give(conn);
        return rt.put(pair);
      },
      puy_net_hold(number) {
        listenersOf(rt).numbers.get(number).holds++;
      },
      puy_net_passed(ptr, cap) {
        return rt.writeTextInto(ptr, cap, listenersOf(rt).passed);
      },
    };
  },
  // The first process of a tree makes its network
  attach(rt) {
    const { table } = processOf(rt);
    if (table instanceof ProcessTable && table.network === null) {
      table.network = new TreeNetwork(Boolean(rt.options.network?.loopback), () => {
        const s = socketsOf(rt);
        const { listening, http } = table.network.ports();
        s.listening = new Set(listening);
        s.http = new Set(http);
        tellListeners(rt);
      });
    }
  },
  init(rt, options) {
    const s = listenersOf(rt);
    const tree = treeOf(rt);
    if (tree === null) {
      return;
    }
    Promise.resolve(tree.join(processOf(rt).pid, (m) => takeTreeMessage(rt, m))).then(
      (gone) => gone.forEach((pid) => takeTreeMessage(rt, { do: "ended", pid })),
      () => {},
    );
    for (const given of options.process.listeners ?? []) {
      const number = addListener(rt, null, new PassedListener(given));
      s.passed += `${number} ${given.address}\n`;
    }
    rt.on("childOver", (request) => {
      s.lent.get(request)?.forEach((end) => end());
      s.lent.delete(request);
    });
  },
  record(rt, tag, data, request) {
    if (tag === TAG_LISTENER) {
      const number = new DataView(data.buffer, data.byteOffset).getUint32(0, true);
      request.listeners.push(lendListener(rt, listenersOf(rt).numbers.get(number), request));
    }
  },
  end(rt) {
    endListeners(rt);
  },
  abandon(rt) {
    endListeners(rt);
  },
};

// The run ended: its listeners close, and what JavaScript has of its connections ends.
function endListeners(rt) {
  const s = listenersOf(rt);
  for (const ends of s.lent.values()) {
    ends.forEach((end) => end());
  }
  s.lent.clear();
  for (const listener of [...s.numbers.values()]) {
    listener.close();
  }
  for (const link of [...s.links]) {
    link.cut();
  }
}
// ---- end listeners ----

// ---- pipes (M7-81) ----
// The anonymous pipes (docs/spec/web.md 3.12, crates/puy-runtime-web/src/pipes.rs): a pipe inside
// the page (`TPipe.Create`), and the ends handed to the children of a run (`TStdio.FromStream`,
// `TStdio.FromChild`). An end is a stream of the table of values with the methods of `SockStreams`.
// This thread relays the bytes between an end handed over and the streams that `spawn` gave,
// whatever runs the child.

// The tag of a request's record of this section: the end of a pipe that is a standard stream
const TAG_PIPE = 32;

// The bytes of a pipe inside the page, and which of its ends are closed.
class PagePipe {
  constructor() {
    this.pieces = [];
    this.size = 0;
    this.ended = false;
    this.broken = false;
    this.waiting = new Set();
  }

  // Resolves at the next change.
  change() {
    return new Promise((resolve) => this.waiting.add(resolve));
  }

  changed() {
    const waiting = [...this.waiting];
    this.waiting.clear();
    waiting.forEach((f) => f());
  }
}

class PipeReadEnd {
  constructor(pipe) {
    this.pipe = pipe;
    // As in `SockStreams`: the read that the runtime has not taken
    this.reading = null;
  }

  read() {
    this.reading ??= this.next();
    return this.reading;
  }

  take(reading) {
    if (this.reading !== reading) {
      return false;
    }
    this.reading = null;
    return true;
  }

  // All there is, once there is some; nothing at the end.
  async next() {
    const { pipe } = this;
    while (pipe.size === 0 && !pipe.ended && !pipe.broken) {
      await pipe.change();
    }
    const all = new Uint8Array(pipe.size);
    let at = 0;
    for (const piece of pipe.pieces.splice(0)) {
      all.set(piece, at);
      at += piece.length;
    }
    pipe.size = 0;
    pipe.changed();
    return all;
  }

  // The writer fails from now on, and what it wrote is gone.
  close() {
    const { pipe } = this;
    pipe.broken = true;
    pipe.pieces.length = 0;
    pipe.size = 0;
    pipe.changed();
  }
}

class PipeWriteEnd {
  constructor(pipe) {
    this.pipe = pipe;
  }

  // Resolves once the pipe has all of `bytes`; the first of them are in it when this returns. Stops
  // when `turn.over` is set.
  async write(bytes, turn = null) {
    const { pipe } = this;
    for (let at = 0; at < bytes.length; ) {
      if (turn?.over || pipe.ended) {
        return;
      }
      if (pipe.broken) {
        throw new Error("the reading end of the pipe is closed");
      }
      const piece = bytes.slice(at, at + PIPE_LIMIT - pipe.size);
      if (piece.length === 0) {
        await pipe.change();
        continue;
      }
      at += piece.length;
      pipe.pieces.push(piece);
      pipe.size += piece.length;
      pipe.changed();
    }
  }

  async onBroken(f) {
    const { pipe } = this;
    while (!pipe.broken && !pipe.ended) {
      await pipe.change();
    }
    if (pipe.broken) {
      f();
    }
  }

  // The reader gets the end after what was written.
  close() {
    this.pipe.ended = true;
    this.pipe.changed();
  }
}

// The state of the section for a run: the ends handed over in a request whose child has not started,
// by the number of the standard stream.
function handedOf(rt) {
  rt.handed ??= new Map();
  return rt.handed;
}

// The ends handed over in `request`, for the child that started.
function takeHanded(rt, request) {
  const ends = handedOf(rt).get(request) ?? [];
  handedOf(rt).delete(request);
  return ends;
}

function closeEnd(rt, end) {
  end.close();
  socketsOf(rt).live.delete(end);
}

// Relays what comes to `end`, handed to the child of `streams`, to its input, the
// stream `writable` of it. `end` closes with the child or when that takes no more, so that who writes to the pipe fails.
async function feedChild(rt, end, streams, writable) {
  const input = writable.getWriter();
  const close = () => closeEnd(rt, end);
  input.closed.then(close, close);
  streams.onEnd(close);
  try {
    if (end.unread?.length > 0) {
      await input.write(end.unread);
    }
    for (;;) {
      const reading = end.read();
      const piece = await reading;
      end.take(reading);
      if (piece.length === 0) {
        break;
      }
      await input.write(piece);
    }
  } catch {
    // The child gets the end of its input, as when who writes to the pipe is gone
  }
  input.close().catch(() => {});
}

// Relays the outputs `sources` of a child to `end`, handed to it, which closes after them. When
// nobody reads the pipe any more, the child's writes fail.
async function drainChild(rt, end, sources) {
  const onStop = (stop) => end.onBroken(stop);
  await Promise.all(sources.map((source) => pumpBytes(source, (piece) => end.write(piece), onStop)));
  closeEnd(rt, end);
}

const pipesSection = {
  imports(rt) {
    return {
      puy_pipe_open(ptr) {
        const pipe = new PagePipe();
        const ends = [new PipeReadEnd(pipe), new PipeWriteEnd(pipe)];
        ends.forEach((end) => socketsOf(rt).live.add(end));
        rt.bytes().set(procWords(...ends.map((end) => rt.put(end))), ptr);
      },
    };
  },
  init(rt) {
    // The ends of a child that did not start
    rt.on("childOver", (request) => takeHanded(rt, request).forEach((end) => closeEnd(rt, end)));
  },
  record(rt, tag, data, request) {
    if (tag === TAG_PIPE) {
      const number = new DataView(data.buffer, data.byteOffset).getUint32(1, true);
      const end = rt.get(number);
      // The runtime closes and releases the number once the request is made
      rt.values.delete(number);
      end.unread = data.slice(5);
      const ends = handedOf(rt).get(request) ?? [];
      ends[data[0]] = end;
      handedOf(rt).set(request, ends);
    }
  },
};
// ---- end pipes ----

// ---- canvas (M7-94) ----
// The canvases of the page (docs/spec/web.md 3.13, 4.14, crates/puy-runtime-web/src/canvas.rs): the
// page gives them by name with the option `canvases` or `run.canvases`, and a program that opened one
// keeps it, whatever the page does with the name later. Each command is an import of its own. An
// import must not throw here (the runtime is in the middle of a step): the first failure of a
// canvas is kept until `puy_canvas_failure` takes it.

// By the numbers of `TLineCap`, `TLineJoin` and `TTextAlign`
const CANVAS_CAPS = ["butt", "round", "square"];
const CANVAS_JOINS = ["miter", "round", "bevel"];
const CANVAS_ALIGNS = ["left", "center", "right"];

// What `puy_canvas_open` returns when the page gave no canvas, or one that cannot be drawn on
const CANVAS_NONE = 0;
const CANVAS_FAILED = -1;

// What no command sets, as a new context has it: the page may have left something else
const CANVAS_DEFAULTS = {
  textBaseline: "alphabetic",
  direction: "inherit",
  letterSpacing: "0px",
  wordSpacing: "0px",
  fontKerning: "auto",
  fontStretch: "normal",
  fontVariantCaps: "normal",
  textRendering: "auto",
  globalCompositeOperation: "source-over",
  imageSmoothingQuality: "low",
  shadowColor: "rgba(0, 0, 0, 0)",
  filter: "none",
};

// The names of fonts that are words of CSS, which a quoted name is not
const CANVAS_GENERIC_FONTS = new Set([
  "serif",
  "sans-serif",
  "monospace",
  "cursive",
  "fantasy",
  "system-ui",
  "ui-serif",
  "ui-sans-serif",
  "ui-monospace",
  "ui-rounded",
  "math",
  "emoji",
  "fangsong",
  "-apple-system",
  "blinkmacsystemfont",
]);

const canvasDecoder = new TextDecoder();

function checkCanvas(name, canvas) {
  if (typeof canvas?.getContext !== "function") {
    throw new TypeError(`puy: the canvas ${JSON.stringify(name)} is not a canvas`);
  }
}

// The names `families`, separated by commas, for the property `font`: quoted, because a name that
// is no identifier of CSS (`Foo 3`) would make the browser ignore the whole font.
function canvasFamilies(families) {
  const names = families
    .split(",")
    .map((name) => name.trim())
    .filter((name) => name !== "")
    .map((name) => {
      if (CANVAS_GENERIC_FONTS.has(name.toLowerCase())) {
        return name;
      }
      // One the program quoted, as in CSS
      const plain = name.replace(/^(["'])(.*)\1$/s, "$2");
      return `"${plain.replace(/[\0-\x1f\x7f]/g, " ").replace(/["\\]/g, "\\$&")}"`;
    });
  return names.length === 0 ? "sans-serif" : names.join(", ");
}

// Marks a context so that `wasReset` can tell whether the page gave its canvas another size, which
// takes all of the state: settings whose values do not show. Not one alone: the page may set some of
// them itself.
const CANVAS_MARKS = { miterLimit: 10.001, lineDashOffset: 0.001, shadowOffsetX: 0.001 };

function markCanvas(context) {
  Object.assign(context, CANVAS_MARKS);
  // As the browser keeps them
  return Object.keys(CANVAS_MARKS).map((name) => [name, context[name]]);
}

// A canvas the program has open.
class OpenCanvas {
  constructor(canvas, context) {
    this.canvas = canvas;
    this.context = context;
    // The text of the first failure not taken yet
    this.failure = null;
    // The marks on the context since the page may have run (`leave`), until the next command
    this.marks = null;
    this.begin();
  }

  // Starts on the state of the page, which gets it back in `close`.
  begin() {
    this.context.save();
    this.setDefaults();
    // How many pixels 1 of the coordinates is, along the lines of text (1 if the page left a
    // transform that draws nothing)
    const { a, b } = this.context.getTransform();
    this.scale = Math.hypot(a, b) || 1;
    // What was set for each `save` of the program
    this.saved = [];
  }

  // Sets those of the defaults this browser knows, and forgets what is set.
  setDefaults() {
    for (const [name, value] of Object.entries(CANVAS_DEFAULTS)) {
      if (name in this.context) {
        this.context[name] = value;
      }
    }
    this.forget();
  }

  // The program yields to the page, which may draw on the canvas or change its size.
  leave() {
    this.marks ??= markCanvas(this.context);
  }

  // Whether the page gave the canvas another size since `leave`: every mark is gone.
  wasReset() {
    return this.marks !== null && this.marks.every(([name, value]) => this.context[name] !== value);
  }

  // Before the first command after the page may have run. A new size took what the program saved
  // too, and the transform the page then set is under those of the program.
  refresh() {
    const reset = this.wasReset();
    this.marks = null;
    if (reset) {
      this.begin();
    } else {
      this.saved = this.saved.map(() => ({ color: -1, alpha: -1, font: null }));
      this.setDefaults();
    }
  }

  // Setting the same again costs more than most commands, so what is set is kept. A color or an
  // opacity of -1 and a font of null are not known
  forget() {
    this.color = -1;
    this.alpha = -1;
    this.font = null;
  }

  save() {
    this.context.save();
    this.saved.push({ color: this.color, alpha: this.alpha, font: this.font });
  }

  restore() {
    if (this.saved.length > 0) {
      this.context.restore();
      Object.assign(this, this.saved.pop());
    }
  }

  // Sets both styles: a command is a fill or a stroke, and says its paint before it.
  setPaint(style, alpha) {
    this.context.fillStyle = style;
    this.context.strokeStyle = style;
    this.context.globalAlpha = alpha;
    this.alpha = alpha;
  }

  setColor(rgba, alpha) {
    if (this.color !== rgba || this.alpha !== alpha) {
      this.setPaint(`#${rgba.toString(16).padStart(8, "0")}`, alpha);
      this.color = rgba;
    }
  }

  setGradient(at, offsets, colors, alpha) {
    const gradient =
      at.length === 4 ? this.context.createLinearGradient(...at) : this.context.createRadialGradient(...at);
    for (let i = 0; i < colors.length; i++) {
      gradient.addColorStop(offsets[i], `#${colors[i].toString(16).padStart(8, "0")}`);
    }
    this.color = -1;
    this.setPaint(gradient, alpha);
  }

  setFont(families, size, weight, italic) {
    const last = this.font;
    if (last?.families === families && last.size === size && last.weight === weight && last.italic === italic) {
      return;
    }
    this.context.font = `${italic ? "italic " : ""}${weight} ${size}px ${canvasFamilies(families)}`;
    this.font = { families, size, weight, italic };
  }

  // Puts the path of the commands `ops` and the coordinates `p` in the context.
  setPath(ops, p) {
    const c = this.context;
    c.beginPath();
    let at = 0;
    for (const op of ops) {
      switch (op) {
        case 0:
          c.moveTo(p[at], p[at + 1]);
          at += 2;
          break;
        case 1:
          c.lineTo(p[at], p[at + 1]);
          at += 2;
          break;
        case 2:
          c.quadraticCurveTo(p[at], p[at + 1], p[at + 2], p[at + 3]);
          at += 4;
          break;
        case 3:
          c.bezierCurveTo(p[at], p[at + 1], p[at + 2], p[at + 3], p[at + 4], p[at + 5]);
          at += 6;
          break;
        default:
          c.closePath();
      }
    }
  }

  // Takes back what the program left, down to the state of the page.
  close() {
    if (this.wasReset()) {
      return;
    }
    while (this.saved.length > 0) {
      this.restore();
    }
    this.context.restore();
  }
}

const canvasSection = {
  imports(rt) {
    const text = (ptr, len) => canvasDecoder.decode(rt.bytes().subarray(ptr, ptr + len));
    const doubles = (ptr, n) => new Float64Array(rt.exports.memory.buffer, ptr, n);
    // Runs the command `f` on the open canvas `handle`, and keeps its failure
    const on = (handle, f) => {
      const canvas = rt.get(handle);
      try {
        if (canvas.marks !== null) {
          canvas.refresh();
        }
        f(canvas, canvas.context);
      } catch (e) {
        canvas.failure ??= errorMessage(e).message || "the command failed";
      }
    };
    return {
      puy_canvas_open(ptr, len) {
        const s = rt.canvas;
        const name = text(ptr, len);
        const canvas = s.given.get(name);
        if (canvas === undefined) {
          return CANVAS_NONE;
        }
        const failed = (reason) => {
          s.failure = `the canvas ${JSON.stringify(name)} ${reason}`;
          return CANVAS_FAILED;
        };
        try {
          const context = canvas.getContext("2d");
          if (!context) {
            return failed("has no 2D context: it is in use for something else, as WebGL");
          }
          // A canvas has one context: what two would keep of it could not both be true
          if (s.open.has(context)) {
            return failed("is already open");
          }
          const opened = new OpenCanvas(canvas, context);
          s.open.set(context, opened);
          return rt.put(opened);
        } catch (e) {
          return failed(`cannot be opened: ${errorMessage(e).message}`);
        }
      },
      puy_canvas_wait(op, ptr, len) {
        const s = rt.canvas;
        const name = text(ptr, len);
        const given = new Promise((resolve) => {
          if (s.given.has(name)) {
            resolve();
          } else {
            s.waits.set(op, { name, resolve });
          }
        });
        rt.begin(op, given, () => [0, null], () => [0, null], () => s.waits.delete(op));
      },
      puy_canvas_failure(handle, ptr, cap) {
        const from = handle === 0 ? rt.canvas : rt.get(handle);
        if (from.failure === null) {
          return 0;
        }
        const len = rt.writeTextInto(ptr, cap, from.failure);
        if (len <= cap) {
          from.failure = null;
        }
        return len;
      },
      puy_canvas_close(handle) {
        const canvas = rt.get(handle);
        // The end of the run closed it already
        if (canvas !== undefined) {
          rt.canvas.open.delete(canvas.context);
          canvas.close();
        }
      },
      puy_canvas_size(handle, out) {
        on(handle, ({ canvas, scale }) => doubles(out, 3).set([canvas.width, canvas.height, scale]));
      },
      puy_canvas_save(handle) {
        on(handle, (canvas) => canvas.save());
      },
      puy_canvas_restore(handle) {
        on(handle, (canvas) => canvas.restore());
      },
      puy_canvas_transform(handle, a, b, c, d, e, f) {
        on(handle, (_, context) => context.transform(a, b, c, d, e, f));
      },
      puy_canvas_clip(handle, ops, n, points, count, evenOdd) {
        on(handle, (canvas, context) => {
          canvas.setPath(rt.bytes().subarray(ops, ops + n), doubles(points, count));
          context.clip(evenOdd ? "evenodd" : "nonzero");
        });
      },
      puy_canvas_color(handle, rgba, alpha) {
        // The numbers of an import are signed
        on(handle, (canvas) => canvas.setColor(rgba >>> 0, alpha));
      },
      puy_canvas_gradient(handle, at, atLen, offsets, colors, stops, alpha) {
        on(handle, (canvas) => {
          const rgba = new Uint32Array(rt.exports.memory.buffer, colors, stops);
          canvas.setGradient(doubles(at, atLen), doubles(offsets, stops), rgba, alpha);
        });
      },
      puy_canvas_fill(handle, ops, n, points, count, evenOdd) {
        on(handle, (canvas, context) => {
          canvas.setPath(rt.bytes().subarray(ops, ops + n), doubles(points, count));
          context.fill(evenOdd ? "evenodd" : "nonzero");
        });
      },
      puy_canvas_stroke(handle, ops, n, points, count, width, cap, join, miter, dash, dashLen, dashOffset) {
        on(handle, (canvas, context) => {
          context.lineWidth = width;
          context.lineCap = CANVAS_CAPS[cap];
          context.lineJoin = CANVAS_JOINS[join];
          context.miterLimit = miter;
          context.setLineDash([...doubles(dash, dashLen)]);
          context.lineDashOffset = dashOffset;
          canvas.setPath(rt.bytes().subarray(ops, ops + n), doubles(points, count));
          context.stroke();
        });
      },
      puy_canvas_text(handle, ptr, len, x, y, align, families, familiesLen, size, weight, italic) {
        on(handle, (canvas, context) => {
          canvas.setFont(text(families, familiesLen), size, weight, italic);
          context.textAlign = CANVAS_ALIGNS[align];
          context.fillText(text(ptr, len), x, y);
        });
      },
      puy_canvas_measure(handle, ptr, len, families, familiesLen, size, weight, italic, out) {
        on(handle, (canvas, context) => {
          canvas.setFont(text(families, familiesLen), size, weight, italic);
          const m = context.measureText(text(ptr, len));
          doubles(out, 3).set([m.width, m.fontBoundingBoxAscent, m.fontBoundingBoxDescent]);
        });
      },
      // `createImageBitmap` gives a `Promise`: a canvas out of the page takes the pixels at once
      puy_canvas_image(width, height, ptr) {
        try {
          const canvas = new OffscreenCanvas(width, height);
          const pixels = new Uint8ClampedArray(rt.exports.memory.buffer, ptr, width * height * 4);
          canvas.getContext("2d").putImageData(new ImageData(pixels, width, height), 0, 0);
          return rt.put(canvas);
        } catch (e) {
          rt.canvas.failure = `cannot make an image of ${width} by ${height} pixels: ${errorMessage(e).message}`;
          return 0;
        }
      },
      puy_canvas_draw(handle, image, at, smooth, alpha) {
        on(handle, (canvas, context) => {
          context.imageSmoothingEnabled = smooth !== 0;
          if (canvas.alpha !== alpha) {
            context.globalAlpha = alpha;
            canvas.alpha = alpha;
          }
          context.drawImage(rt.get(image), ...doubles(at, 8));
        });
      },
      puy_canvas_read(handle, width, height, out, len) {
        on(handle, (_, context) => {
          const { data } = context.getImageData(0, 0, width, height, { colorSpace: "srgb" });
          rt.bytes().set(data.subarray(0, len), out);
        });
      },
    };
  },
  // The start is refused for a value that is not a canvas
  init(rt, options) {
    const canvases = options.canvases ?? {};
    if (typeof canvases !== "object") {
      throw new TypeError("puy: `canvases` is not an object");
    }
    for (const [name, canvas] of rt.canvas.given) {
      checkCanvas(name, canvas);
    }
  },
  attach(rt, run) {
    const s = {
      // name -> the canvas of the page
      given: new Map(Object.entries(rt.options.canvases ?? {})),
      // The contexts the program has open: context -> `OpenCanvas`
      open: new Map(),
      // The operations `puy_canvas_wait` that wait: number -> { name, resolve }
      waits: new Map(),
      // Why the last `puy_canvas_open` or `puy_canvas_image` failed
      failure: null,
    };
    rt.canvas = s;
    rt.on("run", () => {
      for (const canvas of s.open.values()) {
        canvas.leave();
      }
    });
    run.canvases = {
      set(name, canvas) {
        if (typeof name !== "string") {
          throw new TypeError("puy: the name of the canvas is not a string");
        }
        checkCanvas(name, canvas);
        if (rt.settled) {
          return;
        }
        s.given.set(name, canvas);
        for (const [op, wait] of s.waits) {
          if (wait.name === name) {
            s.waits.delete(op);
            wait.resolve();
          }
        }
      },
      delete: (name) => s.given.delete(name),
    };
  },
  end(rt) {
    const s = rt.canvas;
    for (const canvas of s.open.values()) {
      canvas.close();
    }
    s.open.clear();
    s.given.clear();
  },
};
// ---- end canvas ----

// ---- workers (M7-79) ----
// The Workers of the browser that run something for this thread (docs/spec/web.md 4.13): a Worker
// loads this same file, whose end sees by the Worker's name which part of `WORKER_ROLES` it plays.
// The children of a program (`workerProcesses`) are one role; `openWorker` and the pipes know
// nothing of them.

// What the name of a Worker of the glue starts with; its role follows
const WORKER_NAME = "puy:";
// The most bytes in a pipe that its reader has not taken (a pipe of Linux holds as many)
const PIPE_LIMIT = 65536;
// A browser (Chromium) may keep the thread and the memory of a Worker that is terminated right after
// a Worker it had started, though nothing runs in it any more. So a Worker that started others is
// terminated only once they have been gone for this long,
const WORKER_GONE_MS = 100;
// or when it did not say in this long that its run ended (it may be busy inside one call of the
// runtime). One that said so waits for those under it, each no longer than this, and is waited for
const WORKER_WAIT_MS = 1000;
// The promises of the Workers of this thread that are not gone yet
const workersHere = new Set();

// The role this script plays as the script of a Worker of the glue, or undefined. Only a dedicated
// Worker has a name to tell (a Service Worker has none).
function workerRole() {
  const inWorker = typeof WorkerGlobalScope !== "undefined" && self instanceof WorkerGlobalScope;
  if (!inWorker || !self.name?.startsWith(WORKER_NAME)) {
    return undefined;
  }
  return WORKER_ROLES[self.name.slice(WORKER_NAME.length)];
}

// In a Worker of the glue only the glue runs. When it is in one file with the program of the page
// (a bundler), that would run again in every child, which would start children of its own past any
// limit: the start of the child fails with this instead.
function refuseInWorkerRole() {
  if (workerRole() !== undefined) {
    throw new Error("puy: a child process runs the script of the page: serve puy.js as a file of its own, not bundled");
  }
}

// Starts a Worker with the role `role`. `onMessage(data)` gets what it posts; `onError(error)` is
// called when its script does not load, or fails outside a promise.
function openWorker(role, onMessage, onError) {
  const worker = new Worker(import.meta.url, { type: "module", name: WORKER_NAME + role });
  worker.onmessage = (e) => onMessage(e.data);
  worker.onerror = (e) => {
    e.preventDefault();
    onError(new Error(e.message || `the script of the Worker did not load: ${import.meta.url}`));
  };
  return worker;
}

// A pipe of bytes between two threads is a pair of ports, one for each end. The reader is sent
// `{ data }` and `{ end }`, the writer `{ taken }` (how many bytes the reader took) and
// `{ closed }` (the reader takes no more).

// The writing end at `port`, a `WritableStream`: a write waits while the pipe is full. `onOver` is
// called once nothing more is written.
function pipeWriter(port, onOver = () => {}) {
  let room = PIPE_LIMIT;
  let broken = null;
  let wake = () => {};
  const fail = (text) => {
    broken ??= new Error(text);
    wake();
  };
  const finish = () => {
    port.postMessage({ end: true });
    onOver();
  };
  return new WritableStream({
    start(controller) {
      // `abort` below is called only after the write that waits
      controller.signal.addEventListener("abort", () => fail("the pipe was given up"));
      port.onmessage = ({ data: m }) => {
        if (m.closed) {
          fail("the reading end of the pipe is closed");
          controller.error(broken);
          onOver();
          return;
        }
        room += m.taken;
        wake();
      };
    },
    async write(bytes) {
      for (let at = 0; at < bytes.length; ) {
        while (room === 0 && broken === null) {
          await new Promise((resolve) => (wake = resolve));
        }
        if (broken !== null) {
          throw broken;
        }
        const data = bytes.slice(at, at + room);
        at += data.length;
        room -= data.length;
        port.postMessage({ data }, [data.buffer]);
      }
    },
    close: finish,
    abort: finish,
  });
}

// The reading end at `port`: `{ readable, whole }`, where `whole` resolves once all that will come
// is here (read or not), or nobody wants it.
function pipeReader(port) {
  const pieces = [];
  let ended = false;
  let wake = () => {};
  let settle;
  const whole = new Promise((resolve) => (settle = resolve));
  const end = () => {
    ended = true;
    port.close();
    settle();
    wake();
  };
  port.onmessage = ({ data: m }) => {
    if (m.end) {
      end();
      return;
    }
    pieces.push(m.data);
    wake();
  };
  const readable = new ReadableStream(
    {
      async pull(controller) {
        while (pieces.length === 0 && !ended) {
          await new Promise((resolve) => (wake = resolve));
        }
        const piece = pieces.shift();
        if (piece === undefined) {
          controller.close();
          return;
        }
        controller.enqueue(piece);
        port.postMessage({ taken: piece.length });
      },
      cancel() {
        pieces.length = 0;
        port.postMessage({ closed: true });
        end();
      },
    },
    { highWaterMark: 0 },
  );
  return { readable, whole };
}

// A promise with what settles it.
function deferred() {
  const d = {};
  d.promise = new Promise((resolve, reject) => Object.assign(d, { resolve, reject }));
  return d;
}

// An error as a message, and back: what `puy_proc_spawn` tells apart is the name.
const errorMessage = (e) => ({ name: String(e?.name ?? "Error"), message: String(e?.message ?? e) });
const messageError = ({ name, message }) => new DOMException(message, name);

// The option `process` of `start` with which each child is a Worker that runs the same program, or
// one of `programs` (name -> `.puyc`, in the forms of the option `payload`). `limit` is that of the
// option `process`; `unpacker` and `unpackLimit`, those of `start`, are for the programs.
export function workerProcesses(options = {}) {
  refuseInWorkerRole();
  // `false` is not a way to refuse the processes
  if (typeof (options ?? {}) !== "object") {
    throw new TypeError("puy: the options of the processes are not an object");
  }
  const { limit, programs = {}, unpacker, unpackLimit } = options ?? {};
  if (typeof programs !== "object" || programs === null) {
    throw new TypeError("puy: `programs` is not an object");
  }
  if (typeof Worker !== "function") {
    return { unavailable: "there are no Web Workers to run a child process here" };
  }
  // name -> the promise of its bytes, loaded when it is first started
  const loaded = new Map();
  const load = (name) => {
    if (!Object.hasOwn(programs, name)) {
      return Promise.reject(new DOMException("the page has no program of this name", "NotFoundError"));
    }
    if (!loaded.has(name)) {
      const bytes = unpack(programs[name], { unpacker, unpackLimit });
      loaded.set(name, bytes);
      // The next start tries again
      bytes.catch(() => loaded.delete(name));
    }
    return loaded.get(name);
  };
  return { limit, spawn: (request) => spawnWorker(request, load) };
}

// Starts the child of `request` in a Worker (the `spawn` of `workerProcesses`), once its program
// runs. `load(name)` gives the bytes of a program other than the parent's own.
//
// The Worker is posted `{ start }`, then `{ signal }` for the child, `{ relay, signal }` for a
// process under it, `{ to, net }` for the network of the process `to` (the child or one under it),
// and `{ answer, value | error }`. It posts `{ started }` or `{ failed }`, then `{ exit }`, `{ ending }`
// once its run ended, `{ below }` once the Workers it started are gone, and
// `{ call, method, args }` for what only the first process has: the table, the network and the
// programs.
async function spawnWorker(request, load) {
  if (request.cwd !== null) {
    throw new DOMException("a child in the browser has no working directory of its own", "NotSupportedError");
  }
  const { args, env, memoryLimit, pid, image, files } = request;
  const payload = request.self ? image.payload : await load(request.program);
  const [input, output, errors] = [new MessageChannel(), new MessageChannel(), new MessageChannel()];
  const [stdout, stderr] = [pipeReader(output.port1), pipeReader(errors.port1)];
  const started = deferred();
  const exited = deferred();
  // Nobody waits for the end of a child that did not start, nor for the start when posting fails
  exited.promise.catch(() => {});
  started.promise.catch(() => {});
  // Whether the Worker started others, whether it is to end, and its word that its run ended, then
  // that those are gone
  let nested = false;
  let over = false;
  const ending = deferred();
  const below = deferred();
  const gone = deferred();
  workersHere.add(gone.promise);
  gone.promise.then(() => workersHere.delete(gone.promise));
  const stop = async () => {
    if (over) {
      return;
    }
    over = true;
    if (nested) {
      const late = new Promise((resolve) => setTimeout(resolve, WORKER_WAIT_MS));
      await Promise.race([ending.promise.then(() => below.promise), late.then(() => ending.settled && below.promise)]);
    }
    worker.terminate();
    setTimeout(gone.resolve, WORKER_GONE_MS);
  };
  const fail = (error) => {
    stop();
    started.reject(error);
    exited.reject(error);
  };
  const methods = {
    async register(info) {
      nested = true;
      let registered = 0;
      const send = (signal) => {
        worker.postMessage({ relay: registered, signal });
        return true;
      };
      registered = await request.table.register({ ...info, send });
      return registered;
    },
    running: (of) => request.table.running?.(of),
    remove: (of) => request.table.remove(of),
    signalGroup: (group, signal) => request.table.signalGroup(group, signal),
    join: (of) => request.table.network.join(of, (net) => worker.postMessage({ to: of, net }, portsOf(net))),
    network: (message) => request.table.network.request(message),
    load,
  };
  const answer = async ({ call, method, args: given }) => {
    try {
      worker.postMessage({ answer: call, value: await methods[method](...given) });
    } catch (e) {
      worker.postMessage({ answer: call, error: errorMessage(e) });
    }
  };
  const worker = openWorker(
    "process",
    async (m) => {
      if (m.ending) {
        ending.settled = true;
        ending.resolve();
      } else if (m.below) {
        below.resolve();
      } else if (over) {
        // The process has ended for the others: it takes no part in the tree any more
      } else if (m.call !== undefined) {
        answer(m);
      } else if (m.started) {
        started.resolve();
      } else if (m.failed) {
        fail(messageError(m.failed));
      } else {
        started.resolve();
        // What it wrote comes by other ports, perhaps after this
        await Promise.all([stdout.whole, stderr.whole]);
        stop();
        exited.resolve(m.exit);
      }
    },
    fail,
  );
  const ports = [input.port2, output.port2, errors.port2];
  const { listeners } = request;
  // Whether the tree has the network inside the page
  const loopback = request.table.network?.loopback ?? null;
  // Each line of a child that writes where its parent does is seen at once, unless the setting of
  // the native runtime says otherwise (its other values change nothing here)
  const buffering = env.PUY_STDOUT_BUFFERING;
  const lines = buffering === "line" || (buffering !== "full" && request.stdout === "inherit");
  try {
    const start = { image: { wasm: image.wasm, payload }, args, env, memoryLimit, files, pid, lines, ports, listeners, loopback };
    worker.postMessage({ start }, [...ports, ...listeners.map((l) => l.calls)]);
    await started.promise;
  } catch (e) {
    fail(e);
    throw e;
  }
  return {
    stdin: pipeWriter(input.port1),
    stdout: stdout.readable,
    stderr: stderr.readable,
    exited: exited.promise,
    kill(signal) {
      if (signal === "SIGKILL") {
        // One that started others ends its run, and with it those, before it is terminated
        if (nested) {
          worker.postMessage({ signal });
        }
        stop();
        exited.resolve({ signal });
      } else {
        worker.postMessage({ signal });
      }
    },
  };
}

// The role of a child of `workerProcesses`: runs the program the parent hands it.
function processWorker(scope) {
  // The calls that wait for their answers, and what signals the children, by PID
  const calls = new Map();
  const children = new Map();
  // What takes the messages of the network for this process and those under it, by PID
  const members = new Map();
  let lastCall = 0;
  let run = null;
  const call = (method, ...args) =>
    new Promise((resolve, reject) => {
      calls.set(++lastCall, { resolve, reject });
      scope.postMessage({ call: lastCall, method, args }, args.flatMap(portsOf));
    });
  // The table of the tree, which the first process has
  const table = {
    async register({ send, ...info }) {
      const pid = await call("register", info);
      children.set(pid, send);
      return pid;
    },
    running: (pid) => call("running", pid),
    remove(pid) {
      children.delete(pid);
      members.delete(pid);
      return call("remove", pid);
    },
    signalGroup: (group, signal) => call("signalGroup", group, signal),
    network: null,
  };
  const begin = ({ image, args, env, memoryLimit, files, pid, lines, ports: [input, output, errors], listeners, loopback }) => {
    if (loopback !== null) {
      table.network = {
        loopback,
        join(of, post) {
          members.set(of, post);
          return call("join", of);
        },
        request: (message) => call("network", message),
      };
    }
    const launched = launch({
      ...image,
      args,
      env,
      memoryLimit,
      files,
      stdin: { pipe: true },
      stdout: pipeWriter(output),
      stderr: pipeWriter(errors),
      stdoutBuffering: lines ? "line" : "full",
      process: { spawn: (request) => spawnWorker(request, (name) => call("load", name)), table, pid, listeners },
    });
    run = launched.run;
    launched.rt.on("started", () => scope.postMessage({ started: true }));
    // The program may end without reading its input
    pipeReader(input).readable.pipeTo(run.stdin.writable).catch(() => {});
    // A signal and a fatal error do not wait for the output to be read: what the pipes took is all
    // there is
    const cut = (exit) =>
      setTimeout(() => {
        output.postMessage({ end: true });
        errors.postMessage({ end: true });
        scope.postMessage({ exit });
      }, 0);
    // Those this process started end with it
    const endOthers = async () => {
      scope.postMessage({ ending: true });
      await Promise.all(workersHere);
      scope.postMessage({ below: true });
    };
    run.then(endOthers, endOthers);
    run.then(
      ({ exitCode, signal }) => {
        if (signal === null) {
          scope.postMessage({ exit: { code: exitCode } });
        } else {
          cut({ signal });
        }
      },
      (e) => {
        if (e instanceof PuyFatalError) {
          cut({ code: e.exitCode });
        } else {
          scope.postMessage({ failed: errorMessage(e) });
        }
      },
    );
  };
  scope.onmessage = ({ data: m }) => {
    if (m.start) {
      begin(m.start);
    } else if (m.relay !== undefined) {
      children.get(m.relay)?.(m.signal);
    } else if (m.net !== undefined) {
      members.get(m.to)?.(m.net);
    } else if (m.signal !== undefined) {
      run.signal(m.signal);
    } else {
      const { resolve, reject } = calls.get(m.answer);
      calls.delete(m.answer);
      if (m.error) {
        reject(messageError(m.error));
      } else {
        resolve(m.value);
      }
    }
  };
}

const WORKER_ROLES = { process: processWorker };
// ---- end workers ----

const SECTIONS = [core, fetchSection, websocketSection, callSection, sqliteSection, serveSection, socketsSection, clockSection, stdinSection, signalsSection, processSection, listenersSection, pipesSection, canvasSection];

// This file is the script of a Worker of the glue (`openWorker`)
workerRole()?.(self);
