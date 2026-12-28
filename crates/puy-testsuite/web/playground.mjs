// Opens the page of the Playground in headless Chromium (Playwright) and drives it as a user would
// (docs/spec/playground.md 7, docs/design/wasm.md 5.6): an example runs and shows its output, the
// source is colored by its tokens and the colors follow every input and the scrolling, the
// format button formats the source, a program that does not compile shows its diagnostics, the
// stop button ends a waiting program by interrupting it and a busy one by making the Worker again
// a second later, the default memory limit (256 MiB) raises EOutOfMemory, the limit chosen on the
// page is the program's, a fatal error (F0003) is shown and the Worker made again, and the page
// asks for nothing outside its folder (it works offline). Then the export and the import
// (docs/spec/playground.md 8): a zip imported gives the page its sources and data, the zip
// exported runs with `puy run` where it is extracted, its `web/standalone.html` runs from
// `file://`, a classic Worker made from a Blob URL works on a page of `file://` (for a page of the
// Playground in one file), the zip exported imports back, and a zip of a newer format is refused.
// Then the files of the project on the page (docs/spec/playground.md 6.6): the tree shows them,
// a unit added is used by the program, data are added and renamed, another program is made the
// entry, a file is deleted, names that break the rule of the import are refused, the files added
// are in the zip exported, and the tree folds (narrow screens start with it folded).
// Then the diagnostics in the source (docs/spec/playground.md 6.8): the line numbers follow the
// field, a program that does not compile marks the line of its diagnostic and underlines its
// position (counted in scalar values on a line of Japanese and an emoji), a diagnostic clicked
// selects its position, in a unit's file it shows that file, and an input forgets the marks (also
// an input while the program compiles).
// Then the editing aids (docs/spec/playground.md 6.9): Enter keeps the indentation, Tab and
// Shift+Tab indent the lines selected, Ctrl+/ comments them out and back, the undo takes each of
// them back in one step, and the pair of a block's words or of brackets at the caret is shown.
// Then the layout (docs/spec/playground.md 6.7): the output starts folded to its title and opens
// with a run, the line and the column of the caret are shown, the splitter resizes the panes and
// the share is kept when the page opens again, wide screens have one row with the rest in a menu
// (the example at the right before the menu's button, the target of the Build with its label),
// narrow screens put the example and the Build in the menu too, and the examples are offered in
// their groups and chosen across them.
// Then the examples of a package's folder (docs/spec/playground.md 6.2): the project of units shows
// its files in the tree and runs, and the Web app opens its page with "Open page", which calls it.
// Then the child processes (docs/spec/playground.md 6.12): an example shares its work among them, at
// most 4 run at once, they are listed while they run and the one chosen is sent SIGTERM or SIGKILL,
// they read the data, and none runs after the program ended, was stopped, or lost its Worker; the
// template's page of the Web app preview starts as many.
// Then the Build (docs/spec/playground.md 10.1): the targets offered, the runtime of linux-x64
// fetched only for a program that compiles, checked against runtimes.json and kept in the Cache API,
// the executable downloaded and run, and the zip of web extracted and opened over HTTP.
// Last the runtimes of the folder (docs/spec/playground.md 9.1): `runtime/web/` and the files of
// each target are those `runtime/runtimes.json` describes. And the Playground's zip
// (docs/spec/playground.md 9): the page links to it, and its `playground.html` opens from
// `file://`, runs the examples (one of a package's folder too), exports a zip with `web/` and
// builds for the browser only.
//
// Usage: node playground.mjs <folder> <puy>
//
// <folder> is what crates/puy-playground/js/assemble.mjs wrote, with the Playground's zip that
// crates/puy-playground/pascal/release.pas made in it. It is served over HTTP from
// 127.0.0.1 (a module Worker and `fetch` do not work from `file://`). <puy> is the `puy` that runs
// the zip exported. The zips are written and read with Python's `zipfile` (`python3` on the
// PATH). Prints one line per check, and exits with 1 when one fails.
//
// Playwright is a tool of the tests, not a part of what puy ships: it is found next to this file
// (`npm ci` in this folder) or on `NODE_PATH`.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { extname, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { zstdDecompressSync } from "node:zlib";

const { chromium } = createRequire(import.meta.url)("playwright");

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".pas": "text/plain; charset=utf-8",
  ".svg": "image/svg+xml",
  ".wasm": "application/wasm",
};

// How long the page may take to load or to end a run
const TIMEOUT_MS = 60_000;

// A static server of `root` on a free port of 127.0.0.1. It records the paths asked for in
// `server.requested`, and answers the bytes `server.replaced.get(path)(bytes)` for a path of it
// (the Build's checks of the runtimes: a file broken, a manifest of another version).
async function serve(root) {
  const server = createServer(async (req, res) => {
    const pathname = decodeURIComponent(new URL(req.url, "http://x").pathname);
    server.requested.push(pathname);
    const path = normalize(join(root, pathname));
    if (!path.startsWith(root + sep)) {
      res.writeHead(403).end();
      return;
    }
    try {
      const read = await readFile(path);
      const body = server.replaced.get(pathname)?.(read) ?? read;
      res.writeHead(200, { "content-type": TYPES[extname(path)] ?? "application/octet-stream" });
      res.end(body);
    } catch {
      res.writeHead(404).end();
    }
  });
  server.requested = [];
  server.replaced = new Map();
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return server;
}

const checks = [];
function check(name, ok, detail) {
  checks.push({ name, ok, detail });
  console.log(`${ok ? "ok" : "FAILED"}: ${name}${ok ? "" : `\n  ${detail}`}`);
}

// Opens the menu (docs/spec/playground.md 6.7) unless it is open: export, import, the memory
// limit and the clearing of the runtimes are in it.
async function openMenu(page) {
  if ((await page.getAttribute("#menu-toggle", "aria-expanded")) !== "true") {
    await page.click("#menu-toggle");
  }
}

// Clicks `selector` in the menu (which closes it).
async function clickInMenu(page, selector) {
  await openMenu(page);
  await page.click(selector);
}

// Chooses `value` of the select `selector` in the menu, and closes the menu.
async function selectInMenu(page, selector, value) {
  await openMenu(page);
  await page.selectOption(selector, value);
  await page.keyboard.press("Escape");
}

// Waits until the page can run (the Worker is ready).
async function idle(page) {
  await page.waitForFunction(() => document.body.dataset.state === "idle", null, { timeout: TIMEOUT_MS });
}

// What the page shows: the exit code of the run, whether the Worker was made again, the status
// line, the text of the output by the class of its spans, and the source.
async function shown(page) {
  return page.evaluate(() => {
    const output = document.getElementById("output");
    const text = {};
    for (const span of output.children) {
      text[span.className] = (text[span.className] ?? "") + span.textContent;
    }
    return {
      exitCode: output.dataset.exitCode ?? null,
      restarted: output.dataset.restarted === "1",
      status: document.getElementById("status").textContent,
      text,
      source: document.getElementById("source").value,
    };
  });
}

// The texts of the tokens of `kind` the field's colored text shows (docs/spec/playground.md 6.1)
async function coloredText(page, kind) {
  return page.$$eval(`#highlight .hl-${kind}`, (spans) => spans.map((span) => span.textContent));
}

// Clicks run (with `source` in the field, if given) and waits for the run to end and the page to
// be ready again.
async function run(page, source) {
  if (source !== undefined) {
    await page.fill("#source", source);
  }
  await page.click("#run");
  await page.waitForFunction(() => document.getElementById("output").dataset.exitCode !== undefined, null, {
    timeout: TIMEOUT_MS,
  });
  await idle(page);
  return shown(page);
}

// Runs `source`, waits until it printed `started`, clicks stop, and waits for the end.
async function runAndStop(page, source) {
  await page.fill("#source", source);
  await page.click("#run");
  await page.waitForFunction(() => document.getElementById("output").textContent.includes("started"), null, {
    timeout: TIMEOUT_MS,
  });
  const before = Date.now();
  await page.click("#stop");
  await page.waitForFunction(() => document.getElementById("output").dataset.exitCode !== undefined, null, {
    timeout: TIMEOUT_MS,
  });
  const ms = Date.now() - before;
  await idle(page);
  return { ...(await shown(page)), ms };
}

const HELLO = "program Hello;\nbegin\n  WriteLn('Hello again');\nend.\n";

// The project of the zip the test imports: a program with a unit and a data file
const PROGRAM =
  "program Main;\nuses System.SysUtils, System.IOUtils, Greet;\nbegin\n  WriteLn(Greeting);\n  try\n" +
  "    WriteLn(TFile.ReadAllText('data/in.txt'));\n  except\n    on E: ENotSupportedException do\n" +
  "      WriteLn('no file system');\n  end;\nend.\n";
const unit = (greeting) =>
  "unit Greet;\ninterface\nfunction Greeting: string;\nimplementation\n" +
  `function Greeting: string;\nbegin\n  Result := '${greeting}';\nend;\nend.\n`;

// Writes the zip `path` with `entries` (name -> text, in UTF-8, or after `latin1:` in Latin-1)
// with Python's zipfile.
function writeZip(path, entries) {
  execFileSync("python3", [
    "-c",
    "import json, sys, zipfile\nwith zipfile.ZipFile(sys.argv[1], 'w', zipfile.ZIP_DEFLATED) as z:\n" +
      "    for name, text in json.loads(sys.argv[2]).items():\n" +
      "        z.writestr(name, text.encode('latin-1')[7:] if text.startswith('latin1:') else text)\n",
    path,
    JSON.stringify(entries),
  ]);
}

// The names of the entries of the zip `path`, with Python's zipfile.
function zipNames(path) {
  return execFileSync("python3", ["-c", "import sys, zipfile\nprint('\\n'.join(zipfile.ZipFile(sys.argv[1]).namelist()))", path], {
    encoding: "utf8",
  })
    .trim()
    .split("\n");
}

// Imports the zip `path` on the page (the confirmation accepted) and waits for its end.
async function importZip(page, path) {
  // The status of an earlier import must not be taken for this one's
  await page.evaluate(() => {
    document.getElementById("status").textContent = "";
  });
  page.once("dialog", (dialog) => dialog.accept());
  await page.setInputFiles("#import-file", path);
  await page.waitForFunction(() => /^(Imported|The zip was not)/.test(document.getElementById("status").textContent), null, {
    timeout: TIMEOUT_MS,
  });
  await idle(page);
  const shownNow = await page.evaluate(() => ({
    status: document.getElementById("status").textContent,
    output: document.getElementById("output").textContent,
    source: document.getElementById("source").value,
  }));
  return { ...shownNow, ...(await tree(page)) };
}

// What the tree of the files shows (run on the page): the sources and the data in its order,
// the file shown and the entry
function treeOf() {
  const paths = [...document.querySelectorAll(".tree-file")];
  const pick = (attribute) => paths.find((b) => b.hasAttribute(attribute))?.dataset.path ?? null;
  return {
    files: paths.map((b) => b.dataset.path).filter((p) => p.startsWith("src/")),
    data: paths.map((b) => b.dataset.path).filter((p) => p.startsWith("data/")),
    web: paths.map((b) => b.dataset.path).filter((p) => p.startsWith("web/")),
    file: pick("aria-current"),
    entry: pick("data-entry"),
  };
}

// The tree of the page `page` (treeOf)
async function tree(page) {
  return page.evaluate(`(${treeOf})()`);
}

// The previous project may already have the expected file count, even for the same example.
// Mark its files and choose the example in one step, then wait for the new tree.
async function openExample(page, example, files) {
  await page.evaluate((value) => {
    for (const file of document.querySelectorAll(".tree-file")) {
      file.setAttribute("data-stale", "");
    }
    const select = document.getElementById("example");
    select.value = value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  }, example);
  await page.waitForFunction(
    (count) => document.querySelectorAll(".tree-file").length === count && !document.querySelector(".tree-file[data-stale]"),
    files,
    { timeout: TIMEOUT_MS },
  );
}

// Shows the file `path` of the project: clicks it in the tree.
async function choose(page, path) {
  await page.click(`.tree-file[data-path="${path}"]`);
}

// Clicks the button `selector` of the files and answers its dialog, if `answer` is given (a
// prompt with the text, or a confirmation accepted with `true`): the status line, the output and
// the field once it is done.
async function fileAction(page, selector, answer) {
  if (answer !== undefined) {
    page.once("dialog", (dialog) => dialog.accept(answer === true ? undefined : answer));
  }
  await page.click(selector);
  return page.evaluate(() => ({
    status: document.getElementById("status").textContent,
    output: document.getElementById("output").textContent,
    source: document.getElementById("source").value,
  }));
}

