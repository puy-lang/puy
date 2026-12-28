// The page of the Playground (docs/spec/playground.md 6): a field for the source (over its
// colored text: highlight.js) beside the tree of the project's files, the buttons (run, format,
// stop, export, import, build), the choice of an example, of the memory limit and of the target of
// the Build, and the output. The programs run in a Worker (worker.js); this thread only shows what
// it posts.
//
// The page holds a project (8): its sources under `src/`, its data under `data/`, the files of its
// page under `web/` and its program (the entry), `src/main.pas` unless a zip or the page says
// another. The tree shows the files and the field the one chosen; files are added (those of
// `web/` also from the device), renamed and deleted on the page, their paths checked with the rule
// of the import (playground.js's projectPathError; 6.6, 8.5).
//
// The Web app preview (6.11): a project with `web/` has "Open page" in the title of the output,
// which compiles the program as the Build of `web` does and opens the folder (its page the
// `index.html` of `web/`, or the template's) in the preview's frame, under `preview/<session>/app/`;
// the page answers the Service Worker's requests for its files from memory.
//
// The layout (6.7): the output starts folded to its title and opens when something is shown in
// it or the run starts; the splitter between the panes resizes them (the share kept in
// `localStorage`); the row has run, stop and the Build, the example at its right before the menu,
// and the menu the rest (export, import, the memory limit...); narrow screens put the example and
// the Build at the top of the menu too. Format is in the title of the source, with the file it formats.
//
// The Build (10.1): the program built for the target chosen is downloaded (the folder of `web` in
// a zip), and the output says how to run it. The Worker fetches the runtime of a native target the
// first time and keeps it (the Cache API); the bytes fetched are shown on the status line.
//
// The server preview (6.10): while the program's server runs (`THttpServer.Run` on the network
// inside the page), the title of the output has a button "Open port <port>" for each port, which
// opens its pages in an `iframe` in the place of the output, under `preview/<session>/<port>/`.
// The Service Worker of `preview/` (preview-sw.js), registered the first time, asks this tab for
// the requests of its session; the page relays each over a MessageChannel to the Worker, which
// hands it to the program (`run.network.fetch`). The page of file:// and an origin that is not secure have
// no Service Worker: the output says so instead.
//
// The processes (6.12): while the program has child processes (each a Worker of its own, which the
// Worker of the program starts), they are listed under the output or the preview, and the one
// chosen is sent SIGTERM or SIGKILL.
//
// The diagnostics (6.8): the line numbers beside the field (`#gutter`) mark the lines of the
// diagnostics shown in the output, in the file shown, and their positions are underlined
// (`#marks`, over the colored text); a diagnostic in the output goes to its position when clicked.
// The positions are the JSON's (puy.diagnostics/1), never read from the rendered text. A file
// changed (an input, renamed, deleted) loses its marks, and its diagnostics stop going anywhere.
//
// The editing aids (6.9): Enter keeps the line's indentation, Tab and Shift+Tab indent the lines
// selected, Ctrl+/ comments them out and back, each written with `execCommand` so that the undo
// takes it back in one step; the pair of brackets or of a block's words at the caret is shown in
// the colored text (highlight.js's matchAt).
//
// What the tests read besides: the buttons of the tree's files (`.tree-file`), with the path in
// `dataset.path`, `aria-current="true"` on the one shown and `dataset.entry` on the entry's.
//
// What the tests read (crates/puy-testsuite/web/playground.mjs): `document.body.dataset.state`
// ("loading", "idle", "running", "stopping", "busy" while exporting, importing or building) and, on
// `#output`, `dataset.exitCode` once a run ended (the exit code, "none" when the program did not
// compile, "fatal" after a fatal error of the runtime) and `dataset.restarted` ("1" when the
// Worker was made again). The buttons of the ports (`#ports button`) have the port in
// `dataset.port`; `#ports` has `dataset.ports`, the ports the program serves on (space-separated),
// on the page of file:// too. The rows of the processes (`#process-rows tr`) have the PID in
// `dataset.pid`, and `#processes` is hidden without children.
//
// The same page opens from file:// as `playground.html` of the Playground's zip (9.2): the page
// then holds the modules (compressed), the Worker's script, the examples and the files of the
// browser runtime (the element `#puy-embedded` and the Base64 ones), and fetches nothing: the
// Build offers `web` only.

import { VERSION } from "./puy.js";
import { EXAMPLE_GROUPS, EXAMPLES, exampleFiles, exampleId } from "./examples.js";
import { matchAt, offsetOf, paint, paintMarks } from "./highlight.js";
import { projectPathError } from "./playground.js";

// How long the stop button waits for an interrupted program before it ends the Worker
// (docs/design/wasm.md 5.3)
const STOP_GRACE_MS = 1000;
// How long the Worker of a program with child processes has to answer that it ends them, before it
// is ended itself (it may be busy inside one call of the runtime), and how long it then has to do
// so: longer than the glue waits for a chain of as many busy ones as may run (puy.js,
// WORKER_WAIT_MS and WORKER_GONE_MS; 4 children)
const WORKER_ANSWER_MS = 1000;
const WORKER_END_MS = 5000;
// How often the times of the processes shown are written again (6.12)
const PROCESS_TIME_MS = 200;
// The memory limits offered, in MiB, and the default (docs/design/wasm.md 5.4)
const MEMORY_LIMITS_MIB = [64, 128, 256, 512, 1024];
const DEFAULT_MEMORY_MIB = 256;
const MEMORY_KEY = "puy-playground.memoryLimit";
// The project of the page until a zip names it, and the path of its program
const DEFAULT_NAME = "playground";
const DEFAULT_MAIN = "src/main.pas";
// The largest zip the page imports (the total of System.Zip's limit; docs/design/wasm.md 5.10.3)
const MAX_ZIP_BYTES = 64 * 1024 * 1024;
// The folders of the sources and of the data (docs/spec/playground.md 8.5)
const SOURCE_FOLDER = "src/";
const DATA_FOLDER = "data/";
const WEB_FOLDER = "web/";
// The screens on which the tree starts folded (the width of index.html's narrow layout)
const NARROW_SCREEN = "(max-width: 800px)";
// The share of the source beside the output: the default, the bounds, the step of the arrow keys
// on the splitter, and where it is kept
const DEFAULT_SPLIT = 0.5;
const MIN_SPLIT = 0.15;
const MAX_SPLIT = 0.85;
const SPLIT_STEP = 0.05;
const SPLIT_KEY = "puy-playground.split";
// The targets of the Build (10.1): the page that opens from file:// first (the default), `web`, then
// those of docs/spec/build.md 8.1; and where the one chosen is kept
const WEB_TARGETS = ["web-standalone", "web"];
const TARGETS = [...WEB_TARGETS, "linux-x64", "linux-arm64", "macos-x64", "macos-arm64", "windows-x64", "windows-arm64"];
const TARGET_KEY = "puy-playground.target";
// Data are shown as UTF-8 text when they are, with a byte order mark kept as it is
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
// The messages of a relayed request that end it (preview-sw.js)
const PREVIEW_ENDS = new Set(["unserved", "failed", "end", "error"]);
const encoder = new TextEncoder();

const $ = (id) => document.getElementById(id);

// What the page of file:// holds, or null on the page served (docs/spec/playground.md 9.2)
const embedded = readEmbedded();

function readEmbedded() {
  const element = $("puy-embedded");
  if (element === null) {
    return null;
  }
  const { worker, examples, runtime } = JSON.parse(element.textContent);
  return {
    // A classic Worker: Chromium makes no module Worker from a Blob URL on a page of file://
    workerUrl: URL.createObjectURL(new Blob([worker], { type: "text/javascript" })),
    examples,
    init: {
      playground: base64Bytes("puy-playground-wasm"),
      unpacker: base64Bytes("puy-unpacker"),
      runtime: { ...runtime, runtime: base64Bytes("puy-runtime-wasm") },
    },
  };
}

// The bytes of the Base64 in the element `id`
function base64Bytes(id) {
  const text = $(id).textContent.trim();
  if (typeof Uint8Array.fromBase64 === "function") {
    return Uint8Array.fromBase64(text);
  }
  const binary = atob(text);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}
const source = $("source");
// The colored text under the field (`#highlight`'s `code`)
const colored = $("highlight").firstElementChild;
// The line numbers beside the field, and the underlines of the diagnostics over it
const gutter = $("gutter");
const underlines = $("marks").firstElementChild;
const editor = document.querySelector(".editor");
const output = $("output");
const runButton = $("run");
const formatButton = $("format");
const stopButton = $("stop");
const exampleSelect = $("example");
const memorySelect = $("memory");
const status = $("status");
const exportButton = $("export");
const importButton = $("import");
const importFile = $("import-file");
const targetSelect = $("target");
const buildButton = $("build");
const clearButton = $("clear-runtimes");
const tree = $("tree");
const fileTree = $("file-tree");
const filesToggle = $("files-toggle");
const fileName = $("file-name");
const addUnitButton = $("add-unit");
const addDataButton = $("add-data");
const addWebButton = $("add-web");
const uploadButton = $("upload");
const uploadFile = $("upload-file");
const openPageButton = $("open-page");
const renameButton = $("rename");
const deleteButton = $("delete");
const entryButton = $("make-entry");
const main = document.querySelector("main");
const splitter = $("splitter");
const outputToggle = $("output-toggle");
const cursor = $("cursor");
const menu = $("menu");
const menuToggle = $("menu-toggle");
const outputPane = $("output-pane");
const previewTab = $("preview-tab");
const portsBox = $("ports");
const processesBox = $("processes");
const processRows = $("process-rows");
const terminateButton = $("terminate");
const killButton = $("kill");
const previewFrame = $("preview");
const previewNewTab = $("preview-new-tab");

