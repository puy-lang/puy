//! Checks `puy build --target web` with the browser runtime built from this repository
//! (`docs/design/testing.md` 3.12, `docs/spec/build.md` 2.9): it makes the archive of the runtime
//! of `web` as the releases do (`publish/.github/scripts/runtime-archive.py`) in a local mirror,
//! lets `puy` fetch it into a fresh `PUY_HOME` and build a few programs (one with `--compress`;
//! `docs/spec/build.md` 7.5; one with `--target web-standalone`, 2.10), runs the output in Node
//! with the glue `puy build` wrote (`web/run.mjs`), and opens the pages in headless Chromium
//! (`web/browser.mjs`, with Playwright). With `PUY_TEST_CARGO=1` it also builds the application
//! with an extension crate (`tests/custom-runtime/`) for `web`, which builds the runtime with the
//! crate with Cargo (`docs/spec/build.md` 6.8; minutes the first time), and calls the crate's
//! function in Node.
//!
//! Usage: `cargo run -p puy-testsuite --bin check-web-build -- <puy> <puy_runtime_web.wasm>
//! <puy_stub_web.wasm>`.
//! `node` (22 or later; or `PUY_NODE`) and `python3` (or `PUY_PYTHON`) must be on the `PATH`,
//! and Playwright with its Chromium next to `web/browser.mjs` (`npm ci` and
//! `npx playwright install chromium` in `crates/puy-testsuite/web/`) or on `NODE_PATH`. Built
//! for native targets only.

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::path::{Path, PathBuf};
    use std::process::{Command, ExitCode};

    /// The programs built for the checks: their names and sources. `web/browser.mjs` expects
    /// what they write.
    const PROGRAMS: &[(&str, &str)] = &[
        (
            "hello",
            "program Hello;\n\
             begin\n\
             \x20 WriteLn('Hello from the browser');\n\
             \x20 WriteLn(ErrOutput, 'to stderr');\n\
             \x20 WriteLn('line 2');\n\
             \x20 ExitCode := 3;\n\
             end.\n",
        ),
        // Runs for many slices of the loop of the glue
        (
            "busy",
            "program Busy;\n\
             var\n\
             \x20 I, N: Integer;\n\
             begin\n\
             \x20 N := 0;\n\
             \x20 for I := 1 to 20000000 do\n\
             \x20   N := (N + I) mod 1000003;\n\
             \x20 if N >= 0 then\n\
             \x20   WriteLn('done');\n\
             end.\n",
        ),
        // An allocation of Rust past the memory limit (64 MiB in the page's options): F0003
        (
            "out_of_memory",
            "program OutOfMemory;\n\
             uses Puy.Crypto;\n\
             begin\n\
             \x20 WriteLn('before');\n\
             \x20 var B := TCryptoRandom.Bytes(100000000);\n\
             \x20 WriteLn('not reached ', Length(B));\n\
             end.\n",
        ),
    ];

    /// The program built with `--compress`: its name and source. `web/browser.mjs` expects what
    /// it writes.
    const PACKED: (&str, &str) = (
        "small",
        "program Small;\n\
         begin\n\
         \x20 WriteLn('Hello from the compressed folder');\n\
         end.\n",
    );

    /// The bytes of zstd's magic number, which the compressed runtime and program start with.
    const ZSTD_MAGIC: &[u8] = &[0x28, 0xb5, 0x2f, 0xfd];

    pub fn main() -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let [puy, wasm, stub] = &args[..] else {
            eprintln!("usage: check-web-build <puy> <puy_runtime_web.wasm> <puy_stub_web.wasm>");
            return ExitCode::from(2);
        };
        let work = std::env::temp_dir().join(format!("puy-check-web-build-{}", std::process::id()));
        let result = run(Path::new(puy), Path::new(wasm), Path::new(stub), &work);
        let _ = std::fs::remove_dir_all(&work);
        match result {
            Ok(()) => {
                println!("check-web-build: all checks passed");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("check-web-build: {e}");
                ExitCode::from(1)
            }
        }
    }

    pub(super) fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    pub(super) fn node() -> String {
        std::env::var("PUY_NODE").unwrap_or_else(|_| "node".to_string())
    }

    /// Runs `cmd`, failing with its output when it does not succeed; returns its standard output.
    pub(super) fn run_ok(cmd: &mut Command, what: &str) -> Result<String, String> {
        let out = cmd
            .output()
            .map_err(|e| format!("cannot run {what}: {e}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        if !out.status.success() {
            return Err(format!(
                "{what} failed ({}):\n{stdout}{}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(stdout)
    }

    fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub(super) fn read(path: &Path) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Runs `cmd`, which must fail; returns its standard error.
    fn run_failing(cmd: &mut Command, what: &str) -> Result<String, String> {
        let out = cmd
            .output()
            .map_err(|e| format!("cannot run {what}: {e}"))?;
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        if out.status.success() {
            return Err(format!(
                "{what} succeeded, and should have failed:\n{}{stderr}",
                String::from_utf8_lossy(&out.stdout)
            ));
        }
        Ok(stderr)
    }

    fn run(puy: &Path, wasm: &Path, stub: &Path, work: &Path) -> Result<(), String> {
        let puy = std::fs::canonicalize(puy).map_err(|e| format!("{}: {e}", puy.display()))?;
        let runtime = read(wasm)?;
        let unpacker = read(stub)?;
        let version = puy_core::VERSION;
        let repo = repo();

        // The archive of `web`, made by the script of the releases from a tree with what it
        // reads (the glue, the templates, the license files)
        let tree = work.join("tree");
        write(&tree.join("bin/puy_runtime_web.wasm"), &runtime)?;
        write(&tree.join("bin/puy_stub_web.wasm"), &unpacker)?;
        for file in ["puy.js", "index.html", "standalone.html"] {
            let from = repo.join("crates/puy-runtime-web/js").join(file);
            write(
                &tree.join("crates/puy-runtime-web/js").join(file),
                &read(&from)?,
            )?;
        }
        for file in ["LICENSE", "NOTICE"] {
            write(&tree.join(file), &read(&repo.join(file))?)?;
        }
        write(&tree.join("THIRD-PARTY-NOTICES"), b"")?;
        let release = work.join(format!("mirror/download/v{version}"));
        std::fs::create_dir_all(&release).map_err(|e| format!("{}: {e}", release.display()))?;
        let python = std::env::var("PUY_PYTHON").unwrap_or_else(|_| "python3".to_string());
        run_ok(
            Command::new(&python)
                .arg(repo.join("publish/.github/scripts/runtime-archive.py"))
                .args([version, "web", "bin"])
                .arg(&release)
                .current_dir(&tree),
            "runtime-archive.py",
        )?;
        let archive = format!("puy-runtime-{version}-web.tar.gz");
        let sums = run_ok(
            Command::new(&python)
                .args([
                    "-c",
                    "import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], 'rb').read()).hexdigest() + '  ' + sys.argv[1])",
                    &archive,
                ])
                .current_dir(&release),
            "the SHA-256 of the archive",
        )?;
        write(&release.join("SHA256SUMS"), sums.as_bytes())?;
        println!("ok: the archive of the runtime of `web`");

        // `puy build --target web` fetches the runtime and writes the folder of each program
        let app = work.join("app");
        for (name, source) in PROGRAMS {
            write(&app.join(format!("{name}.pas")), source.as_bytes())?;
            run_ok(
                Command::new(&puy)
                    .args(["build", "--target", "web", &format!("{name}.pas")])
                    .current_dir(&app)
                    .env("PUY_HOME", work.join("home"))
                    .env("PUY_TOOLCHAIN_MIRROR", work.join("mirror"))
                    .env_remove("PUY_OFFLINE"),
                "puy build --target web",
            )?;
            let dir = app.join(name);
            let built = read(&dir.join(format!("{name}.wasm")))?;
            if built != runtime {
                return Err(format!("`{name}/{name}.wasm` is not a copy of the runtime"));
            }
            for file in [format!("{name}.puyc"), "puy.js".into(), "index.html".into()] {
                if !dir.join(&file).is_file() {
                    return Err(format!("`puy build` did not write `{name}/{file}`"));
                }
            }
        }
        println!("ok: puy build --target web");

        // `--compress` writes the runtime and the program compressed under the same names, with
        // the unpacker of the archive next to them
        let (packed_name, packed_source) = PACKED;
        write(
            &app.join(format!("{packed_name}.pas")),
            packed_source.as_bytes(),
        )?;
        run_ok(
            Command::new(&puy)
                .args([
                    "build",
                    "--target",
                    "web",
                    "--compress",
                    &format!("{packed_name}.pas"),
                ])
                .current_dir(&app)
                .env("PUY_HOME", work.join("home"))
                .env("PUY_TOOLCHAIN_MIRROR", work.join("mirror"))
                .env_remove("PUY_OFFLINE"),
            "puy build --target web --compress",
        )?;
        let packed = app.join(packed_name);
        let packed_wasm = read(&packed.join(format!("{packed_name}.wasm")))?;
        let packed_puyc = read(&packed.join(format!("{packed_name}.puyc")))?;
        if !packed_wasm.starts_with(ZSTD_MAGIC) || !packed_puyc.starts_with(ZSTD_MAGIC) {
            return Err(format!(
                "`{packed_name}/` does not hold the runtime and the program compressed"
            ));
        }
        if read(&packed.join("puy-stub.wasm"))? != unpacker {
            return Err(format!(
                "`{packed_name}/puy-stub.wasm` is not a copy of the unpacker"
            ));
        }
        // The sizes before and after, for the record (the program uncompressed is its bytecode)
        let plain = work.join(format!("{packed_name}.puyc"));
        run_ok(
            Command::new(&puy)
                .args(["build", "--emit", "bytecode", "-o"])
                .arg(&plain)
                .arg(format!("{packed_name}.pas"))
                .current_dir(&app),
            "puy build --emit bytecode",
        )?;
        println!(
            "ok: puy build --target web --compress (runtime {} -> {} bytes, program {} -> {} \
             bytes, unpacker {} bytes)",
            runtime.len(),
            packed_wasm.len(),
            read(&plain)?.len(),
            packed_puyc.len(),
            unpacker.len(),
        );

        // `web-standalone` writes one page with the runtime, the program and the unpacker in it
        // (`docs/spec/build.md` 2.10); `web/browser.mjs` opens it from `file://`
        run_ok(
            Command::new(&puy)
                .args([
                    "build",
                    "--target",
                    "web-standalone",
                    &format!("{packed_name}.pas"),
                ])
                .current_dir(&app)
                .env("PUY_HOME", work.join("home"))
                .env("PUY_TOOLCHAIN_MIRROR", work.join("mirror"))
                .env_remove("PUY_OFFLINE"),
            "puy build --target web-standalone",
        )?;
        let standalone = read(&app.join(format!("{packed_name}.html")))?;
        println!(
            "ok: puy build --target web-standalone ({} bytes)",
            standalone.len()
        );

        // The programs whose child processes `web/browser.mjs` watches in the pages
        // (`docs/spec/web.md` 4.13), built at the same time: compressing the runtime takes long
        let page_processes = "crates/puy-testsuite/web/page_processes.pas";
        let build = |(target, source): (&str, &str)| {
            run_ok(
                Command::new(&puy)
                    .args(["build", "--target", target])
                    .arg(repo.join(source))
                    .current_dir(&app)
                    .env("PUY_HOME", work.join("home"))
                    .env("PUY_TOOLCHAIN_MIRROR", work.join("mirror"))
                    .env_remove("PUY_OFFLINE"),
                &format!("puy build --target {target} {source}"),
            )
        };
        std::thread::scope(|scope| {
            let builds = [
                ("web", "tests/web/process_run.pas"),
                ("web", "tests/web/process_signals.pas"),
                ("web", "tests/web/listeners_prefork.pas"),
                ("web", "tests/web/listeners_tree.pas"),
                ("web", "tests/web/listeners_fetch.pas"),
                ("web", "tests/web/pipes_children.pas"),
                ("web", "tests/web/supervisor_children.pas"),
                ("web", "tests/web/app_worker_parts.pas"),
                ("web", "examples/prefork_server.pas"),
                ("web", "examples/supervised_prefork.pas"),
                ("web", "examples/worker_rpc.pas"),
                ("web", page_processes),
                ("web", "crates/puy-testsuite/web/canvas_page.pas"),
                ("web-standalone", page_processes),
            ]
            .map(|program| scope.spawn(move || build(program)));
            builds
                .into_iter()
                .try_for_each(|b| b.join().expect("the build does not panic").map(drop))
        })?;

        // The output runs in Node with the glue `puy build` wrote
        let hello = app.join("hello");
        let out = run_ok(
            Command::new(node())
                .arg(repo.join("crates/puy-testsuite/web/run.mjs"))
                .arg(hello.join("puy.js"))
                .arg(hello.join("hello.wasm"))
                .arg(hello.join("hello.puyc")),
            "node run.mjs",
        )?;
        let got: serde_json::Value =
            serde_json::from_str(out.trim()).map_err(|e| format!("run.mjs: {e}: {out}"))?;
        let expected = serde_json::json!({
            "exitCode": 3,
            "report": "",
            "fatal": null,
            "stdout": ["Hello from the browser\n", "line 2\n"],
            "stderr": ["to stderr\n"],
        });
        if got != expected {
            return Err(format!(
                "the output of `puy build --target web` in Node:\n  expected {expected}\n  got      {got}"
            ));
        }
        println!("ok: the output runs in Node");

        // The compressed output runs in Node, unpacked by the unpacker it holds; past the limit
        // of the unpacked size it does not load
        let node_packed = |extra: &[String]| {
            let mut cmd = Command::new(node());
            cmd.arg(repo.join("crates/puy-testsuite/web/run.mjs"))
                .arg(packed.join("puy.js"))
                .arg(packed.join(format!("{packed_name}.wasm")))
                .arg(packed.join(format!("{packed_name}.puyc")))
                .arg("--unpacker")
                .arg(packed.join("puy-stub.wasm"))
                .args(extra);
            cmd
        };
        let out = run_ok(&mut node_packed(&[]), "node run.mjs (compressed)")?;
        let got: serde_json::Value =
            serde_json::from_str(out.trim()).map_err(|e| format!("run.mjs: {e}: {out}"))?;
        let expected = serde_json::json!({
            "exitCode": 0,
            "report": "",
            "fatal": null,
            "stdout": ["Hello from the compressed folder\n"],
            "stderr": [],
        });
        if got != expected {
            return Err(format!(
                "the compressed output in Node:\n  expected {expected}\n  got      {got}"
            ));
        }
        // One byte less than the runtime: the program, much smaller, fits
        let limit = runtime.len() - 1;
        let stderr = run_failing(
            &mut node_packed(&["--unpack-limit".into(), limit.to_string()]),
            "node run.mjs (compressed, over the limit)",
        )?;
        let message = format!(
            "puy: cannot unpack `wasm`: it unpacks to more than {limit} bytes (unpackLimit)"
        );
        if !stderr.contains(&message) {
            return Err(format!(
                "the compressed output over the limit in Node:\n  expected `{message}`\n  got {stderr}"
            ));
        }
        println!("ok: the compressed output runs in Node, and not past the limit");

        if std::env::var("PUY_TEST_CARGO").as_deref() == Ok("1") {
            super::extensions::check_extensions(&puy, &runtime, work)?;
        } else {
            println!("skipped: set PUY_TEST_CARGO=1 to build the runtime of `web` with Cargo");
        }

        // The pages in headless Chromium
        let status = Command::new(node())
            .arg(repo.join("crates/puy-testsuite/web/browser.mjs"))
            .arg(&app)
            .status()
            .map_err(|e| format!("cannot run node: {e}"))?;
        if !status.success() {
            return Err("the checks in Chromium failed".to_string());
        }

        super::examples::check_examples(&puy, work)
    }
}

/// The browser examples (`examples/web/`; `docs/guide/web.md`): built with `puy build --target
/// web`, run in Node against the example's chat server, run natively, and opened in headless
/// Chromium from that server.
#[cfg(not(target_arch = "wasm32"))]
mod examples {
    use std::io::BufRead;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    use super::native::{node, read, repo, run_ok};

    /// The browser programs of `examples/web/`.
    const PROGRAMS: &[&str] = &[
        "chat_client",
        "fetch_members",
        "call_from_js",
        "notify",
        "share_work",
        "chart",
    ];

    /// The input `notify.pas` gets fixed before it starts (in the template page and natively),
    /// and what it then writes: the notification comes after 1 s of real time, once the input
    /// is read.
    const NOTIFY_INPUT: &str = "Alice\nfirst\nsecond";
    const NOTIFY_FIXED: &str = "name? hello, Alice\n\
                                line: first\n\
                                line: second\n\
                                end of input\n\
                                reminder: 1 second passed\n";

    /// The chat server of the examples (`examples/web/chat_server.pas`) run natively with
    /// `puy run`, stopped with SIGTERM when dropped.
    struct ChatServer {
        child: Child,
        /// `127.0.0.1:<port>`
        address: String,
        /// The lines the server wrote after the first one, read on a thread.
        rest: Option<std::thread::JoinHandle<Vec<String>>>,
    }

    impl ChatServer {
        fn start(puy: &Path, root: &Path, work: &Path) -> Result<ChatServer, String> {
            let mut child = Command::new(puy)
                .arg("run")
                .arg(repo().join("examples/web/chat_server.pas"))
                .args(["--port", "0", "--root"])
                .arg(root)
                .env("PUY_HOME", work.join("home"))
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
                .map_err(|e| format!("cannot run the chat server: {e}"))?;
            let stdout = child.stdout.take().expect("stdout is piped");
            let mut lines = std::io::BufReader::new(stdout).lines();
            let first = match lines.next() {
                Some(Ok(line)) => line,
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("the chat server wrote no first line".into());
                }
            };
            let Some(address) = first.strip_prefix("chat server on http://") else {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("the first line of the chat server: {first}"));
            };
            let address = address.to_string();
            let rest = std::thread::spawn(move || lines.map_while(Result::ok).collect());
            Ok(ChatServer {
                child,
                address,
                rest: Some(rest),
            })
        }

        /// Stops the server with SIGTERM, as Ctrl+C would, and returns what it wrote after the
        /// first line.
        fn stop(mut self) -> Result<Vec<String>, String> {
            let pid = self.child.id().to_string();
            run_ok(Command::new("kill").args(["-TERM", &pid]), "kill -TERM")?;
            let status = self.child.wait().map_err(|e| e.to_string())?;
            let rest = self
                .rest
                .take()
                .expect("the lines are read once")
                .join()
                .unwrap_or_default();
            if !status.success() {
                return Err(format!(
                    "the chat server ended with {status} after SIGTERM:\n{}",
                    rest.join("\n")
                ));
            }
            Ok(rest)
        }
    }

    impl Drop for ChatServer {
        fn drop(&mut self) {
            if self.rest.is_some() {
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
    }

    /// Runs the program `name` built in `dir` in Node (`web/example.mjs`) and compares what it
    /// wrote (and what the driver showed) with the expected JSON.
    fn check_node(
        dir: &Path,
        name: &str,
        extra: &[String],
        expected: serde_json::Value,
    ) -> Result<(), String> {
        let out = run_ok(
            Command::new(node())
                .arg(repo().join("crates/puy-testsuite/web/example.mjs"))
                .arg(dir.join(name))
                .arg(name)
                .args(extra),
            "node example.mjs",
        )?;
        let got: serde_json::Value =
            serde_json::from_str(out.trim()).map_err(|e| format!("example.mjs: {e}: {out}"))?;
        if got != expected {
            return Err(format!(
                "examples/web/{name}.pas in Node:\n  expected {expected}\n  got      {got}"
            ));
        }
        println!("ok: examples/web/{name}.pas runs in Node");
        Ok(())
    }

    /// The Web app of the examples (`examples/web/text_stats/`, a package with `web/`; the
    /// Playground's tests call it in the browser, `docs/spec/playground.md` 6.2): built in a copy
    /// as its source says, its folder has the program and the files of `web/`, `web/index.html` as
    /// the page.
    fn check_text_stats(puy: &Path, work: &Path) -> Result<(), String> {
        let sources = repo().join("examples/web/text_stats");
        let package = work.join("text_stats");
        super::extensions::copy_tree(&sources, &package)?;
        run_ok(
            Command::new(puy)
                .args(["build", "--target", "web", "main.pas"])
                .current_dir(&package)
                .env("PUY_HOME", work.join("home"))
                .env("PUY_TOOLCHAIN_MIRROR", work.join("mirror"))
                .env_remove("PUY_OFFLINE"),
            "puy build --target web (examples/web/text_stats)",
        )?;
        let out = package.join("dist/web/main");
        for name in ["main.wasm", "main.puyc", "puy.js"] {
            if !out.join(name).is_file() {
                return Err(format!(
                    "examples/web/text_stats: dist/web/main/ has no {name}"
                ));
            }
        }
        for name in ["index.html", "app.js", "style.css"] {
            if read(&out.join(name))? != read(&sources.join("web").join(name))? {
                return Err(format!(
                    "examples/web/text_stats: dist/web/main/{name} is not web/{name}"
                ));
            }
        }
        println!("ok: puy build --target web of examples/web/text_stats copies its web/");
        Ok(())
    }

    /// Writes `options` (JSON) into the empty options of the template page in `folder`, as a
    /// user would (`#puy-options`; `docs/spec/build.md` 2.9).
    fn set_page_options(folder: &Path, options: &str) -> Result<(), String> {
        let page = folder.join("index.html");
        let text = String::from_utf8(read(&page)?).map_err(|e| e.to_string())?;
        let marker = r#"<script type="application/json" id="puy-options">{}</script>"#;
        if !text.contains(marker) {
            return Err(format!("`{}` has no empty options", page.display()));
        }
        let options =
            format!(r#"<script type="application/json" id="puy-options">{options}</script>"#);
        std::fs::write(&page, text.replace(marker, &options)).map_err(|e| e.to_string())
    }

    pub fn check_examples(puy: &Path, work: &Path) -> Result<(), String> {
        let repo = repo();
        let sources = repo.join("examples/web");
        let dir = work.join("examples");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for name in PROGRAMS {
            run_ok(
                Command::new(puy)
                    .args(["build", "--target", "web"])
                    .arg(sources.join(format!("{name}.pas")))
                    .current_dir(&dir)
                    .env("PUY_HOME", work.join("home"))
                    .env("PUY_TOOLCHAIN_MIRROR", work.join("mirror"))
                    .env_remove("PUY_OFFLINE"),
                "puy build --target web (examples/web)",
            )?;
        }
        // The page of call_from_js and the module it imports, as the example says
        let calls = dir.join("call_from_js");
        std::fs::write(
            calls.join("index.html"),
            read(&sources.join("call_from_js.html"))?,
        )
        .map_err(|e| e.to_string())?;
        std::fs::write(
            calls.join("call_from_js.mjs"),
            read(&sources.join("call_from_js.mjs"))?,
        )
        .map_err(|e| e.to_string())?;
        // The page of chart, as the example says
        std::fs::write(
            dir.join("chart").join("index.html"),
            read(&sources.join("chart.html"))?,
        )
        .map_err(|e| e.to_string())?;
        // The page of notify, as the example says; the same program once more with the template
        // page, whose options fix the input (`docs/spec/build.md` 2.9)
        std::fs::write(
            dir.join("notify").join("index.html"),
            read(&sources.join("notify.html"))?,
        )
        .map_err(|e| e.to_string())?;
        run_ok(
            Command::new(puy)
                .args(["build", "--target", "web", "-o"])
                .arg(dir.join("notify_fixed"))
                .arg(sources.join("notify.pas"))
                .env("PUY_HOME", work.join("home"))
                .env("PUY_TOOLCHAIN_MIRROR", work.join("mirror"))
                .env_remove("PUY_OFFLINE"),
            "puy build --target web (examples/web/notify.pas)",
        )?;
        let options = serde_json::json!({ "stdin": NOTIFY_INPUT }).to_string();
        set_page_options(&dir.join("notify_fixed"), &options)?;
        println!("ok: puy build --target web of examples/web");

        check_text_stats(puy, work)?;

        let server = ChatServer::start(puy, &dir, work)?;
        let address = server.address.clone();
        let ws = format!("ws://{address}/chat");
        let http = format!("http://{address}");

        let chat = |url: &str| {
            format!(
                "joining {url}\n\
                 server: browser joined\n\
                 browser: hello from the browser\n\
                 browser: Pascal on WebAssembly\n\
                 left the room\n"
            )
        };
        let members = |lines: u32| format!("lines said: {lines}\nnobody is in the room\n");
        check_node(
            &dir,
            "chat_client",
            &["--arg".into(), ws.clone()],
            serde_json::json!({ "exitCode": 0, "stdout": chat(&ws), "stderr": "", "shown": [] }),
        )?;
        check_node(
            &dir,
            "fetch_members",
            &["--arg".into(), http.clone()],
            serde_json::json!({ "exitCode": 0, "stdout": members(2), "stderr": "", "shown": [] }),
        )?;
        check_node(
            &dir,
            "call_from_js",
            &[
                "--driver".into(),
                calls
                    .join("call_from_js.mjs")
                    .to_string_lossy()
                    .into_owned(),
            ],
            serde_json::json!({
                "exitCode": 0,
                "stdout": "waiting for calls\ngreet JavaScript\nstats of 5 numbers\nreverse 3 bytes\ndone\n",
                "stderr": "",
                "shown": [
                    "Hello, JavaScript, from Pascal",
                    "count 5, sum 14, mean 2.8",
                    "EArgumentException: stats needs at least one number",
                    "reversed: cba",
                    "the program ended with 0",
                ],
            }),
        )?;

        // The same chat client and fetch run natively too
        for (name, url, expected) in [
            ("chat_client", &ws, chat(&ws)),
            ("fetch_members", &http, members(4)),
        ] {
            let out = run_ok(
                Command::new(puy)
                    .arg("run")
                    .arg(sources.join(format!("{name}.pas")))
                    .arg(url)
                    .env("PUY_HOME", work.join("home")),
                "puy run (examples/web)",
            )?;
            if out != expected {
                return Err(format!(
                    "examples/web/{name}.pas natively:\n--- expected\n{expected}--- got\n{out}"
                ));
            }
        }
        println!("ok: examples/web/chat_client.pas and fetch_members.pas run natively");

        // share_work natively: the same count alone and with children (the times vary)
        let out = run_ok(
            Command::new(puy)
                .arg("run")
                .arg(sources.join("share_work.pas"))
                .args(["20000", "2"])
                .env("PUY_HOME", work.join("home")),
            "puy run (examples/web/share_work.pas)",
        )?;
        let count = "primes below 20000: 2262";
        let lines: Vec<&str> = out.lines().collect();
        if !matches!(lines[..], [a, alone, b, shared]
            if a == count && alone.starts_with("alone: ")
                && b == count && shared.starts_with("with 2 children: "))
        {
            return Err(format!("examples/web/share_work.pas natively:\n{out}"));
        }
        println!("ok: examples/web/share_work.pas runs natively");

        // notify natively, with the input fixed in a file
        let input = work.join("notify.in");
        std::fs::write(&input, NOTIFY_INPUT).map_err(|e| e.to_string())?;
        let begun = std::time::Instant::now();
        let out = run_ok(
            Command::new(puy)
                .arg("run")
                .arg(sources.join("notify.pas"))
                .stdin(std::fs::File::open(&input).map_err(|e| e.to_string())?)
                .env("PUY_HOME", work.join("home")),
            "puy run (examples/web/notify.pas)",
        )?;
        let elapsed = begun.elapsed();
        if elapsed < std::time::Duration::from_secs(1) {
            return Err(format!(
                "examples/web/notify.pas natively ended after {elapsed:?}, before its 1 s sleep"
            ));
        }
        if out != NOTIFY_FIXED {
            return Err(format!(
                "examples/web/notify.pas natively:\n--- expected\n{NOTIFY_FIXED}--- got\n{out}"
            ));
        }
        println!("ok: examples/web/notify.pas runs natively");

        // The pages in headless Chromium, served by the chat server: the same origin. Their
        // options get the server's URL as a user would write it (`docs/spec/build.md` 2.9)
        for (name, url) in [("chat_client", &ws), ("fetch_members", &http)] {
            let options = serde_json::json!({ "args": [url] }).to_string();
            set_page_options(&dir.join(name), &options)?;
        }
        let options = serde_json::json!({ "args": ["200000", "2"] }).to_string();
        set_page_options(&dir.join("share_work"), &options)?;
        let status = Command::new(node())
            .arg(repo.join("crates/puy-testsuite/web/browser-examples.mjs"))
            .arg(&http)
            .arg(NOTIFY_FIXED)
            .status()
            .map_err(|e| format!("cannot run node: {e}"))?;
        if !status.success() {
            return Err("the checks of the examples in Chromium failed".to_string());
        }

        let rest = server.stop()?;
        if rest != ["chat server stopped"] {
            return Err(format!(
                "the chat server after SIGTERM wrote {rest:?}, expected [\"chat server stopped\"]"
            ));
        }
        println!("ok: the chat server stops on SIGTERM");
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod extensions {
    use std::path::Path;
    use std::process::Command;

    use super::native::{node, read, repo, run_ok};

    /// Copies the folder `from` to `to`.
    pub(super) fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
        std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
        for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
            let path = entry.map_err(|e| e.to_string())?.path();
            let dest = to.join(path.file_name().expect("an entry has a name"));
            if path.is_dir() {
                copy_tree(&path, &dest)?;
            } else {
                std::fs::copy(&path, &dest).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        Ok(())
    }

    /// Builds the application of `tests/custom-runtime/` for `web` with Cargo (the crates of puy
    /// from this repository; `PUY_SOURCE_DIR`), with the glue of the archive in the mirror of
    /// `work`, and calls the function of its extension crate in Node. `runtime` is the runtime
    /// of puy without extensions, for the sizes.
    pub fn check_extensions(puy: &Path, runtime: &[u8], work: &Path) -> Result<(), String> {
        let repo = repo();
        // Kept between runs, so that Cargo's `target` is reused, and the application in the same
        // place, so that the project of its crates is too; the toolchains come from the mirror of
        // this run
        let home = repo.join("target/check-web-build-home");
        let _ = std::fs::remove_dir_all(home.join("toolchains"));
        let app = home.join("greet-app");
        let _ = std::fs::remove_dir_all(&app);
        copy_tree(&repo.join("tests/custom-runtime"), &app)?;
        let out = Command::new(puy)
            .args(["build", "--target", "web"])
            .current_dir(&app)
            .env("PUY_HOME", &home)
            .env("PUY_SOURCE_DIR", &repo)
            .env("PUY_TOOLCHAIN_MIRROR", work.join("mirror"))
            .env_remove("PUY_DELEGATED")
            .env_remove("PUY_OFFLINE")
            .output()
            .map_err(|e| format!("cannot run puy: {e}"))?;
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        if !out.status.success() {
            return Err(format!(
                "puy build --target web with an extension crate failed ({}):\n{stderr}",
                out.status
            ));
        }
        let dir = app.join("dist/web/hello");
        let wasm = read(&dir.join("hello.wasm"))?;
        let heading = "building release for web (extensions: greet)";
        let size = format!("  wasm: {} bytes", wasm.len());
        if !stderr.lines().any(|l| l == heading) || !stderr.lines().any(|l| l == size) {
            return Err(format!(
                "the report of `puy build --target web` with an extension crate:\n  expected `{heading}` and `{size}`\n  got {stderr}"
            ));
        }
        let out = run_ok(
            Command::new(node())
                .arg(repo.join("crates/puy-testsuite/web/run.mjs"))
                .arg(dir.join("puy.js"))
                .arg(dir.join("hello.wasm"))
                .arg(dir.join("hello.puyc")),
            "node run.mjs (extension crate)",
        )?;
        let got: serde_json::Value =
            serde_json::from_str(out.trim()).map_err(|e| format!("run.mjs: {e}: {out}"))?;
        let expected = serde_json::json!({
            "exitCode": 0,
            "report": "",
            "fatal": null,
            "stdout": ["Hello, Puy, from Rust\n"],
            "stderr": [],
        });
        if got != expected {
            return Err(format!(
                "the output with an extension crate in Node:\n  expected {expected}\n  got      {got}"
            ));
        }
        println!(
            "ok: the runtime of `web` with an extension crate calls it in Node (runtime {} -> {} \
             bytes)",
            runtime.len(),
            wasm.len()
        );
        // The page of `web-standalone` is built with the runtime with the crate: the report names
        // the crate (`docs/spec/build.md` 2.10)
        let out = Command::new(puy)
            .args(["build", "--target", "web-standalone"])
            .current_dir(&app)
            .env("PUY_HOME", &home)
            .env("PUY_SOURCE_DIR", &repo)
            .env("PUY_TOOLCHAIN_MIRROR", work.join("mirror"))
            .env_remove("PUY_DELEGATED")
            .env_remove("PUY_OFFLINE")
            .output()
            .map_err(|e| format!("cannot run puy: {e}"))?;
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let heading = "building release for web-standalone (compressed; extensions: greet)";
        if !out.status.success() || !stderr.lines().any(|l| l == heading) {
            return Err(format!(
                "puy build --target web-standalone with an extension crate ({}):\n  expected \
                 `{heading}`\n  got {stderr}",
                out.status
            ));
        }
        read(&app.join("dist/web-standalone/hello.html"))?;
        println!("ok: the page of `web-standalone` with an extension crate");
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    native::main()
}

/// On wasm32, only make it build (`cargo test --target wasm32-wasip2` also builds bins).
#[cfg(target_arch = "wasm32")]
fn main() -> std::process::ExitCode {
    eprintln!("check-web-build runs only on native targets");
    std::process::ExitCode::from(2)
}
