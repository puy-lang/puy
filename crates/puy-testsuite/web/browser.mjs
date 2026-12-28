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
// `process_signals/`, `listeners_*/`, `pipes_children/`, `supervisor_children/`, `app_worker_parts/`
// (the cases of tests/web/), `prefork_server/`, `supervised_prefork/`, `worker_rpc/` (of
// examples/), `page_processes/` and `page_processes.html` (page_processes.pas next to this file), and
// `canvas_page/` (canvas_page.pas next to this file, for the canvases; docs/spec/web.md 4.14). The
// folder is served over HTTP from 127.0.0.1, as the page needs (an ES module and `fetch` do not
// work from `file://`); the pages of `web-standalone` are opened from `file://` instead. Prints one line per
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
    if (req.url === "/asked/index.html") {
      res.writeHead(200, { "content-type": TYPES[".html"] }).end(ASKED_PAGE);
      return;
    }
    if (req.url === "/canvas/index.html") {
      res.writeHead(200, { "content-type": TYPES[".html"] }).end(CANVAS_PAGE);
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

// The page `/asked/`: it runs listeners_fetch, whose servers are Workers, and asks them with
// `run.network.fetch`. What it sees goes to the output as lines `[js] …`.
const ASKED_PAGE = `<pre id="output"></pre><script type="module">
import { start, workerProcesses } from "../listeners_fetch/puy.js";
const output = document.getElementById("output");
const show = (kind) => (text) => {
  const span = document.createElement("span");
  span.className = kind;
  span.textContent = text;
  output.append(span);
};
const note = (text) => show("stdout")("[js] " + text + "\\n");
const url = "http://localhost:8080";
let served;
const serving = new Promise((resolve) => (served = resolve));
let said;
const ready = new Promise((resolve) => (said = resolve));
const run = start({
  wasm: "../listeners_fetch/listeners_fetch.wasm",
  payload: "../listeners_fetch/listeners_fetch.puyc",
  process: workerProcesses(),
  network: { loopback: true, onListeners: ([first]) => first?.http && served() },
  onStdout(text) {
    show("stdout")(text);
    said();
  },
  onStderr: show("stderr"),
});
// The line "ready", and a server
await Promise.all([ready, serving]);
const posted = await run.network.fetch(8080, url + "/a", { method: "POST", body: "x".repeat(200000) });
note((await posted.text()).replace(/^\\w+/, "a server"));
const response = await run.network.fetch(8080, url + "/stream");
const reader = response.body.getReader();
let text = "";
while (!text.includes("part 3\\n")) {
  text += new TextDecoder().decode((await reader.read()).value);
}
note(JSON.stringify(text));
const waiting = run.network.fetch(8080, url + "/wait").catch((e) => e.message);
let unsent = "read on";
const endless = new ReadableStream({
  pull: (controller) => controller.enqueue(new Uint8Array(1000)),
  cancel: () => (unsent = "canceled"),
});
const sending = run.network
  .fetch(8080, url + "/wait", { method: "POST", body: endless, duplex: "half" })
  .catch((e) => e.message);
await new Promise((resolve) => setTimeout(resolve, 100));
for (const { pid } of run.processes.list().slice(1)) {
  run.processes.kill(pid, "SIGKILL");
}
note(await sending);
await new Promise((resolve) => setTimeout(resolve, 100));
note("the endless body: " + unsent);
note(await reader.read().catch((e) => e.message));
note(await waiting);
run.signal("SIGTERM");
output.dataset.exitCode = (await run).exitCode;
</script>`;

// The page `/canvas/`: it runs canvas_page on canvases of its own. `scenarios` are what the checks
// call; each gives what it saw as text.
const CANVAS_PAGE = `<!DOCTYPE html><script type="module">
import { start } from "../canvas_page/puy.js";
const files = {
  wasm: await WebAssembly.compileStreaming(fetch("../canvas_page/canvas_page.wasm")),
  payload: await (await fetch("../canvas_page/canvas_page.puyc")).arrayBuffer(),
};
const run = (what, canvases) => {
  let output = "";
  const onStdout = (text) => (output += text);
  const program = start({ ...files, args: [what], canvases, onStdout, onStderr: onStdout });
  return Object.assign(program, { output: () => output });
};
const canvasOf = (width, height) => Object.assign(document.createElement("canvas"), { width, height });
const pixel = (canvas, x, y) => [...canvas.getContext("2d").getImageData(x, y, 1, 1).data].join(" ");
const allPixels = (canvas) => canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data;
const outcome = (promise) => promise.then(() => "resolved", (e) => e.name + ": " + e.message);
const frame = () => new Promise((resolve) => setTimeout(resolve, 50));

globalThis.scenarios = {
  // The pixels, and the state of the page before and after the program
  async pixels() {
    const page = canvasOf(200, 100);
    const c = page.getContext("2d");
    c.scale(2, 2);
    Object.assign(c, {
      textBaseline: "top",
      globalCompositeOperation: "destination-over",
      shadowColor: "red",
      shadowOffsetX: 50,
      filter: "invert(1)",
      letterSpacing: "30px",
      fillStyle: "#123456",
      font: "20px serif",
    });
    const names = ["textBaseline", "globalCompositeOperation", "shadowColor", "filter", "letterSpacing", "fillStyle", "font"];
    const state = () => JSON.stringify([...names.map((name) => c[name]), c.getTransform().toString()]);
    const before = state();
    const program = run("pixels", { page });
    await program;
    // What was drawn stays, and nothing is left saved
    const same = state() === before;
    c.restore();
    return program.output() + "state: " + (same && state() === before) + ", drawn: " + pixel(page, 45, 5) + "\\n";
  },
  // The same drawing on a canvas of the page, and in a Worker on one the page transferred
  async worker() {
    const page = canvasOf(100, 50);
    await run("all", { page });
    const shown = canvasOf(100, 50);
    const offscreen = shown.transferControlToOffscreen();
    const code = \`
      import { start } from "\${new URL("../canvas_page/puy.js", location.href)}";
      onmessage = async ({ data: { canvas, files } }) => {
        const { exitCode } = await start({ ...files, args: ["all"], canvases: { page: canvas } });
        const { data } = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height);
        postMessage({ exitCode, data });
      };\`;
    const worker = new Worker(URL.createObjectURL(new Blob([code], { type: "text/javascript" })), { type: "module" });
    const answer = new Promise((resolve, reject) => {
      worker.onmessage = ({ data }) => resolve(data);
      worker.onerror = (e) => reject(new Error(e.message));
    });
    worker.postMessage({ canvas: offscreen, files }, [offscreen]);
    const { exitCode, data } = await answer;
    worker.terminate();
    const own = allPixels(page);
    let different = 0;
    for (let i = 0; i < own.length; i++) {
      different += own[i] !== data[i] ? 1 : 0;
    }
    const colors = new Set(new Uint32Array(own.buffer)).size;
    return "exit code " + exitCode + ", " + different + " of " + data.length + " bytes differ, many colors: " + (colors > 20) + "\\n";
  },
  // A canvas given later, given another size, and made again
  async wait() {
    const program = run("wait");
    await frame();
    const page = canvasOf(100, 50);
    program.canvases.set("page", page);
    await frame();
    let text = "given: " + pixel(page, 49, 49) + ", " + pixel(page, 50, 49) + "\\n";
    // Another size takes the transform and what was drawn
    page.width = 300;
    page.height = 150;
    page.getContext("2d").scale(3, 3);
    await program.call("draw");
    text += "resized: " + pixel(page, 149, 149) + ", " + pixel(page, 150, 149) + ", " + pixel(page, 299, 149) + "\\n";
    // The program keeps the one it opened
    const other = canvasOf(10, 10);
    program.canvases.set("page", other);
    page.getContext("2d").clearRect(0, 0, 100, 50);
    await program.call("draw");
    text += "replaced: " + pixel(page, 299, 149) + ", " + pixel(other, 9, 9) + "\\n";
    await program.call("stop");
    await program;
    const c = page.getContext("2d");
    const { a, e } = c.getTransform();
    return text + "left: scale " + a + ", at " + e + ", opacity " + c.globalAlpha + "\\n";
  },
  // What cannot be drawn on
  async refused() {
    const taken = canvasOf(10, 10);
    taken.getContext("webgl2") ?? taken.getContext("bitmaprenderer");
    const transferred = canvasOf(10, 10);
    transferred.transferControlToOffscreen();
    let text = "";
    for (const name of ["missing", "taken", "transferred"]) {
      const program = run(name, { taken, transferred });
      const { exitCode } = await program;
      text += name + " (" + exitCode + "): " + /E[A-Z]\\w+: TBrowserCanvas[^\\n]*/.exec(program.output())[0] + "\\n";
    }
    for (const page of [null, "page", document.createElement("div")]) {
      text += (await outcome(run("all", { page }))) + "\\n";
    }
    return text;
  },
};
</script>`;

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
  const inWorkers = ["process_run", "process_signals", "listeners_prefork", "listeners_tree", "pipes_children"];
  for (const name of [...inWorkers, "supervisor_children", "app_worker_parts"]) {
    // The page asks for the network inside it, which the children share
    const more = name.startsWith("listeners_") ? { options: { network: { loopback: true } } } : {};
    const r = await open(browser, base, name, more);
    const file = (extension) => join(cases, `${name}.${extension}`);
    const expected = [settled(await readFile(file("out"), "utf8")), await readFile(file("err"), "utf8").catch(() => "")];
    const got = [settled(text(r.spans, "stdout")), text(r.spans, "stderr")];
    check(
      `${name}: the children run in Workers`,
      JSON.stringify(got) === JSON.stringify(expected) && r.exitCode === 0 && r.errors.length === 0,
      JSON.stringify(r),
    );
  }
  // The examples of examples/ that start processes, as they are. Which worker answers, the pids and
  // the times vary, and a worker may be stopped before it watches the signals
  const ended = "(exit code 0|signal SIGTERM)\n";
  const examples = {
    prefork_server:
      "listening on http://127\\.0\\.0\\.1:\\d+\n" +
      [1, 2, 3, 4].map((i) => `request ${i}: 200 hello from worker [12]\n`).join("") +
      `worker-1: ${ended}worker-2: ${ended}`,
    // Without the lines of the workers; the one that went down is the one restarted
    supervised_prefork:
      "listening on http://127\\.0\\.0\\.1:\\d+\n" +
      "(hello from web[12] \\(pid \\d+\\)\n){3}" +
      "(web[12] counted 17984 primes below 200000 in \\d+ ms\n){2}" +
      "(?<down>web[12]) \\(pid \\d+\\) is going down\n\\k<down> was started again\n" +
      "(hello from web[12] \\(pid \\d+\\)\n){3}" +
      "(?=.*\\k<down>: restarts 1)(?!.*restarts 1.*restarts 1)" +
      `web1: restarts [01], last ${ended}web2: restarts [01], last ${ended}`,
    worker_rpc:
      "started a worker process\n" +
      "text 1: 2 lines, 9 words \\(counted by counter\\)\n" +
      "text 2: 1 lines, 2 words \\(counted by counter\\)\n" +
      "text 3: 3 lines, 6 words \\(counted by counter\\)\n" +
      "remote error: EArgumentException: the text of nothing is empty\n" +
      "the worker ended with exit code 0\n",
  };
  for (const [name, expected] of Object.entries(examples)) {
    // The servers listen in the network inside the page; the page of the other is as it was built
    const more = name === "worker_rpc" ? {} : { options: { network: { loopback: true } } };
    const r = await open(browser, base, name, more);
    const said = text(r.spans, "stdout");
    const own = said.replace(/^web[12] \| .*\n/gm, "");
    check(
      `${name}: the example runs with Workers`,
      new RegExp(`^${expected}$`, "s").test(own) &&
        // A worker stopped early may report that
        text(r.spans, "stderr").replace(/^(web|worker-)[12] +\| .*\n/gm, "") === "" &&
        r.exitCode === 0 &&
        r.errors.length === 0,
      JSON.stringify(r),
    );
    if (name === "supervised_prefork") {
      // The workers' output is buffered by line: one is seen to accept before the counts come
      const [accepting, counted] = [said.indexOf(") accepting\n"), said.indexOf(" counted ")];
      check(`${name}: the lines of the workers come at once`, accepting !== -1 && accepting < counted, said);
    }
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
  // The setting PUY_STDOUT_BUFFERING of a child
  await processes(
    "buffering",
    "line: from the child\nfull: the child wrote\nfrom the child\n",
  );
  // The requests of the page to the servers of the children
  {
    const r = await open(browser, base, "asked");
    const expected =
      "ready\n[js] a server POST: 200000 of /a\n" +
      '[js] "part 1\\npart 2\\npart 3\\n"\n' +
      "[js] puy: the program ended before it answered the request\n[js] the endless body: canceled\n" +
      "[js] puy: the program ended before its response did\n" +
      "[js] puy: the program ended before it answered the request\n" +
      "signal SIGKILL\nsignal SIGKILL\n";
    check(
      "asked: the requests of the page reach the servers in Workers",
      text(r.spans, "stdout") === expected && r.exitCode === 0 && r.errors.length === 0,
      JSON.stringify(r),
    );
  }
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
  // The canvases of the page (docs/spec/web.md 4.14)
  {
    const page = await browser.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    await page.goto(`${base}/canvas/index.html`);
    await page.waitForFunction(() => globalThis.scenarios !== undefined, null, { timeout: TIMEOUT_MS });
    const expected = {
      pixels:
        "100 50 2\n200x100\nFF000080 00FF00FF 0000FFFF 00000000\n" +
        "above the baseline: TRUE, below: FALSE\n4 times as wide: TRUE\n" +
        "state: true, drawn: 0 255 0 255\n",
      worker: "exit code 0, 0 of 20000 bytes differ, many colors: true\n",
      wait:
        "given: 0 0 0 0, 0 128 0 255\n" +
        "resized: 0 0 0 0, 0 128 0 255, 0 128 0 255\n" +
        "replaced: 0 128 0 255, 0 0 0 0\n" +
        "left: scale 3, at 0, opacity 1\n",
    };
    for (const [name, text] of Object.entries(expected)) {
      const got = await page.evaluate((name) => globalThis.scenarios[name](), name);
      check(`canvas: ${name}`, got === text, JSON.stringify(got));
    }
    // The end of the third is the browser's
    const refused = await page.evaluate(() => globalThis.scenarios.refused());
    const lines = [
      'missing (1): EArgumentException: TBrowserCanvas.Open: the page gave no canvas under the name "missing"',
      'taken (1): EInvalidOperation: TBrowserCanvas: the canvas "taken" has no 2D context: it is in use for something else, as WebGL',
      'transferred (1): EInvalidOperation: TBrowserCanvas: the canvas "transferred" cannot be opened: ',
      ...Array(3).fill('TypeError: puy: the canvas "page" is not a canvas'),
      "",
    ];
    const said = refused.split("\n");
    check(
      "canvas: what cannot be drawn on is refused",
      said.length === lines.length && lines.every((line, i) => (i === 2 ? said[i].startsWith(line) : said[i] === line)),
      JSON.stringify(refused),
    );
    check("canvas: no errors of the page", errors.length === 0, errors.join("\n"));
    await page.close();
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
