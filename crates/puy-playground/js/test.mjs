// Calls the entry points of the Playground from Node (docs/spec/playground.md 5): compiling,
// formatting, running and interrupting, the export and the import of a project (8) and the Build
// (10), through its glue (`playground.js`) and the glue of the browser runtime (`puy.js`), copied
// side by side as the site has them. The export and the Build take the runtimes of the site.
//
// Usage: node crates/puy-playground/js/test.mjs <puy_playground.wasm> <runtimes> <archives> <puy>
// (Node 22 or later): `<runtimes>` the folder pascal/runtimes.pas wrote from the archives of the
// runtimes unpacked in `<archives>` (`runtime/` of the site, with `web/` and `linux-x64/`; 9.1),
// and `<puy>` the `puy` whose `puy build --compress` the Build must give the same bytes as, with
// the runtimes of `<archives>` as its toolchains.

import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { inflateRawSync } from "node:zlib";

const here = dirname(fileURLToPath(import.meta.url));
const [wasmPath, runtimes, archives, puy] = process.argv.slice(2);
if (!wasmPath || !runtimes || !archives || !puy) {
  console.error("usage: node crates/puy-playground/js/test.mjs <puy_playground.wasm> <runtimes> <archives> <puy>");
  process.exit(2);
}
const site = mkdtempSync(join(tmpdir(), "puy-playground-"));
process.on("exit", () => rmSync(site, { recursive: true, force: true }));
copyFileSync(join(here, "playground.js"), join(site, "playground.js"));
copyFileSync(join(here, "../../puy-runtime-web/js/puy.js"), join(site, "puy.js"));
const { load, projectPathError } = await import(pathToFileURL(join(site, "playground.js")).href);
const { VERSION, start, unpack, workerProcesses } = await import(pathToFileURL(join(site, "puy.js")).href);
const playground = await load(readFileSync(wasmPath));

// Compiles `source` as `main.pas` and runs it: the exit code and the output as [kind, text].
async function compileAndRun(source, options = {}) {
  const compiled = await playground.compile({ "main.pas": source });
  assert.equal(compiled.ok, true, JSON.stringify(compiled.diagnostics));
  const output = [];
  const { exitCode } = await playground.run(compiled.module, {
    ...options,
    onOutput: (kind, text) => output.push([kind, text]),
  });
  return { exitCode, output };
}

test("a program compiles to a module and runs", async () => {
  const compiled = await playground.compile({ "main.pas": "program Main;\nbegin\n  WriteLn('hi');\nend.\n" });
  assert.equal(compiled.ok, true);
  assert.deepEqual(compiled.diagnostics.summary, { errors: 0, warnings: 0, notes: 0 });
  assert.equal(new TextDecoder().decode(compiled.module.subarray(0, 4)), "PUYC");
  const output = [];
  const { exitCode } = await playground.run(compiled.module, {
    onOutput: (kind, text) => output.push([kind, text]),
  });
  assert.equal(exitCode, 0);
  assert.deepEqual(output, [["stdout", "hi\n"]]);
});

test("errors give the diagnostics and no module", async () => {
  const compiled = await playground.compile({ "main.pas": "program Main;\nbegin\n  X := 1;\nend.\n" });
  assert.equal(compiled.ok, false);
  assert.equal(compiled.module, null);
  assert.equal(compiled.diagnostics.schema, "puy.diagnostics/1");
  assert.deepEqual(
    compiled.diagnostics.diagnostics.map((d) => [d.code, d.primary.file, d.primary.line]),
    [["E0700", "main.pas", 3]],
  );
});

test("the units of a package come from the sources", async () => {
  const compiled = await playground.compile(
    {
      "puy.toml": "",
      "app.pas": "program App;\nuses Greet;\nbegin\n  WriteLn(Greeting);\nend.\n",
      "src/Greet.pas":
        "unit Greet;\ninterface\nfunction Greeting: string;\nimplementation\n" +
        "function Greeting: string;\nbegin\n  Result := 'from a unit';\nend;\nend.\n",
    },
    "app.pas",
  );
  assert.equal(compiled.ok, true, JSON.stringify(compiled.diagnostics));
  const output = [];
  await playground.run(compiled.module, { onOutput: (kind, text) => output.push([kind, text]) });
  assert.deepEqual(output, [["stdout", "from a unit\n"]]);
});

test("the program reads the standard input and writes standard error", async () => {
  const { exitCode, output } = await compileAndRun(
    "program Main;\nvar S: string;\nbegin\n  ReadLn(S);\n  WriteLn(ErrOutput, 'got ', S);\n  ExitCode := 3;\nend.\n",
    { stdin: "abc\n" },
  );
  assert.equal(exitCode, 3);
  assert.deepEqual(output, [["stderr", "got abc\n"]]);
});

test("formatting gives the text, or refuses with the errors", async () => {
  const formatted = await playground.format("program Main; begin writeln('a') end.");
  assert.equal(formatted.ok, true);
  assert.equal(formatted.text, "program Main;\nbegin\n  WriteLn('a')\nend.\n");
  const refused = await playground.format("program Main;\nbegin\n  if then\nend.\n", "cell.pas");
  assert.equal(refused.ok, false);
  assert.equal(refused.text, null);
  assert.ok(refused.diagnostics.summary.errors > 0);
  assert.equal(refused.diagnostics.diagnostics[0].primary.file, "cell.pas");
});

test("interrupting a waiting program runs its finally block", async () => {
  const compiled = await playground.compile({
    "main.pas":
      "program Main;\nuses System.SysUtils;\nbegin\n  try\n    WriteLn('waiting');\n    while True do\n      Sleep(10);\n" +
      "  finally\n    WriteLn('cleaned up');\n  end;\nend.\n",
  });
  assert.equal(compiled.ok, true, JSON.stringify(compiled.diagnostics));
  const output = [];
  const run = playground.run(compiled.module, {
    onOutput: (kind, text) => {
      output.push([kind, text]);
      if (text === "waiting\n") {
        run.interrupt();
      }
    },
  });
  const { exitCode, report } = await run;
  assert.equal(exitCode, 130);
  assert.equal(report, "");
  assert.deepEqual(output, [
    ["stdout", "waiting\n"],
    ["stdout", "cleaned up\n"],
  ]);
});

