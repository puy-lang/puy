// Opens the pages that `puy build --target web` made in headless Chromium (Playwright) and checks
// what they show (`check-web-build`; docs/design/testing.md 3.12, docs/design/wasm.md 5.6): the
// standard output and error of a program, the loop yielding to the page with a `MessageChannel`,
// the fatal error F0003 under the memory limit of the page's options, and a folder built with
// `--compress`, unpacked with the unpacker next to the glue (and not past the limit of the
// unpacked size of the page's options), the page of `web-standalone` from `file://`, and child
// processes in Workers (docs/spec/web.md 4.13).
//
// Usage: node browser.mjs <dir>
//
// <dir> holds one folder per program, as `puy build --target web` writes them: `hello/`,
// `busy/`, `out_of_memory/` and `small/` (with `--compress`; the programs are in
// check_web_build.rs), `small.html` (with `--target web-standalone`), and `process_run/`,
// `process_signals/` (the cases of tests/web/), `page_processes/` and `page_processes.html`
// (page_processes.pas next to this file). The folder is served
// over HTTP from 127.0.0.1, as the page needs (an ES module and `fetch` do not work from
// `file://`); the pages of `web-standalone` are opened from `file://` instead. Prints one line per
// check, and exits with 1 when one fails.
//
// Playwright is a tool of the tests, not a part of what puy ships: it is found next to this file
// (`npm ci` in this folder) or on `NODE_PATH`.

import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { dirname, extname, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const { chromium } = createRequire(import.meta.url)("playwright");

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".wasm": "application/wasm",
};

// How long a page may take to end its program
const TIMEOUT_MS = 60_000;

// How many times a program asked for `/ping`: what tells that a process still runs
let pings = 0;

