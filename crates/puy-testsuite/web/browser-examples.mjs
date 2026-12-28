// Opens the pages of the browser examples (examples/web/) in headless Chromium (Playwright), as
// the example's chat server serves them (`check-web-build`; docs/guide/web.md): the pages and the
// server share one origin, so the WebSocket's Origin and fetch pass without CORS.
//
// Usage: node browser-examples.mjs <base URL of the chat server> <output of notify_fixed>
//
// The server serves the folders `puy build --target web` wrote: `chat_client/` and
// `fetch_members/`, whose pages have the server's URL as their argument in their options,
// `call_from_js/` (whose index.html and call_from_js.mjs come from examples/web/), `notify/`
// (whose index.html is examples/web/notify.html), `chart/` (whose index.html is
// examples/web/chart.html), `share_work/` (whose page has its arguments) and
// `notify_fixed/` (notify.pas again, with the template page whose options fix its input; the
// second argument is what it writes). The chat client has already said two lines twice (in Node and
// natively) by then. Prints one line per check, and exits with 1 when one fails.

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

// Clicks the button `id` of the page of notify.html and waits for the page to have done what it
// asks (the log's data-done counts the actions done).
async function act(page, id) {
  const done = await page.evaluate(() => Number(document.getElementById("log").dataset.done ?? 0));
  await page.click(`#${id}`);
  await page.waitForFunction(
    (before) => Number(document.getElementById("log").dataset.done ?? 0) > before,
    done,
    { timeout: TIMEOUT_MS },
  );
}

// The program's output on the page of notify.html
const notifyOutput = (page) => page.evaluate(() => document.getElementById("output").textContent);

// Drives the page of notify.html through the scenario of docs/design/host-control.md 1 (the
// buttons a user would press) and returns what the program wrote, the log of the page, how many
// clicks its own button counted while ReadLn waited, and the errors of the page. With
// `realSecond`, 1 s of real time passes first, which must not wake the task sleeping 1 s.
async function notifyScenario(browser, base, realSecond) {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  const seen = {};
  await page.goto(`${base}/notify/index.html`);
  // ReadLn waits: the prompt was flushed before it
  await page.waitForFunction(() => document.getElementById("output").textContent === "name? ", null, {
    timeout: TIMEOUT_MS,
  });
  // A button of the page works while ReadLn waits
  for (let i = 0; i < 3; i++) {
    await page.click("#click");
  }
  seen.clicks = await page.evaluate(() => document.getElementById("clicks").textContent);
  if (realSecond) {
    await new Promise((resolve) => setTimeout(resolve, 1100));
    seen.afterRealSecond = await notifyOutput(page);
  }
  // 999 ms wake nothing; 1 ms more wakes the reminder once, while ReadLn still waits
  await act(page, "advance-999");
  seen.after999 = await notifyOutput(page);
  seen.clock999 = await page.evaluate(() => document.getElementById("clock").textContent);
  await act(page, "advance-1");
  // A part of a line: ReadLn still waits; the rest with the newline ends it
  await page.fill("#text", "Al");
  await act(page, "send-part");
  // No timer waits: this only runs the program until it waits again (for the rest of the line)
  await act(page, "advance-next");
  seen.afterPart = await notifyOutput(page);
  await page.fill("#text", "ice");
  await act(page, "send");
  await page.fill("#text", "first");
  await act(page, "send");
  await page.waitForFunction(() => document.getElementById("output").textContent.endsWith("line: first\n"), null, {
    timeout: TIMEOUT_MS,
  });
  // Eof waits on the empty pipe; the lines before the close (the last without a newline) are
  // read before the end
  seen.afterFirst = await notifyOutput(page);
  await page.fill("#text", "second");
  await act(page, "send");
  await page.fill("#text", "third");
  await act(page, "send-part");
  await act(page, "close");
  await page.waitForFunction(() => document.getElementById("output").dataset.exitCode !== undefined, null, {
    timeout: TIMEOUT_MS,
  });
  const r = await page.evaluate(() => ({
    exitCode: Number(document.getElementById("output").dataset.exitCode),
    output: document.getElementById("output").textContent,
    log: document.getElementById("log").textContent,
    clock: document.getElementById("clock").textContent,
  }));
  await page.close();
  return { ...r, ...seen, errors };
}