test("interrupting before the program starts ends it as it starts", async () => {
  const compiled = await playground.compile({
    "main.pas": "program Main;\nuses System.SysUtils;\nbegin\n  while True do\n    Sleep(10);\nend.\n",
  });
  const run = playground.run(compiled.module);
  run.interrupt();
  assert.equal((await run).exitCode, 130);
});

// A program that never waits cannot raise `EInterrupted`: the second interrupt ends it at once,
// without waiting for the grace period (3 s), with the report of the task left running.
test("a second interrupt ends a program that does not wait", async () => {
  const compiled = await playground.compile({
    "main.pas": "program Main;\nvar I: Integer;\nbegin\n  WriteLn('busy');\n  while True do\n    Inc(I);\nend.\n",
  });
  const run = playground.run(compiled.module, {
    onOutput: (kind, text) => {
      if (text === "busy\n") {
        run.interrupt();
        run.interrupt();
      }
    },
  });
  const started = performance.now();
  const { exitCode, report } = await run;
  assert.equal(exitCode, 130);
  assert.ok(performance.now() - started < 2000, "the second interrupt did not end the program at once");
  assert.match(report, /^error: 1 task did not finish/);
});

// The files given to `run` are the program's file system (docs/spec/playground.md 3.3): the
// regular file APIs read and write them, SQLite keeps a database file there, and every isolate
// sees the same tree.
test("the files of a run are the program's file system", async () => {
  const files = {
    "main.pas":
      "program Main;\nuses System.SysUtils, System.IOUtils, Puy.Data, Puy.Data.Sqlite;\nbegin\n" +
      "  WriteLn(TFile.ReadAllText('data/input.txt'));\n" +
      "  TFile.WriteAllText('out.txt', 'written');\n  WriteLn(TFile.ReadAllText('out.txt'));\n" +
      "  var Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');\n" +
      "  Db.Exec('create table t(x integer)');\n  Db.Exec('insert into t values (42)');\n  Db.Close;\n" +
      "  Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');\n" +
      "  var Rows := Db.Query('select x from t');\n  Rows.Next;\n  WriteLn(Rows.GetValue(0).ToString);\n" +
      "  Rows.Close;\n  Db.Close;\nend.\n",
    "data/input.txt": new TextEncoder().encode("from the files"),
  };
  const compiled = await playground.compile(files);
  assert.equal(compiled.ok, true, JSON.stringify(compiled.diagnostics));
  const output = [];
  const { exitCode } = await playground.run(compiled.module, {
    files,
    onOutput: (kind, text) => output.push([kind, text]),
  });
  assert.equal(exitCode, 0, JSON.stringify(output));
  assert.deepEqual(output, [
    ["stdout", "from the files\n"],
    ["stdout", "written\n"],
    ["stdout", "42\n"],
  ]);
});

// The names of `TDirectoryScope` on the file system in memory of the browser runtime (docs/spec/
// stdlib/System.SysUtils/DirectoryScope.md 5): the golden case, with the output it has natively.
test("a directory held open keeps its names inside", async () => {
  const golden = (name) => readFileSync(join(here, "../../../tests/golden/host", name), "utf8");
  const { exitCode, output } = await compileAndRun(golden("directory_scope_no_links.pas"), { files: {} });
  assert.equal(exitCode, 0);
  assert.ok(output.every(([kind]) => kind === "stdout"));
  assert.equal(output.map(([, text]) => text).join(""), golden("directory_scope_no_links.out"));
});

// Without `files` the run has no file system, as the output of `web` (docs/spec/web.md 6).
test("a run without files has no file system", async () => {
  const { exitCode, output } = await compileAndRun(
    "program Main;\nuses System.SysUtils, System.IOUtils;\nbegin\n  try\n    TFile.ReadAllText('main.pas');\n" +
      "  except\n    on E: Exception do\n      WriteLn(E.ClassName);\n  end;\nend.\n",
  );
  assert.equal(exitCode, 0);
  assert.deepEqual(output, [["stdout", "ENotSupportedException\n"]]);
});

// Every example the page offers (web/examples.js) compiles and runs to its end in the Playground,
// with its files where the page puts them (`src/main.pas`, and a package's `src/`, `web/` and
// `data/`) and the `puy.toml` the Worker adds; one that serves tells its port, answers its page,
// and ends when it is interrupted; a Web app answers the calls of its page (docs/spec/playground.md
// 6.2).
const { EXAMPLES, exampleFiles, exampleId } = await import(pathToFileURL(join(here, "../web/examples.js")).href);
const examplesDir = join(here, "../../../examples");

// The files of the compilation and the run of `example`, as the Worker makes them
function exampleProject(example) {
  const files = { "puy.toml": "" };
  for (const [file, path] of exampleFiles(example)) {
    files[path] = readFileSync(join(examplesDir, file));
  }
  return files;
}

// Compiles `example` and starts it, its output put in `output`: `{ run }`, the run in an object
// (the run is a Promise of the end, which an async function would wait for)
async function startExample(example, output, options = {}) {
  const files = exampleProject(example);
  const compiled = await playground.compile(files, "src/main.pas");
  assert.equal(compiled.ok, true, JSON.stringify(compiled.diagnostics));
  const run = playground.run(compiled.module, {
    files,
    memoryLimit: 256 * 1024 * 1024,
    onOutput: (kind, text) => output.push([kind, text]),
    ...options,
  });
  return { run };
}

// A package's list of files is the whole of what the page takes from its folder: its main.pas and
// every file under its src/, web/ and data/, in the order of the names
test("the files of a folder's example are those of its folder", () => {
  for (const example of EXAMPLES.filter((e) => e.folder !== undefined)) {
    const folder = join(examplesDir, example.folder);
    const found = ["main.pas"];
    for (const root of ["src", "web", "data"]) {
      try {
        for (const file of readdirSync(join(folder, root), { recursive: true })) {
          if (statSync(join(folder, root, file)).isFile()) {
            found.push(`${root}/${file.split(/[\\/]/).join("/")}`);
          }
        }
      } catch (e) {
        if (e.code !== "ENOENT") {
          throw e;
        }
      }
    }
    assert.deepEqual(example.files, found.sort(), example.folder);
  }
});

