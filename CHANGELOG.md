# Changelog

Changes in 0.1.1 and earlier are not listed here.

## 0.4.0

### Added

- Run each project with the version of Puy in its `puy.lock`. When it differs from the installed version, `puy` downloads that release, checks its hash and hands the command over to it. Run one command with another version with `puy +<version>`, for example `puy +0.3.0 run app.pas`.
- Install a version in advance with `puy toolchain install <version>`, and remove versions with `puy toolchain remove` and `puy toolchain prune`. `puy toolchain list` also shows the version chosen in the current directory.
- Declare several variables at once inside `begin`, as in `var A, B: Integer;`. Loop over an array written in place, in the order written, as in `for var Name in ['a', 'b'] do`.
- Read and write YAML with `Puy.Yaml`: a DOM, conversion to and from classes and records, multiple documents, anchors and aliases.
- Read and write JPEG images and resize images with `Puy.Imaging`.
- Draw 2D graphics with `Puy.Canvas`. `Puy.Canvas.Browser` draws on a canvas of the page, and `Puy.Canvas.Recording` records the drawing commands.
- Read, write and extract tar archives with `Puy.Tar`. Combine it with `System.ZLib` for `.tar.gz` files.
- Compare and search `TBytes`, and convert them to and from arrays of numbers, with `Puy.Bytes`.
- Work with files without leaving an opened directory using `TDirectoryScope`, and lock files with `TFileLock`, for example to run only one instance of a program. Both are in `Puy.Paths`.
- Use `TFile` for detailed file information, symbolic and hard links, and permission bits and owners (Unix). Create files and directories with given permissions using `TFile.CreateNew` and `TDirectory.CreateNew` (Unix).
- Inspect and stop other processes by process ID with `TProcess`, and replace the current process with another program with `TCommand.Exec` (Unix), both in `Puy.Process`.
- Start child processes on Linux with namespaces, cgroups and capabilities. Together with `Puy.Containers`, which mounts file systems and switches the root, you can build containers.
- Check whether standard input and output are terminals, get the size of the terminal, and read keys without waiting for Enter with `Puy.Console`.
- In `Puy.CommandLine`, limit values with `[Range]`, receive the arguments after `--` with `[AfterDoubleDash]`, and report errors your program finds in the same format with `TCommandLine.Fail`.
- Pass Unix domain sockets, named pipes, TLS and other listeners to `THttpServer.Listen`.
- Send large values without copying them with `TChannel<T>.SendMoved`, and write byte arrays without copying them with `TFileStream.WriteMoved`.
- Use the new `THashCRC32`, `TArray.Contains`, `Copy` and `Fill`, `Truncate`, `ShiftRightArithmetic` and `MultiplyHigh` for integers, `CharInSet`, `StrToInt64Def`, `TryStrToInt64`, `TEncoding.Latin1` and `TNetworkInterface.All`.
- Trace function calls and task switches in order with `--trace` in `puy run`, `puy test` and `puy bench`. Add `--trace-values` for arguments and results, or use `--trace-refs=<class>` to follow reference counts. For built executables, set the environment variable `PUY_TRACE=1`.
- Check the code examples in Markdown files with `puy test`. List the files in `markdown` under `[test]` in `puy.toml`.
- Read explanations of common errors and of the Delphi features Puy does not support with `puy explain`, and a summary of the differences from Delphi with `puy help diff`.
- `puy doc` now shows descriptions for commonly used units, the members of built-in types such as `Double`, and whether a class is freed automatically or needs `Free`.
- `puy fix` can now fix calls to `Free` on classes that are freed automatically.
- Write the license notices to distribute with what `puy build` makes using `puy licenses --with-text --include-toolchain`.
- Run and build programs that use prebuilt extensions (`.puyext`) on Linux, macOS and Windows. The libraries go inside the executable, or next to it with `--separate-extensions`. `puy extensions pack` now works with the prebuilt `puy` executables. On Linux the C library is chosen to match the extensions; fix it with, for example, `--target linux-x64-gnu`.
- Use the program's files from extensions in Rust with `ctx.files()` (declare `files` in `#[pascal_module]`). Prebuilt extensions in Rust and C can also start tasks, run work on other threads and use files.
- Use `TSupervisor`, `TAppWorker` and `TPipe`, and pass listeners to child processes, in browser programs. Programs in the Playground can also start child processes.

### Changed

