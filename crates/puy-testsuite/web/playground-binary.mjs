// Runs the executable that `puy build` made of the Playground's server (examples/web/playground/;
// docs/guide/embedded-site.md 7) alone in an empty folder, and opens the Playground it serves in
// headless Chromium (Playwright): the site comes from inside the executable, the modules are sent
// as gzip with their type, the first example runs in the page, and SIGTERM stops the server with
// exit code 0.
//
// Usage: node playground-binary.mjs <executable>
//
// The executable was built with the site that crates/puy-playground/js/assemble.mjs wrote copied
// to the example's `site/`. Prints one line per check, and exits with 1 when one fails.

import { spawn } from "node:child_process";
import { copyFileSync, mkdtempSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

const { chromium } = createRequire(import.meta.url)("playwright");

// How long the server may take to start, the page to load or a run to end
const TIMEOUT_MS = 60_000;

const checks = [];
function check(name, ok, detail) {
  checks.push({ name, ok, detail });
  console.log(`${ok ? "ok" : "FAILED"}: ${name}${ok ? "" : `\n  ${detail}`}`);
}

const [executable] = process.argv.slice(2);
if (!executable) {
  console.error("usage: node playground-binary.mjs <executable>");
  process.exit(2);
}

// The executable alone in an empty folder, started from there: nothing next to it to read
const dir = mkdtempSync(join(tmpdir(), "puy-playground-binary-"));
const alone = join(dir, basename(executable));
copyFileSync(executable, alone);
const server = spawn(alone, [], { cwd: dir, env: { ...process.env, PORT: "0" }, stdio: ["ignore", "pipe", "pipe"] });
let stdout = "";
let stderr = "";
server.stdout.setEncoding("utf8").on("data", (s) => (stdout += s));
server.stderr.setEncoding("utf8").on("data", (s) => (stderr += s));
// `close`, not `exit`: it comes after the last of stdout, so the line `stopped` is there by then
const exited = new Promise((resolve) => server.on("close", (code, signal) => resolve({ code, signal })));

try {
  // The port the server took, from its first line
  const port = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`the server did not start: ${stdout}${stderr}`)), TIMEOUT_MS);
    const look = () => {
      const m = /serving the Playground on port (\d+)/.exec(stdout);
      if (m) {
        clearTimeout(timer);
        resolve(Number(m[1]));
      }
    };
    server.stdout.on("data", look);
    exited.then(() => reject(new Error(`the server ended: ${stdout}${stderr}`)));
  });
  const base = `http://127.0.0.1:${port}`;

  // The files from inside the executable: the modules (the Playground's and the unpacker of the
  // site's runtimes) as gzip (`resources-gzip`) with the type that streaming compilation needs
  for (const path of ["/puy_playground.wasm", "/runtime/web/puy-stub.wasm"]) {
    const r = await fetch(`${base}${path}`, { headers: { "accept-encoding": "gzip" } });
    const type = r.headers.get("content-type");
    const encoding = r.headers.get("content-encoding");
    const body = new Uint8Array(await r.arrayBuffer());
    // `fetch` takes the gzip off: the body is the module itself
    const magic = body.length > 4 && body[0] === 0 && body[1] === 0x61 && body[2] === 0x73 && body[3] === 0x6d;
    check(
      `${path} is served as gzip with application/wasm`,
      r.status === 200 && type === "application/wasm" && encoding === "gzip" && magic,
      JSON.stringify({ status: r.status, type, encoding, bytes: body.length }),
    );
  }

  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    // The page needs nothing but what the executable serves
    const outside = [];
    await page.context().route("**/*", (route) => {
      const url = route.request().url();
      if (url.startsWith(`${base}/`)) {
        return route.continue();
      }
      outside.push(url);
      return route.abort();
    });
    await page.goto(`${base}/`);
    await page.waitForFunction(() => document.body.dataset.state === "idle", null, { timeout: TIMEOUT_MS });
    await page.waitForFunction(() => document.getElementById("source").value !== "", null, { timeout: TIMEOUT_MS });
    const version = await page.textContent("#version");
    check("the version is shown", /^Puy \d+\.\d+\.\d+/.test(version), version);
    // The first example, compiled and run in the page
    await page.click("#run");
    await page.waitForFunction(() => document.getElementById("output").dataset.exitCode !== undefined, null, {
      timeout: TIMEOUT_MS,
    });
    const r = await page.evaluate(() => ({
      exitCode: document.getElementById("output").dataset.exitCode,
      output: document.getElementById("output").textContent,
      status: document.getElementById("status").textContent,
    }));
    check("the first example runs", r.exitCode === "0" && r.output.length > 0 && r.status === "Exited with code 0.", JSON.stringify(r));
    check("the page has no errors", errors.length === 0, errors.join("\n"));
    check("the page asks for nothing outside the server", outside.length === 0, outside.join("\n"));
  } finally {
    await browser.close();
  }

  // SIGTERM (`docker stop`) ends the server gently
  server.kill("SIGTERM");
  const end = await exited;
  check("SIGTERM stops the server with exit code 0", end.code === 0 && stdout.includes("stopped"), JSON.stringify({ ...end, stdout, stderr }));
} catch (e) {
  check("the server serves the Playground", false, String(e));
} finally {
  if (server.exitCode === null && server.signalCode === null) {
    server.kill("SIGKILL");
  }
  rmSync(dir, { recursive: true, force: true });
}

const failed = checks.filter((c) => !c.ok);
console.log(`${checks.length - failed.length} passed, ${failed.length} failed`);
process.exit(failed.length > 0 ? 1 : 0);