for (const example of EXAMPLES.filter((e) => e.serves)) {
  test(`the example ${exampleId(example)} serves until it is interrupted`, { timeout: 60_000 }, async () => {
    const output = [];
    const told = [];
    let listening;
    const served = new Promise((resolve) => {
      listening = resolve;
    });
    const { run } = await startExample(example, output, {
      network: {
        loopback: true,
        // The ports whose server takes the requests, when they change (as the Worker tells them)
        onListeners: (listeners) => {
          const ports = listeners.filter((l) => l.http).map((l) => l.port);
          if (ports.join() !== (told.at(-1) ?? []).join()) {
            told.push(ports);
          }
          if (ports.length > 0) {
            listening(ports[0]);
          }
        },
      },
    });
    // Fails, with the output, when the program ends before it tells a port
    const port = await Promise.race([
      served,
      run.then(({ exitCode }) => assert.fail(`ended with ${exitCode} before serving: ${JSON.stringify(output)}`)),
    ]);
    const response = await run.network.fetch(port, `http://localhost:${port}/`);
    assert.equal(response.status, 200);
    assert.match(await response.text(), /<!DOCTYPE html>/);
    // The interrupt reaches the watcher of HandleSignals (docs/spec/web.md 4.8): Run stops the
    // server and returns
    run.interrupt();
    const { exitCode } = await run;
    assert.equal(exitCode, 0, JSON.stringify(output));
    assert.deepEqual(told, [[8080], []]);
  });
}

// Every Web app of the examples compiles and waits for the calls of its page until it is
// interrupted
for (const example of EXAMPLES.filter((e) => e.page)) {
  test(`the example ${exampleId(example)} waits for its page until it is interrupted`, { timeout: 60_000 }, async () => {
    const output = [];
    const { run } = await startExample(example, output);
    // Still running a moment later: it waits in TBrowser.Run
    const early = await Promise.race([run.then(({ exitCode }) => exitCode), new Promise((resolve) => setTimeout(resolve, 500, "running"))]);
    assert.equal(early, "running", JSON.stringify(output));
    run.interrupt();
    const { exitCode } = await run;
    assert.equal(exitCode, 130, JSON.stringify(output));
  });
}

// The Web app of the examples answers the call its page makes, then ends when it is interrupted
test("the example web/text_stats/ answers the calls of its page", { timeout: 60_000 }, async () => {
  const example = EXAMPLES.find((e) => e.folder === "web/text_stats");
  assert.equal(example.page, true);
  const output = [];
  const { run } = await startExample(example, output);
  const stats = await run.call("analyze", "The fox and the dog.\nThe dog's bone, the fox's den\n");
  assert.deepEqual(stats, {
    characters: 51,
    words: 11,
    lines: 2,
    top: [
      { word: "the", count: 4 },
      { word: "fox", count: 1 },
      { word: "and", count: 1 },
      { word: "dog", count: 1 },
      { word: "dog's", count: 1 },
    ],
  });
  assert.deepEqual(await run.call("analyze", ""), { characters: 0, words: 0, lines: 0, top: [] });
  run.interrupt();
  const { exitCode } = await run;
  assert.equal(exitCode, 130, JSON.stringify(output));
  assert.deepEqual(output, [["stdout", "waiting for the page to call analyze\n"]]);
});

for (const example of EXAMPLES.filter((e) => !e.serves && !e.page)) {
  test(`the example ${exampleId(example)} runs`, async () => {
    const output = [];
    // As the Worker of the page runs it, but there are no Web Workers in Node: an example that
    // starts child processes does its work without them (the page's test has them)
    const { run } = await startExample(example, output, {
      network: { loopback: true },
      process: workerProcesses({ limit: 4 }),
    });
    const { exitCode } = await run;
    assert.equal(exitCode, 0, JSON.stringify(output));
  });
}

// Files that cannot be put in one tree are the caller's mistake: `run` is refused with an Error
// (not a fatal error) and the program does not start (docs/spec/web.md 4).
test("files that do not fit in one tree are refused", async () => {
  const compiled = await playground.compile({ "main.pas": "program Main;\nbegin\n  WriteLn('started');\nend.\n" });
  const output = [];
  await assert.rejects(
    playground.run(compiled.module, {
      files: { "a": "x", "a/b": "y" },
      onOutput: (kind, text) => output.push([kind, text]),
    }),
    (e) =>
      e.name === "Error" &&
      e.message ===
        "puy: cannot put `files` in a file system: a path is empty, or a file is where a directory must be",
  );
  assert.deepEqual(output, []);
});

// A file given as bytes other than a string, an ArrayBuffer or a view is refused (`fileRecord`).
test("a file that is not a string or bytes is refused", async () => {
  await assert.rejects(playground.compile({ "main.pas": 42 }), (e) => e instanceof TypeError && /a file is not a string or bytes/.test(e.message));
});

// A child process gets the files the run started with, not what its parent wrote since, and what it
// writes is its own (docs/spec/web.md 4.12, 4.13). The children are runs in this thread here.
test("a child process has the files of the run in a file system of its own", async () => {
  const files = {
    "data/in.txt": "from the data",
    "main.pas":
      "program Main;\nuses Puy.Process, System.IOUtils, System.SysUtils;\nbegin\n" +
      "  if ParamStr(1) <> '' then\n  begin\n" +
      "    WriteLn(TFile.ReadAllText('data/in.txt'), ' ', TFile.Exists('data/new.txt'));\n" +
      "    TFile.WriteAllText('data/in.txt', 'changed');\n" +
      "    if ParamStr(1) = 'child' then\n      Write(TCommand.CreateSelf.Arg('grandchild').Output.StdoutText);\n" +
      "    Exit;\n  end;\n" +
      "  TFile.WriteAllText('data/new.txt', 'x');\n" +
      "  Write(TCommand.CreateSelf.Arg('child').Output.StdoutText);\n" +
      "  WriteLn(TFile.ReadAllText('data/in.txt'));\nend.\n",
  };
  const compiled = await playground.compile(files);
  assert.equal(compiled.ok, true, JSON.stringify(compiled.diagnostics));
  const spawn = (request) => {
    const out = new TransformStream();
    const run = start({
      ...request.image,
      args: request.args,
      files: request.files,
      stdout: out.writable,
      onStderr() {},
      process: { spawn, table: request.table, pid: request.pid },
    });
    return { stdout: out.readable, exited: run.then(({ exitCode }) => ({ code: exitCode })) };
  };
  const output = [];
  const { exitCode } = await playground.run(compiled.module, {
    files,
    process: { spawn },
    onOutput: (kind, text) => output.push([kind, text]),
  });
  assert.equal(exitCode, 0, JSON.stringify(output));
  assert.deepEqual(output, [
    ["stdout", "from the data FALSE\n"],
    ["stdout", "from the data FALSE\n"],
    ["stdout", "from the data\n"],
  ]);
});