// The files of the project on the page (docs/spec/playground.md 6.6): adds, renames and deletes
// files from a project of one program, makes another program the entry, and exports the result.
async function projectFiles(page, work) {
  await openExample(page, "hello.pas", 1);
  // A unit added holds the frame of a unit of its name, and the program uses it
  {
    const added = await fileAction(page, "#add-unit", "Greet");
    const t = await tree(page);
    check(
      "a unit is added with the frame of a unit",
      added.status === "Added src/Greet.pas." &&
        added.source === "unit Greet;\n\ninterface\n\nimplementation\n\nend.\n" &&
        JSON.stringify(t.files) === '["src/Greet.pas","src/main.pas"]' &&
        t.file === "src/Greet.pas" &&
        t.entry === "src/main.pas",
      JSON.stringify({ added, t }),
    );
    await page.fill("#source", unit("from the unit added"));
    // A unit in a folder is named after its path (units.md 2.2)
    const nested = await fileAction(page, "#add-unit", "Lib/Words");
    check(
      "a unit added in a folder is named after its path",
      nested.status === "Added src/Lib/Words.pas." && nested.source === "unit Lib.Words;\n\ninterface\n\nimplementation\n\nend.\n",
      JSON.stringify(nested),
    );
    await page.fill(
      "#source",
      "unit Lib.Words;\ninterface\nfunction Word: string;\nimplementation\nfunction Word: string;\nbegin\n  Result := 'and a word';\nend;\nend.\n",
    );
    await choose(page, "src/main.pas");
    const r = await run(page, "program Main;\nuses Greet, Lib.Words;\nbegin\n  WriteLn(Greeting);\n  WriteLn(Word);\nend.\n");
    check("the program uses the units added", r.exitCode === "0" && r.text.stdout === "from the unit added\nand a word\n", JSON.stringify(r));
  }
  // Data are added, edited as text and renamed into a folder; another program made the entry
  // reads them
  {
    const added = await fileAction(page, "#add-data", "in.txt");
    await page.fill("#source", "from the data added");
    const renamed = await fileAction(page, "#rename", "data/sub/input.txt");
    await fileAction(page, "#add-unit", "Other");
    await page.fill("#source", "program Other;\nuses System.IOUtils;\nbegin\n  WriteLn(TFile.ReadAllText('data/sub/input.txt'));\nend.\n");
    const entry = await fileAction(page, "#make-entry");
    const t = await tree(page);
    check(
      "data are added and renamed, and another program is made the entry",
      added.status === "Added data/in.txt." &&
        added.source === "" &&
        renamed.status === "Renamed data/in.txt to data/sub/input.txt." &&
        entry.status === "src/Other.pas is the entry." &&
        JSON.stringify(t.data) === '["data/sub/input.txt"]' &&
        t.entry === "src/Other.pas" &&
        (await page.isDisabled("#delete")) &&
        (await page.isDisabled("#make-entry")),
      JSON.stringify({ added, renamed, entry, t }),
    );
    const r = await run(page);
    check("the entry chosen runs with the data", r.exitCode === "0" && r.text.stdout === "from the data added\n", JSON.stringify(r));
  }
  // The entry renamed stays the entry; a file deleted leaves the tree
  {
    const renamed = await fileAction(page, "#rename", "src/App.pas");
    await choose(page, "src/main.pas");
    const deleted = await fileAction(page, "#delete", true);
    const t = await tree(page);
    check(
      "the entry is renamed and a file deleted",
      renamed.status === "Renamed src/Other.pas to src/App.pas." &&
        deleted.status === "Deleted src/main.pas." &&
        JSON.stringify(t.files) === '["src/Lib/Words.pas","src/App.pas","src/Greet.pas"]' &&
        t.entry === "src/App.pas" &&
        t.file === "src/App.pas",
      JSON.stringify({ renamed, deleted, t }),
    );
  }
  // Names that break the rule of the import are refused, and the project is kept
  {
    const refused = [];
    refused.push(await fileAction(page, "#add-unit", "greet"));
    refused.push(await fileAction(page, "#add-data", "../x.txt"));
    await choose(page, "data/sub/input.txt");
    refused.push(await fileAction(page, "#rename", "src/input.txt"));
    refused.push(await fileAction(page, "#add-data", "sub"));
    refused.push(await fileAction(page, "#add-unit", ".pas"));
    await choose(page, "src/App.pas");
    refused.push(await fileAction(page, "#rename", "src/App.txt"));
    const t = await tree(page);
    const shown = refused.map((r) => `${r.status} ${r.output}`);
    check(
      "names against the rule are refused",
      JSON.stringify(shown) ===
        JSON.stringify([
          'The unit was not added. "src/greet.pas" has the same name as "src/Greet.pas".\n',
          'The data file was not added. "data/../x.txt" has an empty, "." or ".." part.\n',
          'The file was not renamed. "src/input.txt" is not a file under data/.\n',
          'The data file was not added. "data/sub" is the folder of "data/sub/input.txt".\n',
          'The unit was not added. "src/.pas" has no name before ".pas".\n',
          'The file was not renamed. "src/App.txt" does not end with ".pas" (the entry is a Pascal source).\n',
        ]) &&
        JSON.stringify(t.files) === '["src/Lib/Words.pas","src/App.pas","src/Greet.pas"]' &&
        JSON.stringify(t.data) === '["data/sub/input.txt"]',
      JSON.stringify({ shown, t }),
    );
  }
  // The files added are in the zip exported, named after the entry
  {
    const exported = join(work, "files.zip");
    const [download] = await Promise.all([page.waitForEvent("download", { timeout: TIMEOUT_MS }), clickInMenu(page, "#export")]);
    await download.saveAs(exported);
    await idle(page);
    const names = zipNames(exported);
    check(
      "the files added are exported",
      names.join(" ") ===
        "playground.json puy.toml src/Lib/Words.pas src/App.pas src/Greet.pas data/sub/input.txt dist/web/App/App.wasm dist/web/App/App.puyc dist/web/App/puy.js dist/web/App/index.html dist/web/App/puy-stub.wasm dist/standalone.html",
      names.join(" "),
    );
  }
  // The tree folds; a narrow screen starts with it folded
  {
    await page.click("#files-toggle");
    const folded = await page.isHidden("#tree");
    await page.click("#files-toggle");
    const unfolded = await page.isVisible("#tree");
    // The page opened again on the screen of a phone (the project is not kept)
    const size = page.viewportSize();
    await page.setViewportSize({ width: 390, height: 800 });
    await page.reload();
    const narrowFolded = await page.isHidden("#tree");
    await page.click("#files-toggle");
    const narrowShown = await page.isVisible("#tree");
    await page.setViewportSize(size);
    await idle(page);
    check("the tree folds", folded && unfolded && narrowFolded && narrowShown, JSON.stringify({ folded, unfolded, narrowFolded, narrowShown }));
  }
}

// The layout of the page (docs/spec/playground.md 6.7), on a page of its own (its own storage)
// The line numbers and the marks of the diagnostics beside the field, and the underlines (run on
// the page): the severity of each marked line (by its number), the texts of the underlines, and
// the number of lines
function marksOf() {
  const lines = [...document.querySelectorAll("#gutter .gutter-line")];
  const marked = {};
  for (const [k, line] of lines.entries()) {
    if (line.dataset.severity !== undefined) {
      marked[k + 1] = line.dataset.severity;
    }
  }
  return {
    lines: lines.length,
    numbers: lines.every((line, k) => line.textContent === String(k + 1)),
    marked,
    underlined: [...document.querySelectorAll("#marks .mark")].map((span) => `${span.className}:${span.textContent}`),
  };
}

// What a click on the diagnostic of the output `index` did: the file shown, the text selected in
// the field, whether the field has the focus, the caret's line and column, and the marks
async function clickDiagnostic(page, index) {
  await page.locator("#output .diagnostic").nth(index).click();
  const field = await page.evaluate(() => {
    const field = document.getElementById("source");
    return {
      file: document.getElementById("file-name").textContent,
      selected: field.value.slice(field.selectionStart, field.selectionEnd),
      focused: document.activeElement === field,
      cursor: document.getElementById("cursor").textContent,
    };
  });
  return { ...field, ...(await page.evaluate(`(${marksOf})()`)) };
}

// The diagnostics in the source (docs/spec/playground.md 6.8)
async function diagnosticMarks(page) {
  await openExample(page, "hello.pas", 1);
  const marks = () => page.evaluate(`(${marksOf})()`);
  // The line numbers follow the field's lines, stay at its left when it scrolls sideways, and
  // scroll with it down
  {
    await page.fill("#source", `${"// a line wider than the field ".repeat(12)}\n`.repeat(120));
    const before = await marks();
    const scrolled = await page.evaluate(() => {
      const box = document.querySelector(".editor");
      box.scrollTop = box.scrollHeight;
      box.scrollLeft = box.scrollWidth;
      const rect = (element) => element.getBoundingClientRect();
      const last = document.querySelector("#gutter").lastElementChild;
      const lines = document.querySelector("#highlight code").children;
      return {
        moved: box.scrollTop > 0 && box.scrollLeft > 0,
        left: rect(document.getElementById("gutter")).left === rect(box).left,
        same: rect(last).top === rect(lines[lines.length - 1]).top && rect(last).height === rect(lines[lines.length - 1]).height,
      };
    });
    check(
      "the line numbers follow the field",
      before.lines === 121 && before.numbers && scrolled.moved && scrolled.left && scrolled.same,
      JSON.stringify({ before, scrolled }),
    );
  }
  // A diagnostic marks its line and underlines its position, from the JSON's line and column (in
  // scalar values: the emoji is two UTF-16 units, and the text before it is longer in bytes)
  {
    const r = await run(page, "program Main;\nbegin\n  WriteLn('\u65e5\u672c\u8a9e\u{1F600}'); Foo := 1;\nend.\n");
    const m = await marks();
    check(
      "a diagnostic marks its line and underlines its position",
      r.exitCode === "none" &&
        m.lines === 5 &&
        JSON.stringify(m.marked) === '{"3":"error"}' &&
        JSON.stringify(m.underlined) === '["mark mark-error:Foo"]',
      JSON.stringify({ r, m }),
    );
    await page.evaluate(() => {
      const field = document.getElementById("source");
      field.blur();
      field.setSelectionRange(0, 0);
    });
    const c = await clickDiagnostic(page, 0);
    check(
      "a diagnostic clicked selects its position",
      c.file === "src/main.pas" && c.selected === "Foo" && c.focused && c.cursor === "Ln 3, Col 23",
      JSON.stringify(c),
    );
    // An input forgets the marks of the file, and its diagnostic no longer goes to it
    await page.keyboard.press("End");
    await page.keyboard.type(" ");
    await page.evaluate(() => document.getElementById("source").setSelectionRange(0, 0));
    const after = await clickDiagnostic(page, 0);
    check(
      "an input forgets the marks of the file",
      JSON.stringify(after.marked) === "{}" &&
        after.underlined.length === 0 &&
        after.selected === "" &&
        !(await page.locator("#output .diagnostic").first().evaluate((span) => "file" in span.dataset)),
      JSON.stringify(after),
    );
  }
  // An input while the program compiles: the diagnostics that come back are of the text sent,
  // so the file changed meanwhile gets no marks (the input comes in the same task as the click,
  // before the Worker can answer)
  {
    await page.fill("#source", "program Main;\nbegin\n  Foo := 1;\nend.\n");
    await page.evaluate(() => {
      document.getElementById("run").click();
      const field = document.getElementById("source");
      field.value = `\n\n${field.value}`;
      field.dispatchEvent(new Event("input"));
    });
    await page.waitForFunction(() => document.getElementById("output").dataset.exitCode !== undefined, null, {
      timeout: TIMEOUT_MS,
    });
    await idle(page);
    const m = await marks();
    const linked = await page.locator("#output .diagnostic").first().evaluate((span) => "file" in span.dataset);
    check(
      "a file changed while it compiles gets no marks",
      JSON.stringify(m.marked) === "{}" && m.underlined.length === 0 && !linked,
      JSON.stringify({ m, linked }),
    );
  }
  // A diagnostic in a unit's file shows that file in the tree and selects its position there;
  // the program shown meanwhile has no marks
  {
    await fileAction(page, "#add-unit", "Broken");
    await page.fill("#source", "unit Broken;\ninterface\nimplementation\nprocedure P;\nbegin\n  Y := 2;\nend;\nend.\n");
    await choose(page, "src/main.pas");
    const r = await run(page, "program Main;\nuses Broken;\nbegin\nend.\n");
    const inMain = await marks();
    const c = await clickDiagnostic(page, 0);
    const t = await tree(page);
    check(
      "a diagnostic in a unit shows its file",
      r.exitCode === "none" &&
        JSON.stringify(inMain.marked) === "{}" &&
        c.file === "src/Broken.pas" &&
        t.file === "src/Broken.pas" &&
        c.selected === "Y" &&
        c.cursor === "Ln 6, Col 4" &&
        JSON.stringify(c.marked) === '{"6":"error"}',
      JSON.stringify({ r, inMain, c, t }),
    );
  }
}

// The field's text and selection, and the tokens shown as a pair (each `line:text`, the line from 1)
async function field(page) {
  return page.evaluate(async () => {
    // After the selectionchange event of a selection just set (it comes in a task of its own)
    await new Promise((resolve) => setTimeout(resolve, 0));
    const field = document.getElementById("source");
    const lines = [...document.querySelector("#highlight code").children];
    const matched = [];
    for (const [k, line] of lines.entries()) {
      for (const span of line.querySelectorAll(".hl-match")) {
        matched.push(`${k + 1}:${span.textContent}`);
      }
    }
    return { text: field.value, selection: [field.selectionStart, field.selectionEnd], matched };
  });
}

// Puts `text` in the field (its value set as a paste would, with an empty history of the undo)
// and selects from `start` to `end`
async function setField(page, text, start, end = start) {
  await page.fill("#source", text);
  await page.evaluate(([start, end]) => {
    const field = document.getElementById("source");
    field.focus();
    field.setSelectionRange(start, end);
  }, [start, end]);
}

// The editing aids of the field (docs/spec/playground.md 6.9): Enter keeps the indentation, Tab and
// Shift+Tab indent the lines selected, Ctrl+/ comments them out and back, each is one step of the
// undo, and the pair at the caret is shown
async function editingAids(page) {
  await openExample(page, "hello.pas", 1);
  const undo = async () => {
    await page.keyboard.press("Control+z");
    return (await field(page)).text;
  };
  // Enter: the line break has the indentation of the line, up to the caret
  {
    await setField(page, "begin\n    X;", 12);
    await page.keyboard.press("Enter");
    await page.keyboard.type("Y;");
    const typed = await field(page);
    await setField(page, "    A", 2);
    await page.keyboard.press("Enter");
    const inIndent = await field(page);
    const undone = await undo();
    check(
      "Enter keeps the indentation of the line",
      typed.text === "begin\n    X;\n    Y;" && inIndent.text === "  \n    A" && undone === "    A",
      JSON.stringify({ typed, inIndent, undone }),
    );
  }
  // Tab and Shift+Tab over lines: two spaces on each line that is not empty, the selection kept
  // over the same text; Tab with no line break selected still puts two spaces in
  {
    await setField(page, "a\n\nb\n  c\nd", 0, 7);
    await page.keyboard.press("Tab");
    const indented = await field(page);
    const undone = await undo();
    await setField(page, "a\n\nb\n  c\nd", 0, 7);
    await page.keyboard.press("Tab");
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Shift+Tab");
    const outdented = await field(page);
    const outUndone = await undo();
    await setField(page, "x := 1;", 2, 4);
    await page.keyboard.press("Tab");
    const inLine = await field(page);
    // A selection at the start of an empty first line is in one line
    await setField(page, "\nx", 0);
    await page.keyboard.press("Tab");
    const emptyFirst = await field(page);
    check(
      "Tab and Shift+Tab indent the lines selected",
      indented.text === "  a\n\n  b\n    c\nd" &&
        JSON.stringify(indented.selection) === "[0,13]" &&
        undone === "a\n\nb\n  c\nd" &&
        outdented.text === "a\n\nb\nc\nd" &&
        JSON.stringify(outdented.selection) === "[0,5]" &&
        outUndone === "a\n\nb\n  c\nd" &&
        inLine.text === "x    1;" &&
        JSON.stringify(inLine.selection) === "[4,4]" &&
        emptyFirst.text === "  \nx",
      JSON.stringify({ indented, undone, outdented, outUndone, inLine, emptyFirst }),
    );
  }
  // Ctrl+/: the caret's line, then the lines selected at their least indentation (the blank line
  // left as it is), and back
  {
    await setField(page, "begin\n  X := 1;\nend.", 10);
    await page.keyboard.press("Control+/");
    const one = await field(page);
    const undone = await undo();
    await setField(page, "begin\n  X := 1;\n\n  Y := 2;\nend.", 6, 26);
    await page.keyboard.press("Control+/");
    const lines = await field(page);
    await page.keyboard.press("Control+/");
    const back = await field(page);
    const backUndone = await undo();
    // A line selected up to its line break is the only line changed
    await setField(page, "a\nb", 0, 2);
    await page.keyboard.press("Control+/");
    const whole = await field(page);
    // Blank lines from the start of the text (the first one empty): each gets a comment
    await setField(page, "\n\nx", 0, 2);
    await page.keyboard.press("Control+/");
    const blankFirst = await field(page);
    // Data are not Pascal: Ctrl+/ puts no comment in them
    await fileAction(page, "#add-data", "notes.txt");
    await setField(page, "a", 0);
    await page.keyboard.press("Control+/");
    const data = await field(page);
    await fileAction(page, "#delete", true);
    check(
      "Ctrl+/ comments the lines out and back",
      one.text === "begin\n  // X := 1;\nend." &&
        JSON.stringify(one.selection) === "[13,13]" &&
        undone === "begin\n  X := 1;\nend." &&
        lines.text === "begin\n  // X := 1;\n\n  // Y := 2;\nend." &&
        back.text === "begin\n  X := 1;\n\n  Y := 2;\nend." &&
        JSON.stringify(back.selection) === "[6,26]" &&
        backUndone === lines.text &&
        whole.text === "// a\nb" &&
        blankFirst.text === "// \n// \nx" &&
        data.text === "a",
      JSON.stringify({ one, undone, lines, back, backUndone, whole, blankFirst, data }),
    );
  }
  // The pair at the caret: on `begin` its `end` (not the one in a comment or a string, nor the
  // inner block's), on `case` the inner `end`, on a bracket its partner; nothing once the caret
  // is elsewhere or the field loses the focus
  {
    const text = "begin\n  // end\n  case X of\n    1: Y := (A + ['end']);\n  end;\nend.";
    await setField(page, text, 2);
    const onBegin = await field(page);
    await page.evaluate((at) => document.getElementById("source").setSelectionRange(at, at), text.indexOf("case") + 1);
    const onCase = await field(page);
    const paren = text.indexOf("(");
    await page.evaluate((at) => document.getElementById("source").setSelectionRange(at, at), paren);
    const onParen = await field(page);
    await page.evaluate((at) => document.getElementById("source").setSelectionRange(at, at), text.indexOf("Y"));
    const elsewhere = await field(page);
    await page.evaluate(() => document.getElementById("source").setSelectionRange(2, 2));
    await page.evaluate(() => document.getElementById("source").blur());
    const blurred = await field(page);
    check(
      "the pair at the caret is shown",
      JSON.stringify(onBegin.matched) === '["1:begin","6:end"]' &&
        JSON.stringify(onCase.matched) === '["3:case","5:end"]' &&
        JSON.stringify(onParen.matched) === '["4:(","4:)"]' &&
        elsewhere.matched.length === 0 &&
        blurred.matched.length === 0,
      JSON.stringify({ onBegin, onCase, onParen, elsewhere, blurred }),
    );
  }
  // The words of the pairs (matchAt): `|` is the caret, and the expected pair is the texts of the
  // two tokens with their offsets
  {
    const cases = {
      "|repeat X; until Y;": "repeat@0 until@10",
      "repeat begin end; unti|l Y;": "until@18 repeat@0",
      "type T = class;\n  U = |class(TObject)\n    F: record A: Integer; end;\n  end;": "class@22 end@70",
      "type T = class(TObject);\n  U = |record case Integer of 0: (A: Byte); end;": "record@31 end@68",
      "type P = procedure of object;\n  I = |interface ['{0}'] end;": "interface@36 end@54",
      "type G<T: class; U: record> = |class end;": "class@30 end@36",
      "|try X; except end;": "try@0 end@14",
      "|begin { begin } X := '('; (* ) *) end": "begin@0 end@34",
      "|( [ ) ]": "(@0 )@4",
      "F(|[1, (2)]);": "[@2 ]@9",
      "type T = |class\n    class function F: Integer;\n    C: class of T;\n  end;": "class@9 end@67",
      "unit U;\n|interface\ntype R = packed record end;\nimplementation\nend.": "none",
      "type R = packed |record X: Integer; end;": "record@16 end@35",
      "type O = packed |class end;": "class@16 end@22",
    };
    const got = await page.evaluate(async (inputs) => {
      const { matchAt } = await import("./highlight.js");
      return inputs.map((input) => {
        const caret = input.indexOf("|");
        const text = input.slice(0, caret) + input.slice(caret + 1);
        const pair = matchAt(text, caret);
        return pair === null ? "none" : pair.map((t) => `${text.slice(t.start, t.end)}@${t.start}`).join(" ");
      });
    }, Object.keys(cases));
    const wrong = Object.entries(cases)
      .map(([text, expected], k) => ({ text, expected, got: got[k] }))
      .filter(({ expected, got }) => got !== expected);
    check("the pairs follow the blocks and the brackets", wrong.length === 0, JSON.stringify(wrong));
  }
}

