// Opens the pages that `puy build --target web` made in headless Chromium (Playwright) and checks
// what they show (`check-web-build`; docs/design/testing.md 3.12, docs/design/wasm.md 5.6): the
// standard output and error of a program, the loop yielding to the page with a `MessageChannel`,
// the fatal error F0003 under the memory limit of the page's options, and a folder built with
// `--compress`, unpacked with the unpacker next to the glue (and not past the limit of the
// unpacked size of the page's options), and the page of `web-standalone` from `file://`.
//
// Usage: node browser.mjs <dir>
//
// <dir> holds one folder per program, as `puy build --target web` writes them: `hello/`,
// `busy/`, `out_of_memory/` and `small/` (with `--compress`; the programs are in
// check_web_build.rs), and `small.html` (with `--target web-standalone`). The folder is served
// over HTTP from 127.0.0.1, as the page needs (an ES module and `fetch` do not work from
// `file://`); `small.html` is opened from `file://` instead. Prints one line per check, and exits with 1 when one fails.
//
// Playwright is a tool of the tests, not a part of what puy ships: it is found next to this file
// (`npm ci` in this folder) or on `NODE_PATH`.

import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { extname, join, normalize, resolve, sep } from "node:path";
import { pathToFileURL } from "node:url";

const { chromium } = createRequire(import.meta.url)("playwright");

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".wasm": "application/wasm",
};

// How long a page may take to end its program
const TIMEOUT_MS = 60_000;

// A static server of `root` on a free port of 127.0.0.1.
async function serve(root) {
  const server = createServer(async (req, res) => {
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

// Opens the page of `program` and waits for its program to end. `options` replaces the JSON of
// the page's options (`#puy-options`) as it is served. Returns the exit code, the text of each
// span of the output by its class, and what `before` measured.
async function open(browser, base, program, { options, init, url } = {}) {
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
