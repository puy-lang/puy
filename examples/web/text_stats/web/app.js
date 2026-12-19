// The JavaScript side of text_stats (main.pas): starts the program with the glue of the browser
// runtime (puy.js, next to the page once built), then calls analyze with the text each time it
// changes and shows the answer. A call made before the program waits for calls is kept by the
// glue until TBrowser.Run takes it.

import { start } from "./puy.js";

const $ = (id) => document.getElementById(id);

const run = start({
  wasm: new URL("main.wasm", import.meta.url),
  payload: new URL("main.puyc", import.meta.url),
});
// The program ends only if something goes wrong: say so
run.then(({ exitCode }) => {
  $("status").textContent = `The program ended with ${exitCode}.`;
});

// The latest text asked about: an answer to an older one is not shown
let asked = 0;

async function analyze() {
  const ask = ++asked;
  const stats = await run.call("analyze", $("text").value);
  if (ask !== asked) {
    return;
  }
  for (const name of ["characters", "words", "lines"]) {
    $(name).textContent = String(stats[name]);
  }
  $("top").replaceChildren(
    ...stats.top.map(({ word, count }) => {
      const item = document.createElement("li");
      item.textContent = `${word} (${count})`;
      return item;
    }),
  );
  $("status").textContent = "Counted by Pascal.";
}

$("text").addEventListener("input", () => {
  analyze().catch((e) => {
    $("status").textContent = String(e);
  });
});
analyze().catch((e) => {
  $("status").textContent = String(e);
});