- **Projects with a `puy.lock` written by 0.3.0 keep running with 0.3.0 after you update Puy.** To move a project to the latest version, run `puy +latest lock` in it. To run without switching, use `puy +local` for one command or set `PUY_TOOLCHAIN=local`. To stop only the automatic downloads, set `PUY_TOOLCHAIN_FETCH=0`; a missing version is then an error.
- Scripts run with the version in the lock file next to them (`app.pas.lock`) or `toolchain` in their inline metadata. To move one, edit `toolchain`, then run `puy lock app.pas` if it has a lock file.
- Only `puy lock` moves the version in `puy.lock` to that of the running `puy`. Other commands keep it, unless it is older than `toolchain` in `puy.toml`.
- **Prebuilt extensions made with 0.3.0 (`.puyext` packages and shared libraries) no longer load. Rebuild them.** For extensions in Rust, including crates used through `[extensions]`, update `puy-ext` to 0.4 in `Cargo.toml` and rebuild; the source needs no changes. Extensions in C that receive arrays of integers, floating-point numbers, `Boolean`, `Char` or enumerated types (except `TBytes`) must read `PUY_INT32S`, `PUY_DOUBLES` and so on instead of `PUY_ARRAY`.
- `puy test` now also runs the `pascal` code examples in the documentation comments under `src/`. Mark examples that should not run with `no-run` or `ignore`.
- `puy fmt` now breaks long chains of method calls before each `.`, and keeps `([` on one line in calls whose only argument is an array. Sources that were already formatted may change.
- `fmCreateNew` in `TFile.Open` now always fails if the file exists. Opening a directory with `fmOpenOrCreate` or `fmAppend` raises `EFOpenError` instead of `EFCreateError`.
- Programs that implement `IFileSystem` must handle `omCreateNew` and `omOpenOrCreate` in `OpenFile`, or reject them with `ENotSupportedException`, in which case appending to files also fails. `TFileSystemInfo` has new fields, so constants that list every field must include them.
- `System.Zip` now refuses with `EZipException` to extract entries through links that point outside the destination and links with absolute paths. It also refuses more names that are special on Windows, such as `CONIN$`.
- `TZDecompressionStream.CanSeek` now returns `False`.
- Passing an array or record to an extension function while one of its elements or fields is passed as a `var` or `out` argument now raises `EAliasError`. This includes parts of the standard library, such as `TFileStream.Write`.
- `puy publish` and `puy licenses` now include files such as `NOTICE` and `COPYING`.
- Dynamic arrays of `Integer`, `Cardinal` and `Single` use half the memory.
- Appending to arrays and strings, comparing strings, calling virtual methods, `case`, `in`, `ReadLn`, compressing and decompressing small data, and allocating memory in programs with many threads are faster. In exchange, `TMemory.Used` and `TMemory.Peak` can be off by about 16 KiB per thread in programs with several threads.
- Writing `TBytes` to files and sockets, and passing arrays of numbers to and from extensions, avoid copying where possible.
- Programs that write JSON through logging or `TJson.SerializeObject` are smaller.

### Fixed

- `Delete` and `Insert` on dynamic arrays, and slices with constant bounds, no longer use wrong positions or values in some code, such as inside loops.
- Adding a record with a single field to an array with `Insert` or `+` no longer corrupts the value.
- Values already read in an expression or argument list no longer change when a later part of it changes the variable.
- Reading or writing a whole record field of a `nil` instance now raises `EAccessViolation`.
- `InheritsFrom(TObject)` now returns `True` for exception classes, and `TValue.AsObject` works for exceptions.
- Calling a method of an outer loop variable in an anonymous method no longer fails to compile in some cases.
- Fixed internal errors, including when looking up `TFrozenDictionary<Byte, V>` and `TFrozenSet<Byte>` and when logging some arrays of `TValue`.
- Exceptions in expressions split over several lines now report the right line number.
- Appending to a file and similar operations no longer empty a file that another process creates at the same time.
- `TFile.Copy` no longer empties a file on Linux and some other systems when the source and the destination are the same file. It now raises `EInOutError` and keeps the contents, also when they are the same through hard or symbolic links. `TMemoryFileSystem` raises the same exception instead of doing nothing.
- `TStream.CopyFrom`, `TMemoryStream.LoadFromStream` and `TStrings.LoadFromStream` now read streams that cannot seek, such as decompression streams and standard input, to the end.
- When a large allocation fails, for example for a file or an image, the program now gets `EOutOfMemory` instead of ending.
- On Windows, calling `Kill` on a child process that is already ending no longer fails.
- `--variable-dump` no longer shows variables that are out of scope or values from earlier iterations of a loop.
- `[Count]` in `Puy.CommandLine` now works on `UInt64` members.
- With `--format json`, the exit code no longer changes when standard error cannot be written.
- Interrupting `puy test` no longer drops the results of some completed tests.
- Running a program with `..` in its path no longer reads the `puy.toml` of another folder in some cases.
- Running `puy fmt` a second time no longer moves comments after operators.
- On WASI, `puy` no longer crashes when it writes `puy.lock`, and `puy fmt` can write files. WASI programs no longer see writable files as read-only.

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