// The coloring of the HTML, JavaScript and CSS files (docs/spec/playground.md 6.1, M6-97): each
// kind of their tokens gets its `hl-<kind>` span, the inside of `<script>` and `<style>` is colored
// in its language, a text file is not colored, and the sources are still colored as Pascal
async function otherLanguages(page) {
  await openExample(page, "hello.pas", 1);
  // The colored texts of each kind in the file `name` added to the data with `text`
  const colorsOf = async (name, text) => {
    await fileAction(page, "#add-data", name);
    await page.fill("#source", text);
    const colors = {};
    for (const kind of ["keyword", "string", "comment", "directive", "number"]) {
      colors[kind] = await coloredText(page, kind);
    }
    colors.spans = await page.$$eval("#highlight span", (spans) => spans.length);
    await fileAction(page, "#delete", true);
    return colors;
  };
  const html = await colorsOf(
    "page.html",
    '<!DOCTYPE html>\n<!-- note -->\n<p class="a>b" id=x>a < b &amp; &#x1F;</p><br/>\n' +
      "<script>\nconst n = 0x1F; // c\n</SCRIPT>\n<style>a:hover { color: #fff; }</style>\n",
  );
  check(
    "an HTML file is colored by its tokens",
    JSON.stringify(html.keyword) ===
      '["<p",">","</p",">","<br","/>","<script",">","const","</SCRIPT",">","<style",">","color","</style",">"]' &&
      JSON.stringify(html.string) === '["\\"a>b\\""]' &&
      JSON.stringify(html.comment) === '["<!-- note -->","// c"]' &&
      JSON.stringify(html.directive) === '["<!DOCTYPE html>"]' &&
      JSON.stringify(html.number) === '["&amp;","&#x1F;","0x1F","#fff"]',
    JSON.stringify(html),
  );
  // A script of more tokens than a call takes arguments is split as well
  const long = await page.evaluate(async () => {
    const { tokenizeHtml } = await import("./highlight.js");
    const text = `<script>${"a;".repeat(200000)}</script>`;
    try {
      const tokens = tokenizeHtml(text);
      return tokens.length === 400004 && tokens.at(-1).end === text.length;
    } catch (e) {
      return String(e);
    }
  });
  check("a long script in HTML is split", long === true, JSON.stringify(long));
  const js = await colorsOf(
    "app.MJS",
    "const $in = in_x + 1_000n + .5e-3; // c\nlet s = 'a\\'b' + `x ${ {a: 1} } y`; /* d */\nawait f(/re/);\n",
  );
  check(
    "a JavaScript file is colored by its tokens",
    JSON.stringify(js.keyword) === '["const","let","await"]' &&
      JSON.stringify(js.string) === '["\'a\\\\\'b\'","`x ${ {a: 1} } y`"]' &&
      JSON.stringify(js.comment) === '["// c","/* d */"]' &&
      JSON.stringify(js.number) === '["1_000n",".5e-3"]' &&
      js.directive.length === 0,
    JSON.stringify(js),
  );
  const css = await colorsOf(
    "site.css",
    '@media (max-width: 600px) {\n  h1:hover { content: "{"; margin: 1.5em -2px; color: #0af }\n}\n#id { b: translate3d(1px, 50%) /* c */ }\np { x: 1',
  );
  check(
    "a CSS file is colored by its tokens",
    JSON.stringify(css.keyword) === '["content","margin","color","b","x"]' &&
      JSON.stringify(css.string) === '["\\"{\\""]' &&
      JSON.stringify(css.comment) === '["/* c */"]' &&
      JSON.stringify(css.directive) === '["@media"]' &&
      JSON.stringify(css.number) === '["1.5em","2px","#0af","1px","50%","1"]',
    JSON.stringify(css),
  );
  const text = await colorsOf("notes.txt", "<p class='a'>begin 1 // c</p>\n");
  // The sources are still colored as Pascal once a data file was shown
  await choose(page, "src/main.pas");
  const pascal = { keyword: await coloredText(page, "keyword"), string: await coloredText(page, "string") };
  check(
    "a text file is not colored, and a source still is",
    text.spans === 0 &&
      ["program", "begin", "end"].every((w) => pascal.keyword.includes(w)) &&
      pascal.string.includes("'Hello, Puy!'"),
    JSON.stringify({ text, pascal }),
  );
}

async function layout(browser, base) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 720 } });
  try {
    const page = await context.newPage();
    await page.goto(`${base}/index.html`);
    await idle(page);
    // Folded at first: the title stays as a button that opens it
    const atFirst = {
      outputHidden: await page.isHidden("#output"),
      toggleShown: await page.isVisible("#output-toggle"),
      expanded: await page.getAttribute("#output-toggle", "aria-expanded"),
    };
    await page.click("#output-toggle");
    const opened = await page.isVisible("#output");
    await page.click("#output-toggle");
    const folded = await page.isHidden("#output");
    check(
      "the output starts folded and its title opens it",
      atFirst.outputHidden && atFirst.toggleShown && atFirst.expanded === "false" && opened && folded,
      JSON.stringify({ atFirst, opened, folded }),
    );
    const r = await run(page, HELLO);
    const afterRun = {
      shown: await page.isVisible("#output"),
      expanded: await page.getAttribute("#output-toggle", "aria-expanded"),
    };
    check(
      "a run opens the output",
      r.exitCode === "0" && r.text.stdout === "Hello again\n" && afterRun.shown && afterRun.expanded === "true",
      JSON.stringify({ r, afterRun }),
    );
    // The line and the column of the caret (the column counts code points)
    await page.fill("#source", "ab\ncd\u{1F600}e");
    const atEnd = await page.textContent("#cursor");
    await page.evaluate(() => document.getElementById("source").setSelectionRange(1, 1));
    await page.waitForFunction(() => document.getElementById("cursor").textContent === "Ln 1, Col 2", null, { timeout: 5000 }).catch(() => {});
    const moved = await page.textContent("#cursor");
    check("the line and the column of the caret are shown", atEnd === "Ln 2, Col 5" && moved === "Ln 1, Col 2", JSON.stringify({ atEnd, moved }));
    // The splitter: by the keys, then dragged; the share is kept when the page opens again
    const widths = () =>
      page.evaluate(() => [...document.querySelectorAll(".pane")].map((pane) => Math.round(pane.getBoundingClientRect().width)));
    const before = await widths();
    await page.focus("#splitter");
    await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("ArrowLeft");
    const byKeys = {
      now: await page.getAttribute("#splitter", "aria-valuenow"),
      stored: await page.evaluate(() => localStorage.getItem("puy-playground.split")),
      widths: await widths(),
    };
    const box = await page.locator("#splitter").boundingBox();
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.down();
    await page.mouse.move(1280 * 0.7, box.y + box.height / 2, { steps: 5 });
    await page.mouse.up();
    const dragged = await page.getAttribute("#splitter", "aria-valuenow");
    await page.reload();
    await idle(page);
    await page.click("#output-toggle");
    const kept = { now: await page.getAttribute("#splitter", "aria-valuenow"), widths: await widths() };
    check(
      "the splitter resizes the panes and the share is kept",
      before[0] === before[1] &&
        byKeys.now === "40" &&
        byKeys.stored === "0.4" &&
        byKeys.widths[0] < byKeys.widths[1] &&
        dragged === "70" &&
        kept.now === "70" &&
        kept.widths[0] > kept.widths[1] * 2,
      JSON.stringify({ before, byKeys, dragged, kept }),
    );
    // A wide screen: one row with run, stop, the Build and, at its right before the menu's
    // button, the example; the rest in the menu (1,280px, a common laptop: the width the row
    // needs depends on the fonts of the system)
    await page.setViewportSize({ width: 1280, height: 800 });
    const left = async (selector) => Math.round((await page.locator(selector).boundingBox()).x);
    const wide = {
      headerHeight: Math.round((await page.locator("header").boundingBox()).height),
      row: await page.evaluate(() =>
        ["run", "stop", "example", "target", "build", "menu-toggle"].every((id) => document.getElementById(id).closest("#menu") === null),
      ),
      order: [await left("#stop"), await left("#target"), await left("#build"), await left("#example"), await left("#menu-toggle")],
      exampleBeforeMenu: await page.evaluate(
        () => document.getElementById("example-choice")?.nextElementSibling === document.getElementById("menu-toggle"),
      ),
      exportHidden: await page.isHidden("#export"),
      formatInSource: await page.evaluate(() => document.getElementById("format").closest(".pane-title") !== null),
    };
    await page.click("#menu-toggle");
    const wideMenu = { export: await page.isVisible("#export"), memory: await page.isVisible("#memory") };
    await page.keyboard.press("Escape");
    check(
      "a wide screen has one row of buttons and a menu",
      wide.headerHeight < 60 &&
        wide.row &&
        wide.order.every((x, k) => k === 0 || wide.order[k - 1] < x) &&
        wide.exampleBeforeMenu &&
        wide.exportHidden &&
        wide.formatInSource &&
        wideMenu.export &&
        wideMenu.memory,
      JSON.stringify({ wide, wideMenu }),
    );
    // The choices have their labels: the example, the target of the Build and the memory limit
    const labels = await page.evaluate(() =>
      ["example", "target", "memory"].map((id) => {
        const select = document.getElementById(id);
        return [...select.labels].map((label) => label.firstChild.textContent.trim()).join("|");
      }),
    );
    check("the example, the target and the memory have labels", JSON.stringify(labels) === '["Example","Target","Memory"]', JSON.stringify(labels));
    // The examples in their groups, in the order of docs/spec/playground.md 6.2
    const groups = await page.$$eval("#example > *", (children) =>
      children.map((child) => `${child.tagName}:${child.label}: ${[...child.children].map((o) => o.textContent).join(", ")}`),
    );
    const expectedGroups = [
      "OPTGROUP:Basics: Hello, FizzBuzz, Primes, Strings, Arrays, Closures, Exceptions",
      "OPTGROUP:Types and classes: Records, Enumerations and sets, Classes, Interfaces, Generics, Operator overloading, Vectors, A tree, Collections, Reflection",
      "OPTGROUP:Library: Tasks, Child processes, Files, SQLite, Translations",
      "OPTGROUP:Projects: To-do list (units)",
      "OPTGROUP:Servers: Guestbook (HTTP server), Pre-forked HTTP server (child processes), Text statistics (Web app)",
    ];
    check("the examples are in their groups", JSON.stringify(groups) === JSON.stringify(expectedGroups), JSON.stringify(groups));
    // An example of each group chosen in turn, the last going back to the first group
    const chosen = [];
    for (const file of ["shapes.pas", "greetings_i18n.pas", "fizzbuzz.pas"]) {
      await page.selectOption("#example", file);
      await page.waitForFunction(
        async (file) => document.getElementById("source").value === (await (await fetch(`examples/${file}`)).text()),
        file,
        { timeout: TIMEOUT_MS },
      );
      chosen.push(await page.evaluate(() => {
        const select = document.getElementById("example");
        return `${select.selectedOptions[0].parentElement.label}/${select.value}`;
      }));
    }
    check(
      "an example is chosen across the groups",
      JSON.stringify(chosen) === '["Types and classes/shapes.pas","Library/greetings_i18n.pas","Basics/fizzbuzz.pas"]',
      JSON.stringify(chosen),
    );
    // A narrow screen: one row of buttons, the others in the menu
    await page.setViewportSize({ width: 390, height: 800 });
    await page.reload();
    await idle(page);
    const narrow = {
      exportHidden: await page.isHidden("#export"),
      headerHeight: Math.round((await page.locator("header").boundingBox()).height),
      orientation: await page.getAttribute("#splitter", "aria-orientation"),
      outputTitle: await page.isVisible("#output-toggle"),
    };
    await page.click("#menu-toggle");
    const menuOpen = {
      export: await page.isVisible("#export"),
      memory: await page.isVisible("#memory"),
      example: await page.isVisible("#menu #example"),
      target: await page.isVisible("#menu #target"),
      targetLabel: await page.evaluate(() => document.getElementById("target").labels[0]?.closest("#menu") != null),
      build: await page.isVisible("#menu #build"),
      exampleFirst: await page.evaluate(() => document.getElementById("menu").firstElementChild?.id === "example-choice"),
    };
    await page.keyboard.press("Escape");
    const menuClosed = await page.isHidden("#export");
    // A click outside the menu closes it too
    await page.click("#menu-toggle");
    await page.click("#source");
    const closedOutside = await page.isHidden("#export");
    check(
      "a narrow screen has one row of buttons and a menu",
      narrow.exportHidden &&
        narrow.headerHeight < 60 &&
        narrow.orientation === "horizontal" &&
        narrow.outputTitle &&
        menuOpen.export &&
        menuOpen.memory &&
        menuOpen.example &&
        menuOpen.target &&
        menuOpen.targetLabel &&
        menuOpen.build &&
        menuOpen.exampleFirst &&
        menuClosed &&
        closedOutside,
      JSON.stringify({ narrow, menuOpen, menuClosed, closedOutside }),
    );
  } finally {
    await context.close();
  }
}