$("version").textContent = `Puy ${VERSION}`;

let worker = null;
// The compiled `puy_playground.wasm`, kept for the next Worker
let module = null;
let stopTimer = null;
// The project: `sources` (path -> text), `data` and `web` (path -> bytes) as Maps in the order of
// the tree, and `main`, the path of the entry
let project = null;
// The path of the file shown, and the text of the data shown as it was read (null when the file
// shown is a source, or data that are not UTF-8: these are not shown, and the field is read-only)
let shownFile = null;
let shownText = null;
// The diagnostics of the output with a position in a file of the project (6.8): path -> the
// marks `{ id, severity, message, primary, span }` (`span` the diagnostic's in the output)
let marks = new Map();
let nextMarkId = 0;
// The inputs counted, the count of the last input to each file, and the count when the files were
// last sent to the Worker: a file changed since has no marks of the diagnostics that come back
let inputs = 0;
const inputAt = new Map();
let sentAt = 0;
// The server preview (6.10): whether this page can have it (a Service Worker on a secure origin,
// not the page of file://), the session of this tab, and the requests relayed to the Worker,
// `{ sw, worker, head }` (the channels of the Service Worker and of the Worker, and whether the
// head of the response went back)
const previewable = embedded === null && window.isSecureContext && "serviceWorker" in navigator;
const session = previewable ? crypto.randomUUID() : null;
const relays = new Set();
// Whether the output said the program serves on a port that this page cannot preview
let unpreviewableTold = false;
// The folder of `web` the Web app preview serves (path -> bytes), or null before "Open page"
// (6.11); and whether the output said that this page cannot open the project's page
let appFiles = null;
let pagesTold = false;

const isSource = (path) => path.startsWith(SOURCE_FOLDER);
// The folder of the file `path` (its root in the tree), and the files of the project there
const folderOf = (path) => (isSource(path) ? SOURCE_FOLDER : path.startsWith(WEB_FOLDER) ? WEB_FOLDER : DATA_FOLDER);
const filesIn = (path) => ({ [SOURCE_FOLDER]: project.sources, [DATA_FOLDER]: project.data, [WEB_FOLDER]: project.web })[folderOf(path)];
// The files that may be made the entry: the Pascal sources
const isProgramFile = (path) => isSource(path) && path.toLowerCase().endsWith(".pas");

function setState(state) {
  document.body.dataset.state = state;
  for (const button of [runButton, exportButton, importButton, buildButton, clearButton, openPageButton]) {
    button.disabled = state !== "idle";
  }
  // An example, a memory limit or a target chosen meanwhile would change the project or the run
  // under way
  for (const select of [exampleSelect, memorySelect, targetSelect]) {
    select.disabled = state !== "idle";
  }
  stopButton.disabled = state !== "running";
  updateFileButtons();
}

// Enables the buttons of the files for the state and the file shown: the project does not change
// while a run, an export or an import is under way (6.3)
function updateFileButtons() {
  const idle = document.body.dataset.state === "idle" && project !== null && shownFile !== null;
  formatButton.disabled = !idle || !isSource(shownFile);
  addUnitButton.disabled = !idle;
  addDataButton.disabled = !idle;
  addWebButton.disabled = !idle;
  uploadButton.disabled = !idle;
  renameButton.disabled = !idle;
  deleteButton.disabled = !idle || shownFile === project.main;
  entryButton.disabled = !idle || !isProgramFile(shownFile) || shownFile === project.main;
  for (const button of fileTree.querySelectorAll(".tree-file")) {
    button.disabled = !idle;
  }
}

// Colors the text of the field again: after every change of it (an input, or a value set by the
// page, which fires no input event). Only the sources are colored as Pascal; the HTML, JavaScript
// and CSS files are colored in their languages, and the other files not.
function recolor() {
  showMatch();
  showGutter();
}

// Colors the text of the field with the pair at the caret (6.9): a bracket or a word of a block
// and its partner, while the field has the focus and nothing is selected. The lines that did not
// change are kept, so the caret moving costs little.
function showMatch() {
  const pascal = shownFile === null || isSource(shownFile);
  const language = pascal ? "pascal" : languageOf(shownFile);
  const caret = source.selectionStart === source.selectionEnd && document.activeElement === source;
  const pair = pascal && caret ? matchAt(source.value, source.selectionStart) : null;
  // Nothing to make again when the text, its language and the pair are the same (the caret moving
  // between tokens with no partner, or a selection dragged)
  const key = `${language}:${pair === null ? "" : `${pair[0].start},${pair[1].start}`}`;
  if (painted.text === source.value && painted.key === key) {
    return;
  }
  painted.text = source.value;
  painted.key = key;
  paint(colored, source.value, language, pair ?? []);
}

// The language a file that is not a source is colored in, by its extension (the case ignored), or
// null for one not colored (6.1)
function languageOf(path) {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot < 0 ? null : (LANGUAGES.get(name.slice(dot + 1).toLowerCase()) ?? null);
}

// The extensions of the files colored in a language other than Pascal
const LANGUAGES = new Map([
  ["html", "html"],
  ["htm", "html"],
  ["js", "javascript"],
  ["mjs", "javascript"],
  ["css", "css"],
]);

// The text and the pair the colored text shows
const painted = { text: null, key: null };

// Shows the line numbers of the field's text, with the marks of the diagnostics of the file shown
// (the dot of the most severe one of each line, their messages in its title), and underlines their
// positions (6.8)
function showGutter() {
  const text = source.value;
  let count = 1;
  for (let i = text.indexOf("\n"); i !== -1; i = text.indexOf("\n", i + 1)) {
    count++;
  }
  while (gutter.children.length > count) {
    gutter.lastElementChild.remove();
  }
  while (gutter.children.length < count) {
    const line = document.createElement("div");
    line.className = "gutter-line";
    line.textContent = String(gutter.children.length + 1);
    gutter.append(line);
  }
  for (const line of gutter.querySelectorAll("[data-severity]")) {
    delete line.dataset.severity;
    line.removeAttribute("title");
  }
  const shown = (shownFile !== null && marks.get(shownFile)) || [];
  for (const mark of shown) {
    const line = gutter.children[Math.min(mark.primary.line, count) - 1];
    const severity = line.dataset.severity;
    if (severity === undefined || SEVERITIES.indexOf(mark.severity) > SEVERITIES.indexOf(severity)) {
      line.dataset.severity = mark.severity;
    }
    line.title = `${line.title ? `${line.title}\n` : ""}${mark.severity}${mark.code ? `[${mark.code}]` : ""}: ${mark.message}`;
  }
  paintMarks(
    underlines,
    text,
    shown.map((mark) => ({ ...rangeOf(mark), severity: mark.severity, id: mark.id })),
  );
}

// The severities in their order, the least severe first
const SEVERITIES = ["note", "warning", "error"];

// The offsets in the field of the primary position of `mark`, in the file shown
function rangeOf(mark) {
  const { line, column, end_line: endLine, end_column: endColumn } = mark.primary;
  return { start: offsetOf(source.value, line, column), end: offsetOf(source.value, endLine, endColumn) };
}

// Forgets the marks of the file `path` (it changed): its diagnostics in the output stop going to it
function forgetMarks(path) {
  for (const { span } of marks.get(path) ?? []) {
    delete span.dataset.file;
    span.removeAttribute("tabindex");
    span.removeAttribute("title");
    span.onclick = null;
    span.onkeydown = null;
  }
  marks.delete(path);
}

// Forgets the marks of every file
function forgetAllMarks() {
  for (const path of [...marks.keys()]) {
    forgetMarks(path);
  }
}

// The field changed by the user: the marks of the file shown no longer point at their text
function edited() {
  if (shownFile !== null) {
    inputAt.set(shownFile, ++inputs);
    forgetMarks(shownFile);
  }
  recolor();
}

// Shows the file of the diagnostic `mark` and selects its primary position in the field (6.8).
// A click that ends a selection of the output's text does not go.
function goTo(mark) {
  const selection = getSelection();
  if (!selection.isCollapsed && output.contains(selection.anchorNode)) {
    return;
  }
  if (shownFile !== mark.primary.file) {
    showFile(mark.primary.file);
  }
  const { start, end } = rangeOf(mark);
  source.focus({ preventScroll: true });
  source.setSelectionRange(start, end, "forward");
  showCursor();
  // The underline in view, clear of the line numbers on its left
  editor.style.scrollPaddingLeft = `${gutter.offsetWidth}px`;
  const target = underlines.querySelector(`[data-mark="${mark.id}"]`) ?? gutter.children[mark.primary.line - 1];
  target?.scrollIntoView({ block: "center", inline: "nearest" });
}

// One level of indentation, as `puy fmt` indents
const INDENT = "  ";

// Replaces the text of the field from `start` to `end` with `text` as an input would (6.9): with
// `insertText` (or `delete`) of `execCommand`, so that it is one step of the field's own undo and
// fires the input event. Only the part that differs is replaced. Where `execCommand` does nothing
// (a browser without it), the text is set with `setRangeText`, which the undo does not know.
function replaceText(start, end, text) {
  const old = source.value.slice(start, end);
  let head = 0;
  while (head < old.length && head < text.length && old[head] === text[head]) {
    head++;
  }
  let tail = 0;
  while (tail < old.length - head && tail < text.length - head && old[old.length - 1 - tail] === text[text.length - 1 - tail]) {
    tail++;
  }
  const from = start + head;
  const to = end - tail;
  const insert = text.slice(head, text.length - tail);
  if (from === to && insert === "") {
    return;
  }
  source.focus({ preventScroll: true });
  source.setSelectionRange(from, to);
  const done = insert === "" ? document.execCommand("delete") : document.execCommand("insertText", false, insert);
  if (!done) {
    source.setRangeText(insert, from, to, "end");
    edited();
  }
  // The caret after the whole text put in (the part replaced may end before it)
  source.setSelectionRange(start + text.length, start + text.length);
  showCursor();
}

