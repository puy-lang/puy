// Runs one of the browser examples (examples/web/) in Node from the folder `puy build --target
// web` wrote, with the glue in it (`check-web-build`; docs/design/testing.md 3.12), and writes
// what happened as one line of JSON to standard output:
//
//   { "exitCode": 0, "stdout": "…", "stderr": "…", "shown": ["…", …] }
//
// With `--driver <module>`, the module's `useProgram(run, show)` drives the program while it
// runs (as the example's page does), and `shown` holds the lines it showed; the run ends when
// it returns.
//
// Usage:
//   node example.mjs <folder> <name> [--arg <argument>]… [--driver <module.mjs>]

import { join } from "node:path";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const argv = process.argv.slice(2);
const [folder, name] = argv;
const args = [];
let driver;
for (let i = 2; i < argv.length; i += 2) {
  if (argv[i] === "--arg") {
    args.push(argv[i + 1]);
  } else if (argv[i] === "--driver") {
    driver = argv[i + 1];
  } else {
    throw new Error(`unknown option ${argv[i]}`);
  }
}

const glue = await import(pathToFileURL(join(folder, "puy.js")).href);
let stdout = "";
let stderr = "";
const run = glue.start({
  wasm: await readFile(join(folder, `${name}.wasm`)),
  payload: await readFile(join(folder, `${name}.puyc`)),
  args,
  onStdout: (text) => {
    stdout += text;
  },
  onStderr: (text) => {
    stderr += text;
  },
});
const shown = [];
if (driver !== undefined) {
  const module = await import(pathToFileURL(driver).href);
  await module.useProgram(run, (text) => shown.push(text));
}
const { exitCode } = await run;
process.stdout.write(`${JSON.stringify({ exitCode, stdout, stderr, shown })}\n`);
