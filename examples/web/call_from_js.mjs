// The JavaScript side of call_from_js.pas: calls the functions the program exposes. The page
// (call_from_js.html) imports it; so does the check of the examples in Node
// (crates/puy-testsuite/web/example.mjs), which runs the same calls.
//
// `run` is what `start` of the glue (puy.js) returned: a Promise of the program's end with the
// method `call`. `show` writes one line where the page wants it.

import { PuyCallError } from "./puy.js";

export async function useProgram(run, show) {
  show(await run.call("greet", "JavaScript"));

  const stats = await run.call("stats", [3, 1, 4, 1, 5]);
  show(`count ${stats.count}, sum ${stats.sum}, mean ${stats.mean}`);

  // An exception of the function rejects the call with a PuyCallError
  try {
    await run.call("stats", []);
  } catch (e) {
    if (!(e instanceof PuyCallError)) {
      throw e;
    }
    show(`${e.className}: ${e.message}`);
  }

  const reversed = await run.call("reverse", new TextEncoder().encode("abc"));
  show(`reversed: ${new TextDecoder().decode(reversed)}`);

  // TBrowser.Run returns, and the program ends
  await run.call("stop");
  const { exitCode } = await run;
  show(`the program ended with ${exitCode}`);
}