// The end of the selection that counts its lines: a selection that ends at a line's start leaves
// that line out
function selectionLast() {
  const { selectionStart: start, selectionEnd: end } = source;
  return end > start && source.value[end - 1] === "\n" ? end - 1 : end;
}

// The lines of the selection when it spans more than one line: `{ start, end }`, the offset of
// the first line's start and of the last line's end, or null
function selectedLines() {
  const start = source.selectionStart;
  const last = selectionLast();
  if (last <= start || source.value.lastIndexOf("\n", last - 1) < start) {
    return null;
  }
  return linesAround(start, last);
}

// The lines of the selection, or the caret's line
function selectionOrCaretLines() {
  return linesAround(source.selectionStart, selectionLast());
}

// The lines from the one of `start` to the one of `end`: the offset of the first line's start and
// of the last line's end
function linesAround(start, end) {
  const text = source.value;
  const lineEnd = text.indexOf("\n", end);
  return { start: lineStartOf(text, start), end: lineEnd < 0 ? text.length : lineEnd };
}

// The offset of the start of the line of `at` in `text` (lastIndexOf takes a negative offset as
// 0, so a text that starts with "\n" needs `at` 0 apart)
function lineStartOf(text, at) {
  return at === 0 ? 0 : text.lastIndexOf("\n", at - 1) + 1;
}

// Rewrites each line of `lines` (the range of linesAround) with `change`, which gives for a line
// the edit `{ at, remove, insert }` (in the line) or null, and keeps the selection over the same
// text: its ends move with the text before them (an end at an edit's offset stays before the
// inserted text when the selection is not empty and it is the selection's start)
function rewriteLines(lines, change) {
  const text = source.value;
  const edits = [];
  let at = lines.start;
  for (const line of text.slice(lines.start, lines.end).split("\n")) {
    const edit = change(line);
    if (edit !== null) {
      edits.push({ at: at + edit.at, remove: edit.remove, insert: edit.insert });
    }
    at += line.length + 1;
  }
  let next = "";
  let from = lines.start;
  for (const edit of edits) {
    next += text.slice(from, edit.at) + edit.insert;
    from = edit.at + edit.remove;
  }
  next += text.slice(from, lines.end);
  const { selectionStart: start, selectionEnd: end, selectionDirection: direction } = source;
  const collapsed = start === end;
  const move = (x, isStart) => {
    let shift = 0;
    for (const edit of edits) {
      if (edit.at < x || (edit.at === x && (collapsed || !isStart))) {
        shift += edit.insert.length - Math.min(edit.remove, x - edit.at);
      }
    }
    return x + shift;
  };
  const [newStart, newEnd] = [move(start, true), move(end, false)];
  replaceText(lines.start, lines.end, next);
  source.setSelectionRange(newStart, newEnd, direction);
}

// Tab with lines selected: indents each line that is not empty by INDENT
function indentLines() {
  rewriteLines(selectedLines(), (line) => (line === "" ? null : { at: 0, remove: 0, insert: INDENT }));
}

// Shift+Tab: takes up to INDENT (or a tab) from the start of each line of the selection, or of
// the caret's line
function outdentLines() {
  const lines = selectionOrCaretLines();
  rewriteLines(lines, (line) => {
    const remove = line.startsWith("\t") ? 1 : line.startsWith(INDENT) ? INDENT.length : line.startsWith(" ") ? 1 : 0;
    return remove === 0 ? null : { at: 0, remove, insert: "" };
  });
}

// Ctrl+/: comments out each line of the selection (or the caret's line) with `// ` at the least
// indentation of the lines that are not blank, or, when each of those lines already starts with
// `//` after its indentation, takes `//` and one space after it away. Blank lines are left as
// they are, unless every line is blank.
function toggleComments() {
  const lines = selectionOrCaretLines();
  const all = source.value.slice(lines.start, lines.end).split("\n");
  const blank = (line) => line.trim() === "";
  const indentOf = (line) => line.length - line.trimStart().length;
  const allBlank = all.every(blank);
  const counted = allBlank ? all : all.filter((line) => !blank(line));
  if (!allBlank && counted.every((line) => line.trimStart().startsWith("//"))) {
    rewriteLines(lines, (line) => {
      if (blank(line)) {
        return null;
      }
      const at = indentOf(line);
      return { at, remove: line[at + 2] === " " ? 3 : 2, insert: "" };
    });
  } else {
    const at = Math.min(...counted.map(indentOf));
    rewriteLines(lines, (line) => (allBlank || !blank(line) ? { at, remove: 0, insert: "// " } : null));
  }
}

// Enter: a line break and the indentation of the caret's line (up to the caret)
function newLine() {
  const text = source.value;
  const start = lineStartOf(text, source.selectionStart);
  let end = start;
  while (end < source.selectionStart && (text[end] === " " || text[end] === "\t")) {
    end++;
  }
  replaceText(source.selectionStart, source.selectionEnd, `\n${text.slice(start, end)}`);
}

// Puts `text` in the field
function setSource(text) {
  source.value = text;
  recolor();
  showCursor();
}

// Shows the line and the column of the caret (from 1; the column counts code points)
function showCursor() {
  const at = source.selectionDirection === "backward" ? source.selectionStart : source.selectionEnd;
  const before = source.value.slice(0, at);
  const lineStart = before.lastIndexOf("\n") + 1;
  // The line breaks before the caret, counted without an array of the lines
  let line = 1;
  for (let i = before.indexOf("\n"); i !== -1; i = before.indexOf("\n", i + 1)) {
    line++;
  }
  const column = [...before.slice(lineStart)].length + 1;
  cursor.textContent = `Ln ${line}, Col ${column}`;
}

// Keeps the text of the field in the project: a source, or data or a file of `web/` changed in
// the field (those only shown are kept byte for byte)
function keepSource() {
  if (project === null || shownFile === null) {
    return;
  }
  if (isSource(shownFile)) {
    project.sources.set(shownFile, source.value);
  } else if (shownText !== null && source.value !== shownText) {
    filesIn(shownFile).set(shownFile, encoder.encode(source.value));
    shownText = source.value;
  }
}

// Shows the file `path` of the project in the field: a source, data or a file of `web/` as UTF-8
// text, or else said to be binary in a read-only field
function showFile(path) {
  keepSource();
  shownFile = path;
  shownText = null;
  source.readOnly = false;
  source.placeholder = "";
  if (isSource(path)) {
    setSource(project.sources.get(path) ?? "");
  } else {
    const bytes = filesIn(path).get(path);
    try {
      setSource(utf8.decode(bytes));
      // The field gives its line breaks back as "\n": data only shown are compared with that
      shownText = source.value;
    } catch {
      source.readOnly = true;
      source.placeholder = `${path} is not UTF-8 text (${bytes.length} bytes): it is not shown.`;
      setSource("");
    }
  }
  showTree();
}

// The order of the tree: part by part, the folders before the files, the names without the case
// first (two paths never differ only in the case: 8.5)
function compareTreePaths(a, b) {
  const pa = a.split("/");
  const pb = b.split("/");
  for (let i = 0; i < Math.min(pa.length, pb.length); i++) {
    if (pa[i] !== pb[i]) {
      const folderA = i < pa.length - 1;
      const folderB = i < pb.length - 1;
      if (folderA !== folderB) {
        return folderA ? -1 : 1;
      }
      const x = pa[i].toLowerCase();
      const y = pb[i].toLowerCase();
      if (x !== y) {
        return x < y ? -1 : 1;
      }
      return pa[i] < pb[i] ? -1 : 1;
    }
  }
  return pa.length - pb.length;
}

// Puts the files of the project in the order of the tree, which the export keeps (8.2)
function sortProject() {
  const sorted = (files) => new Map([...files].sort(([a], [b]) => compareTreePaths(a, b)));
  project.sources = sorted(project.sources);
  project.data = sorted(project.data);
  project.web = sorted(project.web);
}

// The item of a folder of the tree: its name and the list of what it holds
function folderItem(name, list) {
  const item = document.createElement("li");
  const label = document.createElement("span");
  label.className = "folder-name";
  label.textContent = name;
  item.append(label, list);
  return item;
}

// The list of the files `paths` (in the order of the tree) under the folder `prefix`
function folderList(paths, prefix) {
  const list = document.createElement("ul");
  let i = 0;
  while (i < paths.length) {
    const rest = paths[i].slice(prefix.length);
    const slash = rest.indexOf("/");
    if (slash < 0) {
      list.append(fileItem(paths[i], rest));
      i++;
      continue;
    }
    const folder = prefix + rest.slice(0, slash + 1);
    const inside = [];
    while (i < paths.length && paths[i].startsWith(folder)) {
      inside.push(paths[i++]);
    }
    list.append(folderItem(rest.slice(0, slash + 1), folderList(inside, folder)));
  }
  return list;
}