// ---- The export and the import of a project (docs/spec/playground.md 8) ----

// The files of the browser runtime of the site (`runtime/web/`), as the Worker fetches them for
// the export and the Build of `web`
const webRuntime = {
  runtime: readFileSync(join(runtimes, "web", "puy-runtime.wasm")),
  unpacker: readFileSync(join(runtimes, "web", "puy-stub.wasm")),
  glue: readFileSync(join(runtimes, "web", "puy.js")),
  page: readFileSync(join(runtimes, "web", "index.html")),
};
const standalone = readFileSync(join(runtimes, "web", "standalone.html"));

// The CRC-32 of `bytes` (the zip's, ISO-HDLC).
function crc32(bytes) {
  let crc = 0xffffffff;
  for (const b of bytes) {
    crc ^= b;
    for (let k = 0; k < 8; k++) {
      crc = (crc >>> 1) ^ (0xedb88320 & -(crc & 1));
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
}

// A zip of `entries` ([name, string or bytes]), stored, written here to give the import zips the
// Playground would not write.
function storedZip(entries) {
  const enc = new TextEncoder();
  const parts = [];
  const central = [];
  let offset = 0;
  for (const [name, content] of entries) {
    const n = enc.encode(name);
    const data = typeof content === "string" ? enc.encode(content) : content;
    const crc = crc32(data);
    const local = new DataView(new ArrayBuffer(30));
    local.setUint32(0, 0x04034b50, true);
    local.setUint16(4, 20, true);
    local.setUint16(6, 0x800, true);
    local.setUint32(14, crc, true);
    local.setUint32(18, data.length, true);
    local.setUint32(22, data.length, true);
    local.setUint16(26, n.length, true);
    const head = new DataView(new ArrayBuffer(46));
    head.setUint32(0, 0x02014b50, true);
    head.setUint16(4, 20, true);
    head.setUint16(6, 20, true);
    head.setUint16(8, 0x800, true);
    head.setUint32(16, crc, true);
    head.setUint32(20, data.length, true);
    head.setUint32(24, data.length, true);
    head.setUint16(28, n.length, true);
    head.setUint32(42, offset, true);
    parts.push(new Uint8Array(local.buffer), n, data);
    central.push(new Uint8Array(head.buffer), n);
    offset += 30 + n.length + data.length;
  }
  const size = central.reduce((s, p) => s + p.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, entries.length, true);
  end.setUint16(10, entries.length, true);
  end.setUint32(12, size, true);
  end.setUint32(16, offset, true);
  return Buffer.concat([...parts, ...central, new Uint8Array(end.buffer)]);
}

// The names of the entries of a zip, in the order of its central directory.
function zipNames(zip) {
  const bytes = Buffer.from(zip);
  const end = bytes.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  let at = bytes.readUInt32LE(end + 16);
  const names = [];
  for (let i = 0; i < bytes.readUInt16LE(end + 10); i++) {
    const n = bytes.readUInt16LE(at + 28);
    names.push(bytes.subarray(at + 46, at + 46 + n).toString("utf8"));
    at += 46 + n + bytes.readUInt16LE(at + 30) + bytes.readUInt16LE(at + 32);
  }
  return names;
}

// A manifest (playground.json) with `fields` over those of a project of one source.
function manifest(fields = {}) {
  return JSON.stringify({
    format: 1,
    puy: "0.0.1",
    name: "demo",
    main: "src/main.pas",
    sources: ["src/main.pas"],
    data: [],
    ...fields,
  });
}

const PROGRAM = "program Main;\nuses Greet;\nbegin\n  WriteLn(Greeting);\nend.\n";
const UNIT =
  "unit Greet;\ninterface\nfunction Greeting: string;\nimplementation\n" +
  "function Greeting: string;\nbegin\n  Result := 'from the unit';\nend;\nend.\n";
const BINARY = Uint8Array.from({ length: 300 }, (_, i) => (i * 7) & 0xff);

// The zip has the manifest and puy.toml first, then the sources, the data and dist/ (the output of
// web named after the program, and the page that opens from file://); importing it gives back the
// sources and the data, byte for byte.
test("a project exported is imported back", async () => {
  const web = { ...webRuntime, standalone };
  const { zip, dist, standalone: hasStandalone, diagnostics } = await playground.exportProject(
    {
      name: "hello",
      main: "src/app.pas",
      sources: { "src/app.pas": PROGRAM, "src/Greet.pas": UNIT },
      data: { "data/blob.bin": BINARY, "data/a/b.txt": "text" },
      created: new Date("2026-12-17T01:02:03.456Z"),
    },
    { web },
  );
  assert.equal(dist, true);
  assert.equal(hasStandalone, true);
  assert.equal(diagnostics.summary.errors, 0);
  assert.deepEqual(zipNames(zip), [
    "playground.json",
    "puy.toml",
    "src/app.pas",
    "src/Greet.pas",
    "data/blob.bin",
    "data/a/b.txt",
    "dist/web/app/app.wasm",
    "dist/web/app/app.puyc",
    "dist/web/app/puy.js",
    "dist/web/app/index.html",
    "dist/web/app/puy-stub.wasm",
    "dist/standalone.html",
  ]);
  const manifestOf = JSON.parse(new TextDecoder().decode(zipEntries(zip)[0][1]));
  assert.deepEqual(Object.keys(manifestOf), ["format", "puy", "name", "main", "sources", "data", "web", "created"]);
  assert.equal(manifestOf.format, 2);
  assert.deepEqual(manifestOf.web, []);
  const project = await playground.importProject(zip);
  assert.equal(project.format, 2);
  assert.equal(project.name, "hello");
  assert.equal(project.main, "src/app.pas");
  assert.equal(project.created, "2026-12-17T01:02:03Z");
  assert.equal(project.skipped, 0);
  assert.match(project.puy, /^\d+\.\d+\.\d+/);
  assert.deepEqual(Object.keys(project.sources), ["src/app.pas", "src/Greet.pas"]);
  assert.equal(new TextDecoder().decode(project.sources["src/Greet.pas"]), UNIT);
  assert.deepEqual(Object.keys(project.data), ["data/blob.bin", "data/a/b.txt"]);
  assert.deepEqual(project.data["data/blob.bin"], BINARY);
  assert.deepEqual(project.web, {});
});

// The pages of web/ are in the zip after the data and listed in the manifest's "web", and
// copied to dist/web/<program>/; the zip has no dist/standalone.html then. Importing it gives
// the pages back, byte for byte (an image too).
test("a project with web/ is exported and imported back", async () => {
  const { zip, dist, standalone: hasStandalone } = await playground.exportProject(
    {
      name: "site",
      main: "src/main.pas",
      sources: { "src/main.pas": "program Main;\nbegin\nend.\n" },
      web: { "web/index.html": "<p>hi</p>", "web/img/logo.png": BINARY },
    },
    { web: { ...webRuntime, standalone } },
  );
  assert.equal(dist, true);
  assert.equal(hasStandalone, false);
  assert.deepEqual(zipNames(zip), [
    "playground.json",
    "puy.toml",
    "src/main.pas",
    "web/index.html",
    "web/img/logo.png",
    "dist/web/main/main.wasm",
    "dist/web/main/main.puyc",
    "dist/web/main/puy.js",
    "dist/web/main/puy-stub.wasm",
    "dist/web/main/img/logo.png",
    "dist/web/main/index.html",
  ]);
  const entries = Object.fromEntries(zipEntries(zip));
  assert.deepEqual(JSON.parse(new TextDecoder().decode(entries["playground.json"])).web, ["web/index.html", "web/img/logo.png"]);
  assert.equal(new TextDecoder().decode(entries["dist/web/main/index.html"]), "<p>hi</p>");
  const project = await playground.importProject(zip);
  assert.equal(project.skipped, 0);
  assert.deepEqual(Object.keys(project.web), ["web/index.html", "web/img/logo.png"]);
  assert.deepEqual(project.web["web/img/logo.png"], BINARY);
  assert.equal(new TextDecoder().decode(project.web["web/index.html"]), "<p>hi</p>");
});

// A page with the name of a file of puy, which puy build refuses (E2515), leaves dist/ out of the
// zip with the reason; the project is exported all the same.
test("a page with the name of a file of puy is exported without dist/", async () => {
  const { zip, dist, distError } = await playground.exportProject(
    { name: "site", main: "src/main.pas", sources: { "src/main.pas": "program Main;\nbegin\nend.\n" }, web: { "web/puy.js": "x" } },
    { web: { ...webRuntime, standalone } },
  );
  assert.equal(dist, false);
  assert.match(distError, /^puy: `web\/puy\.js` has the name of a file `puy build` writes for `main`; rename it: /);
  assert.deepEqual(zipNames(zip), ["playground.json", "puy.toml", "src/main.pas", "web/puy.js"]);
});

// A program that does not compile is exported without dist/, with its diagnostics; so is a
// project exported without the files of the runtime. Its pages are in the zip all the same.
test("a project that does not compile has no dist/", async () => {
  const project = {
    name: "broken",
    main: "src/main.pas",
    sources: { "src/main.pas": "program Main;\nbegin\n  X := 1;\nend.\n" },
    web: { "web/a.css": "p {}" },
  };
  const { zip, dist, diagnostics, distError } = await playground.exportProject(project, {
    web: { runtime: "", unpacker: "", glue: "", page: "", standalone: "" },
  });
  assert.equal(dist, false);
  assert.equal(distError, null);
  assert.deepEqual(diagnostics.diagnostics.map((d) => [d.code, d.primary.file]), [["E0700", "src/main.pas"]]);
  assert.deepEqual(zipNames(zip), ["playground.json", "puy.toml", "src/main.pas", "web/a.css"]);
  const plain = await playground.exportProject(project);
  assert.equal(plain.dist, false);
  assert.equal(plain.diagnostics, null);
});

// The files of the zip that the manifest does not list are skipped and counted (but not
// puy.toml, dist/, the directories and, in a zip of format 1, web/: the output of web then); the
// version of the Playground is given back as it is.
test("the files not listed are skipped", async () => {
  const project = await playground.importProject(
    storedZip([
      ["playground.json", manifest({ data: ["data/in.txt"] })],
      ["puy.toml", "[package]\n"],
      ["src/main.pas", PROGRAM],
      ["src/Other.pas", "unit Other;\n"],
      ["data/in.txt", "in"],
      ["data/", ""],
      ["notes.txt", "x"],
      ["web/main.wasm", "x"],
    ]),
  );
  assert.equal(project.puy, "0.0.1");
  assert.equal(project.created, null);
  assert.deepEqual(Object.keys(project.sources), ["src/main.pas"]);
  assert.deepEqual(Object.keys(project.data), ["data/in.txt"]);
  assert.deepEqual(project.web, {});
  assert.equal(project.format, 1);
  assert.equal(project.skipped, 2);
  // Format 2: the pages not listed are counted, dist/ is not
  const second = await playground.importProject(
    storedZip([
      ["playground.json", manifest({ format: 2, web: ["web/index.html"] })],
      ["src/main.pas", PROGRAM],
      ["web/index.html", "<p></p>"],
      ["web/extra.js", "x"],
      ["dist/web/main/main.wasm", "x"],
      ["dist/standalone.html", "x"],
    ]),
  );
  assert.deepEqual(Object.keys(second.web), ["web/index.html"]);
  assert.equal(second.skipped, 1);
});

// A zip that cannot be imported is refused with the exception of the program, or with an Error
// of the glue when the paths of its manifest break the rule of projectPathError (className
// null) (docs/spec/playground.md 8.4).
for (const [what, entries, className, message] of [
  ["not a zip", null, "EZipException", "invalid zip file: no end of central directory record"],
  ["no manifest", [["src/main.pas", PROGRAM]], "EManifest", "the zip has no playground.json: it was not exported by the Playground"],
  ["a manifest that is not JSON", [["playground.json", "{"]], "EManifest", /^invalid playground\.json: /],
  ["a manifest that is not an object", [["playground.json", "[]"]], "EManifest", "invalid playground.json: it is not an object"],
  ["a newer format", [["playground.json", manifest({ format: 3, puy: "9.0.0" })]], "EManifest",
    "the zip was exported by a newer Playground (Puy 9.0.0, format 3); this Playground reads format 2 or older"],
  ["a newer format without the old keys", [["playground.json", JSON.stringify({ format: 3, files: [] })]], "EManifest",
    "the zip was exported by a newer Playground (Puy ?, format 3); this Playground reads format 2 or older"],
  ["format 2 without the pages", [["playground.json", manifest({ format: 2 })]], "EManifest",
    'invalid playground.json: "web" is not a list'],
  ["a page outside web/", [["playground.json", manifest({ format: 2, web: ["data/x.html"] })]], null,
    'invalid playground.json: "data/x.html" in "web" is not a file under web/'],
  ["two pages that differ in the case", [["playground.json", manifest({ format: 2, web: ["web/a.css", "web/A.css"] })]], null,
    'invalid playground.json: "web/A.css" in "web" has the same name as "web/a.css"'],
  ["a format that is not an integer", [["playground.json", manifest({ format: "1" })]], "EManifest",
    'invalid playground.json: "format" is not a positive integer'],
  ["a main not in the sources", [["playground.json", manifest({ main: "src/other.pas" })], ["src/main.pas", PROGRAM]],
    null, 'invalid playground.json: "main" (src/other.pas) is not in "sources"'],
  ["a source outside src/", [["playground.json", manifest({ main: "main.pas", sources: ["main.pas"] })]], null,
    'invalid playground.json: "main.pas" in "sources" is not a file under src/'],
  ["a data file outside data/", [["playground.json", manifest({ data: ["src/in.txt"] })]], null,
    'invalid playground.json: "src/in.txt" in "data" is not a file under data/'],
  ["two sources that differ in the case", [["playground.json", manifest({ sources: ["src/main.pas", "src/Main.pas"] })]], null,
    'invalid playground.json: "src/Main.pas" in "sources" has the same name as "src/main.pas"'],
  ["a source under another", [["playground.json", manifest({ sources: ["src/main.pas", "src/main.pas/x.pas"] })]], null,
    'invalid playground.json: "src/main.pas/x.pas" in "sources" is under the file "src/main.pas"'],
  ["a device name", [["playground.json", manifest({ data: ["data/nul.txt"] })]], null,
    'invalid playground.json: "data/nul.txt" in "data" has a part that is a device name of Windows'],
  ["a listed file missing", [["playground.json", manifest()]], "EManifest", 'invalid playground.json: "src/main.pas" is not in the zip'],
  ["a name that climbs out", [["playground.json", manifest({ main: "src/../x.pas", sources: ["src/../x.pas"] })], ["src/../x.pas", PROGRAM]],
    null, 'invalid playground.json: "src/../x.pas" in "sources" has an empty, "." or ".." part'],
]) {
  test(`a zip with ${what} is refused`, async () => {
    const bytes = entries === null ? new Uint8Array([1, 2, 3]) : storedZip(entries);
    await assert.rejects(playground.importProject(bytes), (e) => {
      assert.equal(e.name, className === null ? "Error" : "PuyCallError");
      assert.equal(e.className, className ?? undefined);
      if (message instanceof RegExp) {
        assert.match(e.message, message);
      } else {
        assert.equal(e.message, message);
      }
      return true;
    });
  });
}

// The rule of the paths of a project's files (docs/spec/playground.md 8.5), which the page
// checks the names given on it with: the folder, the parts System.Zip's extraction refuses, and
// the paths of the project that differ only in the case or hold one another.
test("the paths of a project follow one rule", () => {
  const others = ["src/main.pas", "src/Greet.pas", "data/a/b.txt"];
  for (const [path, folder, expected] of [
    ["src/Util.pas", "src/", null],
    ["data/a/c.txt", "data/", null],
    ["data/x y.json", "data/", null],
    ["src/Util.pas", "data/", "is not a file under data/"],
    ["src/", "src/", "is not a file under src/"],
    ["src/a/", "src/", "is not a file under src/"],
    ["lib/x.pas", "src/", "is not a file under src/"],
    ["src/a\\b.pas", "src/", 'has "\\", ":" or a control character'],
    ["src/c:x.pas", "src/", 'has "\\", ":" or a control character'],
    ["src/a\nb.pas", "src/", 'has "\\", ":" or a control character'],
    ["src//a.pas", "src/", 'has an empty, "." or ".." part'],
    ["src/./a.pas", "src/", 'has an empty, "." or ".." part'],
    ["src/../a.pas", "src/", 'has an empty, "." or ".." part'],
    ["src/a.", "src/", 'has a part that ends with "." or a space'],
    ["data/b /c.txt", "data/", 'has a part that ends with "." or a space'],
    ["data/CON", "data/", "has a part that is a device name of Windows"],
    ["data/x/Lpt1.log", "data/", "has a part that is a device name of Windows"],
    ["data/console.txt", "data/", null],
    ["src/GREET.pas", "src/", 'has the same name as "src/Greet.pas"'],
    ["src/main.pas", "src/", 'has the same name as "src/main.pas"'],
    ["data/A", "data/", 'is the folder of "data/a/b.txt"'],
    ["data/a/b.txt/c", "data/", 'is under the file "data/a/b.txt"'],
  ]) {
    assert.equal(projectPathError(path, folder, others), expected, path);
  }
  // The rows of the rule are checked in their order, each against all the other paths
  assert.equal(projectPathError("data/a", "data/", ["data/a/b.txt", "data/A"]), 'has the same name as "data/A"');
});

// A zip of nearly the largest the page imports (64 MiB) is imported: the program that imports
// holds it several times (docs/spec/playground.md 8.1).
test("a zip near the limit of the page is imported", async () => {
  const big = new Uint8Array(60 * 1024 * 1024).fill(7);
  const project = await playground.importProject(
    storedZip([
      ["playground.json", manifest({ data: ["data/big.bin"] })],
      ["src/main.pas", PROGRAM],
      ["data/big.bin", big],
    ]),
  );
  assert.equal(project.data["data/big.bin"].length, big.length);
});

// The manifest names an entry with its case: another entry that differs only in the case,
// before it, is not taken for it (IndexOf ignores the case).
test("an entry is found by its exact name", async () => {
  const project = await playground.importProject(
    storedZip([
      ["playground.json", manifest()],
      ["src/Main.pas", "unit Main;\n"],
      ["src/main.pas", PROGRAM],
    ]),
  );
  assert.equal(new TextDecoder().decode(project.sources["src/main.pas"]), PROGRAM);
  assert.equal(project.skipped, 1);
});

// ---- The Build (docs/spec/playground.md 10) ----

// The entries of a zip the Playground wrote (stored or DEFLATE), as [name, bytes], in the order
// of its central directory.
function zipEntries(zip) {
  const bytes = Buffer.from(zip);
  const end = bytes.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  let at = bytes.readUInt32LE(end + 16);
  const entries = [];
  for (let i = 0; i < bytes.readUInt16LE(end + 10); i++) {
    const method = bytes.readUInt16LE(at + 10);
    const size = bytes.readUInt32LE(at + 20);
    const n = bytes.readUInt16LE(at + 28);
    const name = bytes.subarray(at + 46, at + 46 + n).toString("utf8");
    const local = bytes.readUInt32LE(at + 42);
    const start = local + 30 + bytes.readUInt16LE(local + 26) + bytes.readUInt16LE(local + 28);
    const data = bytes.subarray(start, start + size);
    assert.ok(method === 0 || method === 8, `${name}: method ${method}`);
    entries.push([name, method === 8 ? inflateRawSync(data) : data]);
    at += 46 + n + bytes.readUInt16LE(at + 30) + bytes.readUInt16LE(at + 32);
  }
  return entries;
}

// `puy` alone in a folder of its own (so that it finds no runtime next to it) with a PUY_HOME
// whose toolchains are the runtimes of `<archives>`, of `web` and `linux-x64`
const puyHome = join(site, "home");
const puyBin = join(site, "bin", "puy");
mkdirSync(dirname(puyBin), { recursive: true });
copyFileSync(puy, puyBin);
for (const target of ["web", "linux-x64"]) {
  cpSync(join(archives, `puy-runtime-${VERSION}-${target}`), join(puyHome, "toolchains", VERSION, target), { recursive: true });
}

// Runs `puy build --compress --target <target>` on the program `main` in `dir`.
function puyBuild(dir, target, main) {
  execFileSync(resolve(puyBin), ["build", "--offline", "--compress", "--target", target, main], {
    cwd: dir,
    env: { ...process.env, PUY_HOME: puyHome },
    stdio: ["ignore", "pipe", "pipe"],
  });
}

// The files of the folder `dir` and of its folders, by their paths in it (with `/`), as bytes.
function folderFiles(dir) {
  return Object.fromEntries(
    readdirSync(dir, { recursive: true })
      .map((file) => file.split("\\").join("/"))
      .filter((file) => statSync(join(dir, file)).isFile())
      .sort()
      .map((file) => [file, readFileSync(join(dir, file))]),
  );
}

// Writes the entries of the zip `zip` but those under dist/ to the folder `dir`, and answers the
// entries under dist/ by their paths after it.
function extractProject(zip, dir) {
  const dist = {};
  for (const [name, bytes] of zipEntries(zip)) {
    if (name.startsWith("dist/")) {
      dist[name.slice("dist/".length)] = bytes;
      continue;
    }
    mkdirSync(dirname(join(dir, name)), { recursive: true });
    writeFileSync(join(dir, name), bytes);
  }
  return dist;
}

// The runtime of `linux-x64` of the site as the Build takes it: compressed, with the length and
// the SHA-256 of runtimes.json, and the stub unpacked with the unpacker of `web`.
async function nativeRuntime(target) {
  const manifest = JSON.parse(readFileSync(join(runtimes, "runtimes.json"), "utf8"));
  const { runtime, stub } = manifest.targets[target];
  return {
    runtime: readFileSync(join(runtimes, runtime.path)),
    length: runtime.unpackedLength,
    sha256: runtime.unpackedSha256,
    stub: await unpack(readFileSync(join(runtimes, stub.path)), { unpacker: webRuntime.unpacker }),
  };
}

const BUILT = {
  name: "hello",
  main: "src/app.pas",
  sources: { "src/app.pas": PROGRAM, "src/Greet.pas": UNIT },
  data: { "data/blob.bin": BINARY },
};
// The files the page compiles and builds with (web/worker.js)
const builtFiles = { "puy.toml": "", ...BUILT.sources, ...BUILT.data };

// Build matches the bytes of `puy build --compress` on the exported project for `linux-x64`,
// `web` and `web-standalone`. The web outputs also match the zip's `dist/web/app/` and
// `dist/standalone.html`. The runtime is requested after compilation and the executable runs.
test("the Build is the output of puy build --compress", async () => {
  const exported = await playground.exportProject(BUILT, { web: { ...webRuntime, standalone } });
  const dir = join(site, "built");
  const dist = extractProject(exported.zip, dir);
  const zipPage = dist["standalone.html"] ?? null;
  const web = Object.fromEntries(
    Object.entries(dist)
      .filter(([name]) => name.startsWith("web/app/"))
      .map(([name, bytes]) => [name.slice("web/app/".length), bytes]),
  );
  puyBuild(dir, "linux-x64", BUILT.main);
  puyBuild(dir, "web", BUILT.main);
  puyBuild(dir, "web-standalone", BUILT.main);
  const expectedWeb = folderFiles(join(dir, "dist", "web", "app"));
  assert.deepEqual(Object.keys(expectedWeb), ["app.puyc", "app.wasm", "index.html", "puy-stub.wasm", "puy.js"]);

  const native = await playground.build(builtFiles, BUILT.main, {
    name: BUILT.name,
    target: "linux-x64",
    runtime: await nativeRuntime("linux-x64"),
  });
  assert.equal(native.ok, true, JSON.stringify(native.diagnostics));
  assert.equal(native.diagnostics.summary.errors, 0);
  assert.deepEqual(native.files.map(([name]) => name), ["app"]);
  const expectedNative = readFileSync(join(dir, "dist", "linux-x64", "app"));
  assert.ok(Buffer.from(native.files[0][1]).equals(expectedNative), "the executable of linux-x64 differs");

  const browser = await playground.build(builtFiles, BUILT.main, { name: BUILT.name, target: "web", runtime: webRuntime });
  assert.equal(browser.ok, true, JSON.stringify(browser.diagnostics));
  assert.deepEqual(browser.files.map(([name]) => name), ["app.wasm", "app.puyc", "puy.js", "index.html", "puy-stub.wasm"]);
  for (const [name, bytes] of browser.files) {
    assert.ok(Buffer.from(bytes).equals(expectedWeb[name]), `${name} of web differs`);
    assert.ok(Buffer.from(web[name]).equals(expectedWeb[name]), `dist/web/app/${name} of the zip differs`);
  }

  let called = 0;
  const page = await playground.build(builtFiles, BUILT.main, {
    name: BUILT.name,
    target: "web-standalone",
    runtime: () => {
      called++;
      return { ...webRuntime, standalone };
    },
  });
  assert.equal(page.ok, true, JSON.stringify(page.diagnostics));
  assert.equal(called, 1);
  assert.deepEqual(page.files.map(([name]) => name), ["app.html"]);
  const expectedPage = folderFiles(join(dir, "dist", "web-standalone"));
  assert.deepEqual(Object.keys(expectedPage), ["app.html"]);
  const pageBytes = Buffer.from(page.files[0][1]);
  assert.ok(pageBytes.equals(expectedPage["app.html"]), "app.html of web-standalone differs");
  assert.ok(
    zipPage !== null && pageBytes.equals(Buffer.from(zipPage)),
    "the page of web-standalone is not the dist/standalone.html of the zip",
  );

  const executable = join(site, "app");
  writeFileSync(executable, native.files[0][1], { mode: 0o755 });
  assert.equal(execFileSync(executable, { encoding: "utf8" }), "from the unit\n");
});

// A project with pages: the folder of the Build of `web` and the `dist/web/<program>/` of the zip
// are what `puy build --target web --compress` makes where the zip is extracted (it copies the
// package's `web/`, its `index.html` instead of the template's); the page of web-standalone leaves
// the pages out.
test("the pages of web/ are copied as puy build copies them", async () => {
  const project = {
    name: "pages",
    main: "src/app.pas",
    sources: BUILT.sources,
    web: { "web/index.html": "<!doctype html><title>mine</title>", "web/css/site.css": "p { color: red }", "web/logo.bin": BINARY },
  };
  const exported = await playground.exportProject(project, { web: { ...webRuntime, standalone } });
  const dir = join(site, "pages");
  const dist = extractProject(exported.zip, dir);
  assert.equal(dist["standalone.html"], undefined);
  puyBuild(dir, "web", project.main);
  const expected = folderFiles(join(dir, "dist", "web", "app"));
  assert.deepEqual(Object.keys(expected), ["app.puyc", "app.wasm", "css/site.css", "index.html", "logo.bin", "puy-stub.wasm", "puy.js"]);
  assert.equal(expected["index.html"].toString(), "<!doctype html><title>mine</title>");
  const zipped = Object.fromEntries(
    Object.entries(dist).map(([name, bytes]) => [name.slice("web/app/".length), Buffer.from(bytes)]),
  );
  assert.deepEqual(zipped, expected);

  const files = { "puy.toml": "", ...project.sources, ...project.web };
  const browser = await playground.build(files, project.main, { name: project.name, target: "web", runtime: webRuntime });
  assert.equal(browser.ok, true, JSON.stringify(browser.diagnostics));
  assert.deepEqual(browser.files.map(([name]) => name), ["app.wasm", "app.puyc", "puy.js", "puy-stub.wasm", "css/site.css", "index.html", "logo.bin"]);
  assert.deepEqual(Object.fromEntries(browser.files.map(([name, bytes]) => [name, Buffer.from(bytes)])), expected);

  const page = await playground.build(files, project.main, { name: project.name, target: "web-standalone", runtime: { ...webRuntime, standalone } });
  const plain = await playground.build({ "puy.toml": "", ...project.sources }, project.main, {
    name: project.name,
    target: "web-standalone",
    runtime: { ...webRuntime, standalone },
  });
  assert.ok(Buffer.from(page.files[0][1]).equals(Buffer.from(plain.files[0][1])), "the page of web-standalone has the pages");
});

// A program that does not compile is not built: the diagnostics and no files, and the runtime
// given as a function is not called.
test("a program that does not compile is not built", async () => {
  let called = 0;
  const built = await playground.build({ "puy.toml": "", "src/main.pas": "program Main;\nbegin\n  X := 1;\nend.\n" }, "src/main.pas", {
    name: "broken",
    target: "web",
    runtime: () => {
      called++;
      return webRuntime;
    },
  });
  assert.equal(built.ok, false);
  // The runtime is not asked for
  assert.equal(called, 0);
  assert.equal(built.files, null);
  assert.deepEqual(built.diagnostics.diagnostics.map((d) => d.code), ["E0700"]);
});

// What cannot be built is refused with why: a stub that is not an executable of the target, a
// target that is not native, a runtime without its SHA-256.
test("what cannot be built is refused", async () => {
  const runtime = { runtime: new Uint8Array(0), length: 0, sha256: "00".repeat(32), stub: new Uint8Array(4) };
  const build = (target, rt = runtime) => playground.build(builtFiles, BUILT.main, { name: BUILT.name, target, runtime: rt });
  await assert.rejects(build("windows-x64"), /^Error: puy: cannot make an executable for `windows-x64` of the stub: /);
  await assert.rejects(build("wasi"), /^Error: puy: cannot make an executable for `wasi` of the stub: unsupported native executable target$/);
  await assert.rejects(build("linux-x64", { ...runtime, sha256: "00" }), (e) => e instanceof TypeError && /SHA-256/.test(e.message));
});