// Opens the page `path` from `file://` in a context of its own, and waits until `ready` holds.
async function openFile(browser, path, ready) {
  const context = await browser.newContext();
  try {
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    await page.goto(pathToFileURL(path).href);
    await page.waitForFunction(ready, null, { timeout: TIMEOUT_MS });
    return { errors, result: await page.evaluate(ready) };
  } finally {
    await context.close();
  }
}

// A server whose handler of /busy never yields: a request to it holds the Worker until the stop
// button makes the Worker again (docs/spec/playground.md 6.10)
const BUSY_SERVER =
  "program Busy;\nuses Puy.Net.HttpServer, Puy.Net.Sockets;\n\n" +
  "function Handle(const Request: THttpServerRequest): THttpServerResponse;\nvar\n  N: Int64;\nbegin\n" +
  "  if Request.Path = '/busy' then\n  begin\n    N := 0;\n    while True do\n      Inc(N);\n  end;\n" +
  "  Result := THttpServerResponse.Text('ready');\nend;\n\n" +
  "begin\n  var Server := THttpServer.Create(Handle);\n" +
  "  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 8081));\n  WriteLn('started');\n  Server.Run;\nend.\n";

// Waits until the title of the output has the button of `port` (6.10), or none when `port` is null.
async function portShown(page, port) {
  await page.waitForFunction(
    (port) => {
      const buttons = [...document.querySelectorAll("#ports button")].map((b) => b.dataset.port);
      return port === null ? buttons.length === 0 : buttons.includes(String(port));
    },
    port,
    { timeout: TIMEOUT_MS },
  );
}

// What the preview's frame shows: its URL and the text of its body (null while it loads)
async function framed(page) {
  const frame = await (await page.$("#preview")).contentFrame();
  try {
    return { url: frame.url(), text: await frame.evaluate(() => document.body?.innerText ?? null) };
  } catch {
    return { url: frame.url(), text: null };
  }
}