// The item of the file `path` of the tree, `name` its last part: a button that shows it
function fileItem(path, name) {
  const item = document.createElement("li");
  const button = document.createElement("button");
  button.type = "button";
  button.className = "tree-file";
  button.dataset.path = path;
  button.title = path;
  const label = document.createElement("span");
  label.className = "name";
  label.textContent = name;
  button.append(label);
  if (path === project.main) {
    button.dataset.entry = "1";
    const mark = document.createElement("span");
    mark.className = "entry-mark";
    mark.textContent = "ENTRY";
    mark.title = "The program that runs";
    button.append(mark);
  }
  if (path === shownFile) {
    button.setAttribute("aria-current", "true");
  }
  button.onclick = () => showFile(path);
  item.append(button);
  return item;
}

// Shows the tree of the project's files (`src/`, `data/`, then `web/`) and the name of the file
// shown
function showTree() {
  fileTree.replaceChildren(
    folderItem(SOURCE_FOLDER, folderList([...project.sources.keys()], SOURCE_FOLDER)),
    folderItem(DATA_FOLDER, folderList([...project.data.keys()], DATA_FOLDER)),
    folderItem(WEB_FOLDER, folderList([...project.web.keys()], WEB_FOLDER)),
  );
  fileName.textContent = shownFile ?? "";
  updateFileButtons();
  showPageButton();
}

// Shows "Open page" for a project with `web/` (6.11), or, on a page without the preview, says once
// for the project where its page opens
function showPageButton() {
  const pages = project.web.size > 0;
  openPageButton.hidden = !(previewable && pages);
  if (pages && !previewable && !pagesTold) {
    pagesTold = true;
    show(
      "status",
      "The project has web/: its page opens in the Playground of a web server (https, or http on localhost), " +
        `or from the Build of web served over HTTP: ${unpreviewableWhy()}.\n`,
    );
  }
}

// Shows or hides the tree (the button "Files"; narrow screens start with it hidden)
function setTreeShown(shown) {
  tree.hidden = !shown;
  filesToggle.setAttribute("aria-expanded", String(shown));
}

// Makes `next` the project of the page and shows its program
function setProject(next) {
  forgetAllMarks();
  pagesTold = false;
  project = { web: new Map(), ...next };
  sortProject();
  shownFile = null;
  showFile(project.main);
}

// The paths of all the files of the project
function projectPaths() {
  return [...project.sources.keys(), ...project.data.keys(), ...project.web.keys()];
}

// Why `path` cannot be a file of the project under `folder` beside its files other than
// `except`, or null (docs/spec/playground.md 8.5)
function pathError(path, folder, except = null) {
  const others = projectPaths().filter((p) => p !== except);
  return projectPathError(path, folder, others);
}

// A name refused on the page: the reason in the output and `text` in the status line (6.3)
function refuse(path, error, text) {
  clearOutput();
  show("stderr", `"${path}" ${error}.\n`);
  status.textContent = text;
  status.className = "error";
}

// A change of the project's files done: `text` in the status line
function changed(text) {
  status.textContent = text;
  status.className = "ok";
}

// The first name `<stem><n><extension>` under `folder` not in the project
function freeName(folder, stem, extension) {
  for (let n = 1; ; n++) {
    const name = `${stem}${n}${extension}`;
    if (pathError(folder + name, folder) === null) {
      return name;
    }
  }
}

// Adds a unit under src/ with the name asked (".pas" added when missing), holding the frame of
// a unit of the name its path gives (docs/spec/units.md 2.2: `src/a/b.pas` is `a.b`)
function addUnit() {
  const answer = prompt('The name of the unit, under src/ (".pas" is added when missing):', freeName(SOURCE_FOLDER, "Unit", ".pas"));
  if (answer === null || answer.trim() === "") {
    return;
  }
  let file = answer.trim();
  if (!file.toLowerCase().endsWith(".pas")) {
    file += ".pas";
  }
  const path = SOURCE_FOLDER + file;
  const error = pathError(path, SOURCE_FOLDER);
  if (error !== null) {
    refuse(path, error, "The unit was not added.");
    return;
  }
  if (file.slice(file.lastIndexOf("/") + 1) === ".pas") {
    refuse(path, 'has no name before ".pas"', "The unit was not added.");
    return;
  }
  // The folders joined by "." and the file's name without ".pas"
  const name = file.slice(0, -".pas".length).replaceAll("/", ".");
  keepSource();
  project.sources.set(path, `unit ${name};\n\ninterface\n\nimplementation\n\nend.\n`);
  sortProject();
  showFile(path);
  changed(`Added ${path}.`);
}

// Adds an empty data file under data/ with the name asked
function addData() {
  const answer = prompt("The name of the data file, under data/:", freeName(DATA_FOLDER, "file", ".txt"));
  if (answer === null || answer.trim() === "") {
    return;
  }
  const path = DATA_FOLDER + answer.trim();
  const error = pathError(path, DATA_FOLDER);
  if (error !== null) {
    refuse(path, error, "The data file was not added.");
    return;
  }
  keepSource();
  project.data.set(path, new Uint8Array());
  sortProject();
  showFile(path);
  changed(`Added ${path}.`);
}

// Adds an empty file of the page under web/ with the name asked (`index.html` first)
function addWeb() {
  const free = pathError(`${WEB_FOLDER}index.html`, WEB_FOLDER) === null ? "index.html" : freeName(WEB_FOLDER, "page", ".html");
  const answer = prompt("The name of the file, under web/:", free);
  if (answer === null || answer.trim() === "") {
    return;
  }
  const path = WEB_FOLDER + answer.trim();
  const error = pathError(path, WEB_FOLDER);
  if (error !== null) {
    refuse(path, error, "The file was not added.");
    return;
  }
  keepSource();
  project.web.set(path, new Uint8Array());
  sortProject();
  showFile(path);
  changed(`Added ${path}.`);
}

// Adds the files chosen on the device under web/ with their names (images and other files that
// are not text too); none is added when one of the names is refused
async function uploadFiles(files) {
  const added = [];
  for (const file of files) {
    const path = WEB_FOLDER + file.name;
    const others = [...projectPaths(), ...added.map(([p]) => p)];
    const error = projectPathError(path, WEB_FOLDER, others);
    if (error !== null) {
      refuse(path, error, "The files were not added.");
      return;
    }
    added.push([path, file]);
  }
  if (added.length === 0) {
    return;
  }
  const target = project;
  const read = await Promise.all(added.map(async ([path, file]) => [path, new Uint8Array(await file.arrayBuffer())]));
  // The project was replaced while the files were read (an example chosen, a zip imported): the
  // names were not checked against the new one, so the files are not added to it
  if (project !== target) {
    return;
  }
  keepSource();
  for (const [path, bytes] of read) {
    project.web.set(path, bytes);
  }
  sortProject();
  showFile(read[read.length - 1][0]);
  changed(read.length === 1 ? `Added ${read[0][0]}.` : `Added ${read.length} files to web/.`);
}

// Gives the file shown the path asked, in the same folder (the text is not changed: a unit keeps
// the name it declares)
function renameFile() {
  const from = shownFile;
  const answer = prompt(`The new path of ${from}:`, from);
  if (answer === null || answer.trim() === "" || answer.trim() === from) {
    return;
  }
  const path = answer.trim();
  const folder = folderOf(from);
  // The entry stays a program file (Make entry takes only those)
  const error =
    pathError(path, folder, from) ?? (from === project.main && !isProgramFile(path) ? 'does not end with ".pas" (the entry is a Pascal source)' : null);
  if (error !== null) {
    refuse(path, error, "The file was not renamed.");
    return;
  }
  keepSource();
  forgetMarks(from);
  const files = filesIn(from);
  files.set(path, files.get(from));
  files.delete(from);
  if (project.main === from) {
    project.main = path;
  }
  sortProject();
  shownFile = null;
  showFile(path);
  changed(`Renamed ${from} to ${path}.`);
}

// Deletes the file shown, once confirmed; the entry is not deleted
function deleteFile() {
  const path = shownFile;
  if (path === project.main || !confirm(`Delete ${path}?`)) {
    return;
  }
  forgetMarks(path);
  filesIn(path).delete(path);
  shownFile = null;
  showFile(project.main);
  changed(`Deleted ${path}.`);
}

// Makes the program shown the entry, the program that runs and that the export names (8.2)
function makeEntry() {
  project.main = shownFile;
  showTree();
  changed(`${shownFile} is the entry.`);
}

// The project as the Worker takes it: objects of path -> text / bytes
function projectMessage() {
  keepSource();
  return {
    name: project.name,
    main: project.main,
    sources: Object.fromEntries(project.sources),
    data: Object.fromEntries(project.data),
    web: Object.fromEntries(project.web),
  };
}

// Opens (`true`) or folds the output to its title (6.7)
function setOutputShown(shown) {
  if (shown) {
    showPane("output");
  }
  openPane(shown);
}

// Opens or folds the pane of the output, whichever of the output and the preview it shows
function openPane(shown) {
  main.classList.toggle("folded", !shown);
  outputToggle.setAttribute("aria-expanded", String(shown));
  // The folded output cannot be resized
  splitter.tabIndex = shown ? 0 : -1;
  splitter.setAttribute("aria-hidden", String(!shown));
}

// The share of the source (MIN_SPLIT to MAX_SPLIT), as the splitter set it
function setSplit(split, keep) {
  // In hundredths: the steps of the keys keep no error of the floating point (0.39999999999999997)
  const share = Math.round(Math.min(MAX_SPLIT, Math.max(MIN_SPLIT, split)) * 100) / 100;
  main.style.setProperty("--source-fr", `${share}fr`);
  main.style.setProperty("--output-fr", `${1 - share}fr`);
  splitter.setAttribute("aria-valuenow", String(Math.round(share * 100)));
  splitter.dataset.split = String(share);
  if (keep) {
    try {
      localStorage.setItem(SPLIT_KEY, String(share));
    } catch {}
  }
}