const base = process.argv[2];
const notifyFixed = process.argv[3];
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
  // The children of the page are Workers. The times are shown, not checked: they depend on the
  // machine (docs/notes/web-processes.md)
  {
    const r = await open(browser, base, "share_work");
    const count = "primes below 200000: 17984\\n";
    const expected = new RegExp(`^${count}alone: \\d+ ms\\n${count}with 2 children: \\d+ ms\\n$`);
    check("share_work: the page shares the work", r.exitCode === 0 && expected.test(r.text) && r.errors.length === 0, JSON.stringify(r));
    console.log(`  ${r.text.trim().split("\n").join(", ")}`);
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
  // The page of chart.html: the program draws on its canvas, and again after a click and with
  // another size of the page. The bar of Friday grows with its value, on a screen of 2 pixels for
  // each of CSS
  {
    const page = await browser.newPage({ viewport: { width: 632, height: 600 }, deviceScaleFactor: 2 });
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    const drawn = (n) =>
      page.waitForFunction((n) => (document.getElementById("output").textContent.match(/bars/g) ?? []).length >= n, n, {
        timeout: TIMEOUT_MS,
      });
    // The width of the canvas, and how many pixels of a line down the bar of Friday are blue
    const seen = () =>
      page.evaluate(() => {
        const canvas = document.getElementById("chart");
        const x = Math.round(canvas.width * 0.85);
        const { data } = canvas.getContext("2d").getImageData(x, 0, 1, canvas.height);
        let blue = 0;
        for (let i = 0; i < data.length; i += 4) {
          blue += data[i + 2] - data[i] > 100 ? 1 : 0;
        }
        return { width: canvas.width, blue };
      });
    await page.goto(`${base}/chart/index.html`);
    await drawn(1);
    const first = await seen();
    await page.click("#more");
    await drawn(2);
    const more = await seen();
    await page.setViewportSize({ width: 432, height: 600 });
    await drawn(3);
    const narrow = await seen();
    const output = await page.evaluate(() => document.getElementById("output").textContent);
    await page.close();
    check(
      "chart: the page draws on its canvas",
      output === "waiting for the canvas\n5 bars on 600 by 256\n5 bars on 600 by 256\n5 bars on 400 by 256\n" &&
        first.width === 1200 &&
        first.blue > 100 &&
        more.blue > first.blue &&
        narrow.width === 800 &&
        narrow.blue === more.blue &&
        errors.length === 0,
      JSON.stringify({ first, more, narrow, output, errors }),
    );
  }
  // The demonstration of the clock and the standard input moved from the page (notify.html;
  // docs/design/host-control.md 1): the same output with or without 1 s of real time first
  {
    const output =
      "name? reminder: 1 second passed\n" +
      "hello, Alice\n" +
      "line: first\n" +
      "line: second\n" +
      "line: third\n" +
      "end of input\n";
    const log =
      "advance(999)\n" +
      "advance(1)\n" +
      'write "Al"\n' +
      "advanceTo(nextTimer())\n" +
      'write "ice\\n"\n' +
      'write "first\\n"\n' +
      'write "second\\n"\n' +
      'write "third"\n' +
      "close\n" +
      "the program ended with 0\n";
    for (const realSecond of [true, false]) {
      const r = await notifyScenario(browser, base, realSecond);
      const ok =
        r.exitCode === 0 &&
        r.output === output &&
        r.log === log &&
        r.clicks === "3 clicks" &&
        (!realSecond || r.afterRealSecond === "name? ") &&
        r.after999 === "name? " &&
        r.clock999 === "999 ms (2026-01-01T00:00:00.999Z), next timer: 1000 ms" &&
        r.afterPart === "name? reminder: 1 second passed\n" &&
        r.afterFirst === "name? reminder: 1 second passed\nhello, Alice\nline: first\n" &&
        r.clock === "1000 ms (2026-01-01T00:00:01.000Z), next timer: none" &&
        r.errors.length === 0;
      check(
        `notify: the page moves the clock and writes the input${realSecond ? " (after 1 s of real time)" : ""}`,
        ok,
        JSON.stringify(r),
      );
    }
  }
  // The same program with the input fixed in the options of the template page: as before, the
  // reminder comes after 1 s of real time
  {
    const begun = Date.now();
    const r = await open(browser, base, "notify_fixed");
    const elapsed = Date.now() - begun;
    check(
      "notify_fixed: the template page with a fixed input",
      r.exitCode === 0 && r.text === notifyFixed && r.errors.length === 0 && elapsed >= 1000,
      JSON.stringify({ ...r, elapsed }),
    );
  }
} finally {
  await browser.close();
}
process.exit(checks.every((c) => c.ok) ? 0 : 1);
