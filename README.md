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
> database API with SQLite (natively and in the browser), Markdown, templates with a
> Django-like syntax (`Puy.Templates`), PNG and JPEG images (`Puy.Imaging`),
> time zones, runtime information, and translations of applications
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
> can use `THTTPClient` (via `fetch`), WebSocket clients and SQLite, start child
> processes as Web Workers, and expose Pascal functions to JavaScript, which can also send
> a running program standard input and signals and advance its clock. You can also build for another OS or CPU
> (`puy toolchain install` downloads the runtime), embed a gzip-compressed site
> in an executable and preview client-side routes with `puy serve --serve-index-for-missing`.
> The [Playground](https://puy-lang.org/playground/) runs the compiler and formatter in the browser.
>
> Tools for understanding your programs include `puy doc` and `puy api-dump` for
> documentation, line coverage (`puy test --coverage`), a profiler (`--profile`), an
> execution trace (`--trace`), and variable values in reports of unhandled exceptions
> (`--variable-dump`). `puy test` also runs the code examples in documentation comments and
> Markdown files.
>
> This release runs each project with its own version of Puy
> (see [Toolchain versions](#toolchain-versions)). The standard library gains YAML
> (`Puy.Yaml`), JPEG images and resizing (`Puy.Imaging`), 2D drawing on a browser canvas
> (`Puy.Canvas`), tar archives (`Puy.Tar`), file operations confined to a directory and file
> locks (`Puy.Paths`), and what you need to run containers on Linux (`Puy.Containers` and
> `Puy.Process`). Programs that use prebuilt extensions (`.puyext`) now run on Linux, macOS
> and Windows, and can be built into one executable or with the libraries next to it.
> Process supervisors and application workers also work in the browser.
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

Run the script again to update (projects keep their own version of Puy: see
[Toolchain versions](#toolchain-versions)). `PUY_VERSION` picks a version, `PUY_INSTALL_DIR` another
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

### Toolchain versions

Each project runs with the version of Puy written in its `puy.lock`, so that it behaves the
same on every computer. When that is not the version you installed, `puy` downloads it from
GitHub Releases on first use, checks it against `SHA256SUMS`, keeps it in
`~/.puy/toolchains`, and hands the command over to it. Without a `puy.lock`, `puy` uses the
newest installed version that satisfies `toolchain` (the oldest version allowed) in `puy.toml`,
and downloads that oldest version when none does. With neither, the `puy` you installed runs.

Updating Puy therefore does not change the version of a project with a `puy.lock`, including
one written by 0.3.0. Move the project when you are ready, and commit the new `puy.lock`:

```sh
puy +latest lock     # or a version: puy +0.4.0 lock
```

A script runs with the version in the lock file next to it (`app.pas.lock`), or else with exactly
the `toolchain` in its inline metadata. To move it, edit the metadata, then run
`puy lock app.pas` if it has a lock file.

| To | Use |
|---|---|
| Run one command with another version | `puy +0.3.0 run app.pas` |
| See the installed versions, and the one chosen here | `puy toolchain list` |
| Install a version in advance, for example to work offline | `puy toolchain install 0.3.0` |
| Remove versions | `puy toolchain remove 0.3.0`, or `puy toolchain prune` for those unused for 90 days |
| Run one command with the installed `puy`, without switching | `puy +local run app.pas` |
| Never switch | Set the environment variable `PUY_TOOLCHAIN=local` |
| Switch, but never download a version automatically | Set the environment variable `PUY_TOOLCHAIN_FETCH=0` (a missing version is an error) |

`puy.toml` and `puy.lock` cannot change where versions are downloaded from; only
`PUY_TOOLCHAIN_MIRROR` can. They can ask for an old release, though: set
`PUY_TOOLCHAIN=local` if your editor runs `puy` on projects you do not trust
(`PUY_TOOLCHAIN_FETCH=0` still switches to the versions already installed).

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
| `thumbnail_server.pas` | A server that makes thumbnails of uploaded photos: `Puy.Imaging` (reading, resizing, JPEG) in an isolate per thumbnail, with limits on the pixels, the memory and how many run at once, and HTTP statuses for photos that are broken or too large |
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
| `web/chart.pas` | Draw a bar chart on a canvas of the page with `Puy.Canvas`. Build with `--target web`, then copy `chart.html` as `index.html` into the output folder |
| `web/text_stats/` | A text statistics package. Run `puy build --target web main.pas` here and serve `dist/web/main/` |
| `web/guestbook.pas` | A guestbook served by `THttpServer`. Use `puy run` or run it in the Playground |
| `processes.pas` | Child processes of Puy itself (`GetExecutablePath`): output and exit status, standard input, `ECommandFailed`, a pipe between two children, stopping a child, and a `TSupervisor` restarting a failing child |
| `worker_rpc.pas` | Start a counter process with `TAppWorker` and call it over RPC |
| `supervised_pipe.pas` | Two supervised processes communicate over a named pipe |
| `prefork_server.pas` | HTTP workers started with `TCommand.CreateSelf` accept connections on a shared listener |
| `supervised_prefork.pas` | A supervisor runs the web workers of a pre-forked HTTP server by role |
| `order_import.pas` | A CSV order export read into records with `Puy.Csv`, totals published as JSON with `TJson`, and read back with the `System.JSON` DOM |
| `app_settings.pas` | Settings from TOML with `Puy.Toml`, overrides from a `.env` file with `Puy.DotEnv`, and `ESerializationError` with the paths of mistyped values |
| `deploy_settings.pas` | Service settings read from YAML files into classes and records with `Puy.Yaml` (anchors, several documents), changed and written back, and every mistake of a broken file listed with its path |
| `feed_digest.pas` | An XML feed read with `Xml.XMLDoc` and `TXmlConvert`, sorted newest first, and a digest built with the `System.JSON` DOM |
| `release_manifest.pas` | Release files compressed with `System.ZLib`, packed into a Base64 manifest and checked with SHA-256 digests from `System.Hash` |
| `backup_archive.pas` | A folder packed into a `.tar.gz` with `Puy.Tar` and `System.ZLib`, listed, and restored without its logs, with the permissions and the links |
| `linux_container.pas` | A container on Linux without commands such as `unshare` or `mount`: image layers unpacked with `Puy.Tar`, an overlay and the switch of the root with `Puy.Containers`, namespaces and capabilities with `Puy.Process`, and commands run inside the running container. Give it a root file system (`rootfs.tar.gz`) to get a shell in it. Needs root or user namespaces, and says so where it is skipped |
| `api_tokens.pas` | Password hashes, HMAC-signed tokens and an AEAD-encrypted secret with `Puy.Crypto`, and token IDs from `Puy.Uuid` |
| `task_store.pas` | A task tracker in an in-memory SQLite database with `Puy.Data`: placeholders, transactions, rows read into records, a structured log with `Puy.Logging` and runtime figures from `Puy.Runtime` |
| `order_mail.pas` | An order confirmation rendered as an HTML page and a plain text mail from `Puy.Templates` templates, with inheritance, inclusion, filters and a filter written in Pascal |
| `greetings_i18n.pas` | `resourcestring` and `TrN` translated through Japanese and English PO catalogs, with the language picked from an `Accept-Language` header |
| `meeting_planner.pas` | A command-line tool with `Puy.CommandLine` that shows a weekly meeting in each attendee's time zone with `Puy.Time` and renders the agenda with `Puy.Markdown` |
| `file_parts.pas` | A command-line tool with subcommands (`[SerialSubtypes]` of `Puy.CommandLine`) that splits a file into parts and joins them: a common option, required arguments, the help of each subcommand and exit codes. Run `puy run examples/file_parts.pas --help` |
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
| `puy run <file\|->` | Compile and run a program (`puy <file>` is the same; `-` reads the source from stdin). `--profile` shows where the time goes, and `--trace` what ran in order |
| `puy build [name\|file]` | Build the programs of `bin/` (or the one named, or a file) with `--compress`, `--emit bytecode`, `--debug` and more. Use `--target` for `web`, `web-standalone` or another OS or CPU |
| `puy toolchain install --target <target>` | Install a runtime for cross-compilation or the browser (`all` installs every available runtime) |
| `puy toolchain install <version>\|latest` | Install another version of `puy` (see [Toolchain versions](#toolchain-versions)) |
| `puy toolchain list` | List the installed versions and runtimes, and the version chosen here |
| `puy toolchain remove <version>...` / `puy toolchain prune` | Remove versions, or those that have not been used for a while |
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
| `puy licenses [file]` | List the licenses of the package (or of a script) and its dependencies. `--with-text --include-toolchain` writes the notices to distribute with what `puy build` makes |
| `puy extensions` | List the extension units of this `puy` (with `[extensions]`, of the custom `puy`) |
| `puy extensions pack` | Make the package (`.puyext`) of a prebuilt extension from a shared library |
| `puy doc <name>` | Show the declarations and documentation comments of a unit, a type, a routine or a member (`puy doc TStringList.Add`) |
| `puy help diff [words...]` | Show what differs from Delphi, or only the sections whose heading has the words (`puy help diff Free`) |
| `puy api-dump` | Write the declarations and documentation comments of every unit of the package as Markdown |
| `puy explain <code>` | Explain an error code, with examples of the mistake and the fix |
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
  puy-unpack/          Unpacks the runtime and extensions of an executable into memory or a cache
  puy-cli/             The puy command (crate `puy`)
  puy-stdlib/          Pascal sources of the standard library units (embedded; no I/O)
  puy-stdlib-ext/      The Rust parts of the standard library, written as extensions (no I/O)
  puy-tls-roots/       Metadata of the bundled TLS trust store (root fingerprints, blocklist)
  puy-po/              gettext PO parser shared by translations and `puy i18n` (no I/O)
  puy-markdown/        CommonMark parser and HTML renderer (no I/O; builds for WASM)
  puy-toml/            TOML 1.0 parser shared by Puy.Toml and the puy command (no I/O)
  puy-yaml/            YAML 1.2 parser of Puy.Yaml (no I/O)
  puy-testsuite/       Test runner for the cases under tests/ (not published)
  puy-test-extension/  The test extensions as a shared library (not published)
tests/                 Differential, lifetime, golden, CLI and fuzzing test cases
examples/              Sample programs
```

## Contributing

Puy is developed in a separate repository; this repository receives a snapshot for each
release. Issues and pull requests are not accepted for now.

## License

What `puy build` makes holds the Puy runtime and third-party software, which need their
license notices when you distribute it. `puy licenses` writes them to one document, with the
license files (`LICENSE*` and `license-file`) of the packages your program depends on:

```sh
puy licenses --with-text --include-toolchain > THIRD-PARTY-NOTICES.txt
puy licenses --with-text --include-toolchain --target web app.pas > THIRD-PARTY-NOTICES.txt
```

Give the `--target` you build for, and the file for a program without a `puy.toml`
(`puy build` prints the command to run). On Windows, run it in `cmd` or PowerShell 7.4 or
later: Windows PowerShell changes the encoding of redirected output. The notices of the extensions of `[extensions]` are not included: add them yourself.

Puy itself is under the [MIT License](LICENSE). Third-party data in the source is listed in [NOTICE](NOTICE),
and [LEGAL.md](LEGAL.md) summarizes how the project handles licensing and trademarks.
