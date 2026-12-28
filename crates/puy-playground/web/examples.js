// The examples the Playground offers (docs/spec/playground.md 6.2): programs of `examples/` that
// run in the browser (at most 4 child processes; the sockets of the network inside the page only),
// in groups by what they show. An example is one program (`file`, the path under `examples/`), or a
// package (`folder`) whose `files` are listed (the page cannot list a folder it fetches): its
// `main.pas` and the files under its `src/`, `web/` and `data/`. An example that `serves` runs
// until it is stopped: its server is opened in the preview (6.10), and the tests do not wait for
// its end. One with a `page` is a Web app: its page of `web/` is opened with "Open page" (6.11),
// and the tests call it. The page's "Example" lists each group (an <optgroup>, in this order) with
// its examples; a group with no examples is not shown. The folder of the site has them under
// `examples/` (assemble.mjs copies them), and the tests run every one in the Playground
// (js/test.mjs). The first of the first group is the one shown when the page opens.
export const EXAMPLE_GROUPS = [
  {
    name: "Basics",
    examples: [
      { file: "hello.pas", title: "Hello" },
      { file: "fizzbuzz.pas", title: "FizzBuzz" },
      { file: "primes.pas", title: "Primes" },
      { file: "strings.pas", title: "Strings" },
      { file: "arrays.pas", title: "Arrays" },
      { file: "closures.pas", title: "Closures" },
      { file: "exceptions.pas", title: "Exceptions" },
    ],
  },
  {
    name: "Types and classes",
    examples: [
      { file: "records.pas", title: "Records" },
      { file: "enums_sets.pas", title: "Enumerations and sets" },
      { file: "shapes.pas", title: "Classes" },
      { file: "interfaces.pas", title: "Interfaces" },
      { file: "generics.pas", title: "Generics" },
      { file: "fractions.pas", title: "Operator overloading" },
      { file: "vectors.pas", title: "Vectors" },
      { file: "tree.pas", title: "A tree" },
      { file: "collections.pas", title: "Collections" },
      { file: "reflection.pas", title: "Reflection" },
    ],
  },
  {
    name: "Library",
    examples: [
      { file: "parallel.pas", title: "Tasks" },
      { file: "web/share_work.pas", title: "Child processes" },
      { file: "file_workspace.pas", title: "Files" },
      { file: "task_store.pas", title: "SQLite" },
      { file: "greetings_i18n.pas", title: "Translations" },
    ],
  },
  {
    name: "Projects",
    examples: [
      {
        folder: "todo",
        title: "To-do list (units)",
        files: ["main.pas", "src/Todo/Items.pas", "src/Todo/Report.pas"],
      },
    ],
  },
  {
    name: "Servers",
    examples: [
      { file: "web/guestbook.pas", title: "Guestbook (HTTP server)", serves: true },
      { file: "prefork_server.pas", title: "Pre-forked HTTP server (child processes)" },
      {
        folder: "web/text_stats",
        title: "Text statistics (Web app)",
        page: true,
        files: ["main.pas", "web/app.js", "web/index.html", "web/style.css"],
      },
    ],
  },
];

// Every example, group after group: what assemble.mjs copies and js/test.mjs runs
export const EXAMPLES = EXAMPLE_GROUPS.flatMap((group) => group.examples);

// The value that names `example` in the page's "Example": the path of its program, or of its
// folder with a `/` at the end
export function exampleId(example) {
  return example.file ?? `${example.folder}/`;
}

// The files of `example` as [its path under `examples/`, its path in the Playground's project]:
// a program alone is `src/main.pas`, and so is the `main.pas` of a package, whose other files
// keep their paths (`src/`, `web/`, `data/`)
export function exampleFiles(example) {
  if (example.file !== undefined) {
    return [[example.file, "src/main.pas"]];
  }
  return example.files.map((file) => [`${example.folder}/${file}`, file === "main.pas" ? "src/main.pas" : file]);
}