// Whether the panes lie one over the other (the narrow layout of index.html)
const stacked = () => matchMedia(NARROW_SCREEN).matches;

// Resizes the panes while the splitter is dragged (with a mouse, a pen or a finger)
function dragSplitter(e) {
  // Only the main button of a mouse, or the first finger
  if (main.classList.contains("folded") || !e.isPrimary || e.button !== 0) {
    return;
  }
  e.preventDefault();
  splitter.setPointerCapture(e.pointerId);
  splitter.classList.add("dragging");
  const box = main.getBoundingClientRect();
  const move = (m) => {
    const split = stacked() ? (m.clientY - box.top) / box.height : (m.clientX - box.left) / box.width;
    setSplit(split, false);
  };
  const end = () => {
    splitter.classList.remove("dragging");
    splitter.removeEventListener("pointermove", move);
    splitter.removeEventListener("pointerup", end);
    splitter.removeEventListener("pointercancel", end);
    setSplit(Number(splitter.dataset.split), true);
  };
  splitter.addEventListener("pointermove", move);
  splitter.addEventListener("pointerup", end);
  splitter.addEventListener("pointercancel", end);
}

// The arrow keys on the splitter move it by SPLIT_STEP; Home and End to the bounds
function splitterKey(e) {
  const split = Number(splitter.dataset.split);
  const back = stacked() ? "ArrowUp" : "ArrowLeft";
  const forth = stacked() ? "ArrowDown" : "ArrowRight";
  const next = { [back]: split - SPLIT_STEP, [forth]: split + SPLIT_STEP, Home: MIN_SPLIT, End: MAX_SPLIT }[e.key];
  if (next !== undefined) {
    e.preventDefault();
    setSplit(next, true);
  }
}

// Opens or closes the menu of narrow screens
function setMenuOpen(open) {
  menu.classList.toggle("open", open);
  menuToggle.setAttribute("aria-expanded", String(open));
}

// Adds `text` to the output, which opens and takes the place of the preview: a message of the
// page must be seen
function show(kind, text) {
  setOutputShown(true);
  return append(kind, text);
}

// Adds a line the program wrote to the output, which opens; the preview stays if it is shown (the
// lines its requests make the server write must not take its place)
function showProgramOutput(kind, text) {
  openPane(true);
  return append(kind, text);
}

// Adds `text` to the output in a span of the class `kind`
function append(kind, text) {
  const span = document.createElement("span");
  span.className = kind;
  span.textContent = text;
  output.append(span);
  output.scrollTop = output.scrollHeight;
  return span;
}

function clearOutput() {
  forgetAllMarks();
  if (shownFile !== null) {
    showGutter();
  }
  output.replaceChildren();
  delete output.dataset.exitCode;
  delete output.dataset.restarted;
  status.textContent = "";
  status.className = "";
}

// Shows the rendered diagnostics, each in a span of the class of its severity. Those with a
// position in a file of the project mark it (6.8): their span has the path in `dataset.file` and
// goes to the position when clicked (or with Enter on it).
function showDiagnostics(diagnostics) {
  for (const d of diagnostics.diagnostics) {
    const span = show(`diagnostic ${d.severity}`, `${d.rendered}\n`);
    const primary = d.primary;
    if (
      primary === null ||
      !(project.sources.has(primary.file) || project.data.has(primary.file) || project.web.has(primary.file)) ||
      (inputAt.get(primary.file) ?? 0) > sentAt
    ) {
      continue;
    }
    const mark = { id: nextMarkId++, severity: d.severity, code: d.code, message: d.message, primary, span };
    if (!marks.has(primary.file)) {
      marks.set(primary.file, []);
    }
    marks.get(primary.file).push(mark);
    span.dataset.file = primary.file;
    span.tabIndex = 0;
    span.title = `Go to ${primary.file}:${primary.line}:${primary.column}`;
    span.onclick = () => goTo(mark);
    span.onkeydown = (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        goTo(mark);
      }
    };
  }
  showGutter();
}

// The run ended: `code` for `#output`'s `dataset.exitCode`, and the status line
function ended(code, text) {
  clearTimeout(stopTimer);
  stopTimer = null;
  output.dataset.exitCode = code;
  status.textContent = text;
  status.className = code === "0" ? "ok" : "error";
  setState("idle");
}

function startWorker() {
  setState("loading");
  status.textContent = "Loading…";
  const made =
    embedded === null
      ? new Worker(new URL("worker.js", import.meta.url), { type: "module" })
      : new Worker(embedded.workerUrl);
  worker = made;
  // A message the Worker posted before it was ended may still arrive: only the current one counts
  made.onmessage = ({ data }) => {
    if (made === worker) {
      receive(data);
    }
  };
  made.onerror = (e) => {
    if (made !== worker) {
      return;
    }
    show("stderr", `${e.message ?? "the worker failed"}\n`);
    if (document.body.dataset.state === "loading") {
      // Making it again would fail the same way
      status.textContent = "The Playground cannot be loaded.";
      return;
    }
    restart();
    output.dataset.exitCode = "fatal";
    status.textContent = "The worker failed and was made again.";
  };
  // The Playground's module is compiled already when the Worker is made again: its bytes are not
  // copied to the Worker then
  const init = embedded === null ? null : module === null ? embedded.init : { ...embedded.init, playground: null };
  made.postMessage({ type: "init", module, embedded: init });
}

// Ends the Worker and makes another: after a program that did not stop, or a fatal error
function restart() {
  if (processItems.size === 0) {
    worker.terminate();
  } else {
    // The Workers of the children go first: the browser may keep those of a Worker terminated with
    // others under it (puy.js, WORKER_GONE_MS). It runs nothing meanwhile, and is not heard any more
    const old = worker;
    let timer = setTimeout(() => old.terminate(), WORKER_ANSWER_MS);
    old.onmessage = ({ data }) => {
      if (data.type === "ending") {
        clearTimeout(timer);
        timer = setTimeout(() => old.terminate(), WORKER_END_MS);
      }
    };
    old.onerror = null;
    old.postMessage({ type: "end" });
  }
  output.dataset.restarted = "1";
  endRelays("the worker was restarted");
  showPorts([]);
  // The children ended with the Worker
  showProcesses([]);
  startWorker();
}

// Ends the requests relayed to the Worker, no server taking them any more (6.10): those without
// the head of their response are answered 503, the others' bodies fail with `message`
function endRelays(message) {
  for (const relay of relays) {
    relay.sw.postMessage(relay.head ? { type: "error", message } : { type: "unserved" });
    relay.sw.close();
    relay.worker.close();
  }
  relays.clear();
}

// Shows `pane` ("output" or "preview") in the pane of the output, the tab of the other one
// shown as not chosen (6.7, 6.10)
function showPane(pane) {
  const previewing = pane === "preview";
  outputPane.classList.toggle("previewing", previewing);
  outputToggle.setAttribute("aria-current", String(!previewing));
  previewTab.setAttribute("aria-current", String(previewing));
}

// The ports the program serves on (6.10): a button to open each in the preview, or, on a page
// that has no preview, a line in the output that says so (once a run)
function showPorts(ports) {
  portsBox.dataset.ports = ports.join(" ");
  if (!previewable) {
    if (ports.length > 0 && !unpreviewableTold) {
      unpreviewableTold = true;
      const where = ports.length === 1 ? `port ${ports[0]}` : `ports ${ports.join(", ")}`;
      show(
        "status",
        `The program serves on ${where}. Its preview needs the Playground of a web server (https, or http on localhost): ${unpreviewableWhy()}.\n`,
      );
    }
    return;
  }
  portsBox.replaceChildren(
    ...ports.map((port) => {
      const button = document.createElement("button");
      button.className = "small";
      button.dataset.port = String(port);
      button.textContent = `Open port ${port}`;
      button.title = `Open the pages of the server on port ${port}`;
      button.onclick = () => openPreview(port);
      return button;
    }),
  );
}

// The rows of the processes shown (6.12), by PID: `{ row, radio, state, time, started }`, and the
// timer that keeps their times
const processItems = new Map();
let processTimer = null;

// Shows the processes of the program (6.12) while it has children: a tree by who started whom,
// each with its state, its time and its arguments. The one chosen stays chosen while it runs.
function showProcesses(processes) {
  const shown = processes.length > 1 ? processes : [];
  const atEnd = output.scrollHeight - output.scrollTop - output.clientHeight < 2;
  const pids = new Set(shown.map((p) => p.pid));
  for (const pid of processItems.keys()) {
    if (!pids.has(pid)) {
      processItems.delete(pid);
    }
  }
  const rows = [];
  const add = (parent, depth) => {
    for (const p of shown) {
      if (p.ppid !== parent) {
        continue;
      }
      if (!processItems.has(p.pid)) {
        processItems.set(p.pid, processItem(p, depth));
      }
      const item = processItems.get(p.pid);
      item.state.textContent = p.state;
      rows.push(item.row);
      add(p.pid, depth + 1);
    }
  };
  // The first process, which the program is, has no parent
  add(0, 0);
  // Only when the rows changed: one put again under the pointer would lose its click
  if (rows.length !== processRows.children.length || rows.some((row, i) => row !== processRows.children[i])) {
    // It takes the focus from the row that has it
    const focused = processRows.contains(document.activeElement) ? document.activeElement : null;
    processRows.replaceChildren(...rows);
    focused?.focus({ preventScroll: true });
  }
  processesBox.hidden = rows.length === 0;
  if (atEnd) {
    // The list takes its room from the output, whose last lines stay in sight
    output.scrollTop = output.scrollHeight;
  }
  showProcessTimes();
  showSignalButtons();
  if (rows.length === 0) {
    clearInterval(processTimer);
    processTimer = null;
  } else {
    processTimer ??= setInterval(showProcessTimes, PROCESS_TIME_MS);
  }
}