// Waits until the preview's frame shows a text that `test` accepts, and returns what it shows.
async function frameShows(page, test) {
  const deadline = Date.now() + TIMEOUT_MS;
  for (;;) {
    const f = await framed(page);
    if (f.text !== null && test(f.text)) {
      return f;
    }
    if (Date.now() > deadline) {
      return f;
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
}

// The server preview (docs/spec/playground.md 6.10): the example of the guestbook tells its port,
// "Open port" opens its page in the frame (the Service Worker registered then, not when the page
// opens), the form is sent and redirected back, the clock's events stream, the output keeps
// the lines of the requests without taking the preview's place, the link opens the preview in a
// tab of its own, the stop ends the server (503), a request the Worker holds is answered 503
// when the Worker is made again, the preview opens again once the Service Worker is gone, and
// the page and its preview ask for nothing outside the folder.
async function serverPreview(browser, base) {
  const context = await browser.newContext();
  const outside = [];
  context.on("request", (request) => {
    if (!request.url().startsWith(`${base}/`)) {
      outside.push(request.url());
    }
  });
  try {
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    await page.goto(`${base}/index.html`);
    await idle(page);
    await page.selectOption("#example", "web/guestbook.pas");
    await page.waitForFunction(() => document.getElementById("source").value.startsWith("program Guestbook;"), null, {
      timeout: TIMEOUT_MS,
    });
    await page.click("#run");
    await portShown(page, 8080);
    const before = await page.evaluate(async () => (await navigator.serviceWorker.getRegistrations()).length);
    const sandbox = await page.getAttribute("#preview", "sandbox");
    await page.click('#ports button[data-port="8080"]');
    const opened = await frameShows(page, (text) => text.includes("Guestbook") && text.includes("Welcome!"));
    const after = await page.evaluate(async () => (await navigator.serviceWorker.getRegistrations()).map((r) => r.scope));
    check(
      "Open port opens the server's page in the preview, with the service worker registered then",
      before === 0 &&
        JSON.stringify(after) === JSON.stringify([`${base}/preview/`]) &&
        new RegExp(`^${base}/preview/[0-9a-f-]{36}/8080/$`).test(opened.url) &&
        sandbox === "allow-scripts allow-same-origin allow-forms allow-popups allow-modals allow-downloads" &&
        (await page.$eval("#output-pane", (pane) => pane.classList.contains("previewing"))) &&
        (await page.getAttribute("#preview-tab", "aria-current")) === "true",
      JSON.stringify({ before, after, opened, sandbox }),
    );
    // The form: POST, then 303 to /, which the service worker keeps under the preview's folder
    const frame = await (await page.$("#preview")).contentFrame();
    await frame.fill('input[name="name"]', "Ada");
    await frame.fill('input[name="text"]', "Hello from the preview");
    await frame.click("button");
    const signed = await frameShows(page, (text) => text.includes("Ada: Hello from the preview"));
    check(
      "the form is sent and the redirect stays in the preview",
      signed.url === opened.url && signed.text.includes("Ada: Hello from the preview"),
      JSON.stringify(signed),
    );
    // The clock's events: a stream that the page reads as it comes
    const ticks = [];
    for (let i = 0; i < 3; i++) {
      const tick = await frameShows(page, (text) => {
        const time = /server: (\d\d:\d\d:\d\d)/.exec(text)?.[1];
        return time !== undefined && !ticks.includes(time);
      });
      ticks.push(/server: (\d\d:\d\d:\d\d)/.exec(tick.text ?? "")?.[1]);
    }
    check("the events of the server stream to the preview", ticks.every((t) => t !== undefined), JSON.stringify(ticks));
    // The output has the lines of the requests, and the preview stays in its place
    const lines = await page.textContent("#output");
    check(
      "the output keeps the server's lines without taking the preview's place",
      lines.includes("GET / -> 200") &&
        lines.includes("POST /sign -> 303") &&
        (await page.$eval("#output-pane", (pane) => pane.classList.contains("previewing"))),
      lines,
    );
    await page.click("#output-toggle");
    const outputShown = await page.$eval("#output-pane", (pane) => !pane.classList.contains("previewing") && !document.querySelector("main").classList.contains("folded"));
    await page.click("#preview-tab");
    // The preview in a tab of its own: the same server
    const href = await page.getAttribute("#preview-new-tab", "href");
    const [tab] = await Promise.all([context.waitForEvent("page"), page.click("#preview-new-tab")]);
    await tab.waitForLoadState();
    const tabText = await tab.evaluate(() => document.body.innerText);
    await tab.close();
    check(
      "the tabs switch the output and the preview, and the preview opens in a tab of its own",
      outputShown && href === opened.url && tabText.includes("Ada: Hello from the preview"),
      JSON.stringify({ outputShown, href, tabText }),
    );
    // Stop: the server ends as HandleSignals stops it (exit code 0), the button of the port goes,
    // and the preview's requests are answered 503
    await page.click("#stop");
    await page.waitForFunction(() => document.getElementById("output").dataset.exitCode !== undefined, null, {
      timeout: TIMEOUT_MS,
    });
    await idle(page);
    await portShown(page, null);
    const stoppedCode = await page.$eval("#output", (output) => output.dataset.exitCode);
    check("stop lets a server that handles signals end by itself", stoppedCode === "0", stoppedCode);
    await frame.goto(opened.url);
    const stopped = await framed(page);
    check(
      "a stopped server is answered 503",
      stopped.text?.trim() === "No server listens on port 8080: run the program first.",
      JSON.stringify(stopped),
    );
    // A message of the page (a name refused) takes the place of the preview, to be seen
    const refusedRename = await fileAction(page, "#rename", "src/main.txt");
    const refusedShown = await page.$eval("#output-pane", (pane) => !pane.classList.contains("previewing"));
    check(
      "a message of the page takes the place of the preview",
      refusedShown && refusedRename.status === "The file was not renamed.",
      JSON.stringify({ refusedShown, refusedRename }),
    );
    // A request the Worker holds when the Worker is made again is answered 503
    await page.fill("#source", BUSY_SERVER);
    await page.click("#run");
    await portShown(page, 8081);
    await page.click('#ports button[data-port="8081"]');
    await frameShows(page, (text) => text === "ready");
    const busy = frame.evaluate(async () => {
      const response = await fetch("busy");
      return `${response.status} ${(await response.text()).trim()}`;
    });
    // The handler has the request once the frame's fetch reached the Worker
    await new Promise((resolve) => setTimeout(resolve, 500));
    await page.click("#stop");
    const held = await busy;
    await idle(page);
    const restarted = await shown(page);
    check(
      "a request the Worker held is answered 503 when the Worker is made again",
      held === "503 No server listens on port 8081: run the program first." &&
        restarted.restarted &&
        restarted.exitCode === "stopped" &&
        (await page.$$("#ports button")).length === 0,
      JSON.stringify({ held, restarted }),
    );
    // The service worker gone (the site's data cleared), the preview opens again
    await page.evaluate(async () => {
      for (const registration of await navigator.serviceWorker.getRegistrations()) {
        await registration.unregister();
      }
    });
    await page.selectOption("#example", "web/guestbook.pas");
    await page.waitForFunction(() => document.getElementById("source").value.startsWith("program Guestbook;"), null, {
      timeout: TIMEOUT_MS,
    });
    await page.click("#run");
    await portShown(page, 8080);
    await page.click('#ports button[data-port="8080"]');
    const again = await frameShows(page, (text) => text.includes("Welcome!"));
    check(
      "the preview opens again once its service worker is gone",
      again.text.includes("Welcome!") && !again.text.includes("Ada"),
      JSON.stringify(again),
    );
    // A stream of the preview in a tab of its own fails once the Playground's tab is reloaded
    // (its requests end on pagehide), instead of waiting for ever
    const [other] = await Promise.all([context.waitForEvent("page"), page.click("#preview-new-tab")]);
    await other.waitForLoadState();
    const streamed = other.evaluate(async () => {
      const reader = (await fetch("clock")).body.getReader();
      await reader.read();
      try {
        for (;;) {
          if ((await reader.read()).done) {
            return "ended";
          }
        }
      } catch {
        return "failed";
      }
    });
    await new Promise((resolve) => setTimeout(resolve, 1500));
    await page.reload();
    const afterReload = await Promise.race([streamed, new Promise((resolve) => setTimeout(() => resolve("still waiting"), 10_000))]);
    await other.close();
    check("a stream of the preview fails once the Playground's tab is reloaded", afterReload === "failed", afterReload);
    await idle(page);
    check("no errors of the page with the preview", errors.length === 0, errors.join("\n"));
    check("the preview asks for nothing outside the folder", outside.length === 0, outside.join("\n"));
  } finally {
    await context.close();
  }
}

// A PNG of one pixel, for a file of web/ that is not text
const PIXEL = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");

// The page of web/ of the Web app preview: it runs the program with the glue next to it, calls
// its function and shows the answer, with a style sheet and an image by relative URLs
const APP_PAGE =
  '<!DOCTYPE html>\n<html>\n<head>\n<link rel="stylesheet" href="style.css">\n</head>\n<body>\n' +
  '<p id="out">waiting</p>\n<img id="logo" src="img/logo.png">\n<script type="module">\n' +
  'import { start } from "./puy.js";\n' +
  'const run = start({ wasm: new URL("main.wasm", import.meta.url), payload: new URL("main.puyc", import.meta.url) });\n' +
  'document.getElementById("out").textContent = await run.call("greet", "web");\n</script>\n</body>\n</html>\n';
const appProgram = (greeting) =>
  "program Main;\nuses Puy.Browser, System.JSON;\nbegin\n  TBrowser.Expose('greet',\n" +
  "    function(const Args: TJSONArray): TJSONValue\n    begin\n" +
  `      Result := TJSONString.Create('${greeting}, ' + Args[0].Value);\n    end);\n  TBrowser.Run;\nend.\n`;

// Clicks "Open page" and waits for its end: the status line and what the frame shows once `test`
// accepts its text.
async function openPage(page, test) {
  await page.evaluate(() => {
    document.getElementById("status").textContent = "";
  });
  await page.click("#open-page");
  await page.waitForFunction(() => /^(Opened|The )/.test(document.getElementById("status").textContent), null, { timeout: TIMEOUT_MS });
  await idle(page);
  return { status: await page.textContent("#status"), ...(await frameShows(page, test)) };
}

// The Web app preview (docs/spec/playground.md 6.11): the files of web/ are added (a text file
// with "+ Web", an image chosen on the device), renamed and refused by the rule of the names;
// "Open page" shows only with web/, compiles the program and opens the page of web/ in the
// frame, which calls the program and reads its style sheet and image by relative URLs; the
// source changed and the page opened again shows the change; the page of the template gets the
// memory limit; the zip has web/ and dist/ (no standalone.html) and imports back; the page of
// web-standalone leaves web/ out; nothing is asked for outside the folder.
async function webAppPreview(browser, base, work) {
  const context = await browser.newContext({ acceptDownloads: true });
  const outside = [];
  context.on("request", (request) => {
    if (!request.url().startsWith(`${base}/`)) {
      outside.push(request.url());
    }
  });
  try {
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    await page.goto(`${base}/index.html`);
    await idle(page);
    await openExample(page, "hello.pas", 1);
    const hiddenBefore = await page.isHidden("#open-page");
    // "+ Web" offers index.html first
    let offered = null;
    page.once("dialog", (dialog) => {
      offered = dialog.defaultValue();
      dialog.accept(offered);
    });
    await page.click("#add-web");
    await page.fill("#source", APP_PAGE);
    const css = await fileAction(page, "#add-web", "style.css");
    await page.fill("#source", "#out { color: rgb(0, 128, 0); }\n");
    await page.setInputFiles("#upload-file", { name: "logo.png", mimeType: "image/png", buffer: PIXEL });
    await page.waitForFunction(() => document.getElementById("status").textContent === "Added web/logo.png.", null, { timeout: TIMEOUT_MS });
    const image = await page.evaluate(() => {
      const field = document.getElementById("source");
      return [field.value, field.readOnly, field.placeholder];
    });
    const renamed = await fileAction(page, "#rename", "web/img/logo.png");
    const t = await tree(page);
    check(
      "the files of web/ are added, an image from the device, and renamed",
      hiddenBefore &&
        offered === "index.html" &&
        css.status === "Added web/style.css." &&
        JSON.stringify(image) === `["",true,"web/logo.png is not UTF-8 text (${PIXEL.length} bytes): it is not shown."]` &&
        renamed.status === "Renamed web/logo.png to web/img/logo.png." &&
        JSON.stringify(t.web) === '["web/img/logo.png","web/index.html","web/style.css"]' &&
        !(await page.isHidden("#open-page")),
      JSON.stringify({ hiddenBefore, offered, css, image, renamed, t }),
    );
    // Names that break the rule are refused, and an upload of a name taken adds nothing
    const refused = await fileAction(page, "#add-web", "a/../b.html");
    await page.setInputFiles("#upload-file", [
      { name: "new.txt", mimeType: "text/plain", buffer: Buffer.from("x") },
      { name: "Style.css", mimeType: "text/css", buffer: Buffer.from("x") },
    ]);
    await page.waitForFunction(() => document.getElementById("status").textContent === "The files were not added.", null, { timeout: TIMEOUT_MS });
    const refusedUpload = await page.textContent("#output");
    check(
      "the names of web/ follow the rule of the names",
      refused.status === "The file was not added." &&
        refused.output === '"web/a/../b.html" has an empty, "." or ".." part.\n' &&
        refusedUpload === '"web/Style.css" has the same name as "web/style.css".\n' &&
        JSON.stringify((await tree(page)).web) === '["web/img/logo.png","web/index.html","web/style.css"]',
      JSON.stringify({ refused, refusedUpload }),
    );
    // Open page: the page of web/ calls the program, with its style sheet and image
    await choose(page, "src/main.pas");
    await page.fill("#source", appProgram("Hello"));
    const opened = await openPage(page, (text) => text.includes("Hello, web"));
    const frame = await (await page.$("#preview")).contentFrame();
    const look = await frame.evaluate(() => [getComputedStyle(document.getElementById("out")).color, document.getElementById("logo").naturalWidth]);
    check(
      "Open page opens the page of web/, which calls the program and reads its files by relative URLs",
      opened.status === "Opened the page." &&
        new RegExp(`^${base}/preview/[0-9a-f-]{36}/app/$`).test(opened.url) &&
        opened.text.includes("Hello, web") &&
        JSON.stringify(look) === '["rgb(0, 128, 0)",1]' &&
        (await page.$eval("#output-pane", (pane) => pane.classList.contains("previewing"))),
      JSON.stringify({ opened, look }),
    );
    // The source changed: the page opened again has the change
    await page.fill("#source", appProgram("Hi"));
    const again = await openPage(page, (text) => text.includes("Hi, web"));
    const missing = await frame.evaluate(async () => (await fetch("nothing.js")).status);
    check("the page opened again has the source changed", again.text.includes("Hi, web") && missing === 404, JSON.stringify({ again, missing }));
    // A program that does not compile opens nothing
    await page.fill("#source", "program Main;\nbegin\n  X := 1;\nend.\n");
    const broken = await openPage(page, () => true);
    check(
      "a program that does not compile does not open the page",
      broken.status === "The program does not compile: the page was not opened." && (await page.textContent("#output")).includes("E0700"),
      JSON.stringify(broken),
    );
    // Without web/index.html: the template's page, which gets the memory limit of the page and
    // the limit of the child processes
    await choose(page, "web/index.html");
    await fileAction(page, "#delete", true);
    await choose(page, "src/main.pas");
    await page.fill("#source", "program Main;\nbegin\n  WriteLn('from the template');\nend.\n");
    const template = await openPage(page, (text) => text.includes("from the template"));
    const options = await frame.evaluate(() => document.getElementById("puy-options").textContent);
    check(
      "the template's page gets the memory limit of the page and the limit of the children",
      template.text.includes("from the template") && options === '{"memoryLimit":268435456,"process":{"limit":4}}',
      JSON.stringify({ template, options }),
    );
    // The zip: web/ after the data and dist/ without standalone.html; it imports back
    const exported = join(work, "webapp.zip");
    const [download] = await Promise.all([page.waitForEvent("download", { timeout: TIMEOUT_MS }), clickInMenu(page, "#export")]);
    await download.saveAs(exported);
    await idle(page);
    const names = zipNames(exported);
    const said = await page.textContent("#output");
    check(
      "a project with web/ is exported with its pages and without dist/standalone.html",
      names.join(" ") ===
        "playground.json puy.toml src/main.pas web/img/logo.png web/style.css dist/web/main/main.wasm dist/web/main/main.puyc dist/web/main/puy.js dist/web/main/index.html dist/web/main/puy-stub.wasm dist/web/main/img/logo.png dist/web/main/style.css" &&
        said.includes("The zip has no dist/standalone.html: one page that opens from file:// cannot read the files of web/."),
      `${names.join(" ")}\n${said}`,
    );
    await openExample(page, "hello.pas", 1);
    const hiddenHello = await page.isHidden("#open-page");
    const back = await importZip(page, exported);
    await choose(page, "web/img/logo.png");
    const readOnly = await page.evaluate(() => document.getElementById("source").readOnly);
    check(
      "the zip with web/ imports back",
      hiddenHello &&
        back.status === "Imported playground." &&
        JSON.stringify(back.web) === '["web/img/logo.png","web/style.css"]' &&
        back.output.includes("Imported the project playground (1 source, 0 data files, 2 files of web/).") &&
        !back.output.includes("other file") &&
        readOnly,
      JSON.stringify({ hiddenHello, back, readOnly }),
    );
    // The page of web-standalone leaves web/ out, and says so
    await page.selectOption("#target", "web-standalone");
    const [standalone] = await Promise.all([page.waitForEvent("download", { timeout: TIMEOUT_MS }), page.click("#build")]);
    await idle(page);
    const built = await page.textContent("#output");
    check(
      "web-standalone leaves web/ out and says so",
      standalone.suggestedFilename() === "main.html" &&
        built.includes("The files of web/ are not in it: one page cannot read other files. Build web for the page of web/."),
      built,
    );
    check("no errors of the page with the Web app preview", errors.length === 0, errors.join("\n"));
    check("the Web app preview asks for nothing outside the folder", outside.length === 0, outside.join("\n"));
  } finally {
    await context.close();
  }
}

// The examples of a package's folder (docs/spec/playground.md 6.2): the project of examples/todo
// has its program as the entry and its two units in the tree, and runs as `puy run` runs it in its
// folder; the Web app of examples/web/text_stats has its page of web/, which "Open page" opens in
// the preview, and the page counts the text typed in it by calling the program; the page and the
// preview ask for nothing outside the folder.
async function folderExamples(browser, base) {
  const context = await browser.newContext();
  const outside = [];
  context.on("request", (request) => {
    if (!request.url().startsWith(`${base}/`)) {
      outside.push(request.url());
    }
  });
  try {
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    await page.goto(`${base}/index.html`);
    await idle(page);
    // The project of units: the tree and the run
    await openExample(page, "todo/", 3);
    const todo = await tree(page);
    const source = await page.inputValue("#source");
    const r = await run(page);
    const todoDir = fileURLToPath(new URL("../../../examples/todo/", import.meta.url));
    const expected = execFileSync(resolve(puy), ["run", "main.pas"], { cwd: todoDir, encoding: "utf8" });
    check(
      "the example of units has its files in the tree and runs as puy run runs it",
      JSON.stringify(todo.files) === '["src/Todo/Items.pas","src/Todo/Report.pas","src/main.pas"]' &&
        todo.file === "src/main.pas" &&
        todo.entry === "src/main.pas" &&
        source === readFileSync(join(todoDir, "main.pas"), "utf8") &&
        r.exitCode === "0" &&
        r.text.stdout === expected &&
        !r.text.stderr,
      JSON.stringify({ todo, r, expected }),
    );
    // The Web app: its page of web/, opened with "Open page", calls the program
    await openExample(page, "web/text_stats/", 4);
    const app = await tree(page);
    const opened = await openPage(page, (text) => text.includes("Counted by Pascal."));
    const frame = await (await page.$("#preview")).contentFrame();
    const counts = () =>
      frame.evaluate(() =>
        [..."characters words lines top".split(" ")].map((id) => document.getElementById(id).innerText.trim().split("\n").join(", ")),
      );
    const first = await counts();
    await frame.fill("#text", "a b a\nc");
    await frame.waitForFunction(() => document.getElementById("words").textContent === "4", null, { timeout: TIMEOUT_MS });
    const typed = await counts();
    check(
      "the example of a Web app opens its page, which counts the text typed by calling the program",
      JSON.stringify(app.files) === '["src/main.pas"]' &&
        JSON.stringify(app.web) === '["web/app.js","web/index.html","web/style.css"]' &&
        app.entry === "src/main.pas" &&
        !(await page.isHidden("#open-page")) &&
        opened.status === "Opened the page." &&
        new RegExp(`^${base}/preview/[0-9a-f-]{36}/app/$`).test(opened.url) &&
        JSON.stringify(first) === '["83","17","2","the (4), fox (2), dog (2), quick (1), brown (1)"]' &&
        JSON.stringify(typed) === '["7","4","2","a (2), b (1), c (1)"]',
      JSON.stringify({ app, opened, first, typed }),
    );
    check("no errors of the page with the examples of folders", errors.length === 0, errors.join("\n"));
    check("the examples of folders ask for nothing outside the folder", outside.length === 0, outside.join("\n"));
  } finally {
    await context.close();
  }
}

// A program with a tree of processes: a child, which computes until it is ended, and a grandchild,
// which waits. `root` is what the first process does next.
const processTree = (root) => `program Tree;
uses Puy.Process, System.IOUtils, System.SysUtils;

procedure Compute;
begin
  var N: Int64 := 0;
  while True do
    Inc(N);
end;

function Start(const Name: string): TChildProcess;
begin
  Result := TCommand.CreateSelf.Args([Name, 'two words']).Spawn;
end;

begin
  if ParamStr(1) = 'child' then
  begin
    var Grandchild := Start('grandchild');
    WriteLn('the grandchild: ', Grandchild.Wait.ToString);
    Compute;
  end;
  if ParamStr(1) = 'grandchild' then
  begin
    WriteLn(TFile.ReadAllText('src/main.pas').Substring(0, 12), ' started');
    Sleep(60000);
  end;
  var Child := Start('child');
${root}
end.
`;

// Waits until `count` processes are listed, all running (0: until the list is gone), and answers the rows: the
// text of each cell but the time, and how deep it is in the tree.
async function processesShown(page, count) {
  await page.waitForFunction(
    (n) => {
      const rows = [...document.querySelectorAll("#process-rows tr")];
      return (
        rows.length === n &&
        rows.every((row) => row.cells[2].textContent === "running") &&
        document.getElementById("processes").hidden === (n === 0)
      );
    },
    count,
    { timeout: TIMEOUT_MS },
  );
  return page.$$eval("#process-rows tr", (rows) =>
    rows.map((row) => {
      const [pid, parent, state, , args] = [...row.cells].map((c) => c.textContent);
      return [row.querySelector("label").style.paddingLeft, pid, parent, state, args].join("|");
    }),
  );
}

// Waits until the page has `count` Workers, those that a Worker started among them, and answers
// whether it came to that: the Worker of the page and one for each child process.
async function workersLeft(page, count) {
  for (let i = 0; i < 50 && page.workers().length !== count; i++) {
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  return page.workers().length === count;
}

// The child processes on the page (docs/spec/playground.md 6.12).
async function childProcesses(browser, base) {
  const context = await browser.newContext();
  try {
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    await page.goto(`${base}/index.html`);
    await idle(page);
    const start = async (root) => {
      await page.fill("#source", processTree(root));
      await page.click("#run");
      await page.waitForFunction(() => document.getElementById("output").textContent.includes("program Tree started"), null, {
        timeout: TIMEOUT_MS,
      });
      const rows = await processesShown(page, 3);
      check("each child process is a Worker", await workersLeft(page, 3), String(page.workers().length));
      return rows;
    };
    const over = async () => {
      await page.waitForFunction(() => document.getElementById("output").dataset.exitCode !== undefined, null, { timeout: TIMEOUT_MS });
      await idle(page);
      const rows = await processesShown(page, 0);
      return { ...(await shown(page)), rows, alone: await workersLeft(page, 1) };
    };
    const signal = async (pid, button) => {
      await page.click(`#process-rows tr[data-pid="${pid}"]`);
      await page.click(button);
    };

    // What the program writes comes some time after the list changed
    const said = (text) =>
      page.waitForFunction((t) => document.getElementById("output").textContent.includes(t), text, { timeout: TIMEOUT_MS });

    // The examples: the most rows the list had while they ran. A worker of the server may be stopped
    // before it watches the signals: the supervisor writes what it says then, after its name
    for (const [example, most, expected] of [
      ["web/share_work.pas", 5, /^primes below 2000000: 148933\nalone: \d+ ms\nprimes below 2000000: 148933\nwith 4 children: \d+ ms\n$/],
      ["prefork_server.pas", 3, /request 4: 200 hello from worker [12]\nworker-1: (exit code 0|signal SIGTERM)\nworker-2: (exit code 0|signal SIGTERM)\n$/],
    ]) {
      await openExample(page, example, 1);
      await page.evaluate(() => {
        window.mostRows = 0;
        const rows = document.getElementById("process-rows");
        window.rowsSeen = new MutationObserver(() => (window.mostRows = Math.max(window.mostRows, rows.children.length)));
        window.rowsSeen.observe(rows, { childList: true });
      });
      const r = await run(page);
      const seen = await page.evaluate(() => (window.rowsSeen.disconnect(), window.mostRows));
      check(
        `the example ${example} runs with child processes, listed while they run`,
        r.exitCode === "0" && expected.test(r.text.stdout) && !(r.text.stderr ?? "").replace(/^worker-\d +\| .*\n/gm, "") && seen === most && (await page.isHidden("#processes")),
        JSON.stringify({ ...r, source: "", seen }),
      );
    }

    // The list, and the signals to the one chosen
    const rows = await start("  WriteLn('the child: ', Child.Wait.ToString);\n  Sleep(60000);");
    const unchosen = await page.isDisabled("#kill");
    check(
      "the processes are listed as a tree while the program has children",
      JSON.stringify(rows) ===
        JSON.stringify(["0rem|2||running|(the program)", '1rem|3|2|running|child "two words"', '2rem|4|3|running|grandchild "two words"']) &&
        unchosen &&
        /^\d+\.\d s$/.test(await page.textContent('#process-rows tr[data-pid="4"] td:nth-child(4)')),
      JSON.stringify({ rows, unchosen }),
    );
    await signal(4, "#terminate");
    const left = await processesShown(page, 2);
    await said("the grandchild: signal SIGTERM\n");
    await signal(3, "#kill");
    await processesShown(page, 0);
    await said("the child: signal SIGKILL\n");
    const signaled = await shown(page);
    await page.click("#stop");
    const interrupted = await over();
    check(
      "SIGTERM and SIGKILL end the process chosen, and the list goes with the last child",
      left.length === 2 &&
        signaled.exitCode === null &&
        signaled.text.stdout.includes("the grandchild: signal SIGTERM\n") &&
        signaled.text.stdout.includes("the child: signal SIGKILL\n") &&
        interrupted.exitCode === "130" &&
        interrupted.alone,
      JSON.stringify({ left, signaled, interrupted }),
    );
    // A signal to the program itself ends it all
    await start("  Child.Wait;");
    await signal(2, "#kill");
    const killed = await over();
    check("SIGKILL to the program ends its children too", killed.exitCode === "137" && killed.alone, JSON.stringify(killed));
    // Stop: a program that waits, and one that must lose its Worker
    await start("  Child.Wait;");
    await page.click("#stop");
    const stopped = await over();
    check(
      "stop ends the children with the program",
      stopped.exitCode === "130" && !stopped.restarted && stopped.alone,
      JSON.stringify(stopped),
    );
    await start("  Compute;");
    await page.click("#stop");
    const restarted = await over();
    check(
      "no child or grandchild is left when the Worker is made again",
      restarted.exitCode === "stopped" && restarted.restarted && restarted.alone,
      JSON.stringify(restarted),
    );
    // The limit, in a run and in the template's page of the Web app preview, whose children are not
    // listed
    const many =
      "program Many;\nuses Puy.Process, System.SysUtils;\nbegin\n  if ParamStr(1) <> '' then\n  begin\n    Sleep(60000);\n    Exit;\n  end;\n" +
      "  for var I := 1 to 5 do\n    try\n      WriteLn('started ', TCommand.CreateSelf.Arg('child').Spawn.Pid);\n" +
      "    except\n      on E: EInOutError do\n        WriteLn(E.Message);\n    end;\nend.\n";
    const limited = "started 3\nstarted 4\nstarted 5\nstarted 6\ncannot start `puy:self`: the limit of 4 processes is reached\n";
    const few = await run(page, many);
    check("a program has at most 4 children", few.exitCode === "0" && few.text.stdout === limited, JSON.stringify(few));
    await fileAction(page, "#add-web", "note.txt");
    await choose(page, "src/main.pas");
    const template = await openPage(page, (text) => text.includes("the limit of"));
    check(
      "a program in the template's page has at most 4 children",
      template.text === limited && (await page.isHidden("#processes")),
      JSON.stringify(template),
    );
    check("no errors of the page with child processes", errors.length === 0, errors.join("\n"));
  } finally {
    await context.close();
  }
}

// The targets the Build offers on the page served (docs/spec/playground.md 10.1)
const TARGETS = ["web-standalone", "web", "linux-x64", "linux-arm64", "macos-x64", "macos-arm64", "windows-x64", "windows-arm64"];

// Builds the program (with `source` in the field, if given) for `target` and waits for the end:
// what the page shows, the status lines it showed meanwhile, the download (null when nothing was
// built), the link to the notices, the paths the server was asked for meanwhile and the caches of
// the runtimes after.
async function buildFor(page, target, source) {
  if (source !== undefined) {
    await page.fill("#source", source);
  }
  await page.selectOption("#target", target);
  await page.evaluate(() => {
    window.statuses = [];
    window.statusObserver ??= new MutationObserver(() => window.statuses.push(document.getElementById("status").textContent));
    window.statusObserver.observe(document.getElementById("status"), { childList: true, characterData: true, subtree: true });
  });
  const from = server.requested.length;
  const downloads = [];
  const onDownload = (d) => downloads.push(d);
  page.on("download", onDownload);
  try {
    await page.click("#build");
    await page.waitForFunction(() => /^(Built |The program)/.test(document.getElementById("status").textContent), null, {
      timeout: TIMEOUT_MS,
    });
    await idle(page);
    const r = await shown(page);
    let download = null;
    if (r.status.startsWith("Built ")) {
      download = downloads[0] ?? (await page.waitForEvent("download", { timeout: TIMEOUT_MS }));
    }
    return {
      ...r,
      statuses: await page.evaluate(() => window.statuses),
      download,
      // Every download started, which must be none when nothing was built
      downloads: downloads.length,
      notices: await page.$eval("#output a", (a) => a.href).catch(() => null),
      requested: server.requested.slice(from),
      caches: await page.evaluate(async () => (await caches.keys()).filter((name) => name.startsWith("puy-runtimes-"))),
      // The URLs kept in the caches of the runtimes
      cached: await page.evaluate(async () => {
        const urls = [];
        for (const name of (await caches.keys()).filter((n) => n.startsWith("puy-runtimes-"))) {
          urls.push(...(await (await caches.open(name)).keys()).map((request) => request.url));
        }
        return urls.sort();
      }),
    };
  } finally {
    page.off("download", onDownload);
  }
}

// The Build on the page served (docs/spec/playground.md 10.1, docs/design/wasm.md 5.11.6): the
// targets offered, nothing fetched to open the page or for a program that does not compile, a
// manifest of another version or set of extensions refused, a runtime whose SHA-256 is not the
// manifest's not kept, the executable of linux-x64 downloaded and run, the runtime fetched once
// (the bytes fetched shown) and kept in the cache of the version, the caches of other versions
// deleted, the runtimes cleared, and the zip of web extracted and opened over HTTP.
async function builds(browser) {
  const version = readFileSync(join(root, "puy.js"), "utf8").match(/export const VERSION = "([^"]+)"/)?.[1];
  const context = await browser.newContext({ acceptDownloads: true });
  try {
    const opened = server.requested.length;
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    await page.goto(`${base}/index.html`);
    await idle(page);
    await page.waitForFunction(() => document.getElementById("source").value !== "", null, { timeout: TIMEOUT_MS });
    const targets = await page.$$eval("#target option", (options) => options.map((o) => o.value));
    const chosen = await page.inputValue("#target");
    check(
      "the Build offers web-standalone (the default), web and the six targets, and opening the page fetches no runtime",
      JSON.stringify(targets) === JSON.stringify(TARGETS) &&
        chosen === "web-standalone" &&
        !server.requested.slice(opened).some((path) => path.startsWith("/runtime/")) &&
        !(await page.$eval("#clear-runtimes", (button) => button.hidden)),
      JSON.stringify({ targets, chosen, requested: server.requested.slice(opened) }),
    );
    {
      const r = await buildFor(page, "linux-x64", "program Broken;\nbegin\n  Missing;\nend.\n");
      check(
        "a program that does not compile shows its diagnostics, and nothing is fetched or built",
        r.status === "The program does not compile: nothing was built." &&
          /error\[E\d+\]/.test(r.text["diagnostic error"] ?? "") &&
          r.downloads === 0 &&
          !r.requested.some((path) => path.startsWith("/runtime/")),
        JSON.stringify({ ...r, download: null }),
      );
    }
    // A manifest of another version or set of extensions is refused, and nothing is built
    for (const [what, change] of [
      ["version", (m) => ({ ...m, version: "0.0.1" })],
      ["set of extensions", (m) => ({ ...m, fingerprint: "0000000000000000" })],
    ]) {
      server.replaced.set("/runtime/runtimes.json", (bytes) => Buffer.from(JSON.stringify(change(JSON.parse(bytes)))));
      const r = await buildFor(page, "linux-x64", HELLO);
      server.replaced.delete("/runtime/runtimes.json");
      check(
        `a manifest of another ${what} is refused`,
        r.status === "The program was not built." &&
          /the runtimes of the site are of Puy [^\n]+, not of this Playground's Puy [^\n]+: reload the page/.test(r.text.stderr ?? "") &&
          r.downloads === 0 &&
          !r.requested.some((path) => path.startsWith("/runtime/linux-x64/")),
        JSON.stringify({ ...r, download: null }),
      );
    }
    // A runtime that is not what the manifest says (one byte changed) is not kept
    {
      const path = "/runtime/linux-x64/puy-runtime.zst";
      server.replaced.set(path, (bytes) => {
        const broken = Buffer.from(bytes);
        broken[broken.length - 1] ^= 0xff;
        return broken;
      });
      const r = await buildFor(page, "linux-x64");
      server.replaced.delete(path);
      const kept = r.cached.includes(`${base}${path}`);
      check(
        "a runtime whose SHA-256 is not the manifest's is not kept",
        r.status === "The program was not built." &&
          (r.text.stderr ?? "").includes("runtime/linux-x64/puy-runtime.zst is not what runtime/runtimes.json says") &&
          r.downloads === 0 &&
          !kept,
        JSON.stringify({ ...r, download: null, kept }),
      );
    }
    // A puy-stub that does not unpack to what the manifest says (its unpacked SHA-256 changed) is
    // refused
    {
      server.replaced.set("/runtime/runtimes.json", (bytes) => {
        const manifest = JSON.parse(bytes);
        manifest.targets["linux-x64"].stub.unpackedSha256 = "0".repeat(64);
        return Buffer.from(JSON.stringify(manifest));
      });
      const r = await buildFor(page, "linux-x64");
      server.replaced.delete("/runtime/runtimes.json");
      // The files were kept (they are what the manifest says): the next Build is the first again
      await page.evaluate(async (name) => caches.delete(name), `puy-runtimes-${version}`);
      check(
        "a puy-stub that does not unpack to what the manifest says is refused",
        r.status === "The program was not built." &&
          (r.text.stderr ?? "").includes("runtime/linux-x64/puy-stub.zst does not unpack to what runtime/runtimes.json says") &&
          r.downloads === 0,
        JSON.stringify({ ...r, download: null }),
      );
    }
    // The executable of linux-x64, downloaded and run
    {
      const r = await buildFor(page, "linux-x64");
      const file = join(work, "built-linux-x64");
      let output = "";
      if (r.download !== null) {
        await r.download.saveAs(file);
        chmodSync(file, 0o755);
        try {
          output = execFileSync(file, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
        } catch (e) {
          output = `${e.message}\n${e.stdout}${e.stderr}`;
        }
      }
      const fetched = r.statuses.filter((text) => text.startsWith("Fetching"));
      check(
        "the Build of linux-x64 downloads an executable that runs",
        r.download?.suggestedFilename() === "main" && r.status === "Built main." && output === "Hello again\n",
        JSON.stringify({ ...r, download: r.download?.suggestedFilename(), output }),
      );
      check(
        "the Build says how to run it and links to the notices of its runtime",
        /^Built main for linux-x64 \(\d+\.\d MB\)\.\n$/.test(r.text.status ?? "") &&
          (r.text.note ?? "").includes("chmod +x main\n  ./main\n") &&
          r.notices === `${base}/runtime/linux-x64/THIRD-PARTY-NOTICES`,
        JSON.stringify({ text: r.text, notices: r.notices }),
      );
      check(
        "the first Build of linux-x64 fetches its runtime and shows the bytes fetched",
        fetched.length > 0 &&
          fetched.every((text) => /^Fetching the runtime of linux-x64… \d+\.\d MB of \d+\.\d MB$/.test(text)) &&
          r.requested.filter((path) => path === "/runtime/linux-x64/puy-runtime.zst").length === 1 &&
          r.requested.filter((path) => path === "/runtime/linux-x64/puy-stub.zst").length === 1 &&
          !r.requested.includes("/runtime/web/puy-runtime.wasm") &&
          JSON.stringify(r.caches) === JSON.stringify([`puy-runtimes-${version}`]) &&
          JSON.stringify(r.cached) ===
            JSON.stringify([`${base}/runtime/linux-x64/puy-runtime.zst`, `${base}/runtime/linux-x64/puy-stub.zst`]),
        JSON.stringify({ fetched, requested: r.requested, caches: r.caches, cached: r.cached }),
      );
    }
    {
      const r = await buildFor(page, "linux-x64");
      check(
        "the second Build of linux-x64 takes its runtime from the cache",
        r.status === "Built main." &&
          !r.requested.some((path) => path.startsWith("/runtime/")) &&
          !r.statuses.some((text) => text.startsWith("Fetching")),
        JSON.stringify({ ...r, download: null }),
      );
    }
    {
      await page.evaluate(async () => (await caches.open("puy-runtimes-0.0.1")).put("/old", new Response("old")));
      const r = await buildFor(page, "linux-x64");
      check(
        "a Build deletes the caches of the runtimes of other versions",
        r.status === "Built main." && JSON.stringify(r.caches) === JSON.stringify([`puy-runtimes-${version}`]),
        JSON.stringify(r.caches),
      );
    }
    {
      await clickInMenu(page, "#clear-runtimes");
      await page.waitForFunction(() => /runtimes/.test(document.getElementById("status").textContent), null, { timeout: TIMEOUT_MS });
      await idle(page);
      const status = await page.textContent("#status");
      const left = await page.evaluate(async () => (await caches.keys()).filter((name) => name.startsWith("puy-runtimes-")));
      const r = await buildFor(page, "linux-x64");
      check(
        "Clear runtimes deletes the runtimes fetched, and the next Build fetches them again",
        status === "Cleared the runtimes fetched." &&
          left.length === 0 &&
          r.status === "Built main." &&
          r.requested.includes("/runtime/linux-x64/puy-runtime.zst"),
        JSON.stringify({ status, left, requested: r.requested }),
      );
    }
    // The page of web-standalone, opened from file://
    {
      const r = await buildFor(page, "web-standalone");
      let opened = null;
      if (r.download !== null) {
        const html = join(work, "built-standalone", "main.html");
        await r.download.saveAs(html);
        opened = await openFile(browser, html, () => {
          const out = document.getElementById("output");
          return out.dataset.exitCode === undefined ? null : [out.dataset.exitCode, out.textContent];
        });
      }
      check(
        "the Build of web-standalone downloads one page that runs from file://",
        r.download?.suggestedFilename() === "main.html" &&
          r.status === "Built main.html." &&
          (r.text.note ?? "").includes("it runs from file:// without a server") &&
          r.notices === `${base}/runtime/web/THIRD-PARTY-NOTICES` &&
          !r.requested.some((path) => path.startsWith("/runtime/linux-x64/")) &&
          JSON.stringify(opened?.result) === '["0","Hello again\\n"]' &&
          opened.errors.length === 0,
        JSON.stringify({ ...r, download: r.download?.suggestedFilename(), opened }),
      );
    }
    // The zip of web, extracted and opened over HTTP
    {
      const r = await buildFor(page, "web");
      const zip = join(work, "built-web.zip");
      let names = [];
      let opened = null;
      if (r.download !== null) {
        await r.download.saveAs(zip);
        names = zipNames(zip);
        const dir = join(work, "built-web");
        execFileSync("python3", ["-m", "zipfile", "-e", zip, dir]);
        const site = await serve(join(dir, "main"));
        try {
          const other = await context.newPage();
          await other.goto(`http://127.0.0.1:${site.address().port}/index.html`);
          await other.waitForFunction(() => document.getElementById("output").dataset.exitCode !== undefined, null, {
            timeout: TIMEOUT_MS,
          });
          opened = await other.evaluate(() => [document.getElementById("output").dataset.exitCode, document.getElementById("output").textContent]);
          await other.close();
        } finally {
          site.close();
        }
      }
      check(
        "the Build of web downloads the folder in a zip",
        r.download?.suggestedFilename() === "main-web.zip" &&
          r.status === "Built main-web.zip." &&
          names.join(" ") === "main/main.wasm main/main.puyc main/puy.js main/index.html main/puy-stub.wasm" &&
          (r.text.note ?? "").includes("python3 -m http.server") &&
          r.notices === `${base}/runtime/web/THIRD-PARTY-NOTICES`,
        JSON.stringify({ ...r, download: r.download?.suggestedFilename(), names }),
      );
      check("the zip of web extracted runs over HTTP", JSON.stringify(opened) === '["0","Hello again\\n"]', JSON.stringify(opened));
    }
    check("no errors of the page while building", errors.length === 0, errors.join("\n"));
  } finally {
    await context.close();
  }
}

// The magic number of a frame of Zstandard
const ZSTD_MAGIC = "28b52ffd";

// The runtimes of the folder (docs/spec/playground.md 9.1): the files of `runtime/web/` (the
// runtime compressed with Zstandard), and `runtime/runtimes.json` of the glue's version, whose
// targets have the files it describes (compressed and unpacked).
function siteRuntimes() {
  const runtime = join(root, "runtime");
  const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
  const magic = (bytes) => Buffer.from(bytes.subarray(0, 4)).toString("hex");
  const version = readFileSync(join(root, "puy.js"), "utf8").match(/export const VERSION = "([^"]+)"/)?.[1];
  const manifest = JSON.parse(readFileSync(join(runtime, "runtimes.json"), "utf8"));
  check(
    "runtimes.json is of the glue's version",
    manifest.format === 1 && manifest.version === version && /^[0-9a-f]{16}$/.test(manifest.fingerprint),
    JSON.stringify({ format: manifest.format, version: manifest.version, glue: version, fingerprint: manifest.fingerprint }),
  );
  const web = readdirSync(join(runtime, "web")).sort();
  const wasm = readFileSync(join(runtime, "web", "puy-runtime.wasm"));
  check(
    "runtime/web/ has the browser runtime compressed, its unpacker, glue, templates and notices",
    JSON.stringify(web) === '["THIRD-PARTY-NOTICES","index.html","puy-runtime.wasm","puy-stub.wasm","puy.js","standalone.html"]' &&
      magic(wasm) === ZSTD_MAGIC &&
      readFileSync(join(runtime, "web", "puy.js"), "utf8") === readFileSync(join(root, "puy.js"), "utf8"),
    `${web.join(" ")} ${magic(wasm)}`,
  );
  const targets = Object.keys(manifest.targets);
  const folders = readdirSync(runtime)
    .filter((name) => name !== "web" && name !== "runtimes.json")
    .sort();
  check(
    "runtime/ has a folder of each target of runtimes.json",
    targets.length > 0 && JSON.stringify(folders) === JSON.stringify([...targets].sort()),
    `${folders.join(" ")} / ${targets.join(" ")}`,
  );
  for (const target of targets) {
    for (const [kind, name] of [["runtime", "puy-runtime.zst"], ["stub", "puy-stub.zst"]]) {
      const entry = manifest.targets[target][kind];
      const file = readFileSync(join(runtime, target, name));
      const unpacked = zstdDecompressSync(file);
      check(
        `runtimes.json describes ${target}/${name}`,
        entry.path === `${target}/${name}` &&
          entry.length === file.length &&
          entry.sha256 === sha256(file) &&
          magic(file) === ZSTD_MAGIC &&
          entry.unpackedLength === unpacked.length &&
          entry.unpackedSha256 === sha256(unpacked),
        JSON.stringify({ entry, length: file.length, unpacked: unpacked.length }),
      );
    }
    check(
      `runtime/${target}/ has THIRD-PARTY-NOTICES`,
      JSON.stringify(readdirSync(join(runtime, target)).sort()) === '["THIRD-PARTY-NOTICES","puy-runtime.zst","puy-stub.zst"]',
      readdirSync(join(runtime, target)).join(" "),
    );
  }
}

// The Playground's zip in the folder (docs/spec/playground.md 9.1): its files, and its
// `playground.html` from file://, which runs the examples (SQLite included), makes the Worker
// again after stop and exports a zip with `web/`, asking for nothing but what the page holds.
async function playgroundZip(browser) {
  const zips = readdirSync(root).filter((name) => /^puy-playground-.*\.zip$/.test(name));
  check("the folder has one Playground's zip", zips.length === 1, zips.join(" "));
  if (zips.length !== 1) {
    return;
  }
  const top = zips[0].slice(0, -".zip".length);
  const names = new Set(zipNames(join(root, zips[0])));
  const expected = ["README.txt", "playground.html", "index.html", "app.js", "highlight.js", "worker.js", "playground.js", "puy.js", "puy_playground.wasm", "examples/hello.pas", "runtime/web/puy-runtime.wasm", "runtime/web/puy-stub.wasm", "runtime/web/standalone.html"];
  check(
    "the Playground's zip has the site and playground.html, and of runtime/ only web/",
    expected.every((name) => names.has(`${top}/${name}`)) &&
      [...names].every(
        (name) => name.startsWith(`${top}/`) && (!name.startsWith(`${top}/runtime/`) || name.startsWith(`${top}/runtime/web/`)),
      ),
    [...names].join(" "),
  );
  const dir = join(work, "playground-zip");
  execFileSync("python3", ["-m", "zipfile", "-e", join(root, zips[0]), dir]);
  const context = await browser.newContext({ acceptDownloads: true });
  try {
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    // The page has what it needs: a request that is not of the page itself (blob:, data:) is
    // refused and recorded
    const html = pathToFileURL(join(dir, top, "playground.html")).href;
    const requested = [];
    await context.route("**/*", (route) => {
      const url = route.request().url();
      if (url === html || url.startsWith("blob:") || url.startsWith("data:")) {
        return route.continue();
      }
      requested.push(url);
      return route.abort();
    });
    await page.goto(html);
    await idle(page);
    await page.waitForFunction(() => document.getElementById("source").value !== "", null, { timeout: TIMEOUT_MS });
    const first = await run(page);
    check(
      "playground.html runs the first example from file://",
      first.exitCode === "0" && first.text.stdout?.length > 0 && first.source.startsWith("program "),
      JSON.stringify(first),
    );
    const words = await coloredText(page, "keyword");
    check("playground.html colors the source", words.includes("program") && words.includes("begin"), JSON.stringify(words));
    await page.selectOption("#example", "task_store.pas");
    await page.waitForFunction(() => document.getElementById("source").value.includes("Sqlite"), null, { timeout: TIMEOUT_MS });
    const sqlite = await run(page);
    check("playground.html runs the example of SQLite", sqlite.exitCode === "0" && !sqlite.text.stderr, JSON.stringify(sqlite));
    // The example of a package's folder: its files are in the page too
    await openExample(page, "todo/", 3);
    const todo = await run(page);
    check(
      "playground.html runs the example of units",
      todo.exitCode === "0" && todo.text.stdout?.includes("Still to do:") && !todo.text.stderr,
      JSON.stringify(todo),
    );
    // A server: no service worker from file://, so no "Open port" but a line that says why
    // (docs/spec/playground.md 6.10)
    await page.selectOption("#example", "web/guestbook.pas");
    await page.waitForFunction(() => document.getElementById("source").value.startsWith("program Guestbook;"), null, {
      timeout: TIMEOUT_MS,
    });
    await page.click("#run");
    await page.waitForFunction(() => document.getElementById("ports").dataset.ports === "8080", null, { timeout: TIMEOUT_MS });
    const serving = await page.textContent("#output");
    const portButtons = (await page.$$("#ports button")).length;
    await page.click("#stop");
    await page.waitForFunction(() => document.getElementById("output").dataset.exitCode !== undefined, null, {
      timeout: TIMEOUT_MS,
    });
    await idle(page);
    check(
      "playground.html offers no preview of a server and says why",
      portButtons === 0 &&
        serving.includes(
          "The program serves on port 8080. Its preview needs the Playground of a web server (https, or http on localhost): this page opens from a file.",
        ) &&
        (await page.isHidden("#preview-tab")),
      JSON.stringify({ portButtons, serving }),
    );
    // No Worker for a child without the URL of its script: the program is told why (6.12)
    await openExample(page, "web/share_work.pas", 1);
    const alone = await run(page);
    const refused = await run(page, "program Main;\nuses Puy.Process;\nbegin\n  TCommand.CreateSelf.Spawn;\nend.\n");
    check(
      "playground.html starts no child processes and says why",
      alone.exitCode === "0" &&
        alone.text.stdout.endsWith("this page starts no child processes\n") &&
        refused.exitCode === "1" &&
        refused.text.stderr.includes("the Playground opened from a file cannot start processes (use the one of a web server)") &&
        (await page.isHidden("#processes")),
      JSON.stringify({ alone, refused }),
    );
    await openExample(page, "hello.pas", 1);
    const [download] = await Promise.all([page.waitForEvent("download", { timeout: TIMEOUT_MS }), clickInMenu(page, "#export")]);
    // Stop a busy program: the Worker made again from the Blob URL with the module kept runs again
    const stopped = await runAndStop(
      page,
      "program Busy;\nvar\n  N: Int64;\nbegin\n  WriteLn('started');\n  N := 0;\n  while True do\n    Inc(N);\nend.\n",
    );
    const again = await run(page, HELLO);
    check(
      "playground.html makes the Worker again after stop and runs again",
      stopped.exitCode === "stopped" && stopped.restarted && again.exitCode === "0" && again.text.stdout === "Hello again\n",
      JSON.stringify({ stopped, again }),
    );
    const exported = join(work, "from-playground-html.zip");
    await download.saveAs(exported);
    await idle(page);
    const exportedNames = zipNames(exported);
    check(
      "playground.html exports a zip with dist/",
      exportedNames.includes("dist/web/main/main.wasm") && exportedNames.includes("dist/standalone.html"),
      exportedNames.join(" "),
    );
    check("playground.html shows no link to the zip", await page.isHidden("#download"), "the link is shown");
    // The Build offers the browser only, and makes the page of web-standalone (the default) and
    // the zip of web from what the page holds
    const targets = await page.$$eval("#target option", (options) => options.map((o) => o.value));
    const [standalonePage] = await Promise.all([page.waitForEvent("download", { timeout: TIMEOUT_MS }), page.click("#build")]);
    await idle(page);
    await page.selectOption("#target", "web");
    const [web] = await Promise.all([page.waitForEvent("download", { timeout: TIMEOUT_MS }), page.click("#build")]);
    await idle(page);
    const builtZip = join(work, "from-playground-html-web.zip");
    await web.saveAs(builtZip);
    const builtText = await page.textContent("#output");
    check(
      "playground.html builds for the browser only",
      JSON.stringify(targets) === '["web-standalone","web"]' &&
        standalonePage.suggestedFilename() === "main.html" &&
        (await page.$eval("#clear-runtimes", (button) => button.hidden)) &&
        web.suggestedFilename() === "main-web.zip" &&
        zipNames(builtZip).includes("main/main.wasm") &&
        builtText.includes("The native targets are built on the Playground of the site, or with puy build --compress."),
      JSON.stringify({ targets, name: web.suggestedFilename(), builtText }),
    );
    // A file of web/ added: no "Open page" on the page of file://, which says where the page opens
    await fileAction(page, "#add-web", "index.html");
    const pagesText = await page.textContent("#output");
    check(
      "playground.html has no Open page and says where the page of web/ opens",
      (await page.isHidden("#open-page")) &&
        pagesText.includes("The project has web/: its page opens in the Playground of a web server (https, or http on localhost), or from the Build of web served over HTTP: this page opens from a file."),
      pagesText,
    );
    check("no errors of playground.html", errors.length === 0, errors.join("\n"));
    check("playground.html asks for nothing outside the page", requested.length === 0, requested.join("\n"));
  } finally {
    await context.close();
  }
}

const [folder, puy] = process.argv.slice(2);
if (!folder || !puy) {
  console.error("usage: node playground.mjs <folder> <puy>");
  process.exit(2);
}
const root = resolve(folder);
const work = mkdtempSync(join(tmpdir(), "puy-playground-zip-"));
process.on("exit", () => rmSync(work, { recursive: true, force: true }));
const server = await serve(root);
const base = `http://127.0.0.1:${server.address().port}`;
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  // The page needs nothing but the files of its folder (it works offline): a request to another
  // origin is refused and recorded
  const outside = [];
  await page.context().route("**/*", (route) => {
    const url = route.request().url();
    if (url.startsWith(`${base}/`)) {
      return route.continue();
    }
    outside.push(url);
    return route.abort();
  });
  await page.goto(`${base}/index.html`);
  await idle(page);
  await page.waitForFunction(() => document.getElementById("source").value !== "", null, { timeout: TIMEOUT_MS });

  // The version, the first example and its output
  {
    const version = await page.textContent("#version");
    check("the version is shown", /^Puy \d+\.\d+\.\d+/.test(version), version);
    // The link to the Playground's zip of this version, shown once the page found it
    await page.waitForFunction(() => !document.getElementById("download").hidden, null, { timeout: TIMEOUT_MS });
    const href = await page.getAttribute("#download", "href");
    check("the page links to the Playground's zip", href === `${base}/puy-playground-${version.slice(4)}.zip`, href);
    const r = await run(page);
    check(
      "the first example runs",
      r.exitCode === "0" && r.text.stdout?.length > 0 && r.source.startsWith("program ") && r.status === "Exited with code 0.",
      JSON.stringify(r),
    );
  }
  // The coloring: an example chosen is colored by its tokens, every input is colored at once (the
  // colored text is the field's after each input event), the colored text scrolls with the field,
  // and the colors are of the light and the dark schemes
  {
    await page.selectOption("#example", "fizzbuzz.pas");
    await page.waitForFunction(() => document.getElementById("source").value.startsWith("// Script mode"), null, {
      timeout: TIMEOUT_MS,
    });
    const keywords = await coloredText(page, "keyword");
    const strings = await coloredText(page, "string");
    const comments = await coloredText(page, "comment");
    const numbers = await coloredText(page, "number");
    check(
      "an example is colored by its tokens",
      ["for", "var", "to", "do", "if", "mod", "then", "else"].every((w) => keywords.includes(w)) &&
        !keywords.includes("WriteLn") &&
        strings.includes("'FizzBuzz'") &&
        comments.length === 1 &&
        comments[0].startsWith("// Script mode") &&
        numbers.includes("15"),
      JSON.stringify({ keywords, strings, comments, numbers }),
    );
    // Each input event: whether the colored text was the field's after the page's own handler
    await page.evaluate(() => {
      window.__lagged = [];
      document.getElementById("source").addEventListener("input", (e) => {
        if (document.querySelector("#highlight code").textContent !== `${e.target.value}\n`) {
          window.__lagged.push(e.target.value);
        }
      });
    });
    await page.focus("#source");
    await page.keyboard.press("Control+End");
    await page.keyboard.type("\n{$R+} (* note *) X := 'abc'#13 + $1F; begin");
    await page.keyboard.press("Tab");
    const lagged = await page.evaluate(() => window.__lagged);
    const typed = {
      keywords: await coloredText(page, "keyword"),
      strings: await coloredText(page, "string"),
      comments: await coloredText(page, "comment"),
      directives: await coloredText(page, "directive"),
      numbers: await coloredText(page, "number"),
      same: await page.evaluate(
        () => document.querySelector("#highlight code").textContent === `${document.getElementById("source").value}\n`,
      ),
    };
    check(
      "every input is colored at once",
      lagged.length === 0 &&
        typed.same &&
        typed.keywords.at(-1) === "begin" &&
        typed.strings.at(-1) === "'abc'#13" &&
        typed.comments.at(-1) === "(* note *)" &&
        typed.directives.at(-1) === "{$R+}" &&
        typed.numbers.at(-1) === "$1F",
      JSON.stringify({ lagged, typed }),
    );
    // A source longer and wider than the field: the caret moved to its end is scrolled into view,
    // and the field and its colored text scroll together (only the box around them scrolls)
    await page.fill("#source", `${"// a long line of a comment that is wider than the field ".repeat(8)}\n`.repeat(200));
    await page.focus("#source");
    await page.keyboard.press("Control+End");
    await page.keyboard.type("end.");
    const scrolled = await page.evaluate(() => {
      const box = document.querySelector(".editor");
      box.scrollLeft = box.scrollWidth;
      const field = document.getElementById("source");
      const top = (selector) => document.querySelector(selector).getBoundingClientRect();
      const [a, b] = [top("#source"), top("#highlight")];
      return {
        box: box.scrollTop,
        boxLeft: box.scrollLeft,
        field: [field.scrollTop, field.scrollLeft],
        same: a.top === b.top && a.left === b.left && a.height === b.height && a.width === b.width,
        text: document.querySelector("#highlight code").textContent === `${field.value}\n`,
      };
    });
    check(
      "the field and its colored text scroll together",
      scrolled.box > 0 && scrolled.boxLeft > 0 && scrolled.field.every((v) => v === 0) && scrolled.same && scrolled.text,
      JSON.stringify(scrolled),
    );
    const colors = async (scheme) => {
      await page.emulateMedia({ colorScheme: scheme });
      return page.evaluate(() => {
        const color = (selector) => getComputedStyle(document.querySelector(selector)).color;
        return { text: color("#highlight"), comment: color("#highlight .hl-comment") };
      });
    };
    const light = await colors("light");
    const dark = await colors("dark");
    await page.emulateMedia({ colorScheme: null });
    check(
      "the colors are of the light and the dark schemes",
      light.comment !== light.text && dark.comment !== dark.text && light.comment !== dark.comment,
      JSON.stringify({ light, dark }),
    );
  }
  // The tokens on the edges of docs/spec/lexical.md 3 (docs/spec/playground.md 6.1): what the
  // compiler reads as one token is one, and what it rejects still ends where its ERROR token does
  {
    const cases = {
      "&begin Begin": "identifier:&begin keyword:Begin",
      "#!/usr/bin/env puy\nbegin": "comment:#!/usr/bin/env puy keyword:begin",
      "x #! y": "identifier:x symbol:# symbol:! identifier:y",
      "123abc 1..3 1.e5 2.5E-3 $FF_FF %101 $G":
        "number:123abc number:1 symbol:. symbol:. number:3 number:1 symbol:. identifier:e5 number:2.5E-3 number:$FF_FF number:%101 symbol:$ identifier:G",
      "'a''b'#13#$0A#%1 'c'# ;": "string:'a''b'#13#$0A#%1 string:'c' symbol:# symbol:;",
      "'open\nbegin": "string:'open keyword:begin",
      "S := '''\n  a\n  ''';": "identifier:S symbol:: symbol:= string:'''\n  a\n  ''' symbol:;",
      "S := '''\n  a := ''';\nend": "identifier:S symbol:: symbol:= string:'''\n  a := ''' symbol:; keyword:end",
      "{$R+} (*$I x*) { c } (* d *) // e\n/// f":
        "directive:{$R+} directive:(*$I x*) comment:{ c } comment:(* d *) comment:// e comment:/// f",
      "{ open\nbegin": "comment:{ open\nbegin",
    };
    const got = await page.evaluate(async (inputs) => {
      const { tokenize } = await import("./highlight.js");
      return inputs.map((text) => {
        const tokens = tokenize(text);
        // The tokens cover the text with no gaps
        const covered =
          tokens.every((t, k) => t.start === (k === 0 ? 0 : tokens[k - 1].end)) && tokens.at(-1).end === text.length;
        const shown = tokens.filter((t) => t.kind !== "space").map((t) => `${t.kind}:${text.slice(t.start, t.end)}`);
        return covered ? shown.join(" ") : "not covered";
      });
    }, Object.keys(cases));
    const wrong = Object.entries(cases)
      .map(([text, expected], k) => ({ text, expected, got: got[k] }))
      .filter(({ expected, got }) => got !== expected);
    check("the tokens follow the lexical rules on their edges", wrong.length === 0, JSON.stringify(wrong));
  }
  // An example chosen in the list: the one with SQLite and files of the regular APIs
  for (const file of ["task_store.pas", "file_workspace.pas"]) {
    await page.selectOption("#example", file);
    await page.waitForFunction(
      async (file) => {
        const expected = await (await fetch(`examples/${file}`)).text();
        return document.getElementById("source").value === expected;
      },
      file,
      { timeout: TIMEOUT_MS },
    );
    const r = await run(page);
    check(`the example ${file} runs`, r.exitCode === "0" && !r.text.stderr, JSON.stringify(r));
  }
  // The files of the run: the program's source is in the file system, and SQLite keeps a
  // database file there
  {
    const r = await run(
      page,
      "program Files;\nuses System.SysUtils, System.IOUtils, Puy.Data, Puy.Data.Sqlite;\nbegin\n" +
        "  WriteLn(TFile.ReadAllLines('src/main.pas')[0]);\n" +
        "  var Db := TDatabase.Open(TSqliteDriver.Create, 'data.db');\n" +
        "  Db.Exec('create table t(x integer)');\n  Db.Exec('insert into t values (42)');\n  Db.Close;\n" +
        "  WriteLn(TFile.Exists('data.db'), ' ', TFile.GetSize('data.db') > 0);\nend.\n",
    );
    check(
      "the run reads its files and keeps a database file",
      r.exitCode === "0" && r.text.stdout === "program Files;\nTRUE TRUE\n",
      JSON.stringify(r),
    );
  }
  // Format
  {
    await page.fill("#source", "program Main; begin writeln('a') end.");
    await page.click("#format");
    await page.waitForFunction(() => document.getElementById("source").value.includes("\n"), null, {
      timeout: TIMEOUT_MS,
    });
    await idle(page);
    const r = await shown(page);
    check("format formats the source", r.source === "program Main;\nbegin\n  WriteLn('a')\nend.\n", JSON.stringify(r));
  }
  // A program that does not compile shows its diagnostics
  {
    const r = await run(page, "program Main;\nbegin\n  X := 1;\nend.\n");
    check(
      "the diagnostics are shown",
      r.exitCode === "none" && /error\[E0700\][^]*src\/main\.pas:3:3/.test(r.text["diagnostic error"] ?? ""),
      JSON.stringify(r),
    );
  }
  // Stop a waiting program: it is interrupted (EInterrupted), its `finally` runs, it ends with 130
  {
    const r = await runAndStop(
      page,
      "program Waits;\nuses System.SysUtils;\nbegin\n  WriteLn('started');\n  try\n" +
        "    while True do\n      Sleep(10);\n  finally\n    WriteLn('cleaned up');\n  end;\nend.\n",
    );
    check(
      "stop interrupts a waiting program",
      r.exitCode === "130" && !r.restarted && r.text.stdout === "started\ncleaned up\n" && r.ms < 1000,
      JSON.stringify(r),
    );
  }
  // Stop a busy program: it does not end within a second, so the Worker is made again
  {
    const r = await runAndStop(
      page,
      "program Busy;\nvar\n  N: Int64;\nbegin\n  WriteLn('started');\n  N := 0;\n" +
        "  while True do\n    Inc(N);\nend.\n",
    );
    check(
      "stop makes the Worker again for a busy program",
      r.exitCode === "stopped" && r.restarted && r.ms >= 1000 && r.ms < 5000,
      JSON.stringify(r),
    );
    const again = await run(page, HELLO);
    check("the page runs again after the Worker was made again", again.exitCode === "0" && again.text.stdout === "Hello again\n", JSON.stringify(again));
  }
  // The default memory limit (256 MiB): the program's values past it raise EOutOfMemory
  const FILL =
    "program Fill;\nuses System.SysUtils, System.Generics.Collections, Puy.Runtime;\nbegin\n" +
    "  WriteLn(TMemory.Limit);\n  var Chunks := TList<TBytes>.Create;\n  try\n    while True do\n    begin\n" +
    "      var B: TBytes;\n      SetLength(B, 1024 * 1024);\n      Chunks.Add(B);\n    end;\n" +
    "  except\n    on E: EOutOfMemory do\n      WriteLn(E.ClassName, ' after ', Chunks.Count, ' MiB');\n  end;\n" +
    "  Chunks.Clear;\nend.\n";
  {
    const r = await run(page, FILL);
    const m = /^268435456\nEOutOfMemory after (\d+) MiB\n$/.exec(r.text.stdout ?? "");
    check(
      "the default limit of 256 MiB raises EOutOfMemory",
      r.exitCode === "0" && m !== null && Number(m[1]) > 150 && Number(m[1]) < 256,
      JSON.stringify(r),
    );
  }
  // The limit chosen on the page
  {
    await selectInMenu(page, "#memory", "64");
    const r = await run(page, FILL);
    check(
      "the limit chosen on the page is the program's",
      r.exitCode === "0" && /^67108864\nEOutOfMemory after \d+ MiB\n$/.test(r.text.stdout ?? ""),
      JSON.stringify(r),
    );
  }
  // An allocation of Rust past the limit: F0003 is shown and the Worker made again
  {
    const r = await run(
      page,
      "program OutOfMemory;\nuses Puy.Crypto;\nbegin\n  WriteLn('before');\n" +
        "  var B := TCryptoRandom.Bytes(100000000);\n  WriteLn('not reached ', Length(B));\nend.\n",
    );
    check(
      "F0003 is shown and the Worker made again",
      r.exitCode === "fatal" &&
        r.restarted &&
        r.text.stdout === "before\n" &&
        r.text.stderr === "fatal[F0003]: out of memory: allocation of 100000000 bytes failed\n",
      JSON.stringify(r),
    );
    await selectInMenu(page, "#memory", "256");
    const again = await run(page, HELLO);
    check("the page runs again after a fatal error", again.exitCode === "0" && again.text.stdout === "Hello again\n", JSON.stringify(again));
  }
  // Import a zip: its sources (the program shown first), its data, and what it skipped
  {
    const zip = join(work, "demo.zip");
    writeZip(zip, {
      "playground.json": JSON.stringify({
        format: 1,
        puy: "0.0.1",
        name: "demo",
        main: "src/main.pas",
        sources: ["src/Greet.pas", "src/main.pas", "src/Latin.pas"],
        data: ["data/in.txt", "data/raw.bin", "data/crlf.txt"],
      }),
      "src/main.pas": PROGRAM,
      "src/Greet.pas": unit("from the unit"),
      "src/Latin.pas": "latin1:unit Latin; // caf\u00e9\ninterface\nimplementation\nend.\n",
      "data/in.txt": "from the data",
      "data/raw.bin": "latin1:\u00ff\u0000",
      "data/crlf.txt": "a\r\nb\r\n",
      "notes.txt": "not imported",
    });
    const r = await importZip(page, zip);
    check(
      "a zip imported gives its sources and data",
      r.status === "Imported demo." &&
        JSON.stringify(r.files) === '["src/Greet.pas","src/Latin.pas","src/main.pas"]' &&
        JSON.stringify(r.data) === '["data/crlf.txt","data/in.txt","data/raw.bin"]' &&
        r.file === "src/main.pas" &&
        r.entry === "src/main.pas" &&
        r.source === PROGRAM &&
        r.output.includes("Imported the project demo (3 sources, 3 data files).") &&
        r.output.includes("src/Latin.pas is not UTF-8: what is not was replaced with U+FFFD.") &&
        r.output.includes("1 other file was not imported.") &&
        r.output.includes("The zip was exported by Puy 0.0.1;"),
      JSON.stringify(r),
    );
    const ran = await run(page);
    check("the project imported runs with its unit and data", ran.exitCode === "0" && ran.text.stdout === "from the unit\nfrom the data\n", JSON.stringify(ran));
    // Data are shown as text when they are UTF-8, and else said to be binary in a read-only field;
    // data only shown (with CRLF, which the field gives back as LF) are kept byte for byte
    await choose(page, "data/crlf.txt");
    await choose(page, "data/in.txt");
    const text = await page.evaluate(() => [document.getElementById("source").value, document.getElementById("source").readOnly]);
    await choose(page, "data/raw.bin");
    const binary = await page.evaluate(() => [document.getElementById("source").value, document.getElementById("source").readOnly, document.getElementById("source").placeholder]);
    check(
      "the tree shows the data, as text or as binary",
      JSON.stringify(text) === '["from the data",false]' &&
        JSON.stringify(binary) === '["",true,"data/raw.bin is not UTF-8 text (2 bytes): it is not shown."]',
      JSON.stringify({ text, binary }),
    );
  }
  // Edit the unit, export, and run the zip where it is extracted: with puy, and its page from
  // file://
  const exported = join(work, "exported.zip");
  {
    await choose(page, "src/Greet.pas");
    await page.fill("#source", unit("edited"));
    const [download] = await Promise.all([page.waitForEvent("download", { timeout: TIMEOUT_MS }), clickInMenu(page, "#export")]);
    await download.saveAs(exported);
    await idle(page);
    const status = await page.textContent("#status");
    const names = zipNames(exported);
    check(
      "the project is exported to a zip",
      download.suggestedFilename() === "demo.zip" &&
        status === "Exported demo.zip." &&
        names.join(" ") ===
          "playground.json puy.toml src/Greet.pas src/Latin.pas src/main.pas data/crlf.txt data/in.txt data/raw.bin dist/web/main/main.wasm dist/web/main/main.puyc dist/web/main/puy.js dist/web/main/index.html dist/web/main/puy-stub.wasm dist/standalone.html",
      `${download.suggestedFilename()} ${status} ${names.join(" ")}`,
    );
    const dir = join(work, "exported");
    execFileSync("python3", ["-m", "zipfile", "-e", exported, dir]);
    const manifest = JSON.parse(readFileSync(join(dir, "playground.json"), "utf8"));
    check(
      "the manifest lists the project",
      manifest.format === 2 &&
        JSON.stringify(manifest.web) === "[]" &&
        manifest.name === "demo" &&
        manifest.main === "src/main.pas" &&
        JSON.stringify(manifest.sources) === '["src/Greet.pas","src/Latin.pas","src/main.pas"]' &&
        JSON.stringify(manifest.data) === '["data/crlf.txt","data/in.txt","data/raw.bin"]' &&
        readFileSync(join(dir, "data", "raw.bin")).toString("hex") === "ff00" &&
        readFileSync(join(dir, "data", "crlf.txt"), "latin1") === "a\r\nb\r\n" &&
        /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/.test(manifest.created),
      JSON.stringify(manifest),
    );
    let output;
    try {
      output = execFileSync(resolve(puy), ["run", "src/main.pas"], { cwd: dir, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
    } catch (e) {
      output = `${e.message}\n${e.stdout}${e.stderr}`;
    }
    check("puy runs the zip exported where it is extracted", output === "edited\nfrom the data\n", output);
    const standalone = await openFile(browser, join(dir, "dist", "standalone.html"), () => {
      const out = document.getElementById("output");
      return out.dataset.exitCode === undefined ? null : [out.dataset.exitCode, out.textContent];
    });
    check(
      "the page of the zip runs from file://",
      JSON.stringify(standalone.result) === '["0","edited\\nno file system\\n"]' && standalone.errors.length === 0,
      JSON.stringify(standalone),
    );
  }
  // A Worker made from a Blob URL on a page of file://, as a page of the Playground in one file
  // would make it. A classic Worker: Chromium does not make a module Worker from a Blob URL on a
  // page of file:// (docs/design/wasm.md 5.10.5)
  {
    const html = join(work, "blob-worker.html");
    writeFileSync(
      html,
      '<!DOCTYPE html><body><script type="module">\n' +
        "const url = URL.createObjectURL(new Blob([\"postMessage('from the worker')\"], { type: 'text/javascript' }));\n" +
        "const worker = new Worker(url);\n" +
        "worker.onmessage = (e) => { document.body.dataset.result = e.data; };\n" +
        "worker.onerror = (e) => { document.body.dataset.result = 'error: ' + (e.message ?? 'the worker failed'); };\n" +
        "</script></body>\n",
    );
    const r = await openFile(browser, html, () => document.body.dataset.result ?? null);
    check("a Worker from a Blob URL works on a page of file://", r.result === "from the worker" && r.errors.length === 0, JSON.stringify(r));
  }
  // The zip exported imports back; a zip of a newer format is refused and the project is kept
  {
    await openExample(page, "hello.pas", 1);
    const r = await importZip(page, exported);
    await choose(page, "src/Greet.pas");
    const greet = await page.inputValue("#source");
    check(
      "the zip exported imports back",
      r.status === "Imported demo." && r.data.length === 3 && greet === unit("edited") && !r.output.includes("exported by Puy"),
      JSON.stringify({ ...r, greet }),
    );
    const newer = join(work, "newer.zip");
    writeZip(newer, { "playground.json": JSON.stringify({ format: 3, puy: "9.0.0", name: "x", main: "src/main.pas", sources: [], data: [] }) });
    const refused = await importZip(page, newer);
    check(
      "a zip of a newer format is refused and the project kept",
      refused.status === "The zip was not imported." &&
        refused.output.includes("the zip was exported by a newer Playground (Puy 9.0.0, format 3)") &&
        JSON.stringify(refused.files) === '["src/Greet.pas","src/Latin.pas","src/main.pas"]' &&
        refused.source === unit("edited"),
      JSON.stringify(refused),
    );
  }
  await projectFiles(page, work);
  await diagnosticMarks(page);
  await editingAids(page);
  await otherLanguages(page);
  check("no errors of the page", errors.length === 0, errors.join("\n"));
  check("the page asks for nothing outside its folder", outside.length === 0, outside.join("\n"));
  await layout(browser, base);
  await serverPreview(browser, base);
  await webAppPreview(browser, base, work);
  await folderExamples(browser, base);
  await childProcesses(browser, base);
  await builds(browser);
  siteRuntimes();
  await playgroundZip(browser);
} finally {
  await browser.close();
  server.close();
}
process.exit(checks.every((c) => c.ok) ? 0 : 1);