// A static server of `root` on a free port of 127.0.0.1.
async function serve(root) {
  const server = createServer(async (req, res) => {
    if (req.url.startsWith("/ping")) {
      pings++;
      res.writeHead(200).end("pong");
      return;
    }
    if (req.url.startsWith("/bundled/")) {
      await serveBundled(req.url, root, res);
      return;
    }
    const path = normalize(join(root, decodeURIComponent(new URL(req.url, "http://x").pathname)));
    if (!path.startsWith(root + sep)) {
      res.writeHead(403).end();
      return;
    }
    try {
      const body = await readFile(path);
      res.writeHead(200, { "content-type": TYPES[extname(path)] ?? "application/octet-stream" });
      res.end(body);
    } catch {
      res.writeHead(404).end();
    }
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return server;
}

// Serves `/bundled/`: page_processes with the glue and a script of the page in one file, as a
// bundler writes them.
async function serveBundled(url, root, res) {
  const script = url.endsWith(".js");
  const page = '<pre id="output"></pre><script type="module" src="app.js"></script>';
  const app = `
const show = (kind) => (text) => {
  const span = document.createElement("span");
  span.className = kind;
  span.textContent = text;
  document.getElementById("output").append(span);
};
start({
  wasm: "../page_processes/page_processes.wasm",
  payload: "../page_processes/page_processes.puyc",
  args: ["hello"],
  process: workerProcesses({ programs: { hello: "../hello/hello.puyc" } }),
  onStdout: show("stdout"),
  onStderr: show("stderr"),
}).then(({ exitCode }) => (document.getElementById("output").dataset.exitCode = exitCode));`;
  const body = script ? (await readFile(join(root, "page_processes/puy.js"), "utf8")) + app : page;
  res.writeHead(200, { "content-type": TYPES[script ? ".js" : ".html"] }).end(body);
}

// Opens the page of `program` and waits for its program to end. `options` replaces the JSON of
// the page's options (`#puy-options`) as it is served. Returns the exit code, the text of each
// span of the output by its class, and what `before` measured.
async function open(browser, base, program, { options, init, url, after } = {}) {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  if (init) {
    await page.addInitScript(init);
  }
  if (options !== undefined) {
    await page.route(`${base}/${program}/index.html`, async (route) => {
      const response = await route.fetch();
      const text = await response.text();
      const marker = '<script type="application/json" id="puy-options">{}</script>';
      if (!text.includes(marker)) {
        throw new Error("the page has no empty options");
      }
      const replaced = text.replace(
        marker,
        `<script type="application/json" id="puy-options">${JSON.stringify(options)}</script>`,
      );
      await route.fulfill({ response, body: replaced });
    });
  }
  await page.goto(url ?? `${base}/${program}/index.html`);
  await page.waitForFunction(() => document.getElementById("output").dataset.exitCode !== undefined, null, {
    timeout: TIMEOUT_MS,
  });
  const result = await page.evaluate(() => {
    const output = document.getElementById("output");
    const spans = [...output.children].map((s) => [s.className, s.textContent]);
    return { exitCode: Number(output.dataset.exitCode), spans, title: document.title, probe: globalThis.probe ?? null };
  });
  // While the page is still open
  await after?.(page);
  await page.close();
  return { ...result, errors };
}

const checks = [];
function check(name, ok, detail) {
  checks.push({ name, ok, detail });
  console.log(`${ok ? "ok" : "FAILED"}: ${name}${ok ? "" : `\n  ${detail}`}`);
}

const text = (spans, kind) =>
  spans
    .filter(([k]) => k === kind)
    .map(([, t]) => t)
    .join("");

// resolve() drops a trailing separator, so the prefix check of the server holds for any spelling
const root = resolve(process.argv[2]);
const cases = join(dirname(fileURLToPath(import.meta.url)), "../../../tests/web");
const server = await serve(root);
const base = `http://127.0.0.1:${server.address().port}`;
const browser = await chromium.launch();
try {
  // The output line by line, standard error apart, and the exit code
  {
    const r = await open(browser, base, "hello");
    const expected = { stdout: "Hello from the browser\nline 2\n", stderr: "to stderr\n", exitCode: 3 };
    const got = { stdout: text(r.spans, "stdout"), stderr: text(r.spans, "stderr"), exitCode: r.exitCode };
    check("hello: output and exit code", JSON.stringify(got) === JSON.stringify(expected), JSON.stringify(got));
    check("hello: one span per line", r.spans.every(([, t]) => t.indexOf("\n") === -1 || t.indexOf("\n") === t.length - 1), JSON.stringify(r.spans));
    check("hello: title", r.title === "hello", r.title);
    check("hello: no errors of the page", r.errors.length === 0, r.errors.join("\n"));
  }
  // A program that computes for a long while: the glue yields between slices with a
  // `MessageChannel`, and the page's own timer runs meanwhile
  {
    const init = () => {
      const probe = { posts: 0, ticks: 0 };
      globalThis.probe = probe;
      const post = MessagePort.prototype.postMessage;
      MessagePort.prototype.postMessage = function (...args) {
        probe.posts++;
        return post.apply(this, args);
      };
      const tick = () => {
        probe.ticks++;
        if (document.getElementById("output")?.dataset.exitCode === undefined) {
          setTimeout(tick, 10);
        }
      };
      setTimeout(tick, 10);
    };
    const r = await open(browser, base, "busy", { init });
    check("busy: output", text(r.spans, "stdout") === "done\n" && r.exitCode === 0, JSON.stringify(r));
    check("busy: the loop yields with a MessageChannel", r.probe.posts > 1, JSON.stringify(r.probe));
    check("busy: the page's timers run while the program runs", r.probe.ticks > 1, JSON.stringify(r.probe));
  }
  // An allocation of Rust past the memory limit of the page's options: F0003 is shown
  {
    const r = await open(browser, base, "out_of_memory", { options: { memoryLimit: 64 * 1024 * 1024 } });
    const stderr = text(r.spans, "stderr");
    check(
      "out_of_memory: F0003 is shown",
      r.exitCode === 101 &&
        text(r.spans, "stdout") === "before\n" &&
        stderr === "fatal[F0003]: out of memory: allocation of 100000000 bytes failed\n",
      JSON.stringify(r),
    );
  }
  // The folder built with `--compress`: the glue fetches the unpacker next to it
  {
    const r = await open(browser, base, "small");
    check(
      "small: the compressed folder runs",
      text(r.spans, "stdout") === "Hello from the compressed folder\n" && r.exitCode === 0 && r.errors.length === 0,
      JSON.stringify(r),
    );
  }
  // The page of `web-standalone` (`small.html`, next to the folders) opens from `file://`: the
  // runtime, the program and the unpacker are in it (docs/spec/build.md 2.10)
  {
    const r = await open(browser, base, "small", { url: pathToFileURL(join(root, "small.html")).href });
    check(
      "small.html: the page of web-standalone runs from file://",
      text(r.spans, "stdout") === "Hello from the compressed folder\n" &&
        r.exitCode === 0 &&
        r.title === "small" &&
        r.errors.length === 0,
      JSON.stringify(r),
    );
  }
  // The cases of the child processes, whose children are Workers here: what they write in Node
  // (tests/web/), where they run in one thread. What a signal sent at once finds depends on how far
  // the other thread is, so that line is left out
  const settled = (output) => output.replace(/^SIGTERM at once: .*\n/m, "");
  for (const name of ["process_run", "process_signals"]) {
    const r = await open(browser, base, name);
    const file = (extension) => join(cases, `${name}.${extension}`);
    const expected = [settled(await readFile(file("out"), "utf8")), await readFile(file("err"), "utf8").catch(() => "")];
    const got = [settled(text(r.spans, "stdout")), text(r.spans, "stderr")];
    check(
      `${name}: the children run in Workers`,
      JSON.stringify(got) === JSON.stringify(expected) && r.exitCode === 0 && r.errors.length === 0,
      JSON.stringify(r),
    );
  }
  // The rest that only a page shows, by the first argument of page_processes.pas
  const processes = async (what, expected, { args = [], stderr = "", ...more } = {}) => {
    const { options, ...rest } = more;
    const r = await open(browser, base, "page_processes", { options: { args: [what, ...args], ...options }, ...rest });
    check(
      `page_processes: ${what}`,
      text(r.spans, "stdout") === expected &&
        text(r.spans, "stderr") === stderr &&
        r.exitCode === 0 &&
        r.errors.length === 0,
      JSON.stringify(r),
    );
  };
  // What the page registers, loaded when it is started: a program, a compressed one, a file that is
  // not there and one that is no program; a child starts them too, through its parent
  await processes(
    "programs",
    "Hello from the browser\nline 2\nhello: exit code 3\n" +
      "Hello from the compressed folder\nsmall: exit code 0\n" +
      `missing: EInOutError: cannot start \`missing\`: puy: cannot load ${base}/missing.puyc: 404 Not Found\n` +
      "page: exit code 101\n" +
      "directory: ENotSupportedException: cannot start `hello`: a child in the browser has no working directory of its own\n" +
      "Hello from the browser\nline 2\nhello: exit code 3\nnested: exit code 0\n",
    {
      stderr: "to stderr\nto stderr\n",
      options: {
        process: {
          programs: {
            hello: "../hello/hello.puyc",
            small: "../small/small.puyc",
            missing: "../missing.puyc",
            page: "index.html",
          },
          unpacker: "../small/puy-stub.wasm",
        },
      },
    },
  );
  // The limit of the unpacked size of the page's options is for the programs too
  {
    const process = { programs: { hello: "../small/small.puyc" }, unpacker: "../small/puy-stub.wasm" };
    const r = await open(browser, base, "page_processes", { options: { args: ["hello"], unpackLimit: 100, process } });
    check(
      "page_processes: a program past unpackLimit does not start",
      r.exitCode === 1 && text(r.spans, "stderr").includes("it unpacks to more than 100 bytes (unpackLimit)"),
      JSON.stringify(r),
    );
  }
  // What is not an object does not allow the children
  {
    const r = await open(browser, base, "page_processes", { options: { process: false } });
    check(
      "page_processes: `process` that is not an object is refused",
      r.exitCode === 101 && text(r.spans, "stderr").includes("the options of the processes are not an object"),
      JSON.stringify(r),
    );
  }
  // 16 at once, and more once some ended
  await processes("limit", "16 started\ncannot start `puy:self`: the limit of 16 processes is reached\nall killed\nexit code 7\n");
  // The memory limit of the page is the child's too, whose fatal error is its own
  await processes(
    "fatal",
    "exit code 101\nfatal[F0003]: out of memory: allocation of 100000000 bytes failed\n",
    { options: { memoryLimit: 64 * 1024 * 1024 } },
  );
  // So it is while the output nobody reads fills the pipe
  await processes("stuck", "exit code 101\n", { options: { memoryLimit: 64 * 1024 * 1024 } });
  // The glue in one file with the script of the page: a child does not run the page again
  {
    const r = await open(browser, base, "bundled");
    const said = text(r.spans, "stderr");
    check(
      "bundled: a child does not run the script of the page",
      r.exitCode === 1 && said.includes("serve puy.js as a file of its own") && r.errors.length === 0,
      JSON.stringify(r),
    );
  }
  // The program ends while its child and its grandchild ask for `/ping`: both stop
  {
    let left = null;
    const after = async (page) => {
      // What was on its way comes first
      await new Promise((resolve) => setTimeout(resolve, 300));
      const before = pings;
      await new Promise((resolve) => setTimeout(resolve, 500));
      left = { before, more: pings - before, workers: page.workers().length };
    };
    await processes("leave", "both run\n", { args: [base], after });
    check(
      "page_processes: nothing runs after the program",
      left.before >= 2 && left.more === 0 && left.workers === 0,
      JSON.stringify(left),
    );
  }
  // A page whose options allow no processes, and the page of `web-standalone`, which says why
  {
    const none = (reason) => (r) =>
      text(r.spans, "stdout") === `can start: FALSE\n${reason("TCommand.CreateSelf: ")}` && r.exitCode === 0;
    const refused = await open(browser, base, "page_processes", { options: { process: null } });
    check(
      "page_processes: none when the options say so",
      none(
        (self) => `process control is not available on this target\n${self}this program cannot be started again\n`,
      )(refused),
      JSON.stringify(refused),
    );
    const url = pathToFileURL(join(root, "page_processes.html")).href;
    const standalone = await open(browser, base, "page_processes", { url });
    const why = "a page of web-standalone cannot start processes (build with --target web)";
    check(
      "page_processes.html: web-standalone says why it starts none",
      none((self) => `${why}\n${self}${why}\n`)(standalone),
      JSON.stringify(standalone),
    );
  }
  // Past the limit of the unpacked size of the page's options, the page shows why it did not load
  {
    const r = await open(browser, base, "small", { options: { unpackLimit: 1000 } });
    const stderr = text(r.spans, "stderr");
    check(
      "small: not loaded past unpackLimit",
      r.exitCode === 101 &&
        /^Error: puy: cannot unpack `(wasm|payload)`: it unpacks to more than 1000 bytes \(unpackLimit\)\n$/.test(stderr),
      JSON.stringify(r),
    );
  }
} finally {
  await browser.close();
  server.close();
}
process.exit(checks.every((c) => c.ok) ? 0 : 1);