// The row of the process `p`, `depth` parents under the program
function processItem(p, depth) {
  const row = document.createElement("tr");
  row.dataset.pid = String(p.pid);
  const cell = (text) => {
    const td = document.createElement("td");
    td.textContent = text;
    row.append(td);
    return td;
  };
  const radio = document.createElement("input");
  radio.type = "radio";
  radio.name = "process";
  radio.value = String(p.pid);
  radio.onchange = showSignalButtons;
  const label = document.createElement("label");
  label.append(radio, String(p.pid));
  label.style.paddingLeft = `${depth}rem`;
  cell("").append(label);
  cell(p.ppid === 0 ? "" : String(p.ppid));
  const state = cell(p.state);
  const time = cell("");
  // An argument that would not be seen as one is quoted
  cell(p.ppid === 0 && p.args.length === 0 ? "(the program)" : p.args.map((a) => (/^[^\s"]+$/.test(a) ? a : JSON.stringify(a))).join(" "));
  row.onclick = () => {
    radio.checked = true;
    showSignalButtons();
  };
  return { row, radio, state, time, started: p.started };
}

function showProcessTimes() {
  for (const { time, started } of processItems.values()) {
    // Rounded down, so that a minute is never shown as 60.0 s
    const seconds = Math.floor(Math.max(0, Date.now() - started) / 100) / 10;
    time.textContent =
      seconds < 60 ? `${seconds.toFixed(1)} s` : `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;
  }
}

// The PID of the process chosen, or null
function chosenProcess() {
  for (const [pid, { radio }] of processItems) {
    if (radio.checked) {
      return pid;
    }
  }
  return null;
}

function showSignalButtons() {
  terminateButton.disabled = killButton.disabled = chosenProcess() === null;
}

function signalProcess(signal) {
  const pid = chosenProcess();
  if (pid !== null) {
    worker.postMessage({ type: "signal", pid, signal });
  }
}

// Why this page has no preview (6.10, 6.11)
function unpreviewableWhy() {
  return embedded !== null
    ? "this page opens from a file"
    : !window.isSecureContext
      ? "this page is not on a secure origin"
      : "this browser gives this page no service worker";
}

// Registers the Service Worker of the preview (each time: a new version takes the place of the
// old one) and waits until it is active. The Playground's page is out of its scope.
async function previewWorker() {
  const registration = await navigator.serviceWorker.register(new URL("preview-sw.js", import.meta.url), {
    scope: new URL("preview/", import.meta.url).href,
    updateViaCache: "none",
  });
  const sw = registration.installing ?? registration.waiting ?? registration.active;
  if (sw.state === "activated") {
    return;
  }
  await new Promise((resolve, reject) => {
    sw.addEventListener("statechange", () => {
      if (sw.state === "activated") {
        resolve();
      } else if (sw.state === "redundant") {
        reject(new Error("the service worker of the preview was not installed"));
      }
    });
  });
}

// Opens the pages of the server on `port` (or, with "app", the page of the Web app preview) in the
// preview; whether it opened. The page shown again is loaded again.
async function openPreview(port) {
  try {
    await previewWorker();
  } catch (e) {
    show("stderr", `The preview cannot be opened: ${e?.message ?? e}\n`);
    return false;
  }
  const url = new URL(`preview/${session}/${port}/`, import.meta.url).href;
  previewFrame.hidden = false;
  let reloaded = false;
  if (previewFrame.src === url) {
    try {
      previewFrame.contentWindow.location.replace(url);
      reloaded = true;
    } catch {
      // The frame went to a page of another origin: it is given the URL again
    }
  }
  if (!reloaded) {
    previewFrame.src = url;
  }
  previewNewTab.href = url;
  previewNewTab.hidden = false;
  previewTab.hidden = false;
  showPane("preview");
  openPane(true);
  return true;
}

// The types of the files of the Web app preview, by their extensions (the case ignored)
const CONTENT_TYPES = new Map([
  ["html", "text/html; charset=utf-8"],
  ["htm", "text/html; charset=utf-8"],
  ["js", "text/javascript; charset=utf-8"],
  ["mjs", "text/javascript; charset=utf-8"],
  ["css", "text/css; charset=utf-8"],
  ["json", "application/json"],
  ["txt", "text/plain; charset=utf-8"],
  ["svg", "image/svg+xml"],
  ["png", "image/png"],
  ["jpg", "image/jpeg"],
  ["jpeg", "image/jpeg"],
  ["gif", "image/gif"],
  ["webp", "image/webp"],
  ["ico", "image/x-icon"],
  ["wasm", "application/wasm"],
]);

// Answers on `sw` the request of the Web app preview `request` with a file of the folder built by
// "Open page" (6.11): `index.html` for a folder, 404 for a file it does not have, 405 for a method
// other than GET and HEAD. The body is one piece, sent at the first pull.
function answerApp(sw, request) {
  const head = (status, type, extra = []) =>
    sw.postMessage({ type: "head", status, statusText: "", headers: [["Content-Type", type], ["Cache-Control", "no-store"], ...extra] });
  const text = (status, body, extra) => {
    head(status, "text/plain; charset=utf-8", extra);
    return encoder.encode(body);
  };
  let body;
  if (request.method !== "GET" && request.method !== "HEAD") {
    body = text(405, `${request.method} is not allowed: the preview serves the files of the page.\n`, [["Allow", "GET, HEAD"]]);
  } else if (appFiles === null) {
    body = text(404, "The page is not built: open it again from the Playground.\n");
  } else {
    let path;
    try {
      path = new URL(request.url).pathname.slice(1).split("/").map(decodeURIComponent).join("/");
    } catch {
      path = null;
    }
    if (path !== null && (path === "" || path.endsWith("/"))) {
      path += "index.html";
    }
    const bytes = path === null ? undefined : appFiles.get(path);
    if (bytes === undefined) {
      body = text(404, `Not found: ${path ?? request.url}\n`);
    } else {
      const dot = path.lastIndexOf(".");
      const type = dot < path.lastIndexOf("/") + 1 ? null : CONTENT_TYPES.get(path.slice(dot + 1).toLowerCase());
      head(200, type ?? "application/octet-stream");
      body = bytes;
    }
  }
  let sent = false;
  sw.onmessage = ({ data }) => {
    if (data.type === "pull" && !sent) {
      sent = true;
      sw.postMessage({ type: "chunk", bytes: body });
    } else {
      if (data.type === "pull") {
        sw.postMessage({ type: "end" });
      }
      sw.close();
    }
  };
}

// Compiles the program as the Build of `web` does, and opens the folder in the preview (6.11)
function openPage() {
  clearOutput();
  setState("busy");
  status.textContent = "Building the page…";
  sentAt = inputs;
  worker.postMessage({ type: "preview", project: projectMessage(), memoryLimit: Number(memorySelect.value) * 1024 * 1024 });
}

// The folder of "Open page" made, or why not (6.11)
async function previewed({ ok, files, diagnostics, message }) {
  if (!ok) {
    show("stderr", `${message}\n`);
    done("The page was not opened.", false);
    return;
  }
  showDiagnostics(diagnostics);
  if (files === null) {
    done("The program does not compile: the page was not opened.", false);
    return;
  }
  appFiles = new Map(files);
  if (await openPreview("app")) {
    done("Opened the page.", true);
  } else {
    done("The page was not opened.", false);
  }
}

// Answers the Service Worker of the preview (6.10, preview-sw.js): whether this tab owns the
// session, and, if it does, relays the request to the Worker and its answer back.
function previewMessage({ data, ports: [sw] }) {
  if (data?.type !== "puy-preview" || sw === undefined) {
    return;
  }
  const owner = data.session === session;
  sw.postMessage({ type: "owner", owner });
  if (!owner) {
    sw.close();
    return;
  }
  sw.onmessage = ({ data: request }) => {
    if (request.type !== "request") {
      return;
    }
    // The Web app preview: the page answers from the folder it holds
    if (request.port === null) {
      answerApp(sw, request);
      return;
    }
    const { port1, port2 } = new MessageChannel();
    const relay = { sw, worker: port1, head: false };
    relays.add(relay);
    // "pull" and "cancel" go to the Worker; a cancel ends the request
    sw.onmessage = ({ data: message }) => {
      port1.postMessage(message);
      if (message.type === "cancel") {
        relays.delete(relay);
        sw.close();
        port1.close();
      }
    };
    port1.onmessage = ({ data: message }) => {
      relay.head ||= message.type === "head";
      sw.postMessage(message);
      if (PREVIEW_ENDS.has(message.type)) {
        relays.delete(relay);
        sw.close();
        port1.close();
      }
    };
    worker.postMessage(request, request.body === null ? [port2] : [port2, request.body]);
  };
}

function receive(data) {
  switch (data.type) {
    case "ready":
      module = data.module;
      if (document.body.dataset.state === "loading") {
        // Keep the status of the run that made the Worker again
        if (status.textContent === "Loading…") {
          status.textContent = "";
        }
        setState("idle");
      }
      break;
    case "diagnostics":
      showDiagnostics(data.diagnostics);
      break;
    case "output":
      showProgramOutput(data.kind, data.text);
      break;
    case "ports":
      showPorts(data.ports);
      break;
    case "processes":
      showProcesses(data.processes);
      break;
    case "exit":
      if (data.exitCode === null) {
        ended("none", "The program did not compile.");
      } else {
        ended(String(data.exitCode), `Exited with code ${data.exitCode}.`);
      }
      break;
    case "fatal":
      // The runtime of this Worker cannot be used any more (docs/spec/web.md 4.4)
      clearTimeout(stopTimer);
      restart();
      output.dataset.exitCode = "fatal";
      status.textContent = "Fatal error: the runtime was restarted.";
      status.className = "error";
      break;
    case "formatted":
      if (data.ok) {
        setSource(data.text);
        status.textContent = "Formatted.";
      } else {
        showDiagnostics(data.diagnostics);
        status.textContent = "The source was not formatted.";
        status.className = "error";
      }
      setState("idle");
      break;
    case "exported":
      exported(data);
      break;
    case "imported":
      imported(data);
      break;
    case "fetching":
      status.textContent = `Fetching the runtime of ${targetSelect.value}… ${megabytes(data.loaded)} of ${megabytes(data.total)}`;
      break;
    case "built":
      built(data);
      break;
    case "previewed":
      previewed(data);
      break;
    case "cleared":
      if (data.ok) {
        done(data.count === 0 ? "No runtimes were kept." : "Cleared the runtimes fetched.", true);
      } else {
        show("stderr", `${data.message}\n`);
        done("The runtimes were not cleared.", false);
      }
      break;
    case "failed":
      show("stderr", `${data.message}\n`);
      ended("fatal", "Failed.");
      break;
  }
}

// The end of an export or an import: the status line
function done(text, ok) {
  status.textContent = text;
  status.className = ok ? "ok" : "error";
  setState("idle");
}

// Downloads `bytes` as the file `name`
function download(bytes, name, type) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([bytes], { type }));
  link.download = name;
  document.body.append(link);
  link.click();
  link.remove();
  // The download has started from the URL: it may be let go a moment later
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}

function exported({ ok, zip, dist, standalone, diagnostics, distError, message }) {
  if (!ok) {
    show("stderr", `${message}\n`);
    done("The project was not exported.", false);
    return;
  }
  const file = `${project.name}.zip`;
  download(zip, file, "application/zip");
  if (distError) {
    showDiagnostics(diagnostics);
    show("stderr", `${distError}\n`);
    show("status", "The program was not built: the zip has no dist/.\n");
  } else if (!dist) {
    showDiagnostics(diagnostics);
    show("status", "The program does not compile: the zip has no dist/.\n");
  } else if (!standalone) {
    show("status", "The zip has no dist/standalone.html: one page that opens from file:// cannot read the files of web/.\n");
  }
  done(`Exported ${file}.`, true);
}

// A size in megabytes, with one decimal (`4.3 MB`)
function megabytes(bytes) {
  return `${(bytes / 1e6).toFixed(1)} MB`;
}

// The end of a Build (10.1): the file downloaded and what to do with it, the diagnostics of a
// program that does not compile, or why it was not built
function built({ ok, target, name, file, diagnostics, message, pages }) {
  if (!ok) {
    show("stderr", `${message}\n`);
    done("The program was not built.", false);
    return;
  }
  if (file === null) {
    showDiagnostics(diagnostics);
    done("The program does not compile: nothing was built.", false);
    return;
  }
  // Warnings are shown as with a run
  showDiagnostics(diagnostics);
  const types = { "web-standalone": "text/html", web: "application/zip" };
  download(file, name, types[target] ?? "application/octet-stream");
  const program = target === "web" ? name.slice(0, -"-web.zip".length) : name;
  if (target === "web-standalone") {
    show("status", `Built ${name} (${megabytes(file.length)}).\n`);
    show("note", "Open it in a browser, e.g. by double-clicking it: it runs from file:// without a server.\n");
    if (pages) {
      show("note", "The files of web/ are not in it: one page cannot read other files. Build web for the page of web/.\n");
    }
  } else if (target === "web") {
    show("status", `Built ${name} (${megabytes(file.length)}).\n`);
    show(
      "note",
      "Extract it and serve the folder over HTTP (it does not open from file://), e.g.\n" +
        `  cd ${program}\n  python3 -m http.server\nthen open http://localhost:8000/.\n`,
    );
  } else {
    show("status", `Built ${name} for ${target} (${megabytes(file.length)}).\n`);
    if (target.startsWith("windows-")) {
      show("note", "It is not signed: SmartScreen may warn the first time it runs\n(More info, then Run anyway).\n");
    } else if (target.startsWith("macos-")) {
      show(
        "note",
        "A download loses the permission to run, and macOS quarantines it. To run it:\n" +
          `  chmod +x ${name}\n  xattr -d com.apple.quarantine ${name}\n  ./${name}\n`,
      );
    } else {
      show("note", `A download loses the permission to run. To run it:\n  chmod +x ${name}\n  ./${name}\n`);
    }
  }
  // The notices of the crates linked into the runtime of the target, in its folder of the site (9.1;
  // the page of web-standalone has the runtime of web)
  const notices = document.createElement("a");
  const folder = target === "web-standalone" ? "web" : target;
  notices.href = new URL(`runtime/${folder}/THIRD-PARTY-NOTICES`, document.baseURI).href;
  notices.target = "_blank";
  notices.rel = "noopener";
  notices.textContent = "THIRD-PARTY-NOTICES";
  show("note", "The notices of the crates in the runtime: ").append(notices, "\n");
  if (embedded !== null) {
    show("note", "The native targets are built on the Playground of the site, or with puy build --compress.\n");
  }
  done(`Built ${name}.`, true);
}

function imported({ ok, project: p, message }) {
  if (!ok) {
    show("stderr", `${message}\n`);
    done("The zip was not imported.", false);
    return;
  }
  // A source that is not UTF-8 is read with U+FFFD in place of what is not, and said so: it
  // would be exported changed
  const strict = new TextDecoder("utf-8", { fatal: true });
  const lenient = new TextDecoder("utf-8");
  const notUtf8 = [];
  const text = (path, bytes) => {
    try {
      return strict.decode(bytes);
    } catch {
      notUtf8.push(path);
      return lenient.decode(bytes);
    }
  };
  setProject({
    name: p.name,
    main: p.main,
    sources: new Map(Object.entries(p.sources).map(([path, bytes]) => [path, text(path, bytes)])),
    data: new Map(Object.entries(p.data)),
    web: new Map(Object.entries(p.web)),
  });
  const plural = (n, what) => `${n} ${what}${n === 1 ? "" : "s"}`;
  const pages = project.web.size > 0 ? `, ${plural(project.web.size, "file")} of web/` : "";
  const counts = `${plural(project.sources.size, "source")}, ${plural(project.data.size, "data file")}${pages}`;
  show("status", `Imported the project ${p.name} (${counts}).\n`);
  if (p.skipped > 0) {
    show("status", `${p.skipped} other file${p.skipped === 1 ? " was" : "s were"} not imported.\n`);
  }
  for (const path of notUtf8) {
    show("stderr", `${path} is not UTF-8: what is not was replaced with U+FFFD.\n`);
  }
  if (p.puy !== VERSION) {
    show("status", `The zip was exported by Puy ${p.puy}; this is Puy ${VERSION}.\n`);
  }
  done(`Imported ${p.name}.`, true);
}

function run() {
  clearOutput();
  unpreviewableTold = false;
  setOutputShown(true);
  setState("running");
  status.textContent = "Running…";
  sentAt = inputs;
  worker.postMessage({
    type: "run",
    project: projectMessage(),
    memoryLimit: Number(memorySelect.value) * 1024 * 1024,
  });
}

function format() {
  clearOutput();
  setOutputShown(true);
  setState("running");
  status.textContent = "Formatting…";
  stopButton.disabled = true;
  sentAt = inputs;
  worker.postMessage({ type: "format", source: source.value, path: shownFile });
}

function exportProject() {
  clearOutput();
  setOutputShown(true);
  setState("busy");
  status.textContent = "Exporting…";
  sentAt = inputs;
  worker.postMessage({ type: "export", project: projectMessage() });
}

// Builds the program for the target chosen (10.1)
function buildProgram() {
  clearOutput();
  setOutputShown(true);
  setState("busy");
  status.textContent = "Building…";
  sentAt = inputs;
  worker.postMessage({ type: "build", project: projectMessage(), target: targetSelect.value });
}

// Deletes the runtimes the Builds fetched (10.1)
function clearRuntimes() {
  setState("busy");
  status.textContent = "Clearing the runtimes…";
  worker.postMessage({ type: "clear-runtimes" });
}

// Imports the zip the user chose, once the current project may be replaced
async function importProject(file) {
  if (file.size > MAX_ZIP_BYTES) {
    clearOutput();
    show("stderr", `${file.name} is larger than 64 MiB.\n`);
    done("The zip was not imported.", false);
    return;
  }
  if (!confirm(`Replace the current project with ${file.name}?`)) {
    return;
  }
  clearOutput();
  setOutputShown(true);
  setState("busy");
  status.textContent = "Importing…";
  const zip = new Uint8Array(await file.arrayBuffer());
  worker.postMessage({ type: "import", zip }, [zip.buffer]);
}

// Interrupts the program; a program still running a second later (it swallows EInterrupted, it
// watches SIGINT and goes on or takes longer to stop, or Rust is busy inside one call) ends with
// the Worker (docs/design/wasm.md 5.3, docs/spec/playground.md 6.4)
function stop() {
  setState("stopping");
  status.textContent = "Stopping…";
  worker.postMessage({ type: "interrupt" });
  stopTimer = setTimeout(() => {
    stopTimer = null;
    show("status", "The program did not stop: the worker was restarted.\n");
    restart();
    output.dataset.exitCode = "stopped";
    status.textContent = "Stopped.";
    status.className = "error";
  }, STOP_GRACE_MS);
}

// The example chosen last: an example read after another was chosen is not shown
let exampleChosen = 0;

// Makes `example` the project (6.2): its program as `src/main.pas`, or the files of its package
// (`main.pas` as `src/main.pas`, and its `src/`, `web/` and `data/`). A source that cannot be read
// becomes a comment that says so; data and a file of web/ that cannot be read are left out
async function showExample(example) {
  const chosen = ++exampleChosen;
  // The bytes of `file` under `examples/`, or why they cannot be read
  const read = async (file) => {
    if (embedded !== null) {
      const text = embedded.examples[file];
      return text === undefined ? { error: `cannot load ${file}` } : { bytes: encoder.encode(text) };
    }
    try {
      const response = await fetch(new URL(`examples/${file}`, import.meta.url));
      return response.ok ? { bytes: new Uint8Array(await response.arrayBuffer()) } : { error: `cannot load ${file}: ${response.status}` };
    } catch (e) {
      return { error: `cannot load ${file}: ${e}` };
    }
  };
  const files = exampleFiles(example);
  const contents = await Promise.all(files.map(([file]) => read(file)));
  if (chosen !== exampleChosen) {
    return;
  }
  const next = { name: DEFAULT_NAME, main: DEFAULT_MAIN, sources: new Map(), data: new Map(), web: new Map() };
  files.forEach(([, path], i) => {
    const { bytes, error } = contents[i];
    if (folderOf(path) === SOURCE_FOLDER) {
      next.sources.set(path, bytes !== undefined ? new TextDecoder().decode(bytes) : `// ${error}\n`);
    } else if (bytes !== undefined) {
      (folderOf(path) === WEB_FOLDER ? next.web : next.data).set(path, bytes);
    }
  });
  setProject(next);
}

// The link to the Playground's zip (docs/spec/playground.md 9.1), shown when the site has it
async function showDownload() {
  const link = $("download");
  const url = new URL(`puy-playground-${VERSION}.zip`, import.meta.url);
  try {
    const response = await fetch(url, { method: "HEAD" });
    if (response.ok) {
      link.href = url.href;
      link.hidden = false;
    }
  } catch {}
}

// The examples in their groups (6.2); a group with no examples is not shown
for (const { name, examples } of EXAMPLE_GROUPS) {
  if (examples.length > 0) {
    const group = document.createElement("optgroup");
    group.label = name;
    for (const example of examples) {
      group.append(new Option(example.title, exampleId(example)));
    }
    exampleSelect.append(group);
  }
}
exampleSelect.onchange = () => showExample(EXAMPLES.find((example) => exampleId(example) === exampleSelect.value));

for (const mib of MEMORY_LIMITS_MIB) {
  memorySelect.append(new Option(mib >= 1024 ? `${mib / 1024} GiB` : `${mib} MiB`, String(mib)));
}
// The storage may be refused (site data blocked, a sandboxed frame): the default is used then, and
// the choice is not kept
let savedMemory = NaN;
try {
  savedMemory = Number(localStorage.getItem(MEMORY_KEY));
} catch {}
memorySelect.value = String(MEMORY_LIMITS_MIB.includes(savedMemory) ? savedMemory : DEFAULT_MEMORY_MIB);
memorySelect.onchange = () => {
  try {
    localStorage.setItem(MEMORY_KEY, memorySelect.value);
  } catch {}
};

// The page of file:// builds for the browser only (docs/design/wasm.md 5.11.4)
for (const target of embedded === null ? TARGETS : WEB_TARGETS) {
  targetSelect.append(new Option(target, target));
}
let savedTarget = null;
try {
  savedTarget = localStorage.getItem(TARGET_KEY);
} catch {}
targetSelect.value = (embedded === null ? TARGETS : WEB_TARGETS).includes(savedTarget) ? savedTarget : TARGETS[0];
targetSelect.onchange = () => {
  try {
    localStorage.setItem(TARGET_KEY, targetSelect.value);
  } catch {}
};
if (embedded !== null) {
  targetSelect.title = "The native targets are built on the Playground of the site, or with puy build --compress";
}
clearButton.hidden = embedded !== null;

runButton.onclick = run;
formatButton.onclick = format;
stopButton.onclick = stop;
exportButton.onclick = exportProject;
importButton.onclick = () => importFile.click();
buildButton.onclick = buildProgram;
clearButton.onclick = clearRuntimes;
importFile.onchange = () => {
  const [file] = importFile.files;
  // The same file may be chosen again
  importFile.value = "";
  if (file) {
    importProject(file);
  }
};
filesToggle.onclick = () => setTreeShown(tree.hidden);
addUnitButton.onclick = addUnit;
addDataButton.onclick = addData;
addWebButton.onclick = addWeb;
uploadButton.onclick = () => uploadFile.click();
uploadFile.onchange = () => {
  const files = [...uploadFile.files];
  // The same files may be chosen again
  uploadFile.value = "";
  uploadFiles(files);
};
openPageButton.onclick = openPage;
terminateButton.onclick = () => signalProcess("SIGTERM");
killButton.onclick = () => signalProcess("SIGKILL");
renameButton.onclick = renameFile;
deleteButton.onclick = deleteFile;
entryButton.onclick = makeEntry;
setTreeShown(!stacked());
// The tab of the output folds it when it is shown, and shows it in the place of the preview
outputToggle.onclick = () => {
  if (outputPane.classList.contains("previewing")) {
    setOutputShown(true);
  } else {
    setOutputShown(main.classList.contains("folded"));
  }
};
previewTab.onclick = () => {
  showPane("preview");
  openPane(true);
};
// The link to the preview follows the page the frame shows (its links and forms)
previewFrame.addEventListener("load", () => {
  try {
    const href = previewFrame.contentWindow.location.href;
    if (href.startsWith(new URL("preview/", import.meta.url).href)) {
      previewNewTab.href = href;
    }
  } catch {
    // A page of another origin (a link out of the preview)
  }
});
if (previewable) {
  navigator.serviceWorker.onmessage = previewMessage;
  // A preview open in another tab must not wait for this one once it is closed or reloaded
  window.addEventListener("pagehide", () => endRelays("the Playground was closed"));
}
splitter.addEventListener("pointerdown", dragSplitter);
splitter.addEventListener("keydown", splitterKey);
let savedSplit = NaN;
try {
  savedSplit = Number(localStorage.getItem(SPLIT_KEY) ?? NaN);
} catch {}
setSplit(Number.isFinite(savedSplit) ? savedSplit : DEFAULT_SPLIT, false);
setOutputShown(false);
// The separator lies between columns on wide screens and between rows on narrow ones
const orient = () => splitter.setAttribute("aria-orientation", stacked() ? "horizontal" : "vertical");
orient();
matchMedia(NARROW_SCREEN).addEventListener("change", orient);
menuToggle.onclick = () => setMenuOpen(!menu.classList.contains("open"));
// The menu closes once a button in it is pressed (the focus going back to the menu's button, as
// the menu hides the one pressed), on a click outside it, on Escape, and when the screen's width
// crosses that of the narrow layout
menu.addEventListener("click", (e) => {
  if (menu.classList.contains("open") && e.target.closest("button, a")) {
    setMenuOpen(false);
    menuToggle.focus();
  }
});
// The example and the Build: in the row on wide screens (the Build after stop, the example at
// the right before the menu's button), at the top of the menu on narrow ones (the example first)
const bar = $("bar");
const exampleChoice = $("example-choice");
const placeBar = () => {
  if (stacked()) {
    menu.prepend(exampleChoice, bar);
  } else {
    document.querySelector("header > .spacer").before(bar);
    menuToggle.before(exampleChoice);
  }
};
placeBar();
matchMedia(NARROW_SCREEN).addEventListener("change", () => {
  setMenuOpen(false);
  placeBar();
});
document.addEventListener("pointerdown", (e) => {
  if (!menu.contains(e.target) && !menuToggle.contains(e.target)) {
    setMenuOpen(false);
  }
});
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && menu.classList.contains("open")) {
    setMenuOpen(false);
    menuToggle.focus();
  }
});
document.addEventListener("selectionchange", () => {
  if (document.activeElement === source) {
    showCursor();
    showMatch();
  }
});
source.addEventListener("blur", showMatch);
source.addEventListener("focus", showMatch);
source.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
    e.preventDefault();
    if (!runButton.disabled) {
      run();
    }
    return;
  }
  // The editing aids (6.9); not while an input method composes (its Enter commits the text)
  if (source.readOnly || e.isComposing || e.keyCode === 229) {
    return;
  }
  const only = (ctrl, shift) => e.altKey === false && (e.ctrlKey || e.metaKey) === ctrl && (shift === null || e.shiftKey === shift);
  if (e.key === "Enter" && only(false, null)) {
    e.preventDefault();
    newLine();
  } else if (e.key === "Tab" && only(false, false)) {
    e.preventDefault();
    if (selectedLines() === null) {
      // Two spaces, as `puy fmt` indents
      replaceText(source.selectionStart, source.selectionEnd, INDENT);
    } else {
      indentLines();
    }
  } else if (e.key === "Tab" && only(false, true)) {
    e.preventDefault();
    outdentLines();
  } else if (e.key === "/" && only(true, null) && shownFile !== null && isSource(shownFile)) {
    // Pascal's comments: only in the sources
    e.preventDefault();
    toggleComments();
  }
});
source.addEventListener("input", () => {
  edited();
  showCursor();
});

setProject({ name: DEFAULT_NAME, main: DEFAULT_MAIN, sources: new Map([[DEFAULT_MAIN, ""]]), data: new Map() });
startWorker();
showExample(EXAMPLES[0]);
if (embedded === null) {
  showDownload();
}
