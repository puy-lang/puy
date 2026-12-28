//! Runs the `diff/` and `web/` cases with the browser runtime in Node (`docs/design/testing.md`
//! 3.12): each case is compiled to a payload (`.puyc`) here, run by `web/run.mjs` through the
//! glue (`crates/puy-runtime-web/js/puy.js`) and the given runtime, and compared with its
//! `.out`, `.code` and (in `web/`) `.err`. A case marked `skip-web` (or `native-only`) is not
//! run. It never writes files under `tests/`.
//!
//! Before the cases, a self-test checks the glue: the names and the count of its imports against
//! the runtime's list (`puy_runtime_web::imports::NAMES`; the `.wasm` imports only names of the
//! list), the exports it calls, and the default sinks of the output (one call of `console.log` /
//! `console.error` per line), that the option `files` is refused (the runtime has no file
//! system), and that a `network`, a `clock` or a `process` that is not one is refused.
//!
//! The cases of the browser's WebSocket client talk to a native WebSocket server
//! (`web/websocket_server.pas`), which runs on a thread here for the whole run; its URL is in
//! the environment variable `PUY_TEST_WEBSOCKET_URL` of the runner, which hands it to the cases.
//!
//! Usage: `cargo run -p puy-testsuite --bin check-web -- <puy_runtime_web.wasm> [<case name>…]`.
//! `node` (22 or later) must be on the `PATH`, or named by `PUY_NODE`. The cases run with
//! `TZ=Asia/Tokyo` and `LANG=ja_JP.UTF-8`, which the time zone of `Intl` and
//! `navigator.languages` follow. Built for native targets only.

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::path::{Path, PathBuf};
    use std::process::{Command, ExitCode};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use puy_core::driver::compile;
    use puy_testsuite::{CASES, Case, CaseConfig, compile_options, find_case, parse_config};

    /// The program of the self-test of the default sinks: a line, the rest of a line written out
    /// by `Flush`, a line of standard error, and the rest of a line at the end.
    const SELF_TEST: &str = "program SelfTest;\n\
        begin\n\
        \x20 WriteLn('a');\n\
        \x20 Write('b');\n\
        \x20 Flush(Output);\n\
        \x20 WriteLn('c');\n\
        \x20 WriteLn(ErrOutput, 'e');\n\
        \x20 Write('d');\n\
        end.\n";

    /// The calls of the console the self-test expects: one per line, without the newline.
    const SELF_TEST_CONSOLE: &[(&str, &str)] = &[
        ("log", "a"),
        ("log", "b"),
        ("log", "c"),
        ("error", "e"),
        ("log", "d"),
    ];

    /// How long one case may run.
    const TIMEOUT_SECS: u64 = 120;

    enum Outcome {
        Passed,
        Skipped(&'static str),
        Failed(String),
    }

    struct Paths {
        node: String,
        glue: PathBuf,
        runner: PathBuf,
        wasm: PathBuf,
        work: PathBuf,
        /// The URL of the native WebSocket server (`ws://127.0.0.1:<port>`), once it runs.
        websocket_url: String,
    }

    pub fn main() -> ExitCode {
        let mut args = std::env::args().skip(1);
        let Some(wasm) = args.next() else {
            eprintln!("usage: check-web <puy_runtime_web.wasm> [<case name>…]");
            return ExitCode::from(2);
        };
        let names: Vec<String> = args.collect();
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut paths = Paths {
            node: std::env::var("PUY_NODE").unwrap_or_else(|_| "node".to_string()),
            glue: manifest.join("../puy-runtime-web/js/puy.js"),
            runner: manifest.join("web/run.mjs"),
            wasm: PathBuf::from(wasm),
            work: std::env::temp_dir().join(format!("puy-check-web-{}", std::process::id())),
            websocket_url: String::new(),
        };
        if let Err(e) = std::fs::create_dir_all(&paths.work) {
            eprintln!("check-web: cannot create {}: {e}", paths.work.display());
            return ExitCode::from(2);
        }
        let code = run(&mut paths, &names);
        let _ = std::fs::remove_dir_all(&paths.work);
        code
    }

    fn run(paths: &mut Paths, names: &[String]) -> ExitCode {
        if let Err(e) = self_test(paths) {
            eprintln!("check-web: the self-test of the glue failed:\n{e}");
            return ExitCode::from(1);
        }
        println!("ok: self-test of the glue");
        match start_websocket_server(&paths.work) {
            Ok(url) => paths.websocket_url = url,
            Err(e) => {
                eprintln!("check-web: the WebSocket server did not start:\n{e}");
                return ExitCode::from(1);
            }
        }
        let paths = &*paths;
        let cases: Vec<&'static Case> = if names.is_empty() {
            CASES
                .iter()
                .filter(|c| matches!(c.group, "diff" | "web"))
                .collect()
        } else {
            let mut cases = Vec::new();
            for n in names {
                match find_case(n) {
                    Some(c) if matches!(c.group, "diff" | "web") => cases.push(c),
                    _ => {
                        eprintln!("check-web: no diff or web case named `{n}`");
                        return ExitCode::from(2);
                    }
                }
            }
            cases
        };
        let next = AtomicUsize::new(0);
        let results: Mutex<Vec<(&'static str, Outcome)>> = Mutex::default();
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get());
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(case) = cases.get(i) else {
                            break;
                        };
                        let outcome = check(paths, case);
                        results
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push((case.name, outcome));
                    }
                });
            }
        });
        let mut results = results.into_inner().unwrap_or_else(|e| e.into_inner());
        results.sort_by_key(|(name, _)| *name);
        let (mut passed, mut skipped, mut failed) = (0, 0, Vec::new());
        for (name, outcome) in &results {
            match outcome {
                Outcome::Passed => {
                    passed += 1;
                    println!("ok: {name}");
                }
                Outcome::Skipped(why) => {
                    skipped += 1;
                    println!("skipped ({why}): {name}");
                }
                Outcome::Failed(e) => {
                    eprintln!("FAILED: {name}\n{e}");
                    failed.push(*name);
                }
            }
        }
        println!(
            "\n{passed} passed, {skipped} skipped, {} failed{}{}",
            failed.len(),
            if failed.is_empty() { "" } else { ": " },
            failed.join(", ")
        );
        if failed.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        }
    }

    /// The node command for the runner, with the environment the cases expect.
    fn node(paths: &Paths) -> Command {
        let mut cmd = Command::new(&paths.node);
        cmd.arg(&paths.runner)
            .env("TZ", "Asia/Tokyo")
            .env("LANG", "ja_JP.UTF-8")
            .env("PUY_TEST_WEBSOCKET_URL", &paths.websocket_url)
            .env_remove("LC_ALL")
            .env_remove("LANGUAGE");
        cmd
    }

    /// Runs `cmd` and parses the one line of JSON it writes, within the time limit.
    fn run_node(mut cmd: Command) -> Result<serde_json::Value, String> {
        use std::process::Stdio;
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot run node: {e}"))?;
        // Read the output on threads while waiting: a run that writes more than the pipe holds
        // would otherwise block on the write and never end
        let mut out_pipe = child.stdout.take().expect("stdout is piped");
        let mut err_pipe = child.stderr.take().expect("stderr is piped");
        let read_out = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = std::io::Read::read_to_end(&mut out_pipe, &mut b);
            b
        });
        let read_err = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = std::io::Read::read_to_end(&mut err_pipe, &mut b);
            b
        });
        let start = std::time::Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if start.elapsed().as_secs() >= TIMEOUT_SECS => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("did not end within {TIMEOUT_SECS} s"));
                }
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(5)),
                Err(e) => return Err(format!("cannot wait for node: {e}")),
            }
        };
        let out = std::process::Output {
            status,
            stdout: read_out.join().unwrap_or_default(),
            stderr: read_err.join().unwrap_or_default(),
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() {
            return Err(format!(
                "node failed ({}):\n{stdout}{}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        serde_json::from_str(stdout.trim())
            .map_err(|e| format!("bad output of the runner ({e}):\n{stdout}"))
    }

    fn self_test(paths: &Paths) -> Result<(), String> {
        let mut provider = puy_core::source::MemorySourceProvider::new();
        let opts = puy_core::driver::CompileOptions {
            extensions: puy_stdlib_ext::extensions(),
            ..Default::default()
        };
        let out = compile(
            "self_test.pas",
            SELF_TEST.as_bytes().to_vec(),
            &mut provider,
            &opts,
        );
        let module = out
            .module
            .ok_or("the program of the self-test does not compile")?;
        let puyc = paths.work.join("self_test.puyc");
        std::fs::write(&puyc, &*module).map_err(|e| e.to_string())?;
        let mut cmd = node(paths);
        cmd.arg("--self-test")
            .arg(&paths.glue)
            .arg(&paths.wasm)
            .arg(&puyc);
        let v = run_node(cmd)?;
        let mut errors = Vec::new();
        let strings = |key: &str| -> Vec<String> {
            v[key]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        // The glue gives every import of the list, and the runtime imports only from the list
        let mut listed: Vec<String> = puy_runtime_web::imports::NAMES
            .iter()
            .flat_map(|section| section.iter().map(|n| n.to_string()))
            .collect();
        listed.sort();
        let glue = strings("glueImports");
        if glue != listed {
            errors.push(format!(
                "the imports of the glue differ from the list ({} in the glue, {} in the list):\n  only in the glue: {:?}\n  only in the list: {:?}",
                glue.len(),
                listed.len(),
                glue.iter().filter(|n| !listed.contains(n)).collect::<Vec<_>>(),
                listed.iter().filter(|n| !glue.contains(n)).collect::<Vec<_>>()
            ));
        }
        let unlisted: Vec<String> = strings("wasmImports")
            .into_iter()
            .filter(|n| !listed.contains(n))
            .collect();
        if !unlisted.is_empty() {
            errors.push(format!(
                "the runtime imports names not in the list: {unlisted:?}"
            ));
        }
        let other = strings("otherImports");
        if !other.is_empty() {
            errors.push(format!("the runtime imports from other modules: {other:?}"));
        }
        let missing = strings("missingExports");
        if !missing.is_empty() {
            errors.push(format!("the runtime lacks the exports {missing:?}"));
        }
        let console: Vec<(String, String)> = v["console"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|c| {
                        (
                            c[0].as_str().unwrap_or_default().to_string(),
                            c[1].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<(String, String)> = SELF_TEST_CONSOLE
            .iter()
            .map(|(k, t)| (k.to_string(), t.to_string()))
            .collect();
        if console != expected {
            errors.push(format!(
                "the console got {console:?}, expected {expected:?}"
            ));
        }
        if v["exitCode"].as_u64() != Some(0) {
            errors.push(format!("the self-test ended with {}", v["exitCode"]));
        }
        // `files` needs the Playground's `puy_files` (`docs/spec/web.md` 6.1)
        let refused = v["filesRefused"].as_str().unwrap_or_default();
        if refused != "puy: the runtime has no file system for `files`" {
            errors.push(format!(
                "the runtime without a file system took `files`: {}",
                v["filesRefused"]
            ));
        }
        // `network` that is not one refuses the start (`docs/spec/web.md` 4.10)
        let expected = [
            "TypeError: puy: `network` is not an object",
            "TypeError: puy: `network.fetch` is not a function",
            "TypeError: puy: `network.onListeners` is not a function",
        ];
        let got: Vec<&str> = v["networkRefused"]
            .as_array()
            .map(|a| a.iter().filter_map(|e| e.as_str()).collect())
            .unwrap_or_default();
        if got != expected {
            errors.push(format!(
                "the glue took a `network` that is not one: {}",
                v["networkRefused"]
            ));
        }
        // What is not a canvas refuses the start (`docs/spec/web.md` 4.14)
        let expected = [
            "TypeError: puy: `canvases` is not an object",
            r#"TypeError: puy: the canvas "chart" is not a canvas"#,
            r#"TypeError: puy: the canvas "chart" is not a canvas"#,
        ];
        let got: Vec<&str> = v["canvasesRefused"]
            .as_array()
            .map(|a| a.iter().filter_map(|e| e.as_str()).collect())
            .unwrap_or_default();
        if got != expected {
            errors.push(format!(
                "the glue took a canvas that is not one: {}",
                v["canvasesRefused"]
            ));
        }
        // `clock` that is not one refuses the start, and `run.clock` gives its error; with an
        // option that is not one, the move waits for nothing (`docs/spec/web.md` 4.11)
        let expected = [
            "TypeError: puy: `clock` is not an object / advance: TypeError: puy: `clock` is not an object / now: TypeError: puy: `clock` is not an object",
            "RangeError: puy: invalid clock.wall: x / advance: RangeError: puy: invalid clock.wall: x / now: RangeError: puy: invalid clock.wall: x",
            "RangeError: puy: invalid memoryLimit: -1 / advance: resolved / now: read",
        ];
        let got: Vec<&str> = v["clockRefused"]
            .as_array()
            .map(|a| a.iter().filter_map(|e| e.as_str()).collect())
            .unwrap_or_default();
        if got != expected {
            errors.push(format!(
                "the glue took a `clock` that is not one: {}",
                v["clockRefused"]
            ));
        }
        // A `stdin` that is not a string, bytes or a pipe refuses the start, and `run.stdin`
        // gives its error; with an option that is not one, a write waits for nothing
        // (`docs/spec/web.md` 4.2)
        let expected = [
            "TypeError: puy: `stdin` is not a string, bytes or { pipe: true } / write: TypeError: puy: `stdin` is not a string, bytes or { pipe: true }",
            "TypeError: puy: unknown item of `stdin`: size / write: TypeError: puy: unknown item of `stdin`: size",
            "RangeError: puy: invalid stdin.limit: 0 / write: RangeError: puy: invalid stdin.limit: 0",
            "RangeError: puy: invalid stdin.limit: 1.5 / write: RangeError: puy: invalid stdin.limit: 1.5",
            "RangeError: puy: invalid memoryLimit: -1 / write: Error: puy: the program has ended",
        ];
        let got: Vec<&str> = v["stdinRefused"]
            .as_array()
            .map(|a| a.iter().filter_map(|e| e.as_str()).collect())
            .unwrap_or_default();
        if got != expected {
            errors.push(format!(
                "the glue took a `stdin` that is not one: {}",
                v["stdinRefused"]
            ));
        }
        // `run.signal` refuses a name that is not one of a signal it sends (`docs/spec/web.md` 4.8)
        let expected = ["SIGSTOP", "sigTerm", "15", "toString", "undefined"]
            .map(|name| format!("TypeError: puy: not a signal that can be sent: {name}"));
        let got: Vec<&str> = v["signalsRefused"]
            .as_array()
            .map(|a| a.iter().filter_map(|e| e.as_str()).collect())
            .unwrap_or_default();
        if got != expected {
            errors.push(format!(
                "`run.signal` took a name that is not one: {}",
                v["signalsRefused"]
            ));
        }
        // Options of the processes that are not ones refuse the start (`docs/spec/web.md` 4.1, 4.12)
        let expected = [
            "TypeError: puy: `process` is not an object",
            "TypeError: puy: `process.spawn` is not a function",
            "RangeError: puy: invalid process.limit: 0",
            "TypeError: puy: `process.table` and `process.pid` are not those of a request",
            "TypeError: puy: `process.listeners` are not those of a request",
            "TypeError: puy: `process.onProcesses` is not a function",
            "TypeError: puy: `process.unavailable` is not a text alone",
            "TypeError: puy: `process.unavailable` is not a text alone",
            "TypeError: puy: `stdout` is not a WritableStream",
            "TypeError: puy: `stdout` and `onStdout` cannot be given together",
            "TypeError: puy: `stdoutBuffering` is not \"line\" or \"full\"",
            "TypeError: puy: the options of the processes are not an object",
            "TypeError: puy: `programs` is not an object",
            r#"{"unavailable":"there are no Web Workers to run a child process here"}"#,
            "imported true",
        ];
        let got: Vec<&str> = v["processRefused"]
            .as_array()
            .map(|a| a.iter().filter_map(|e| e.as_str()).collect())
            .unwrap_or_default();
        if got != expected {
            errors.push(format!(
                "the glue took options of the processes that are not ones: {}",
                v["processRefused"]
            ));
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("\n"))
        }
    }

    /// The settings the web runner can honor: everything else needs the test host of the native
    /// runner, and the case must be marked `skip-web`.
    fn web_settings(cfg: &CaseConfig, group: &str) -> CaseConfig {
        CaseConfig {
            native_only: cfg.native_only,
            skip_web: cfg.skip_web,
            release: cfg.release,
            defines: cfg.defines.clone(),
            // The process's limit of the glue (`memoryLimit`), only in `web/`
            memory_limit: cfg.memory_limit.filter(|_| group == "web"),
            ..CaseConfig::default()
        }
    }

    fn check(paths: &Paths, case: &'static Case) -> Outcome {
        match check_case(paths, case) {
            Ok(None) => Outcome::Passed,
            Ok(Some(why)) => Outcome::Skipped(why),
            Err(e) => Outcome::Failed(e),
        }
    }

    fn check_case(paths: &Paths, case: &'static Case) -> Result<Option<&'static str>, String> {
        let src = case.source();
        let cfg = parse_config(src)?;
        if cfg.skip_web {
            return Ok(Some("skip-web"));
        }
        if cfg.native_only {
            return Ok(Some("native-only"));
        }
        if web_settings(&cfg, case.group) != cfg {
            return Err(
                "the case needs settings of the native runner's test host: mark it `skip-web`"
                    .into(),
            );
        }
        let (path, mut provider, opts) = compile_options(case, &cfg, puy_stdlib_ext::extensions());
        let out = compile(&path, src.to_vec(), &mut provider, &opts);
        if !out.diagnostics.is_empty() {
            return Err(format!(
                "the case must compile without diagnostics:\n{}",
                puy_core::diagnostics::render::render_all(&out.diagnostics, &out.sources)
            ));
        }
        if out.is_unit {
            return Ok(Some("a unit"));
        }
        let module = out.module.ok_or("compilation produced no module")?;
        let puyc = paths.work.join(format!("{}.puyc", case.name));
        std::fs::write(&puyc, &*module).map_err(|e| e.to_string())?;
        let mut cmd = node(paths);
        cmd.arg(&paths.glue).arg(&paths.wasm).arg(&puyc);
        if let Some(a) = case.file("args") {
            for line in String::from_utf8_lossy(a).lines() {
                cmd.arg("--arg").arg(line);
            }
        }
        if let Some(input) = case.file("in") {
            let file = paths.work.join(format!("{}.in", case.name));
            std::fs::write(&file, input).map_err(|e| e.to_string())?;
            cmd.arg("--stdin").arg(file);
        }
        if let Some(limit) = cfg.memory_limit {
            cmd.arg("--memory-limit").arg(limit.to_string());
        }
        let v = run_node(cmd)?;
        let mut failures = Vec::new();
        let stdout = chunks(&v, "stdout", &mut failures);
        let stderr = chunks(&v, "stderr", &mut failures);
        let expected_out = String::from_utf8_lossy(case.file("out").unwrap_or_default());
        if stdout != expected_out {
            failures.push(format!(
                "stdout differs from .out:\n--- expected\n{expected_out}--- got\n{stdout}--- stderr\n{stderr}"
            ));
        }
        let expected_code: u64 = case
            .file("code")
            .and_then(|b| String::from_utf8_lossy(b).trim().parse().ok())
            .unwrap_or(0);
        let code = v["exitCode"].as_u64().unwrap_or(u64::MAX);
        if code != expected_code {
            failures.push(format!(
                "exit code {code} differs from .code ({expected_code})\nstderr:\n{stderr}"
            ));
        }
        // The `diff/` cases' standard error is not compared, as on the other runners
        if case.group == "web" {
            let expected_err = String::from_utf8_lossy(case.file("err").unwrap_or_default());
            if stderr != expected_err {
                failures.push(format!(
                    "stderr differs from .err:\n--- expected\n{expected_err}--- got\n{stderr}"
                ));
            }
            // The reports of the end come back with the result too, and a fatal error with the
            // rejection: both are at the end of standard error
            let tail = v["fatal"]
                .as_str()
                .or(v["report"].as_str())
                .unwrap_or_default();
            if !stderr.ends_with(tail) {
                failures.push(format!(
                    "the result's report is not the end of stderr:\n{tail}"
                ));
            }
        }
        if failures.is_empty() {
            Ok(None)
        } else {
            Err(failures.join("\n"))
        }
    }

    /// Starts the native WebSocket server of the cases (`web/websocket_server.pas`) on a thread
    /// that runs until the process ends, and returns its URL once it listens.
    fn start_websocket_server(work: &Path) -> Result<String, String> {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let path = manifest.join("web/websocket_server.pas");
        let source = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut provider = puy_core::source::MemorySourceProvider::new();
        let opts = puy_core::driver::CompileOptions {
            extensions: puy_runtime_native::extensions(),
            ..Default::default()
        };
        let out = compile("websocket_server.pas", source, &mut provider, &opts);
        if !out.diagnostics.is_empty() {
            return Err(puy_core::diagnostics::render::render_all(
                &out.diagnostics,
                &out.sources,
            ));
        }
        let bytes = out.module.ok_or("the server compiled to no module")?;
        let module = puy_core::bytecode::Module::decode(&bytes, puy_core::VERSION)
            .map_err(|e| e.to_string())?;
        let port_file = work.join("websocket_server.port");
        let arg = port_file.to_string_lossy().into_owned();
        std::thread::Builder::new()
            .name("websocket-server".into())
            .spawn(move || {
                let reactor = match puy_runtime_native::Reactor::new() {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("check-web: the WebSocket server has no reactor: {e}");
                        return;
                    }
                };
                let config = puy_core::vm::IsolateConfig {
                    extensions: puy_runtime_native::extensions(),
                    ..Default::default()
                };
                let host = puy_runtime_native::host_set(Some(&reactor));
                let ended = puy_runtime_native::run_module(
                    std::sync::Arc::new(module),
                    host,
                    reactor,
                    config,
                    vec!["websocket_server".into(), arg],
                    |_| {},
                    None,
                );
                eprintln!("check-web: the WebSocket server ended: {:?}", ended.err());
            })
            .map_err(|e| format!("cannot start its thread: {e}"))?;
        let start = std::time::Instant::now();
        loop {
            if let Ok(port) = std::fs::read_to_string(&port_file) {
                return Ok(format!("ws://127.0.0.1:{}", port.trim()));
            }
            if start.elapsed().as_secs() >= 30 {
                return Err("it did not write its port within 30 s".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// The texts of one stream joined, checking that the glue handed them on line by line: each
    /// a line with its newline, or the rest of a line without one.
    fn chunks(v: &serde_json::Value, key: &str, failures: &mut Vec<String>) -> String {
        let mut all = String::new();
        for c in v[key].as_array().into_iter().flatten() {
            let t = c.as_str().unwrap_or_default();
            let lines = t.matches('\n').count();
            if lines > 1 || (lines == 1 && !t.ends_with('\n')) {
                failures.push(format!("{key}: a call of the sink was not one line: {t:?}"));
            }
            all.push_str(t);
        }
        all
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    native::main()
}

/// On wasm32, only make it build (`cargo test --target wasm32-wasip2` also builds bins).
#[cfg(target_arch = "wasm32")]
fn main() -> std::process::ExitCode {
    eprintln!("check-web runs only on native targets");
    std::process::ExitCode::from(2)
}
