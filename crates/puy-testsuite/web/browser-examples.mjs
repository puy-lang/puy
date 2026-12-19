// Opens the pages of the browser examples (examples/web/) in headless Chromium (Playwright), as
// the example's chat server serves them (`check-web-build`; docs/guide/web.md): the pages and the
// server share one origin, so the WebSocket's Origin and fetch pass without CORS.
//
// Usage: node browser-examples.mjs <base URL of the chat server>
//
// The server serves the folders `puy build --target web` wrote: `chat_client/` and
// `fetch_members/`, whose pages have the server's URL as their argument in their options, and
// `call_from_js/` (whose index.html and call_from_js.mjs come from examples/web/). The chat
// client has already said two lines twice (in Node and natively) by then. Prints one line per
// check, and exits with 1 when one fails.

import { createRequire } from "node:module";

const { chromium } = createRequire(import.meta.url)("playwright");

// How long a page may take to end its program
const TIMEOUT_MS = 60_000;

const checks = [];
function check(name, ok, detail) {
  checks.push({ name, ok, detail });
  console.log(`${ok ? "ok" : "FAILED"}: ${name}${ok ? "" : `\n  ${detail}`}`);
}

// Opens the page of the template of `program`, whose options check_web_build.rs wrote into the
// folder as a user would (`#puy-options`; intercepting the page instead would make Chromium take
// it for a page of a public address, whose WebSocket to the loopback interface it then blocks:
// Local Network Access), and waits for its program to end. Returns its exit code, its output
// and the errors of the page.
async function open(browser, base, program) {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto(`${base}/${program}/index.html`);
  await page.waitForFunction(() => document.getElementById("output").dataset.exitCode !== undefined, null, {
    timeout: TIMEOUT_MS,
  });
  const result = await page.evaluate(() => {
    const output = document.getElementById("output");
    return { exitCode: Number(output.dataset.exitCode), text: output.textContent };
  });
  await page.close();
  return { ...result, errors };
}

const base = process.argv[2];
const ws = `${base.replace(/^http:/, "ws:")}/chat`;
const browser = await chromium.launch();
try {
  {
    const r = await open(browser, base, "chat_client");
    const expected =
      `joining ${ws}\n` +
      "server: browser joined\n" +
      "browser: hello from the browser\n" +
      "browser: Pascal on WebAssembly\n" +
      "left the room\n";
    check("chat_client: the page chats", r.exitCode === 0 && r.text === expected && r.errors.length === 0, JSON.stringify(r));
  }
  {
    const r = await open(browser, base, "fetch_members");
    const expected = "lines said: 6\nnobody is in the room\n";
    check("fetch_members: the page fetches", r.exitCode === 0 && r.text === expected && r.errors.length === 0, JSON.stringify(r));
  }
  // The page of the example itself (call_from_js.html), which shows what JavaScript got
  {
    const page = await browser.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    await page.goto(`${base}/call_from_js/index.html`);
    await page.waitForFunction(() => document.getElementById("calls").textContent.includes("the program ended"), null, {
      timeout: TIMEOUT_MS,
    });
    const r = await page.evaluate(() => ({
      calls: document.getElementById("calls").textContent,
      output: document.getElementById("output").textContent,
    }));
    await page.close();
    const calls =
      "Hello, JavaScript, from Pascal\n" +
      "count 5, sum 14, mean 2.8\n" +
      "EArgumentException: stats needs at least one number\n" +
      "reversed: cba\n" +
      "the program ended with 0\n";
    const output = "waiting for calls\ngreet JavaScript\nstats of 5 numbers\nreverse 3 bytes\ndone\n";
    check(
      "call_from_js: the page calls Pascal",
      r.calls === calls && r.output === output && errors.length === 0,
      JSON.stringify({ ...r, errors }),
    );
  }
} finally {
  await browser.close();
}
process.exit(checks.every((c) => c.ok) ? 0 : 1);
