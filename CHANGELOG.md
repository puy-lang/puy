# Changelog

Changes in 0.1.1 and earlier are not listed here.

## 0.3.0

### Added

- Show declarations and documentation comments from the standard library and your packages with `puy doc`, and write a package's API to one Markdown document with `puy api-dump`.
- Get warnings for mistakes in documentation comments, such as unknown parameter names or exceptions. XMLDoc comments are also reported, and `puy fix` converts most of them to Markdown. Turn the warnings off with `[warnings]` in `puy.toml`.
- Report line coverage with `puy test --coverage`, and write an LCOV file with `--coverage-lcov`.
- Profile programs with `--profile` in `puy run`, `puy test` and `puy bench`. It shows the time spent in each function and where tasks waited, and can write files for flame graphs. For built executables, set the environment variable `PUY_PROFILE=1`.
- Include the values of arguments and local variables in reports of unhandled exceptions with `--variable-dump` in `puy run` and `puy test`.
- Render templates with a Django-like syntax using `Puy.Templates`.
- Read and write PNG images, crop them, rotate them by 90-degree steps and flip them with `Puy.Imaging`. JPEG is not supported yet.
- Start child processes as Web Workers from programs built with `puy build --target web`, for example with `TCommand.CreateSelf`.
- Send standard input and signals to a running browser program and advance its clock from JavaScript.
- Build Rust extensions as shared libraries and package them as `.puyext` files with `puy extensions pack`. Packaging a shared library needs a `puy` built from source or with `cargo install` on glibc-based Linux; the prebuilt executables cannot do it yet. Programs that use prebuilt extensions can be type-checked, but not run or built yet.
- Write to the log from Rust extensions with `ctx.log`.

### Changed

- `System.ZLib` and `System.Zip` compress and decompress faster and produce smaller output.
- `TIsolate.Run` moves the contents of returned strings and dynamic arrays instead of copying them where possible, which makes returning large values faster.
- In the browser, the first `run.interrupt()` now goes to the program's SIGINT watcher if it has one (`TSignals.Watch`).

### Fixed

- Receiving data over TLS no longer fails with `received plaintext buffer full`. This affected `THTTPClient`, `TTlsStream`, `puy toolchain install` and other TLS connections.
- Programs no longer end with an internal error when global variables of several units run destructors one after another at exit.
- Items removed by `#[cfg]` in Rust extensions no longer remain in the generated units.

## 0.2.0

### Added

- Connect WebSocket clients and servers, stream server-sent events (SSE), and authenticate connections with tickets or JWTs.
- Send typed messages over channels using CBOR. Use request-response messaging or call remote procedures, including RPC over HTTP.
- Read and write ZIP archives with `System.Zip` and start worker processes with `TAppWorker`.
- Build browser apps with `puy build --target web` or create a single HTML file that opens locally with `puy build --target web-standalone`.
- Use `THTTPClient`, WebSocket clients and SQLite in the browser, and call Pascal functions from JavaScript.
- Install and list runtimes for other platforms and the browser with `puy toolchain`.
- Embed a compressed site in an executable. Preview client-side routes with `puy serve --serve-index-for-missing`.
- Run benchmarks marked with `[Benchmark]` using `puy bench`.
- Compile, run and format Pascal code in the browser with the Playground.

### Fixed

- On Windows Arm64, `install.ps1` now selects the Arm64 build in Windows PowerShell 5.1.
