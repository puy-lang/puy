# Puy

[![crates.io](https://img.shields.io/crates/v/puy.svg)](https://crates.io/crates/puy)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Puy is an Object Pascal implementation modeled on the feel of writing Delphi code.
It compiles Pascal source to bytecode and runs it on a stackless VM written in Rust,
aiming at single native binaries, WASI and the browser from the same source.

Try the [Playground](https://puy-lang.org/playground/) to compile, run and format
Pascal in your browser. Export your project as a ZIP file or use **Build** to
produce a native executable or web files you can distribute.

Puy aims to keep the feel of the Object Pascal that people have written with Delphi and
Free Pascal, while adding modern features and making it hard to write unsafe code:

- **Familiar Pascal.** Delphi's syntax, deterministic lifetime management, and the names
  of commonly used units and routines.
- **Modern features.** Newer data-type operations (dynamic arrays, slices, collections)
  follow modern languages such as Python, Go and Rust.
- **Safe by default.** Mistakes are reported as compile errors or exceptions instead of
  passing silently.
- **Written by people and coding agents.** Puy is designed with AI coding agents in mind
  as well as people: knowledge of Delphi carries over, and diagnostics come with
  suggested fixes and machine-readable output.

It does not promise compatibility with Delphi or Free Pascal, and does not follow the
ISO Pascal standards (see [Compatibility](#compatibility)).

> **Status: early development.** The current release covers the core of the language:
> records and arrays, exceptions, units, classes and interfaces, anonymous methods,
> operator overloading, generics and `System.Generics.Collections`, together with a
> growing standard library: strings, files and streams, paths and OS basics, regular
> expressions, math and dates, runtime type information (`TValue` and `System.Rtti`), the
> testing framework (`puy test`), lightweight tasks with channels and deadlines, isolates
> for using several cores, and (natively) TCP / UDP / Unix domain sockets, I/O
> multiplexing, TLS, child processes and signals, a process supervisor, an HTTP/1.1 client
> and a simple HTTP server (`puy serve`).
> It also has data formats and features for applications: JSON (streaming, a DOM and
> typed conversion), XML, TOML, CSV and `.env` files, Base64 and other encodings, hashes,
> zlib, cryptography and UUIDs, structured logging, command-line argument parsing, a
> database API with SQLite (natively and in the browser), Markdown, time zones,
> runtime information, and translations of applications
> (`resourcestring` with gettext PO files and `puy i18n`)
> (see [`examples/`](#example)).
> The toolchain includes packages with dependencies (`puy.toml`, `puy.lock`,
> local repositories, HTTP indexes and Git, workspaces and tasks), `puy build` for single
> native executables (optionally compressed, with embedded files and Windows resources), a
> runtime with your own Rust extensions built in, the formatter (`puy fmt`), a cache of
> compiled units, and prebuilt executables with install scripts.
>
> For communication there are WebSocket clients and servers, Server-Sent Events (SSE),
> CBOR, typed channels between processes, and request/response messaging and RPC
> (including RPC over HTTP), with authentication by tickets and JWTs.
> `System.Zip` handles ZIP archives, and `TAppWorker` starts another part of your
> application.
>
> Build for the browser with `puy build --target web` or produce a single HTML
> file you can open via `file://` with `--target web-standalone`. Browser programs
> can use `THTTPClient` (via `fetch`), WebSocket clients and SQLite, and expose
> Pascal functions to JavaScript. You can also build for another OS or CPU
> (`puy toolchain install` downloads the runtime), embed a gzip-compressed site
> in an executable and preview client-side routes with `puy serve --serve-index-for-missing`.
> The [Playground](https://puy-lang.org/playground/) runs the compiler and formatter in the browser.
>
> This release adds tools for understanding your programs: `puy doc` and `puy api-dump`
> for documentation, line coverage (`puy test --coverage`), a profiler (`--profile`), and
> variable values in reports of unhandled exceptions (`--variable-dump`). The standard
> library gains templates with a Django-like syntax (`Puy.Templates`) and PNG images
> (`Puy.Imaging`). Programs built with `--target web` can start child processes as Web
> Workers, and JavaScript can send a running program standard input and signals and
> advance its clock. Support for prebuilt extensions (`.puyext`) has started: they can be
> packaged (with a `puy` built from source or by Cargo on glibc-based Linux) and
> type-checked, but programs that use them cannot run yet.
>
> `puy build --target wasi` is not supported yet. WASI still lacks sockets, TLS,
> child processes and SQLite. Using an unimplemented language feature reports
> a "not supported yet" error (E3200).

## Compatibility

Puy follows Delphi's syntax, so everyday Object Pascal (units, records, classes,
exceptions, `try..finally`, `for..in`, and so on) reads and is written the same way.
Keeping the syntax does not mean keeping every behavior, though:

- **Safer by default.** Some rules are stricter than Delphi's so that mistakes are caught
  instead of passing silently. For example, reading a variable before it is assigned is a
  compile error, using a freed object raises an exception, typecasts are checked, and
  overflow in constant expressions is a compile error.
- **Some features are left out.** Features tied to a particular OS, CPU or memory layout
  are not supported: inline assembler (`asm`), pointers (for now), variant records and `absolute`,
  `library` / `exports` / `external`, COM and `Variant`. A few legacy constructs
  (`with`, `goto`, the old `object` type) are also removed. Using any of these is a
  compile error with a hint on what to write instead.
- **No silent changes in meaning.** Where Puy behaves differently, it prefers an error to
  quietly running ported code with a different result.

Puy also keeps an eye on Free Pascal. Programs in the common core of the language are
tested against the output of Free Pascal (`{$mode delphiunicode}`), so code written for
that mode should behave the same where Puy supports it. Free Pascal's own dialects
(`{$mode objfpc}`, `specialize`, and so on) are not accepted for now.

## Installation

Prebuilt executables for Linux (x64, Arm64), macOS (Intel, Apple silicon) and Windows (x64,
Arm64) are on [GitHub Releases](https://github.com/puy-lang/puy/releases). The install
scripts download the latest release for your computer, check it against `SHA256SUMS`, and put
`puy`, `puy-runtime` and `puy-stub` in `~/.puy/bin`.

On Linux and macOS:

```sh
curl -fsSL https://github.com/puy-lang/puy/releases/latest/download/install.sh | sh
```

On Windows (PowerShell):

```powershell
irm https://github.com/puy-lang/puy/releases/latest/download/install.ps1 | iex
```

Run the script again to update. `PUY_VERSION` picks a version, `PUY_INSTALL_DIR` another
directory, and `PUY_TOOLCHAIN_MIRROR` a mirror (a URL or a local directory laid out as the
releases are). The Linux executables are statically linked against musl and run on any
distribution.

Alternatively, install from crates.io with Cargo (Rust 1.99 or later). Install all three
crates, so that `puy build` finds the runtime next to `puy`:

```sh
cargo install --locked puy puy-runtime puy-stub
```

Built this way, the bundled SQLite keeps its (unused) extension loading compiled in, which the
release executables leave out; Puy offers no way to enable it either way.

To build it from a checkout of this repository instead, see [Building](#building).

## Example

```pascal
program Hello;

begin
  WriteLn('Hello, Puy!');
end.
```

```sh
$ puy run hello.pas
Hello, Puy!
```

More samples are in [`examples/`](examples/):

| File | Shows |
|---|---|
| `fizzbuzz.pas` | Script mode (no `program` header), `for var` |
| `primes.pas` | Dynamic arrays, `for..in`, `Write` with a width |
| `records.pas` | Records, value semantics, `var` and open-array parameters, `Format` |
| `enums_sets.pas` | Enumerated types, sets, `case` |
| `exceptions.pas` | Exception classes with fields and constructors, `try..except`, `try..finally` |
| `temperature.pas` | Floating point, `overload`, default parameters |
| `strings.pas` | String routines from `System.SysUtils`, UTF-16 strings |
| `nested.pas` | Nested routines that use the outer routine's variables and `Result` |
| `arrays.pas` | Static arrays with subrange and multi-dimensional indexes, typed array constants, slices, `Insert` / `Delete` |
| `invoice.pas` | `Currency`, `case` on strings, `UTF8String`, `AnsiUpperCase` / `AnsiSameText` |
| `shapes.pas` | Classes: inheritance, virtual and abstract methods, constructors and destructors, properties, `class of`, `is` / `as`, `Free` |
| `interfaces.pas` | Interfaces, `TInterfacedObject`, automatic freeing by reference counting, `Supports` |
| `tree.pas` | Reference counted classes (`TRefObject`), `[weak]` fields |
| `vectors.pas` | Records with methods, constructors, static class functions and properties |
| `closures.pas` | Procedural types, method references (`of object`) as events, anonymous methods that capture variables, nested routines as values, `TProc` |
| `helpers.pas` | Record helpers for `string`, `Integer` and an enumerated type, class helpers and their inheritance, the built-in `ToString` / `Length` |
| `fractions.pas` | Operator overloading on a record: arithmetic, comparison, `Inc` / `Dec`, `Trunc`, `Implicit` / `Explicit` |
| `collections.pas` | Default array properties overloaded by index type, slices through `TIndexRange`, `for..in` with `GetEnumerator` (record and class enumerators) |
| `generics.pas` | Generic records, classes and routines, type arguments inferred from the arguments, `TFunc` / `TPredicate` / `TProc`, class, interface and `constructor` constraints |
| `containers.pas` | `System.Generics.Collections`: `TList<T>` (slices, stable `Sort` with a comparer, `BinarySearch`), `TArray.Sort`, `TDictionary<K, V>` in insertion order, a case-insensitive comparer, `THashSet<T>` set operations, `TStack<T>` / `TQueue<T>` |
| `equality.pas` | Keys in containers: records compared field by field, a record with `Equal` / `GetHashCode` / `LessThan`, classes overriding `Equals` / `GetHashCode`, `KeyEquals` / `KeyHash` / `KeyCompare` / `HashCombine` |
| `owning.pas` | Owning containers for manually managed objects: `TObjectList<T>`, `TObjectStack<T>` / `TObjectQueue<T>`, `TObjectDictionary<K, V>`, `Extract` |
| `distinct.pas` | Distinct types (`type X = type Y`): overloads and helpers of their own, assignment compatibility with the root type |
| `todo/` | A multi-file package: `puy.toml`, units under `src/` (`interface` / `implementation`, `initialization`), `uses … as`. Run `puy run examples/todo/main.pas` |
| `log_messages.pas` | String helpers, `System.StrUtils`, Unicode character classification, and regex named groups and replacement callbacks |
| `streams.pas` | UTF-8 settings with `TStringList`, text and binary streams, and `TConsole.Output` |
| `file_workspace.pas` | Paths and file I/O in a `TMemoryFileSystem`, host capability checks, and a virtual clock with `Sleep` and `TStopwatch` |
| `delivery_slots.pas` | `System.Math` and `System.DateUtils`, time windows with `TInstant` and `TTimeSpan`, lazy initialization and seeded shuffling |
| `reflection.pas` | `TValue`, `array of const`, published properties, attributes and method invocation with `System.Rtti` and `System.TypInfo` |
| `memory_usage.pas` | Isolate and process memory usage, live heap blocks by type, `GetMemoryManagerState` and shutdown leak reporting |
| `legacy_objects.pas` | The non-generic `System.Contnrs.TObjectList` with ownership and `Extract` |
| `pipeline.pas` | Lightweight tasks: futures, a pipeline of buffered channels, a pool of workers in a task group, a failing child canceling its siblings, `TTask.Select` with a timer, `TTask.WithTimeout` |
| `parallel.pas` | Isolates for several cores: `TIsolate.Run<T>` futures, `TParallel.Map`, a channel between isolates, `TShared<T>` |
| `multicore.pas` | Lightweight tasks in one isolate per core, with a job queue shared across isolates, `TTask.Group`, and task switching during `Sleep` |
| `sockets.pas` | A line-based TCP key-value server with a task per connection and concurrent clients, UDP datagrams, waiting on several sockets with `TPoll` |
| `http_service.pas` | A small HTTP service with `THttpServer` (routing on method and path, query parameters, bodies, cookies, redirects, status codes) called by `THTTPClient`, and a graceful `Shutdown` |
| `chat_room.pas` | A WebSocket chat server and clients on the loopback interface |
| `sse_clock.pas` | A clock that sends a tick every second over SSE |
| `rpc_jobs.pas` | One set of RPC handlers shared by WebSocket and HTTP clients |
| `auth_chat.pas` | Sign in and get a ticket to join a WebSocket chat room |
| `auth_event_stream.pas` | Subscribe to an SSE stream with a ticket in the query string |
| `auth_separate_server.pas` | WebSocket servers verify Ed25519-signed tickets and JWTs and use introspection to check opaque access tokens from a separate identity provider |
| `embedded_site/` | From this folder, run `puy run bin/site.pas` to serve files from disk or `puy build` to embed the site in one executable |
| `web/chat_client.pas`, `web/fetch_members.pas` | Build with `--target web` to chat over WebSocket or fetch the member list with `THTTPClient` |
| `web/chat_server.pas` | Native chat server that also serves the built pages with `--root <dir>` |
| `web/call_from_js.pas` | Call Pascal from JavaScript. Build with `--target web`, then copy `call_from_js.html` as `index.html` and `call_from_js.mjs` into the output folder |
| `web/share_work.pas` | Share a count among child processes, which are Web Workers in the browser, to use several cores. Build with `--target web` or use `puy run` |
| `web/notify.pas` | Send standard input to a running program and advance its clock from JavaScript. Build with `--target web`, then copy `notify.html` as `index.html` into the output folder |
| `web/text_stats/` | A text statistics package. Run `puy build --target web main.pas` here and serve `dist/web/main/` |
| `web/guestbook.pas` | A guestbook served by `THttpServer`. Use `puy run` or run it in the Playground |
| `processes.pas` | Child processes of Puy itself (`GetExecutablePath`): output and exit status, standard input, `ECommandFailed`, a pipe between two children, stopping a child, and a `TSupervisor` restarting a failing child |
| `worker_rpc.pas` | Start a counter process with `TAppWorker` and call it over RPC |
| `supervised_pipe.pas` | Two supervised processes communicate over a named pipe |
| `prefork_server.pas` | HTTP workers started with `TCommand.CreateSelf` accept connections on a shared listener |
| `supervised_prefork.pas` | A supervisor runs the web workers of a pre-forked HTTP server by role |
| `order_import.pas` | A CSV order export read into records with `Puy.Csv`, totals published as JSON with `TJson`, and read back with the `System.JSON` DOM |
| `app_settings.pas` | Settings from TOML with `Puy.Toml`, overrides from a `.env` file with `Puy.DotEnv`, and `ESerializationError` with the paths of mistyped values |
| `feed_digest.pas` | An XML feed read with `Xml.XMLDoc` and `TXmlConvert`, sorted newest first, and a digest built with the `System.JSON` DOM |
| `release_manifest.pas` | Release files compressed with `System.ZLib`, packed into a Base64 manifest and checked with SHA-256 digests from `System.Hash` |
| `api_tokens.pas` | Password hashes, HMAC-signed tokens and an AEAD-encrypted secret with `Puy.Crypto`, and token IDs from `Puy.Uuid` |
| `task_store.pas` | A task tracker in an in-memory SQLite database with `Puy.Data`: placeholders, transactions, rows read into records, a structured log with `Puy.Logging` and runtime figures from `Puy.Runtime` |
| `order_mail.pas` | An order confirmation rendered as an HTML page and a plain text mail from `Puy.Templates` templates, with inheritance, inclusion, filters and a filter written in Pascal |
| `greetings_i18n.pas` | `resourcestring` and `TrN` translated through Japanese and English PO catalogs, with the language picked from an `Accept-Language` header |
| `meeting_planner.pas` | A command-line tool with `Puy.CommandLine` that shows a weekly meeting in each attendee's time zone with `Puy.Time` and renders the agenda with `Puy.Markdown` |
| `test_report/` | A package with a paired test unit, parameterized tests, exception checks and a committed output snapshot |
| `expr_calc/` | A calculator whose expression parser is an extension written in Rust (`[extensions]` in `puy.toml`); running it builds a custom `puy` and needs Cargo |

Run the report and its tests from `examples/test_report/`:

```sh
puy run main.pas
puy test
puy test --format json
```

If you built Puy from this checkout, `puy test --junit ../../target/test-report.xml` writes JUnit XML to Cargo's ignored `target/` directory.

After an intentional change to the report format, use `puy test --update` to regenerate the snapshot and review the diff.

## Building

Puy requires the Rust toolchain pinned in `rust-toolchain.toml` (rustup installs it
automatically).

```sh
cargo build --workspace
cargo run -p puy -- run examples/hello.pas
cargo run -p puy -- --help
```

The `puy` command:

| Command | Description |
|---|---|
| `puy run <file\|->` | Compile and run a program (`puy <file>` is the same; `-` reads the source from stdin). `--profile` shows where the time goes |
| `puy build [name\|file]` | Build the programs of `bin/` (or the one named, or a file) with `--compress`, `--emit bytecode`, `--debug` and more. Use `--target` for `web`, `web-standalone` or another OS or CPU |
| `puy toolchain install --target <target>` | Install a runtime for cross-compilation or the browser (`all` installs every available runtime) |
| `puy toolchain list` | List installed runtimes by version and target |
| `puy bench` | Run benchmarks marked with `[Benchmark]` |
| `puy check <file\|->` | Type-check only; `--dump tokens\|cst\|hir\|ir\|bytecode` prints a compiler stage |
| `puy fix <file>` | Apply the safe fixes suggested by diagnostics |
| `puy fmt [paths...]` | Format the sources of the package, or the files and folders given (`-` formats stdin) |
| `puy test [paths...]` | Run the tests of the package, or of the test files given (`--filter`, `--junit`, `--update`, `--coverage` and more) |
| `puy serve [directory]` | Serve a directory over HTTP or HTTPS for development (`127.0.0.1:8000` by default; `--port`, `--bind`, `--no-listing`, `--serve-index-for-missing`, `--tls-cert` / `--tls-key`) |
| `puy i18n extract\|update\|init\|check` | Extract, merge, create and check the translations of an application (gettext PO files under `locales/` by default) |
| `puy init [directory]` | Make a package |
| `puy add <name>[@<range>]` / `puy remove <name>` | Add a dependency to `puy.toml` (resolving and fetching it), or remove one |
| `puy sync` / `puy lock` | Resolve the dependencies and write `puy.lock` (`sync` also fetches them) |
| `puy task [name] [-- args...]` | Run a task of `[tasks]` (without a name, list the tasks) |
| `puy publish --to <repository>` | Write the package to a local repository, or mark a published version as yanked |
| `puy cache` | Clean up the cache or show its size |
| `puy licenses` | List the licenses of the package and its dependencies |
| `puy extensions` | List the extension units of this `puy` (with `[extensions]`, of the custom `puy`) |
| `puy extensions pack` | Make the package (`.puyext`) of a prebuilt extension from a shared library (needs a `puy` built from source or by Cargo on glibc-based Linux; programs that use one cannot run yet) |
| `puy doc <name>` | Show the declarations and documentation comments of a unit, a type, a routine or a member (`puy doc TStringList.Add`) |
| `puy api-dump` | Write the declarations and documentation comments of every unit of the package as Markdown |
| `puy explain <code>` | Explain an error code (explanations are not included in this release yet) |
| `puy -e '<statements>'` | Run statements given on the command line |

Diagnostics can also be printed as JSON with `--format json`. `puy --help` lists all
commands and `puy help <command>` the options of one.

### WebAssembly

```sh
# WASI (run with a WASI runtime such as wasmtime)
cargo build -p puy --target wasm32-wasip2
```

On WASI, sockets, TLS, child processes and SQLite are not available yet (sockets and
SQLite are planned). `TCapabilities` in `Puy.Platform` tells a program what the host
provides.

For the browser, build a folder and serve it over HTTP. If the web runtime is
missing locally, the first `puy build --target web` downloads it from GitHub Releases.

```sh
puy build --target web -o site examples/hello.pas
puy serve site
```

Open <http://127.0.0.1:8000/>. The page loads JavaScript modules and fetches
the runtime and bytecode, so keep the files together. To open the program
directly via `file://`, build a single self-contained HTML file instead:

```sh
puy build --target web-standalone -o hello.html examples/hello.pas
```

## Testing

```sh
cargo test --workspace
```

The end-to-end cases live under `tests/` (see [tests/README.md](tests/README.md)).
Each release is built and tested on Linux, Windows and macOS (x86_64 and aarch64 each)
and on `wasm32-wasip2` before it is published here. We also build for
`wasm32-unknown-unknown` and test the web output in Node.js and Chromium.

## Repository layout

```
crates/
  puy-core/            Lexer, parser (CST), semantic analysis, code generation, bytecode, VM
                       (no I/O; builds for WASM)
  puy-host/            Host interface traits
  puy-ext/             API for extensions written in Rust (no I/O)
  puy-ext-abi/         The C ABI of prebuilt extensions: the C header and its Rust definitions
  puy-ext-macros/      Attribute macros that declare and register extensions
  puy-fmt/             Formatter
  puy-runtime-native/  Native runtime
  puy-runtime-wasi/    WASI runtime
  puy-runtime-web/     Browser runtime
  puy-runtime/         The runtime without the compiler, which `puy build` attaches the bytecode to
  puy-stub/            Unpacks and starts the runtime of a compressed executable
  puy-stub-web/        Decompresses web builds in the browser (not published)
  puy-playground/      Compiler, formatter and browser runtime for the Playground (not published)
  puy-exe/             Writers for ELF, PE, Mach-O, Windows resources, and compressed bundles
  puy-cli/             The puy command (crate `puy`)
  puy-stdlib/          Pascal sources of the standard library units (embedded; no I/O)
  puy-stdlib-ext/      The Rust parts of the standard library, written as extensions (no I/O)
  puy-tls-roots/       Metadata of the bundled TLS trust store (root fingerprints, blocklist)
  puy-po/              gettext PO parser shared by translations and `puy i18n` (no I/O)
  puy-markdown/        CommonMark parser and HTML renderer (no I/O; builds for WASM)
  puy-toml/            TOML 1.0 parser shared by Puy.Toml and the puy command (no I/O)
  puy-testsuite/       Test runner for the cases under tests/ (not published)
  puy-test-extension/  The test extensions as a shared library (not published)
tests/                 Differential, lifetime, golden, CLI and fuzzing test cases
examples/              Sample programs
```

## Contributing

Puy is developed in a separate repository; this repository receives a snapshot for each
release. Issues and pull requests are not accepted for now.

## License

[MIT License](LICENSE). Third-party data in the source is listed in [NOTICE](NOTICE),
and [LEGAL.md](LEGAL.md) summarizes how the project handles licensing and trademarks.
