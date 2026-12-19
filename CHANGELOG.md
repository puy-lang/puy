# Changelog

Changes in 0.1.1 and earlier are not listed here.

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
