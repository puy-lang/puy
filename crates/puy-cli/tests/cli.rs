//! Tests through the `puy` command (`docs/design/testing.md` 3.10).
//!
//! 1. Runs the executable cases in `tests/diff/` and `tests/golden/` also as `puy run` child
//!    processes, and checks that stdout, stderr, and exit code match the runner (`puy-testsuite`).
//! 2. Runs the cases in `tests/cli/` (things only the CLI produces: inline metadata E2507,
//!    `puy fix` lines, usage error exit code 2, `--format json`, `-e`, stdin) with the arguments
//!    in `<name>.cmd` and optional environment overrides in `<name>.env`. A case with
//!    `<name>.os` runs only on the operating systems it lists; one with `<name>.root` runs as root
//!    (through `sudo` with `PUY_TEST_SUDO=1`), else it is reported as skipped; one with `<name>.dir` runs in the
//!    folder it names (from the case's folder).
//!
//! `PUY_UPDATE_GOLDEN=1` rewrites `.out` / `.err` / `.code` / `.xml` / `.fixed.pas` in `tests/cli/`.
//! Native only (spawns child processes).

#![cfg(not(target_os = "wasi"))]

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[path = "cli/help_diff.rs"]
mod help_diff;
#[path = "cli/prebuilt.rs"]
mod prebuilt;
#[path = "cli/switch.rs"]
mod switch;

fn puy() -> &'static str {
    env!("CARGO_BIN_EXE_puy")
}

/// Builds the runtime `puy-runtime` and the stub `puy-stub` next to `puy` (where `puy build`
/// looks for them; `docs/spec/build.md` 2.5, 7.1): `cargo test -p puy` does not build the
/// executables of other packages, and Cargo does nothing when they are up to date. Once per test
/// process.
fn ensure_runtime() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| {
        let dir = Path::new(puy()).parent().expect("puy is in a directory");
        // `target/<profile>/`, or `target/<triple>/<profile>/` with `--target`. Cargo puts
        // `CACHEDIR.TAG` in `target/<triple>/` too, so the layout is told by the name of the
        // directory (the triple this is built for) and the directory above it (the target
        // directory, with the tag); a target directory nested in another one is not taken for
        // `target/<triple>/`
        let profile = dir.file_name().expect("a profile directory");
        let above = dir.parent().expect("a target directory");
        let mut cargo = Command::new(env!("CARGO"));
        cargo.args([
            "build",
            "-p",
            "puy-runtime",
            "-p",
            "puy-stub",
            "--target-dir",
        ]);
        match above.parent() {
            Some(outer)
                if above.file_name() == Some(std::ffi::OsStr::new(env!("PUY_BUILD_TARGET")))
                    && outer.join("CACHEDIR.TAG").exists() =>
            {
                cargo
                    .arg(outer)
                    .arg("--target")
                    .arg(env!("PUY_BUILD_TARGET"));
            }
            _ => {
                cargo.arg(above);
            }
        }
        if profile != "debug" {
            cargo.arg("--profile").arg(profile);
        }
        let status = cargo.status().expect("run cargo");
        assert!(status.success(), "cannot build puy-runtime and puy-stub");
        // Built for another target, they would replace the ones of this target in its directory
        // and `puy build` would make executables of the wrong target
        for file in ["puy-runtime", "puy-stub"] {
            let path = dir.join(format!("{file}{}", std::env::consts::EXE_SUFFIX));
            let out = command_output(Command::new(&path).arg("--describe"));
            let target = format!("\"target\":\"{}\"", puy_host::runtime_target());
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && stdout.contains(&target),
                "{file} is not built for {target}: {stdout}{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    });
}

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests")
}

fn update() -> bool {
    std::env::var_os("PUY_UPDATE_GOLDEN").is_some_and(|v| !v.is_empty() && v != "0")
}

struct Outcome {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: i32,
}

impl Outcome {
    fn of(output: std::process::Output) -> Outcome {
        Outcome {
            code: exit_code(&output.status),
            stdout: output.stdout,
            stderr: output.stderr,
        }
    }
}

/// A run of `puy` that went past its time limit: stopped with its process group, with what it
/// wrote until then.
struct TimedOut {
    limit: Duration,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    /// Whether the output stayed open after the stop (a process out of the group holds it).
    output_left_open: bool,
    /// Whether `puy` itself ended within the limit, and only its output did not close.
    puy_ended: bool,
}

impl TimedOut {
    fn message(&self) -> String {
        let what = if self.puy_ended {
            "ended, but its output (held by a program it started) did not close"
        } else {
            "did not end"
        };
        let mut text = format!(
            "{what} within {} s; stopped\n--- stdout until then ---\n{}\n--- stderr until then ---\n{}\n",
            self.limit.as_secs(),
            String::from_utf8_lossy(&self.stdout),
            String::from_utf8_lossy(&self.stderr)
        );
        if self.output_left_open {
            text.push_str(
                "the output stayed open after the stop: a process out of its group holds it\n",
            );
        }
        text
    }
}

/// The time limit of a run of `puy` in the tests (a case of `tests/cli/` sets its own in
/// `<name>.timeout`; `docs/design/testing.md` 3.10): a run past it is stopped and fails, rather
/// than holding up the tests until the job's own limit.
const RUN_LIMIT: Duration = Duration::from_secs(120);

/// Runs `puy` with arguments in `cwd`, feeding `stdin` to standard input.
fn run(cwd: &Path, args: &[String], stdin: &[u8]) -> Outcome {
    run_with_env(cwd, args, stdin, Vec::new())
}

/// [`run`] with environment overrides; a run past [`RUN_LIMIT`] fails the test.
fn run_with_env(cwd: &Path, args: &[String], stdin: &[u8], env: Vec<(String, String)>) -> Outcome {
    run_limited(cwd, args, stdin, env, RUN_LIMIT)
        .unwrap_or_else(|t| panic!("puy {}: {}", args.join(" "), t.message()))
}

/// Runs `puy` in a process group of its own, stopped with the whole group (the programs it
/// started included) past `limit`.
fn run_limited(
    cwd: &Path,
    args: &[String],
    stdin: &[u8],
    env: Vec<(String, String)>,
    limit: Duration,
) -> Result<Outcome, TimedOut> {
    command_limited(&mut puy_command(cwd, args, env), Some(stdin), limit).map(Outcome::of)
}

/// `puy` with arguments in `cwd`, in the environment of the tests.
fn puy_command(cwd: &Path, args: &[String], env: Vec<(String, String)>) -> Command {
    let mut command = Command::new(puy());
    command
        .args(args)
        .current_dir(cwd)
        .env("PUY_STDOUT_BUFFERING", "full")
        // The records of the log (the runtime warnings) without their time, to the standard
        // error (docs/design/logging.md 6.1)
        .env("PUY_LOG_TIME", "none")
        .env_remove("PUY_LOG_LEVEL")
        .env_remove("PUY_LOG_FORMAT")
        .env_remove("PUY_LOG_OUTPUT")
        .env_remove("PUY_RUNTIME_INFO")
        .env_remove("PUY_RUNTIME_INFO_FILE")
        .env_remove("PUY_LONG_HOST_OPERATION")
        .env_remove("PUY_RUNTIME_WARNINGS")
        .env_remove("PUY_VARIABLE_DUMP")
        // The version of puy the tests are for is this one (`docs/spec/build.md` 8.8)
        .env_remove("PUY_TOOLCHAIN")
        .env_remove("PUY_SWITCHED")
        .env_remove("PUY_ENTRY_VERSION")
        .env_remove("PUY_TEST_AS_RELEASED")
        .env_remove("NO_COLOR")
        .env_remove("CLICOLOR_FORCE")
        // Same environment variables as the runner's (puy-testsuite) `FixedEnv`
        .env("PUY_TEST_HOME", "/home/puy")
        // The cache of the dependency packages in the working directory, never the user's
        // (`docs/spec/packages.md` 6.4); a test that runs in the source tree keeps it in the
        // target's temporary directory, as `puy run` writes the compiled programs there (13)
        .env("PUY_HOME", puy_home_for(cwd))
        .env("EMPTY", "")
        .env_remove("PUY_TEST_MISSING")
        // `cargo test` builds the runtime in debug: no W0044 on every `puy build` (a test that
        // checks it sets the variable empty)
        .env("PUY_ALLOW_DEBUG_RUNTIME", "1")
        // A directory that is not there: the runtimes of other targets are never fetched from the
        // network (`docs/spec/build.md` 8.6); a case names its own mirror in its `.env`
        .env("PUY_TOOLCHAIN_MIRROR", "no-toolchain-mirror")
        .envs(env);
    command
}

/// How the cases that need root (`<name>.root`) run, or why they do not.
#[derive(Clone, Copy)]
enum AsRoot {
    /// The tests run as root.
    Already,
    /// Through `sudo`, which `PUY_TEST_SUDO=1` allows (CI): the tests never use it by themselves.
    Sudo,
    No,
}

/// Where the runs of `test` through `sudo` work: outside of the checkout. A canceled CI job is killed at
/// any moment, and what root made until then would stay: in the checkout, the next job of the
/// runner could not remove it, and would fail before its first step.
fn sudo_dir(test: &str) -> PathBuf {
    std::env::temp_dir().join(format!("puy-cli-root-{test}-{}", std::process::id()))
}

/// Whether `path` is in the [`sudo_dir`] of one of the tests that have one.
fn in_sudo_dir(path: &Path) -> bool {
    ["cases", "container"]
        .iter()
        .any(|test| path.starts_with(sudo_dir(test)))
}

impl AsRoot {
    fn here() -> AsRoot {
        #[cfg(unix)]
        // SAFETY: geteuid has no preconditions.
        if unsafe { libc::geteuid() } == 0 {
            return AsRoot::Already;
        }
        match std::env::var("PUY_TEST_SUDO") {
            Ok(value) if value == "1" => AsRoot::Sudo,
            _ => AsRoot::No,
        }
    }

    /// [`run_limited`] as root. With `sudo`, `cwd` is in a [`sudo_dir`], and the files the run
    /// made there are given back to the user of the tests.
    fn run(
        self,
        cwd: &Path,
        args: &[String],
        stdin: &[u8],
        env: Vec<(String, String)>,
        limit: Duration,
    ) -> Result<Outcome, TimedOut> {
        let AsRoot::Sudo = self else {
            return run_limited(cwd, args, stdin, env, limit);
        };
        assert!(in_sudo_dir(cwd), "{}", cwd.display());
        let command = puy_command(cwd, args, env);
        let mut sudo = Command::new("sudo");
        // The user of the tests cannot stop what runs as root: `timeout` does, before the limit
        let secs = limit.as_secs().saturating_sub(10).max(1).to_string();
        sudo.args(["-n", "timeout", "--kill-after=5", &secs, "env"])
            .current_dir(cwd);
        for (name, _) in command.get_envs().filter(|(_, value)| value.is_none()) {
            sudo.arg("-u").arg(name);
        }
        for (name, value) in command.get_envs() {
            if let Some(value) = value {
                let mut pair = name.to_owned();
                pair.push("=");
                pair.push(value);
                sudo.arg(pair);
            }
        }
        sudo.arg(command.get_program()).args(command.get_args());
        let outcome = command_limited(&mut sudo, Some(stdin), limit).map(Outcome::of);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let owner = fs::metadata(env!("CARGO_TARGET_TMPDIR")).expect("the target directory");
            let owner = format!("{}:{}", owner.uid(), owner.gid());
            let given = Command::new("sudo")
                .args(["-n", "chown", "-R", &owner])
                .arg(cwd)
                .status()
                .expect("run sudo");
            assert!(given.success(), "cannot give back {}", cwd.display());
        }
        outcome
    }
}

/// Whether a user without privileges can use a user namespace. AppArmor may forbid it (Ubuntu).
fn has_user_namespaces() -> bool {
    let setting = |name: &str| fs::read_to_string(format!("/proc/sys/{name}")).unwrap_or_default();
    setting("kernel/apparmor_restrict_unprivileged_userns").trim() != "1"
        && setting("kernel/unprivileged_userns_clone").trim() != "0"
        && setting("user/max_user_namespaces").trim() != "0"
}

/// Whether the root of the tests is one of a user namespace, as in an unprivileged container: the
/// first namespace alone maps every ID.
fn in_user_namespace() -> bool {
    let map = fs::read_to_string("/proc/self/uid_map").unwrap_or_default();
    !map.split_whitespace().eq(["0", "0", "4294967295"])
}

/// Says that a case did not run, also without `--nocapture`: `eprintln!` would be kept back.
fn report_skipped(reason: &str, name: &str) {
    let _ = writeln!(io::stderr(), "skipped ({reason}): {name}");
}

/// Like Command::output, with supervision and without the environment overrides of run_limited.
fn command_output(command: &mut Command) -> std::process::Output {
    command_output_within(command, RUN_LIMIT)
}

fn command_output_within(command: &mut Command, limit: Duration) -> std::process::Output {
    command_limited(command, None, limit)
        .unwrap_or_else(|timeout| panic!("{command:?}: {}", timeout.message()))
}

fn command_limited(
    command: &mut Command,
    stdin: Option<&[u8]>,
    limit: Duration,
) -> Result<std::process::Output, TimedOut> {
    command
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = Supervised::spawn(command);
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        let (sender, receiver) = mpsc::channel();
        let mut pipe = pipe.expect("a piped output");
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            // Taken up to where the reading stops; an error ends the output there
            let _ = pipe.read_to_end(&mut bytes);
            let _ = sender.send(bytes);
        });
        receiver
    };
    let stdout = read(child.child.stdout.take().map(|p| Box::new(p) as _));
    let stderr = read(child.child.stderr.take().map(|p| Box::new(p) as _));
    if let Some(stdin) = stdin {
        // On a thread of its own, so that a child that does not read it cannot hold up the
        // limit; writing fails once the child is stopped
        let mut input = child.child.stdin.take().expect("a piped stdin");
        let stdin = stdin.to_vec();
        std::thread::spawn(move || {
            let _ = input.write_all(&stdin);
        });
    }
    let deadline = Instant::now() + limit;
    let status = child.poll_until(deadline);
    // Within the limit too, for the output that a program `puy` started may keep open
    let output = |receiver: &mpsc::Receiver<Vec<u8>>, until: Instant| {
        receiver
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .ok()
    };
    let (out, err) = match status {
        Some(_) => {
            // The output of a `puy` that ended near the limit may still be on its way from the
            // reader threads
            let until = deadline.max(Instant::now() + Duration::from_secs(1));
            (output(&stdout, until), output(&stderr, until))
        }
        None => (None, None),
    };
    if let (Some(status), Some(out), Some(err)) = (status, &out, &err) {
        child.finish();
        return Ok(std::process::Output {
            stdout: out.clone(),
            stderr: err.clone(),
            status,
        });
    }
    child.stop();
    // The programs of the group are gone: their output ends soon
    let grace = Instant::now() + Duration::from_secs(10);
    let out = out.or_else(|| output(&stdout, grace));
    let err = err.or_else(|| output(&stderr, grace));
    Err(TimedOut {
        limit,
        puy_ended: status.is_some(),
        output_left_open: out.is_none() || err.is_none(),
        stdout: out.unwrap_or_default(),
        stderr: err.unwrap_or_default(),
    })
}

/// A child process in a process group of its own (Unix), with a watcher that stops the group
/// when this test process ends without saying the child is done: a test process killed (a
/// cancelled CI job, Ctrl+C) leaves no `puy` behind. On Windows only the child is stopped, at
/// its time limit.
struct Supervised {
    child: std::process::Child,
    /// The watcher's standard input: `done` and its end stand it down, its end alone (this
    /// process gone) has it stop the group.
    #[cfg(unix)]
    watcher: Option<(std::process::ChildStdin, std::process::Child)>,
}

impl Supervised {
    fn poll_until(&mut self, deadline: Instant) -> Option<std::process::ExitStatus> {
        loop {
            if let Some(status) = self.child.try_wait().expect("wait for child") {
                return Some(status);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn wait(&mut self) -> std::process::ExitStatus {
        self.poll_until(Instant::now() + RUN_LIMIT)
            .expect("child did not exit within RUN_LIMIT")
    }

    fn spawn(command: &mut Command) -> Supervised {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let child = command.spawn().expect("spawn puy");
        #[cfg(unix)]
        {
            // The group's number is the child's process ID. The watcher ignores the signals
            // that end the tests with it (Ctrl+C reaches the whole foreground group).
            let mut watcher = Command::new("/bin/sh")
                .args([
                    "-c",
                    r#"trap '' INT TERM HUP; read line; [ "$line" = done ] || kill -s KILL -- "-$1""#,
                    "puy-test-watcher",
                ])
                .arg(child.id().to_string())
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn the watcher of puy");
            let input = watcher.stdin.take().expect("a piped stdin");
            Supervised {
                child,
                watcher: Some((input, watcher)),
            }
        }
        #[cfg(not(unix))]
        Supervised { child }
    }

    /// Stops the child with its group and waits for it.
    fn stop(&mut self) {
        #[cfg(unix)]
        {
            let group = libc::pid_t::try_from(self.child.id()).expect("a process ID");
            // The group's number is the child's while the child is not waited for. Once it is,
            // only a program left in the group keeps the number taken; with none left (the
            // output is held by a program that moved to a group of its own) the number may be
            // reused, so the group is stopped only if it still has a member. A window remains
            // between the check and the stop, and the watcher of a test process killed after
            // the child was waited for has the same one: both are accepted, as the OS hands the
            // process IDs out in turn and comes round to one only after many others.
            let ended = self.child.try_wait().ok().flatten().is_some();
            // SAFETY: `kill` takes no pointers
            if !ended || unsafe { libc::kill(-group, 0) } == 0 {
                // SAFETY: as above
                unsafe { libc::kill(-group, libc::SIGKILL) };
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.finish();
    }

    /// Stands the watcher down once the child has ended.
    fn finish(&mut self) {
        #[cfg(unix)]
        if let Some((mut input, mut watcher)) = self.watcher.take() {
            let _ = input.write_all(b"done\n");
            drop(input);
            let _ = watcher.wait();
        }
    }
}

impl Drop for Supervised {
    // A test that panicked before the child ended leaves no `puy` behind either.
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            self.stop();
        } else {
            self.finish();
        }
    }
}

/// `PUY_HOME` for `puy` run in `cwd`: `puy-home` in it when it is a copy in the target's
/// temporary directory (the expected outputs show that path), else one directory there.
fn puy_home_for(cwd: &Path) -> PathBuf {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    if cwd.starts_with(tmp) || in_sudo_dir(cwd) {
        PathBuf::from("puy-home")
    } else {
        tmp.join("puy-home-source")
    }
}

/// The exit code, or for a process ended by a signal 128 + its number, as a POSIX shell shows
/// it (`docs/design/process.md` 7.2).
fn exit_code(status: &std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(status) {
        return 128 + signal;
    }
    status.code().unwrap_or(-1)
}

/// Reads the file with the same stem.
fn sibling(pas: &Path, ext: &str) -> Option<Vec<u8>> {
    let p = pas.with_extension(ext);
    fs::read(&p).ok()
}

fn parse_code(bytes: &[u8]) -> i32 {
    String::from_utf8_lossy(bytes).trim().parse().unwrap()
}

/// Arguments from `.args` (one per line; same as `puy-testsuite`).
fn parse_args(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect()
}

/// Optional environment overrides from `<name>.env`, one `name=value` per line.
fn read_env(path: &Path) -> Vec<(String, String)> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(err) => panic!("{}: {err}", path.display()),
    };
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
        .map(|(i, line)| {
            let (name, value) = line
                .split_once('=')
                .unwrap_or_else(|| panic!("{}:{}: expected name=value", path.display(), i + 1));
            (name.to_owned(), value.to_owned())
        })
        .collect()
}

/// Arguments from `.cmd` (whitespace-separated; wrap in `'...'` / `"..."` to include whitespace).
fn parse_cmd(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in text.trim().chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                has = true;
            }
            None if c.is_whitespace() => {
                if has {
                    args.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            None => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        args.push(cur);
    }
    args
}

/// The last line of the report of a release build of `puy build` (`docs/spec/build.md` 2.7):
/// `more` is what follows the options every one has.
fn notices_note(more: &str) -> String {
    format!(
        "note: to distribute it, add the notices that `puy licenses --with-text --include-toolchain{more}` writes\n"
    )
}

/// Replaces the version of this puy where E2514 names it (`` this puy (`0.0.9`) ``;
/// `docs/spec/packages.md` 1.4) and where the runtimes of the targets are fetched from and put
/// (`download/v0.0.9/`, `puy-runtime-0.0.9-`, `toolchains/0.0.9`; `docs/spec/build.md` 8.6) with
/// `<version>`, so that the expected output does not change when the version is raised.
fn mask_version(bytes: &[u8]) -> Vec<u8> {
    let v = puy_core::VERSION;
    let current = format!("this puy (`{v}`)");
    // The line of the toolchain in a lock file (`docs/spec/packages.md` 7.1)
    let lock = format!("toolchain = \"{v}\"");
    String::from_utf8_lossy(bytes)
        .replace(&current, "this puy (`<version>`)")
        .replace(&lock, "toolchain = \"<version>\"")
        .replace(&format!("{v} (this puy"), "<version> (this puy")
        .replace(&format!("download/v{v}/"), "download/v<version>/")
        .replace(&format!("puy-runtime-{v}-"), "puy-runtime-<version>-")
        .replace(&format!("toolchains/{v}/"), "toolchains/<version>/")
        .into_bytes()
}

/// Shares Windows build snapshots between x64 and arm64 while keeping a wrong target visible.
fn mask_windows_build_arch(stderr: &[u8], arch: &str) -> Vec<u8> {
    let target = format!(" for windows-{arch}");
    let mut normalized = String::new();
    for line in String::from_utf8_lossy(stderr).split_inclusive('\n') {
        if line.starts_with("building ") {
            normalized.push_str(&line.replacen(&target, " for windows-<arch>", 1));
        } else {
            normalized.push_str(line);
        }
    }
    normalized.into_bytes()
}

// The host architecture is masked in a build heading even as the first line or in a debug build.
#[test]
fn masks_windows_arch_in_build_heading() {
    for (actual, expected) in [
        (
            "building debug for windows-arm64 (defines: APP)\n",
            "building debug for windows-<arch> (defines: APP)\n",
        ),
        (
            "warning\nbuilding release for windows-arm64\n",
            "warning\nbuilding release for windows-<arch>\n",
        ),
        (
            "building debug for windows-x64\n",
            "building debug for windows-x64\n",
        ),
    ] {
        assert_eq!(
            mask_windows_build_arch(actual.as_bytes(), "arm64"),
            expected.as_bytes(),
            "{actual}"
        );
    }
}

/// Replaces the time of each test on the lines of `puy test` (`(12ms)` at the end of a line;
/// `docs/spec/test.md` 5) with `(Nms)`, so that the expected output does not depend on the
/// machine.
fn mask_durations(stdout: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(stdout);
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches('\n');
        let masked = body.strip_suffix("ms)").and_then(|rest| {
            let open = rest.rfind(" (")?;
            let digits = &rest[open + 2..];
            (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                .then(|| format!("{} (Nms)", &rest[..open]))
        });
        match masked {
            Some(m) => {
                out.push_str(&m);
                out.push_str(&line[body.len()..]);
            }
            None => out.push_str(line),
        }
    }
    out.into_bytes()
}

/// Replaces what `puy bench` measured (`docs/spec/test.md` 15.3) with `<measured>`: the rest of a
/// line of a measured benchmark (`bench <name>: …`) and of a line of the comparison
/// (`  <name>: … ns/op, was …`), so that the expected output does not depend on the machine.
fn mask_measurements(stdout: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(stdout);
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches('\n');
        let measured = (body.starts_with("bench ") && !body.starts_with("bench result: "))
            || (body.starts_with("  ") && body.contains("/op, was "));
        match body.find(": ").filter(|_| measured) {
            Some(at) => {
                out.push_str(&body[..at + 2]);
                out.push_str("<measured>");
                out.push_str(&line[body.len()..]);
            }
            None => out.push_str(line),
        }
    }
    out.into_bytes()
}

/// Sets what `puy bench --format json` measured (`docs/spec/test.md` 15.4, 15.5) to zero: the
/// times and the ratios. `n` and `peak_bytes` are kept: the cases measure benchmarks for which
/// they do not depend on the machine.
fn mask_bench_json(report: &[u8]) -> Vec<u8> {
    let mut out = report.to_vec();
    for key in ["duration_ms", "median_ns", "min_ns", "max_ns", "ratio"] {
        out = mask_report_times(&out, &format!("\"{key}\":"), "0");
    }
    out
}

/// Sets the elapsed times in JSON and JUnit to zero for comparison.
fn mask_report_times(report: &[u8], prefix: &str, replacement: &str) -> Vec<u8> {
    let mut text = String::from_utf8_lossy(report).into_owned();
    let mut start = 0;
    while let Some(offset) = text[start..].find(prefix) {
        start += offset + prefix.len();
        let len = text[start..]
            .bytes()
            .take_while(|b| b.is_ascii_digit() || *b == b'.')
            .count();
        if len > 0 {
            text.replace_range(start..start + len, replacement);
            start += replacement.len();
        }
    }
    text.into_bytes()
}

/// Copies a directory, leaving out the expected files after the command (`*.fixed.pas` of
/// `puy fix`, `*.after`).
fn copy_tree(from: &Path, to: &Path) {
    if from.is_dir() {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let p = entry.unwrap().path();
            copy_tree(&p, &to.join(p.file_name().unwrap()));
        }
    } else if !is_fixed_expectation(from) {
        fs::copy(from, to).unwrap();
    }
}

fn is_fixed_expectation(p: &Path) -> bool {
    p.file_name().is_some_and(|n| {
        let n = n.to_string_lossy();
        n.ends_with(".fixed.pas") || n.ends_with(".after")
    })
}

/// The file an expected file after the command stands for: `<path>.pas` for `<path>.fixed.pas`
/// (the result of `puy fix`), `<path>` for `<path>.after` (a file the command writes, such as a
/// snapshot of `puy test --update`).
fn expected_target(rel: &Path) -> String {
    let rel = rel.to_string_lossy();
    match rel.strip_suffix(".after") {
        Some(t) => t.to_string(),
        None => rel.replace(".fixed.pas", ".pas"),
    }
}

/// The expected files after the command under `dir`, as paths relative to it.
fn fixed_expectations(dir: &Path, rel: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir.join(rel))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        let r = rel.join(p.file_name().unwrap());
        if p.is_dir() {
            fixed_expectations(dir, &r, out);
        } else if is_fixed_expectation(&p) {
            out.push(r);
        }
    }
}

/// Makes the files named in `<name>.readonly` (one path per line) read-only, so that `puy fix`
/// fails to write them. `false` if the files stay writable (running as root on Unix), when the
/// case cannot be run.
fn make_readonly(work: &Path, list: &[u8], readonly: bool) -> bool {
    for line in String::from_utf8_lossy(list)
        .lines()
        .filter(|l| !l.trim().is_empty())
    {
        let p = work.join(line.trim());
        let mut perm = fs::metadata(&p).unwrap().permissions();
        perm.set_readonly(readonly);
        fs::set_permissions(&p, perm).unwrap();
        if readonly && fs::OpenOptions::new().write(true).open(&p).is_ok() {
            return false;
        }
    }
    true
}

fn diff_message(what: &str, expected: &[u8], actual: &[u8]) -> String {
    format!(
        "{what} differs\n--- expected ---\n{}\n--- actual ---\n{}\n",
        String::from_utf8_lossy(expected),
        String::from_utf8_lossy(actual)
    )
}

fn compare(
    what: &str,
    expected: &[u8],
    actual: &[u8],
    update_path: Option<&Path>,
    failures: &mut Vec<String>,
) {
    if expected == actual {
        return;
    }
    match update_path {
        Some(p) if update() => {
            if actual.is_empty() {
                let _ = fs::remove_file(p);
            } else {
                fs::write(p, actual).unwrap();
            }
        }
        _ => failures.push(diff_message(what, expected, actual)),
    }
}

/// Runner cases that should give the same result under `puy run`.
fn runnable_cases() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for group in ["diff", "golden"] {
        let mut stack = vec![tests_dir().join(group)];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "pas")
                    && !path.to_string_lossy().ends_with(".fixed.pas")
                {
                    out.push(path);
                }
            }
        }
    }
    out.sort();
    out
}

/// Strips the CLI-only `help:` lines (`spec/diagnostics.md` 10.4; the `puy fix` and `puy explain`
/// hints) from stderr. They are not part of `.diag` (`design/testing.md` 3.6), so re-runs of runner
/// cases don't compare them (the line format is pinned by the `tests/cli/` cases).
fn strip_cli_help_lines(stderr: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(stderr);
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let is_help = line.starts_with("help: ")
            && (line.contains("can be applied with `puy fix`")
                || line.contains("try `puy explain"));
        if !is_help {
            out.push_str(line);
        }
    }
    out.into_bytes()
}

/// Unlike the CLI, the runner never reuses freed block numbers during leak checks.
/// The runner pins the exact numbers in `.err`. Compare identities across the whole CLI report.
fn renumber_objects(stderr: &[u8]) -> Vec<u8> {
    let text = std::str::from_utf8(stderr).expect("reports are UTF-8");
    let mut seen = std::collections::HashMap::new();
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        // Variable lines have at least six spaces before a single name followed by " = ".
        let Some((name, mut rest)) = line.split_once(" = ").filter(|(name, _)| {
            let id = name.trim_start();
            name.starts_with("      ") && !id.is_empty() && !id.contains(' ')
        }) else {
            out.push_str(line);
            continue;
        };
        out.push_str(name);
        out.push_str(" = ");
        // A doubled quote closes and reopens the literal without changing the state.
        let mut quoted = false;
        while let Some(at) = rest.find(['\'', '@']) {
            let (before, after) = rest.split_at(at + 1);
            out.push_str(before);
            rest = after;
            if before.ends_with('\'') {
                quoted = !quoted;
                continue;
            }
            let len = rest.bytes().take_while(u8::is_ascii_digit).count();
            if quoted || len == 0 {
                continue;
            }
            let (number, after) = rest.split_at(len);
            let next = seen.len() + 1;
            let id = seen.entry(number).or_insert(next);
            out.push_str(&format!("#{id}"));
            rest = after;
        }
        out.push_str(rest);
    }
    out.into_bytes()
}

#[test]
fn renumber_objects_nested_values() {
    // Nested generic values share the numbering of earlier variables.
    assert_eq!(
        renumber_objects(b"      A = TFoo@10\n        B = (X: TBar<Integer>@9; Y: TFoo@10)\n"),
        b"      A = TFoo@#1\n        B = (X: TBar<Integer>@#2; Y: TFoo@#1)\n"
    );
}

#[test]
fn renumber_objects_preserves_text() {
    // Messages, stack frames and quoted strings may contain literal at signs.
    let text =
        b"error: uncaught exception E: a@7\n  at Test (a@7.pas:1)\n      S = 'it''s@10'#10'@9'\n";
    assert_eq!(renumber_objects(text), text);
}

#[test]
fn renumber_objects_preserves_identity() {
    // Aliases must remain distinguishable from two distinct instances.
    assert_eq!(
        renumber_objects(b"      A = T@1\n      B = T@1\n"),
        b"      A = T@#1\n      B = T@#1\n"
    );
    assert_eq!(
        renumber_objects(b"      A = T@1\n      B = T@2\n"),
        b"      A = T@#1\n      B = T@#2\n"
    );
}

#[test]
fn renumber_objects_preserves_types() {
    // Only the number determines identity, but both class names must survive.
    assert_eq!(
        renumber_objects(b"      A = TFoo@1\n      B = TBar@1\n"),
        b"      A = TFoo@#1\n      B = TBar@#1\n"
    );
}

/// Whether `runner_cases_through_puy_run` runs the case: it executes (has `.out`, `.code` or
/// `.err`) and needs no condition the CLI cannot set.
fn runs_through_puy_run(pas: &Path) -> bool {
    let src = fs::read(pas).unwrap();
    let cfg = puy_testsuite::parse_config(&src).unwrap();
    // Skip cases with conditions the CLI cannot set (host presence, limits, release, merged stderr)
    if cfg.release
        || cfg.no_console
        || cfg.no_env
        || cfg.stack_limit.is_some()
        || cfg.memory_limit.is_some()
        || cfg.merge_stderr
        || cfg.test_ext
        || cfg.test_fs
        || cfg.no_fs
        || cfg.no_process
        || cfg.test_net
        || cfg.tls
        || cfg.no_net
        || cfg.test_pipes
        || cfg.test_child
        || cfg.absent_unsupported
        || cfg.clock.is_some()
        || cfg.no_clock
        || cfg.random.is_some()
        || cfg.no_random
        || cfg.no_random_seed
        || cfg.long_host_operation_ms.is_some()
    {
        return false;
    }
    // Only cases that execute (have `.out`, `.code`, or `.err`)
    ["out", "code", "err"]
        .iter()
        .any(|ext| sibling(pas, ext).is_some())
}

/// Runs one case with `puy run` and returns what differs from its expectation, if anything.
fn run_case_through_puy_run(pas: &Path) -> Option<String> {
    let src = fs::read(pas).unwrap();
    let cfg = puy_testsuite::parse_config(&src).unwrap();
    let out = sibling(pas, "out");
    let code = sibling(pas, "code");
    let err = sibling(pas, "err");
    let name = pas.file_name().unwrap().to_string_lossy().to_string();
    let mut args = vec!["run".to_string()];
    if cfg.variable_dump {
        args.push("--variable-dump".into());
    }
    if let Some(b) = &cfg.stdout_buffering {
        args.push("--stdout-buffering".into());
        args.push(b.clone());
    }
    if let Some(l) = &cfg.log_level {
        args.push("--log-level".into());
        args.push(l.clone());
    }
    if let Some(f) = &cfg.log_format {
        args.push("--log-format".into());
        args.push(f.clone());
    }
    for d in &cfg.defines {
        args.push("--define".into());
        args.push(d.clone());
    }
    args.push(name.clone());
    if let Some(a) = sibling(pas, "args") {
        args.extend(parse_args(&a));
    }
    let stdin = sibling(pas, "in").unwrap_or_default();
    let mut env = match &cfg.log_time {
        Some(t) => vec![("PUY_LOG_TIME".to_string(), t.clone())],
        None => Vec::new(),
    };
    if let Some(seed) = cfg.random_seed {
        env.push(("PUY_RANDOM_SEED".to_string(), seed.to_string()));
    }
    let r = run_with_env(pas.parent().unwrap(), &args, &stdin, env);
    let mut expected_err = sibling(pas, "diag").unwrap_or_default();
    expected_err.extend(err.unwrap_or_default());
    let mut f = Vec::new();
    compare("stdout", &out.unwrap_or_default(), &r.stdout, None, &mut f);
    let mut actual_err = strip_cli_help_lines(&r.stderr);
    if cfg.variable_dump {
        expected_err = renumber_objects(&expected_err);
        actual_err = renumber_objects(&actual_err);
    }
    compare("stderr", &expected_err, &actual_err, None, &mut f);
    let want_code = code.map(|c| parse_code(&c)).unwrap_or(0);
    if r.code != want_code {
        f.push(format!("exit code: expected {want_code}, got {}", r.code));
    }
    if f.is_empty() {
        None
    } else {
        Some(format!("[{name}]\n{}", f.join("")))
    }
}

/// Runs the cases of the runner through `puy run`, as many at a time as there are CPUs (one `puy`
/// process each): one after another they took over three minutes on the slower CI machines.
/// Each case has an entry of its own in the cache of compiled programs, written atomically, so
/// the runs do not get in each other's way.
#[test]
fn runner_cases_through_puy_run() {
    let cases: Vec<PathBuf> = runnable_cases()
        .into_iter()
        .filter(|pas| runs_through_puy_run(pas))
        .collect();
    assert!(!cases.is_empty(), "no runnable cases found");
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(cases.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut results: Vec<(usize, String)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut found = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(pas) = cases.get(i) else { break };
                        if let Some(f) = run_case_through_puy_run(pas) {
                            found.push((i, f));
                        }
                    }
                    found
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("a worker running the cases panicked"))
            .collect()
    });
    // In the order of the cases, whichever worker ran them
    results.sort_by_key(|(i, _)| *i);
    let failures: Vec<String> = results.into_iter().map(|(_, f)| f).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every program in `examples/` runs to completion with exit code 0, prints something and writes
/// nothing to stderr (no diagnostics or warnings), so the samples keep working as the language
/// changes. A directory with `puy.toml` is a multi-file example, run as `puy run main.pas` inside
/// it. `puy run` does not enable leak detection, so leaks are checked by the `puy-testsuite`
/// runner, which also runs `examples/` (`docs/design/testing.md` 3.11). A package with
/// `[extensions]` is skipped: it needs Cargo to build its custom puy, and
/// `examples_expr_calc_with_cargo` runs it instead. `examples/web/` holds the browser examples
/// (programs, and packages such as the Web app `text_stats/`), which are not read here:
/// `check-web-build` builds them for `web`, and runs the programs.
#[test]
fn examples_run_cleanly() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    // (directory to run in, file to pass to `puy run`)
    let mut programs: Vec<(PathBuf, String)> = Vec::new();
    for e in fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if p.is_dir() && p.join("puy.toml").is_file() {
            if !has_extensions(&p) {
                programs.push((p, "main.pas".into()));
            }
        } else if name.ends_with(".pas") {
            programs.push((dir.clone(), name));
        }
    }
    programs.sort();
    assert!(
        programs.iter().any(|(d, _)| *d == dir),
        "no single-file examples found"
    );
    assert!(
        programs.iter().any(|(d, _)| *d != dir),
        "no multi-file examples found"
    );
    let mut failures = Vec::new();
    for (cwd, name) in &programs {
        let r = run(cwd, &["run".into(), name.clone()], b"");
        if r.code != 0 || !r.stderr.is_empty() || r.stdout.is_empty() {
            failures.push(format!(
                "[{}] exit code {}, stdout {} bytes\n{}",
                cwd.join(name).display(),
                r.code,
                r.stdout.len(),
                String::from_utf8_lossy(&r.stderr)
            ));
        } else if let Some(reason) = r.stdout.strip_prefix(b"Skipped: ") {
            // An example that needs a privilege says so itself
            report_skipped(String::from_utf8_lossy(reason).trim(), name);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The container example as root, where it may not skip itself: with the image it makes, and with
/// one it is given (the shell of the host and its libraries, packed by `tar`).
#[cfg(target_os = "linux")]
#[test]
fn examples_linux_container_as_root() {
    let name = "linux_container.pas";
    let how = AsRoot::here();
    let dir = match how {
        AsRoot::No => {
            report_skipped("needs root, or PUY_TEST_SUDO=1 to use sudo", name);
            return;
        }
        AsRoot::Sudo => sudo_dir("container"),
        AsRoot::Already => Path::new(env!("CARGO_TARGET_TMPDIR")).join("container-example"),
    };
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("image/etc")).unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    fs::copy(example.join(name), dir.join(name)).unwrap();
    fs::write(dir.join("image/etc/name"), "an image of its own\n").unwrap();
    let packed = command_output(
        Command::new("sh")
            .args([
                "-ec",
                "for program in /bin/sh /bin/sleep /bin/cat; do
                   cp -L --parents $program $(ldd $program | grep -o '/[^ ]*') image
                 done
                 tar -C image -czf image.tar.gz .",
            ])
            .current_dir(&dir),
    );
    assert!(
        packed.status.success(),
        "{}",
        String::from_utf8_lossy(&packed.stderr)
    );
    let run = |args: &[&str], stdin: &str| {
        let mut all = vec!["run".to_string(), name.to_string()];
        all.extend(args.iter().map(|a| a.to_string()));
        let r = how
            .run(&dir, &all, stdin.as_bytes(), Vec::new(), RUN_LIMIT)
            .unwrap_or_else(|t| panic!("{args:?}: {}", t.message()));
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert_eq!((r.code, &*stderr), (0, ""), "{args:?}");
        String::from_utf8_lossy(&r.stdout).into_owned()
    };
    let made = run(&[], "");
    // Root of a container (Docker's, for one) may lack the privilege; `sudo` in the CI has it
    if let (AsRoot::Already, Some(reason)) = (how, made.strip_prefix("Skipped: ")) {
        report_skipped(reason.trim(), name);
        return;
    }
    assert_eq!(
        made,
        "The container is running
host name: box
process 1: /bin/sh -c
message:   from the layer of the application
/opt:      app
/tmp:      note
/usr:      read-only
The container has stopped: exit code 0
"
    );
    assert_eq!(
        run(&["image.tar.gz"], "cat /etc/name\n"),
        "The container is running
an image of its own
The container has stopped: exit code 0
"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Whether the package in `dir` has an `[extensions]` table in its `puy.toml`: its custom puy
/// takes Cargo to build, so the checks of the examples without Cargo skip it.
fn has_extensions(dir: &Path) -> bool {
    fs::read_to_string(dir.join("puy.toml"))
        .expect("read puy.toml")
        .lines()
        .any(|line| line.trim() == "[extensions]")
}

/// Run the report example's four tests, including its checked-in snapshot, through package discovery.
#[test]
fn examples_test_report_runs_cleanly() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/test_report");
    let r = run(&dir, &["test".into(), "--seed".into(), "1".into()], b"");
    let stdout = String::from_utf8_lossy(&r.stdout);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stdout}\n{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    assert!(
        stdout
            .lines()
            .any(|line| line.starts_with("test result: ok. 4 ok;")),
        "{stdout}"
    );
}

/// The subcommand example with real arguments and files, which `examples_run_cleanly` does not pass:
/// what it writes, which stream its mistakes go to, and its exit codes.
#[test]
fn examples_file_parts_with_arguments() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("file-parts-example");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let name = "file_parts.pas";
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    fs::copy(example.join(name), dir.join(name)).unwrap();
    fs::write(dir.join("a.txt"), "0123456789").unwrap();
    let check = |args: &[&str], code: i32, stdout: &str, stderr: &str| {
        let mut all = vec!["run".to_string(), name.to_string()];
        all.extend(args.iter().map(|a| a.to_string()));
        let r = run(&dir, &all, b"");
        assert_eq!(
            (
                r.code,
                &*String::from_utf8_lossy(&r.stdout),
                &*String::from_utf8_lossy(&r.stderr)
            ),
            (code, stdout, stderr),
            "{args:?}"
        );
    };
    check(
        &["split", "--size", "6", "a.txt"],
        0,
        "a.txt.001: 6 bytes\na.txt.002: 4 bytes\n",
        "",
    );
    check(
        &["-q", "join", "-o", "b.txt", "a.txt.001", "a.txt.002"],
        0,
        "",
        "",
    );
    assert_eq!(fs::read(dir.join("b.txt")).unwrap(), b"0123456789");
    // An existing file is kept
    check(
        &["join", "-o", "b.txt", "a.txt.001"],
        1,
        "",
        "error: cannot create file 'b.txt': already exists\n",
    );
    assert_eq!(fs::read(dir.join("b.txt")).unwrap(), b"0123456789");
    // An empty file has one part whatever the size: rounding up alone gives none for 1
    fs::write(dir.join("empty"), "").unwrap();
    check(
        &["split", "--size", "1", "empty"],
        0,
        "empty.001: 0 bytes\n",
        "",
    );
    check(
        &["split", "--size", "0", "a.txt"],
        2,
        "",
        "error: invalid value for '--size <BYTES>': must be at least 1 but found 0

Usage: file_parts split [OPTIONS] <FILE>
Try 'file_parts split --help' for more information.
",
    );
    check(
        &["-q"],
        2,
        "",
        "error: a subcommand is required

Usage: file_parts [OPTIONS] <COMMAND>
Try 'file_parts --help' for more information.
",
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Nesting-limit cases also pass on the main thread with `puy check` (`design/testing.md` 3.9).
#[test]
fn nesting_limit_on_main_thread() {
    let dir = tests_dir().join("golden/syntax");
    let ok = run(&dir, &["check".into(), "nest_256.pas".into()], b"");
    assert_eq!(ok.code, 0, "{}", String::from_utf8_lossy(&ok.stderr));
    let ng = run(&dir, &["check".into(), "nest_257.pas".into()], b"");
    assert_eq!(ng.code, 1);
    let diag = fs::read(dir.join("nest_257.diag")).unwrap();
    assert!(
        ng.stderr.starts_with(&diag),
        "{}",
        String::from_utf8_lossy(&ng.stderr)
    );
}

/// A string the system refuses to allocate is `EOutOfMemory`, caught by the program, on every
/// path that takes the length of a new string from a value (`docs/spec/semantics.md` 3.5). The
/// refusal comes from `ulimit -v`, so this runs on Linux only (a case in `tests/` cannot limit
/// the process; `design/testing.md` 3.6).
#[cfg(target_os = "linux")]
#[test]
fn string_refused_by_the_system_is_out_of_memory() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("refused-string");
    fs::create_dir_all(&dir).unwrap();
    // Each length is within the string length limit and there is no isolate limit, so only the
    // system (1 GB of address space) refuses the gigabytes asked for
    let program = "program Refused;
uses System.SysUtils;
var
  N: Integer;
  S: string;
  U: UTF8String;

procedure Report(const What: string; E: Exception);
begin
  WriteLn(What, ': ', E.ClassName, ': ', E.Message);
end;

begin
  N := 2147483000;
  try S := StringOfChar('x', N); except on E: Exception do Report('StringOfChar', E); end;
  try SetLength(S, N); except on E: Exception do Report('SetLength', E); end;
  try SetLength(U, N); except on E: Exception do Report('SetLength UTF8String', E); end;
  try WriteLn('x':N); except on E: Exception do Report('width', E); end;
  try S := Format('%*d', [N, 1]); except on E: Exception do Report('Format width', E); end;
  try S := Format('%.*f', [N - 1000, 1.5]); except on E: Exception do Report('Format f', E); end;
  try S := Format('%.*e', [N - 1000, 1.5]); except on E: Exception do Report('Format e', E); end;
  try WriteLn(1.5:0:N - 1000); except on E: Exception do Report('X:W:D', E); end;
  S := StringOfChar('y', 3);
  WriteLn('still running: ', S);
end.
";
    fs::write(dir.join("refused.pas"), program).unwrap();
    let out = command_output(
        Command::new("sh")
            .arg("-c")
            .arg("ulimit -v 1000000 && exec \"$0\" run refused.pas")
            .arg(puy())
            .current_dir(&dir)
            .env("PUY_HOME", puy_home_for(&dir)),
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert_eq!(
        stdout,
        "StringOfChar: EOutOfMemory: out of memory
SetLength: EOutOfMemory: out of memory
SetLength UTF8String: EOutOfMemory: out of memory
width: EOutOfMemory: out of memory
Format width: EOutOfMemory: out of memory
Format f: EOutOfMemory: out of memory
Format e: EOutOfMemory: out of memory
X:W:D: EOutOfMemory: out of memory
still running: yyy
"
    );
    assert_eq!(stderr, "");
}

/// The copy of a written string into the standard output buffer is a copy of a Pascal value, so
/// a refusal of the system is `EOutOfMemory` the program catches, not F0003
/// (`docs/spec/semantics.md` 7.1). Linux only, for `ulimit -v` (`design/testing.md` 3.6).
#[cfg(target_os = "linux")]
#[test]
fn stdout_buffer_refused_by_the_system_is_out_of_memory() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("refused-stdout");
    fs::create_dir_all(&dir).unwrap();
    // The string (300 MB as UTF-16) and its UTF-8 text (450 MB) fit in the 1 GB of address
    // space, but a third copy of 450 MB into the buffer does not
    let program = "program Refused;
uses System.SysUtils;
var
  S: string;
begin
  S := StringOfChar('あ', 150000000);
  try Write(S); except on E: Exception do WriteLn('Write: ', E.ClassName, ': ', E.Message); end;
  S := '';
  WriteLn('still running');
end.
";
    fs::write(dir.join("refused.pas"), program).unwrap();
    // Allow 180 seconds for this large string conversion: a parallel debug run exceeded 120.
    let out = command_output_within(
        Command::new("sh")
            .arg("-c")
            .arg("ulimit -v 1000000 && exec \"$0\" run refused.pas")
            .arg(puy())
            .current_dir(&dir)
            .env("PUY_HOME", puy_home_for(&dir)),
        Duration::from_secs(180),
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr:\n{stderr}");
    assert_eq!(
        stdout,
        "Write: EOutOfMemory: out of memory
still running
"
    );
    assert_eq!(stderr, "");
}

/// `TFilePath.Resolve` follows symbolic links through the OS, while `Normalize` takes `..` by
/// name (`docs/spec/stdlib/Puy.Paths/README.md` 3). The runner's file system in memory has no
/// links, so this runs `puy` in a directory with one. Unix only, for making the link.
#[cfg(unix)]
#[test]
fn resolve_follows_symbolic_links() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("resolve-links");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("real/sub")).unwrap();
    fs::write(dir.join("real/f.txt"), "f").unwrap();
    std::os::unix::fs::symlink("real/sub", dir.join("link")).unwrap();
    let program = "program ResolveLinks;
uses Puy.Paths;
begin
  WriteLn(TFilePath('link/../f.txt').Resolve.ToString);
  WriteLn(TFilePath('link/../f.txt').Normalize.ToString);
end.
";
    fs::write(dir.join("resolve.pas"), program).unwrap();
    let out = run(&dir, &["run".into(), "resolve.pas".into()], b"");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 0, "stderr:\n{stderr}");
    let canon = fs::canonicalize(&dir).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("{}/real/f.txt\nf.txt\n", canon.display())
    );
}

/// Makes a package `pkg` in a fresh directory `name` under the target's temporary directory, with
/// a directory `shared` beside it holding a unit and an include file, and returns the directory.
#[cfg(unix)]
fn package_beside_shared(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("pkg/src")).unwrap();
    fs::create_dir_all(dir.join("shared")).unwrap();
    fs::write(
        dir.join("pkg/puy.toml"),
        "[package]\nname = \"demo\"\nedition = \"2027\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("shared/Linked.pas"),
        "unit Linked;\n\ninterface\n\nimplementation\n\nend.\n",
    )
    .unwrap();
    fs::write(dir.join("shared/defs.inc"), "{$DEFINE SHARED}\n").unwrap();
    dir
}

/// The files under `src/` are listed without following symbolic links: a link is W0036 and the
/// unit behind it is not found (`docs/spec/packages.md` 3.4). The runner's file system in memory
/// has no links. Unix only, for making the links.
#[cfg(unix)]
#[test]
fn symbolic_links_under_src_are_not_followed() {
    let dir = package_beside_shared("src-links");
    std::os::unix::fs::symlink("../../shared/Linked.pas", dir.join("pkg/src/Linked.pas")).unwrap();
    std::os::unix::fs::symlink("../../shared", dir.join("pkg/src/Shared")).unwrap();
    fs::write(dir.join("pkg/main.pas"), "uses Linked;\n").unwrap();
    let out = run(&dir.join("pkg"), &["check".into(), "main.pas".into()], b"");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 1, "stderr:\n{stderr}");
    assert_eq!(
        stderr,
        "warning[W0036]: `src/Linked.pas` is a symbolic link, which is not followed (symlink-in-source)

warning[W0036]: `src/Shared` is a symbolic link, which is not followed (symlink-in-source)

error[E2500]: unit `Linked` not found
  --> main.pas:1:6
   |
 1 | uses Linked;
   |      ^^^^^^
   |
   = note: unit `Linked` is looked up as `src/Linked.pas`

error: aborting due to 1 error; 2 warnings emitted
"
    );
}

/// In a package, `{$I}` reads only files under the root, by their real paths: a file reached
/// through a link inside the package to a directory outside is E0209 (`docs/spec/directives.md`
/// 5). Unix only, for making the link.
#[cfg(unix)]
#[test]
fn include_through_a_link_out_of_the_package() {
    let dir = package_beside_shared("include-link");
    std::os::unix::fs::symlink("../shared", dir.join("pkg/inc")).unwrap();
    fs::write(dir.join("pkg/own.inc"), "{$DEFINE OWN}\n").unwrap();
    fs::write(
        dir.join("pkg/main.pas"),
        "{$I own.inc}\n{$I inc/defs.inc}\nWriteLn(1);\n",
    )
    .unwrap();
    let out = run(&dir.join("pkg"), &["check".into(), "main.pas".into()], b"");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 1, "stderr:\n{stderr}");
    assert_eq!(
        stderr,
        "error[E0209]: include file `inc/defs.inc` is outside the package
  --> main.pas:2:1
   |
 2 | {$I inc/defs.inc}
   | ^^^^^^^^^^^^^^^^^
   |
   = note: a package includes only files under its root (the directory of `puy.toml`)
   = note: the path is checked after resolving `..` and symbolic links

error: aborting due to 1 error
"
    );
}

/// `puy fmt` writes only the files that change: a file already formatted keeps its time of
/// modification (`docs/spec/fmt.md` 6.1). A case in `tests/cli/` cannot see the time.
#[test]
fn fmt_leaves_formatted_files_alone() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fmt-mtime");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("done.pas"),
        "program Done;\nbegin\n  WriteLn(1);\nend.\n",
    )
    .unwrap();
    fs::write(dir.join("todo.pas"), "program Todo;\nBEGIN\nend.\n").unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    for name in ["done.pas", "todo.pas"] {
        fs::File::options()
            .write(true)
            .open(dir.join(name))
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    let out = run(&dir, &["fmt".into(), ".".into()], b"");
    assert_eq!(out.code, 0, "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "formatted ./todo.pas\n"
    );
    let modified = |name: &str| fs::metadata(dir.join(name)).unwrap().modified().unwrap();
    assert_eq!(modified("done.pas"), old);
    assert_ne!(modified("todo.pas"), old);
    assert_eq!(
        fs::read_to_string(dir.join("todo.pas")).unwrap(),
        "program Todo;\nbegin\nend.\n"
    );
}

/// A file named through a symbolic link is written where the link points, and the link stays
/// (`docs/spec/fmt.md` 6.1). Unix only, for making the link.
#[cfg(unix)]
#[test]
fn fmt_writes_through_a_link() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fmt-link");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("real")).unwrap();
    fs::write(dir.join("real/r.pas"), "program R;\nBEGIN\nend.\n").unwrap();
    std::os::unix::fs::symlink("real/r.pas", dir.join("link.pas")).unwrap();
    let out = run(&dir, &["fmt".into(), "link.pas".into()], b"");
    assert_eq!(out.code, 0, "{}", String::from_utf8_lossy(&out.stderr));
    let meta = fs::symlink_metadata(dir.join("link.pas")).unwrap();
    assert!(meta.file_type().is_symlink());
    assert_eq!(
        fs::read_to_string(dir.join("real/r.pas")).unwrap(),
        "program R;\nbegin\nend.\n"
    );
}

/// A file that cannot be read stops `puy fmt` before any file is written (`docs/spec/fmt.md`
/// 6.1). Unix only, for taking the permission away; skipped where the file stays readable (root).
#[cfg(unix)]
#[test]
fn fmt_unreadable_file_stops_before_writing() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fmt-unreadable");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.pas"), "program A;\nBEGIN\nend.\n").unwrap();
    fs::write(dir.join("b.pas"), "program B;\nbegin\nend.\n").unwrap();
    fs::set_permissions(dir.join("b.pas"), fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(dir.join("b.pas")).is_ok() {
        eprintln!("skipped (the file stays readable for this user)");
        return;
    }
    let out = run(&dir, &["fmt".into(), "a.pas".into(), "b.pas".into()], b"");
    fs::set_permissions(dir.join("b.pas"), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(out.code, 2);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "error[F0002]: cannot read `b.pas`: permission denied\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("a.pas")).unwrap(),
        "program A;\nBEGIN\nend.\n"
    );
}

/// `GetExecutablePath` names the `puy` binary running the script, not the script
/// (`docs/spec/stdlib/Puy.OS/README.md` 2.2). The path depends on the build, so a `tests/cli/`
/// case cannot hold it.
#[test]
fn executable_path_is_the_puy_binary() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("executable-path");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let program = "program ExecutablePath;
uses Puy.OS;
begin
  WriteLn(GetExecutablePath);
  WriteLn(GetExecutablePath(True));
end.
";
    fs::write(dir.join("exe.pas"), program).unwrap();
    let out = run(&dir, &["run".into(), "exe.pas".into()], b"");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 0, "stderr:\n{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{stdout}");
    let real = fs::canonicalize(puy()).unwrap();
    assert!(Path::new(lines[0]).is_absolute(), "{stdout}");
    assert_eq!(fs::canonicalize(lines[0]).unwrap(), real, "{stdout}");
    // The resolved form is the canonical path without Windows' `\\?\` prefix, which
    // `fs::canonicalize` keeps, so the two are compared as canonical paths.
    assert!(Path::new(lines[1]).is_absolute(), "{stdout}");
    assert!(!lines[1].starts_with(r"\\?\"), "{stdout}");
    assert_eq!(fs::canonicalize(lines[1]).unwrap(), real, "{stdout}");
}

/// Started through a symbolic link, `GetExecutablePath(True)` is the binary the link points to.
/// Unix only, for making the link.
#[cfg(unix)]
#[test]
fn executable_path_resolves_a_link_to_puy() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("executable-path-link");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let link = dir.join("puy-link");
    std::os::unix::fs::symlink(puy(), &link).unwrap();
    let program = "program ExecutablePathLink;
uses Puy.OS;
begin
  WriteLn(GetExecutablePath(True));
end.
";
    fs::write(dir.join("exe.pas"), program).unwrap();
    let out = command_output(
        Command::new(&link)
            .args(["run", "exe.pas"])
            .current_dir(&dir)
            .env("PUY_HOME", puy_home_for(&dir)),
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr:\n{stderr}");
    let real = fs::canonicalize(puy()).unwrap();
    assert_eq!(stdout.trim_end(), real.to_string_lossy(), "{stderr}");
}

/// A deadline stops a `ReadLn` waiting for standard input at once, and the bytes the host reads
/// afterwards stay in the buffer for the next read (`docs/spec/tasks.md` 11.1). The input is
/// written once the program has said it timed out, which a case's `.in` cannot do. The program
/// has one task: a scope with a deadline keeps the read on the runtime's thread all the same
/// (3).
#[test]
fn stdin_read_past_a_deadline_stays_buffered() {
    use std::io::BufRead;

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("stdin-deadline");
    fs::create_dir_all(&dir).unwrap();
    let program = "program StdinDeadline;
uses System.SysUtils, Puy.Tasks;
var
  S: string;
begin
  try
    TTask.WithTimeout(100, procedure begin ReadLn(S); end);
    WriteLn('read in time: ', S);
  except
    on E: ETimeoutError do
      WriteLn('timed out');
  end;
  ReadLn(S);
  WriteLn('read: ', S);
end.
";
    fs::write(dir.join("deadline.pas"), program).unwrap();
    let mut child = Supervised::spawn(
        Command::new(puy())
            .args(["run", "deadline.pas"])
            .current_dir(&dir)
            .env("PUY_HOME", puy_home_for(&dir))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut input = child.child.stdin.take().unwrap();
    let mut output = std::io::BufReader::new(child.child.stdout.take().unwrap());
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        // Standard output is written out before the next read of standard input
        // (`docs/spec/semantics.md` 6.1): the line comes once the deadline has passed
        let mut first = String::new();
        output.read_line(&mut first).unwrap();
        if send.send(first).is_err() {
            return;
        }
        input.write_all(b"hello\n").unwrap();
        drop(input);
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut output, &mut rest).unwrap();
        let _ = send.send(rest);
    });
    let mut errors = child.child.stderr.take().unwrap();
    let (send, stderr) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        errors.read_to_end(&mut bytes).unwrap();
        let _ = send.send(bytes);
    });
    let first = receive.recv_timeout(RUN_LIMIT).expect("read first line");
    assert_eq!(first, "timed out\n");
    let status = child.wait();
    let rest = receive.recv_timeout(RUN_LIMIT).expect("read puy stdout");
    let stderr = stderr.recv_timeout(RUN_LIMIT).expect("read puy stderr");
    let stderr = String::from_utf8_lossy(&stderr);
    assert_eq!(status.code(), Some(0), "stderr:\n{stderr}");
    assert_eq!(rest, "read: hello\n");
    assert_eq!(stderr, "");
}

fn check_kill_on_parent_exit(abrupt: bool) {
    use std::io::{BufRead, BufReader, Read};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let name = if abrupt { "abrupt" } else { "normal" };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("parent-exit-{name}"));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("sleeper.pas"),
        "program Sleeper; uses System.SysUtils; begin Sleep(60000); end.",
    )
    .unwrap();
    let after_ready = if abrupt { "Sleep(60000);" } else { "" };
    fs::write(
        dir.join("parent.pas"),
        format!(
            "program Parent;
uses System.SysUtils, Puy.Process;
begin
  TCommand.Create(GetEnvironmentVariable('PUY_TEST_COMMAND')).Args(['run', 'sleeper.pas'])
    .KillOnParentExit.Spawn;
  WriteLn('ready');
  {after_ready}
end.
"
        ),
    )
    .unwrap();

    let mut parent = Supervised::spawn(
        Command::new(puy())
            .args(["run", "parent.pas"])
            .current_dir(&dir)
            .env("PUY_HOME", puy_home_for(&dir))
            .env("PUY_TEST_COMMAND", puy())
            .env("PUY_STDOUT_BUFFERING", "line")
            .stdin(Stdio::null())
            .stdout(Stdio::piped()),
    );
    let mut output = BufReader::new(parent.child.stdout.take().expect("piped stdout"));
    let (ready, first_line) = mpsc::channel();
    let (finished, remainder) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let first = output.read_line(&mut line).map(|_| line);
        if ready.send(first).is_ok() {
            let mut rest = String::new();
            let _ = finished.send(output.read_to_string(&mut rest).map(|_| rest));
        }
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    let line = first_line.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    if abrupt || !matches!(&line, Ok(Ok(line)) if line.trim_end() == "ready") {
        let _ = parent.child.kill();
    }
    let rest = remainder.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    if rest.is_err() {
        let _ = parent.child.kill();
    }
    let status = parent.wait();

    assert_eq!(
        line.expect("parent signaled readiness").unwrap().trim_end(),
        "ready"
    );
    assert_eq!(
        rest.expect("stdout reached EOF within 20 seconds").unwrap(),
        ""
    );
    assert_eq!(status.success(), !abrupt, "parent status: {status}");
    fs::remove_dir_all(dir).unwrap();
}

// The sleeping child must close its inherited stdout after the parent exits normally.
#[test]
fn kill_on_parent_exit_on_normal_exit() {
    check_kill_on_parent_exit(false);
}

// Killing the parent skips its exit handlers; the OS must stop the sleeping child.
#[cfg(any(target_os = "linux", windows))]
#[test]
fn kill_on_parent_exit_on_abrupt_death() {
    check_kill_on_parent_exit(true);
}

/// Runs `program` (a `.pas` source) in a fresh directory beside `sleeper.pas`, a program that
/// sleeps for ten minutes, with a time limit of ten seconds; it must not end by itself.
fn run_past_the_limit(name: &str, program: &str) -> TimedOut {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("sleeper.pas"),
        "program Sleeper; uses System.SysUtils; begin Sleep(600000); end.",
    )
    .unwrap();
    fs::write(dir.join("main.pas"), program).unwrap();
    let env = vec![
        ("PUY_TEST_COMMAND".to_string(), puy().to_string()),
        ("PUY_STDOUT_BUFFERING".to_string(), "line".to_string()),
    ];
    let started = Instant::now();
    let limit = Duration::from_secs(10);
    let args = ["run".to_string(), "main.pas".to_string()];
    let Err(t) = run_limited(&dir, &args, b"", env, limit) else {
        panic!("{name}: the program ended");
    };
    assert!(
        started.elapsed() < limit + Duration::from_secs(20),
        "{name}"
    );
    let _ = fs::remove_dir_all(dir);
    t
}

// A run past its time limit is stopped and fails with what it wrote until then.
#[test]
fn run_limit_stops_a_run_that_does_not_end() {
    let t = run_past_the_limit(
        "run-limit",
        "program Main; uses System.SysUtils; begin WriteLn('started'); Sleep(600000); end.",
    );
    assert_eq!(String::from_utf8_lossy(&t.stdout), "started\n");
    assert!(!t.puy_ended, "{}", t.message());
    assert!(!t.output_left_open, "{}", t.message());
}

// The stop is of the process group: a program the run started does not keep its output open.
#[cfg(unix)]
#[test]
fn run_limit_stops_the_process_group() {
    let t = run_past_the_limit(
        "run-limit-group",
        "program Main;
uses System.SysUtils, Puy.Process;
begin
  TCommand.Create(GetEnvironmentVariable('PUY_TEST_COMMAND')).Args(['run', 'sleeper.pas']).Spawn;
  WriteLn('started');
  Sleep(600000);
end.
",
    );
    assert_eq!(String::from_utf8_lossy(&t.stdout), "started\n");
    assert!(!t.puy_ended, "{}", t.message());
    assert!(!t.output_left_open, "{}", t.message());
}

// A program left by a `puy` that ended keeps the output open: the limit still applies, and the
// stop takes that program with the group.
#[cfg(unix)]
#[test]
fn run_limit_covers_output_kept_open_after_the_end() {
    let t = run_past_the_limit(
        "run-limit-left",
        "program Main;
uses System.SysUtils, Puy.Process;
begin
  TCommand.Create(GetEnvironmentVariable('PUY_TEST_COMMAND')).Args(['run', 'sleeper.pas']).Spawn;
  WriteLn('started');
end.
",
    );
    assert_eq!(String::from_utf8_lossy(&t.stdout), "started\n");
    assert!(t.puy_ended, "{}", t.message());
    assert!(!t.output_left_open, "{}", t.message());
}

// A `puy` that writes more than a pipe holds before reading its standard input does not
// deadlock with the writing of a large input.
#[test]
fn large_input_and_output_do_not_deadlock() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("run-large-input");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("main.pas"),
        "program Main;
uses System.SysUtils;
begin
  for var I := 1 to 1000 do
    WriteLn(StringOfChar('x', 999));
  var Line: string;
  ReadLn(Line);
  WriteLn(Line);
end.
",
    )
    .unwrap();
    let mut input = b"first\n".to_vec();
    input.extend(std::iter::repeat_n(b'y', 1 << 20));
    let args = ["run".to_string(), "main.pas".to_string()];
    let r = run_limited(&dir, &args, &input, Vec::new(), Duration::from_secs(60))
        .unwrap_or_else(|t| panic!("{}", t.message()));
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(r.stdout.len(), 1000 * 1000 + "first\n".len());
    assert!(r.stdout.ends_with(b"x\nfirst\n"));
    let _ = fs::remove_dir_all(dir);
}

// When the test process ends without standing the watcher down (killed by a cancelled job), the
// watcher stops the child's process group.
#[cfg(unix)]
#[test]
fn watcher_stops_the_group_when_the_tests_end() {
    let mut supervised = Supervised::spawn(Command::new("sleep").arg("600"));
    let (input, mut watcher) = supervised.watcher.take().expect("a watcher");
    drop(input);
    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(status) = supervised.child.try_wait().unwrap() {
            break status;
        }
        assert!(
            Instant::now() < deadline,
            "the watcher did not stop the child"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(status.signal(), Some(libc::SIGKILL));
    assert!(watcher.wait().unwrap().success());
}

/// The child program of the console Ctrl+C tests: it reports once it watches `sigTerm`, then
/// waits for it and ends normally. Ctrl+C reaching it would end it by the default shutdown.
#[cfg(windows)]
const CTRL_C_CHILD: &str = "program CtrlCChild;
uses Puy.Signals;
begin
  var W := TSignals.Watch([TSignal.sigTerm]);
  WriteLn('up');
  W.Receive;
  WriteLn('stopping');
end.
";

/// Runs `parent.pas` in `dir` as the helper of `console_ctrl_c_through_a_new_console`: a
/// supervisor of the command in `PUY_TEST_COMMAND`, sent a console Ctrl+C once its child is up.
#[cfg(windows)]
fn send_console_ctrl_c_to_supervisor(dir: &Path) {
    use std::io::{BufRead, BufReader, Read};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> i32;
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
    }
    const CTRL_C_EVENT: u32 = 0;

    // The supervisor takes Ctrl+C even if this process was started with it ignored
    // SAFETY: a plain call
    unsafe { SetConsoleCtrlHandler(None, 0) };
    let mut parent = Supervised::spawn(
        Command::new(puy())
            .args(["run", "parent.pas"])
            .current_dir(dir)
            .env("PUY_HOME", puy_home_for(dir))
            .env("PUY_STDOUT_BUFFERING", "line")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    // Only after the spawn, so that the supervisor does not inherit it
    // SAFETY: a plain call
    unsafe { SetConsoleCtrlHandler(None, 1) };
    // Read while the supervisor runs, so that a long report on it cannot block it
    let mut errors = parent.child.stderr.take().expect("piped stderr");
    let (send, errors_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = errors.read_to_string(&mut text);
        let _ = send.send(text);
    });
    let mut output = BufReader::new(parent.child.stdout.take().expect("piped stdout"));
    let (ready, first_line) = mpsc::channel();
    let (finished, remainder) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let first = output.read_line(&mut line).map(|_| line);
        if ready.send(first).is_ok() {
            let mut rest = String::new();
            let _ = finished.send(output.read_to_string(&mut rest).map(|_| rest));
        }
    });
    let deadline = Instant::now() + Duration::from_secs(60);
    let line = first_line.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    if matches!(&line, Ok(Ok(line)) if line.trim_end() == "child: up") {
        // To every process of this console: this one ignores it
        // SAFETY: a plain call
        let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) };
        assert_ne!(sent, 0, "{}", io::Error::last_os_error());
    }
    let rest = remainder.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    if rest.is_err() {
        let _ = parent.child.kill();
    }
    let status = parent.wait();
    let stderr = errors_rx
        .recv_timeout(RUN_LIMIT)
        .expect("read supervisor stderr");
    let line = line.expect("the child is up within 60 seconds").unwrap();
    let rest = rest
        .expect("the supervisor ends within 60 seconds")
        .unwrap();
    assert_eq!(
        format!("{line}{rest}"),
        "child: up\nchild: stopping\nreturned\nexit code 0\n",
        "stderr:\n{stderr}"
    );
    assert!(status.success(), "{status}, stderr:\n{stderr}");
}

/// Writes the supervisor of `command` in `dir`, then runs this test again, in a console of its
/// own, as the helper that sends the supervisor a console Ctrl+C (which reaches every process of
/// a console, the test runner's included).
#[cfg(windows)]
fn console_ctrl_c_through_a_new_console(test: &str, dir: &Path, command: &Path) {
    use std::os::windows::process::CommandExt;

    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

    fs::write(
        dir.join("parent.pas"),
        "program CtrlCParent;
uses System.SysUtils, Puy.Isolates, Puy.Process;
begin
  var S := TSupervisor.Create;
  var Cmd := TCommand.Create(GetEnvironmentVariable('PUY_TEST_COMMAND'));
  if GetEnvironmentVariable('PUY_TEST_SCRIPT') <> '' then
    Cmd := Cmd.Args(['run', GetEnvironmentVariable('PUY_TEST_SCRIPT')]);
  var C := TSupervisedChild.Create('child', Cmd);
  C.StartSeconds := 0;
  C.Output := TChildOutput.Callback;
  C.OnLine :=
    procedure(Name: string; IsStderr: Boolean; Line: string)
    begin
      WriteLn(Name, ': ', Line);
    end;
  S.Add(C);
  S.Run;
  WriteLn('returned');
  WriteLn(S.Status[0].LastExit.ToString);
end.
",
    )
    .unwrap();
    // `puy` runs the source; a built executable is the program itself
    let script = if command == Path::new(puy()) {
        "child.pas"
    } else {
        ""
    };
    let std::process::Output {
        status,
        stdout,
        stderr,
    } = command_output(
        Command::new(std::env::current_exe().expect("the test executable"))
            .args([test, "--exact", "--nocapture", "--test-threads=1"])
            .env("PUY_TEST_CTRL_C_HELPER", dir)
            .env("PUY_TEST_COMMAND", command)
            .env("PUY_TEST_SCRIPT", script)
            .creation_flags(CREATE_NEW_CONSOLE),
    );
    assert!(
        status.success(),
        "{status}\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
}

/// The folder of a console Ctrl+C test, with the child program; `None` in the helper, which
/// runs the supervisor in the folder it was given instead.
#[cfg(windows)]
fn console_ctrl_c_case(name: &str) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("PUY_TEST_CTRL_C_HELPER") {
        send_console_ctrl_c_to_supervisor(Path::new(&dir));
        return None;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("child.pas"), CTRL_C_CHILD).unwrap();
    Some(dir)
}

// A Puy child of a `TSupervisor`, in a new process group, keeps the ignored console Ctrl+C it
// inherits (`docs/spec/stdlib/Puy.Process` 8.6): only the supervisor's Ctrl+Break stops it, and
// it ends normally (exit code 0) instead of by the default shutdown (0xC000013A).
#[cfg(windows)]
#[test]
fn supervised_puy_child_ignores_console_ctrl_c() {
    let name = "supervised_puy_child_ignores_console_ctrl_c";
    if let Some(dir) = console_ctrl_c_case(name) {
        console_ctrl_c_through_a_new_console(name, &dir, Path::new(puy()));
    }
}

// The same through an executable of `puy build --compress`: its stub starts the runtime in the
// stub's process group, so the runtime inherits the ignored Ctrl+C too.
#[cfg(windows)]
#[test]
fn supervised_compressed_child_ignores_console_ctrl_c() {
    let name = "supervised_compressed_child_ignores_console_ctrl_c";
    if let Some(dir) = console_ctrl_c_case(name) {
        ensure_runtime();
        let r = run(
            &dir,
            &[
                "build".into(),
                "--compress".into(),
                "child.pas".into(),
                "-o".into(),
                "child.exe".into(),
            ],
            b"",
        );
        assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
        console_ctrl_c_through_a_new_console(name, &dir, &dir.join("child.exe"));
    }
}

/// A file operation a deadline abandons (`AbandonBlocking`) leaves its stream broken
/// (`docs/spec/tasks.md` 5.4): later operations raise `EStreamError`. A read of a FIFO nobody
/// writes to blocks for good, which only the OS can give. The program has one task: the scope
/// with a deadline keeps the read on the runtime's thread (`docs/spec/tasks.md` 3). Linux only,
/// where a FIFO opened for reading and writing does not wait for a writer.
#[cfg(target_os = "linux")]
#[test]
fn abandoned_file_operation_breaks_the_stream() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("abandoned-file");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let made = Command::new("mkfifo")
        .arg("pipe")
        .current_dir(&dir)
        .status()
        .expect("spawn mkfifo");
    assert!(made.success());
    let program = "program AbandonedFile;
uses System.SysUtils, System.Classes, Puy.Tasks;
var
  B: TBytes;
begin
  var S := TFileStream.Create('pipe', fmOpenReadWrite);
  SetLength(B, 1);
  try
    TTask.WithTimeout(100, procedure begin S.Read(B, 0, 1); end,
      [TTimeoutOption.AbandonBlocking]);
  except
    on E: ETimeoutError do
      WriteLn('timed out');
  end;
  try
    S.Read(B, 0, 1);
  except
    on E: EStreamError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  S := nil;
end.
";
    fs::write(dir.join("abandoned.pas"), program).unwrap();
    let out = run(&dir, &["run".into(), "abandoned.pas".into()], b"");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 0, "stderr:\n{stderr}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "timed out\nEStreamError: the stream is broken: an operation on it was abandoned\n"
    );
    assert_eq!(stderr, "");
}

/// The first line of the record of a runtime warning (W0030) written by `puy run` to the file
/// `PUY_LOG_OUTPUT` names, with `PUY_LOG_TIME` and the variables `extra`, after the text the file
/// had: the standard error stays empty, and the file is appended to (`docs/spec/tasks.md` 10.0).
fn log_file_first_line(name: &str, time: &str, extra: &[(&str, &str)]) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let program = "program LogFile;
uses System.SysUtils, Puy.Tasks;

procedure Lose;
begin
  TTask.Future(procedure begin raise EInvalidOperation.Create('lost') end);
end;

begin
  Lose;
  TTask.Yield;
  WriteLn('done');
end.
";
    fs::write(dir.join("log_file.pas"), program).unwrap();
    fs::write(dir.join("log.txt"), "before\n").unwrap();
    let mut env = vec![
        ("PUY_LOG_OUTPUT".to_string(), "log.txt".to_string()),
        ("PUY_LOG_TIME".to_string(), time.to_string()),
    ];
    env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    let out = run_with_env(&dir, &["run".into(), "log_file.pas".into()], b"", env);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 0, "stderr:\n{stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "done\n");
    assert_eq!(stderr, "");
    let log = fs::read_to_string(dir.join("log.txt")).unwrap();
    let mut lines = log.lines();
    assert_eq!(lines.next(), Some("before"), "{log}");
    let first = lines.next().unwrap_or_default().to_string();
    assert_eq!(
        lines.next(),
        Some("  at LogFile.Lose.<anon1> (log_file.pas:6)"),
        "{log}"
    );
    first
}

/// Runs `program` (`runtime_info.pas`) with `puy run` and the arguments `args` before the file,
/// and the environment `env`, in a directory of its own (`docs/spec/stdlib/Puy.Runtime/README.md`
/// 5.6). Returns the directory with the outcome.
fn run_runtime_info(
    name: &str,
    program: &str,
    args: &[&str],
    env: &[(&str, &str)],
) -> (PathBuf, Outcome) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("runtime_info.pas"), program).unwrap();
    let mut argv: Vec<String> = vec!["run".into()];
    argv.extend(args.iter().map(|a| a.to_string()));
    argv.push("runtime_info.pas".into());
    let env = env
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let out = run_with_env(&dir, &argv, b"", env);
    (dir, out)
}

/// The keys of every section of the runtime information (`puy.runtime-info/1`), in order.
const RUNTIME_INFO_KEYS: [&str; 7] = [
    "{\"schema\":\"puy.runtime-info/1\",\"runtime\":{",
    ",\"settings\":[",
    ",\"tls\":{",
    ",\"process\":{",
    ",\"isolate\":",
    ",\"logging\":{",
    "}}",
];

/// Checks that `line` is one runtime information with every section; the values differ from
/// machine to machine, so only the keys are checked. `isolate` says whether the isolate's
/// section is there (`null` after a fatal error).
fn assert_runtime_info(line: &str, isolate: bool) {
    let mut rest = line;
    for (idx, key) in RUNTIME_INFO_KEYS.iter().enumerate() {
        let at = rest
            .find(key)
            .unwrap_or_else(|| panic!("key {idx} `{key}` missing in {line}"));
        if idx == 0 {
            assert_eq!(at, 0, "{line}");
        }
        rest = &rest[at + key.len()..];
    }
    assert_eq!(rest, "", "{line}");
    assert_eq!(line.contains(",\"isolate\":{\"id\":0,"), isolate, "{line}");
    assert_eq!(line.contains(",\"isolate\":null,"), !isolate, "{line}");
}

const RUNTIME_INFO_HALT: &str = "program RuntimeInfo;
begin
  WriteLn('done');
  Halt(3);
end.
";

// `--runtime-info=startup` writes the runtime information as the first line of the standard
// error, before the program runs, and names the argument as the source of the setting.
#[test]
fn runtime_info_at_startup() {
    let program = "program RuntimeInfo;
begin
  WriteLn(ErrOutput, 'program');
end.
";
    let (_, out) = run_runtime_info(
        "runtime-info-startup",
        program,
        &["--runtime-info=startup"],
        &[],
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 0, "stderr:\n{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 2, "{stderr}");
    assert_runtime_info(lines[0], true);
    assert!(
        lines[0].contains(r#"{"name":"runtime-info","value":"startup","source":"argument"}"#),
        "{stderr}"
    );
    assert_eq!(lines[1], "program", "{stderr}");
}

// `exit` writes the runtime information as the last line of the standard error even when the
// program ends with `Halt`, whose exit code stays; the variable is read without the argument.
#[test]
fn runtime_info_at_exit_after_halt() {
    let (_, out) = run_runtime_info(
        "runtime-info-exit",
        RUNTIME_INFO_HALT,
        &[],
        &[("PUY_RUNTIME_INFO", "exit")],
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 3, "stderr:\n{stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "done\n");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 1, "{stderr}");
    assert_runtime_info(lines[0], true);
    assert!(
        lines[0].contains(r#"{"name":"runtime-info","value":"exit","source":"environment"}"#),
        "{stderr}"
    );
}

// The end's runtime information comes after the report of an uncaught exception, the last of
// the end of the program.
#[test]
fn runtime_info_at_exit_after_uncaught_exception() {
    let program = "program RuntimeInfo;
uses System.SysUtils;
begin
  raise EInvalidOperation.Create('boom');
end.
";
    let (_, out) = run_runtime_info(
        "runtime-info-exception",
        program,
        &["--runtime-info=exit"],
        &[],
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 1, "stderr:\n{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(
        lines.first().copied(),
        Some("error: uncaught exception EInvalidOperation: boom"),
        "{stderr}"
    );
    assert_runtime_info(lines.last().copied().unwrap_or_default(), true);
}

// `both` writes two lines, and the argument wins over the variable.
#[test]
fn runtime_info_both() {
    let (_, out) = run_runtime_info(
        "runtime-info-both",
        RUNTIME_INFO_HALT,
        &["--runtime-info", "both"],
        &[("PUY_RUNTIME_INFO", "startup")],
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 3, "stderr:\n{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 2, "{stderr}");
    for (idx, line) in lines.iter().enumerate() {
        assert_runtime_info(line, true);
        assert!(
            line.contains(r#"{"name":"runtime-info","value":"both","source":"argument"}"#),
            "{idx}: {stderr}"
        );
    }
}

// `PUY_RUNTIME_INFO_FILE` writes the runtime information to the file, overwriting what it had,
// and nothing to the standard error.
#[test]
fn runtime_info_to_a_file() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("runtime-info-file");
    let _ = fs::remove_dir_all(&dir);
    let (dir2, out) = run_runtime_info(
        "runtime-info-file",
        RUNTIME_INFO_HALT,
        &[],
        &[
            ("PUY_RUNTIME_INFO", "both"),
            ("PUY_RUNTIME_INFO_FILE", "info.jsonl"),
        ],
    );
    assert_eq!(dir, dir2);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 3, "stderr:\n{stderr}");
    assert_eq!(stderr, "");
    let text = fs::read_to_string(dir.join("info.jsonl")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    for line in &lines {
        assert_runtime_info(line, true);
        assert!(
            line.contains(
                r#"{"name":"runtime-info-file","value":"info.jsonl","source":"environment"}"#
            ),
            "{text}"
        );
    }
    // A second run overwrites the file
    let out = run_with_env(
        &dir,
        &["run".into(), "runtime_info.pas".into()],
        b"",
        vec![
            ("PUY_RUNTIME_INFO".into(), "exit".into()),
            ("PUY_RUNTIME_INFO_FILE".into(), "info.jsonl".into()),
        ],
    );
    assert_eq!(out.code, 3);
    let text = fs::read_to_string(dir.join("info.jsonl")).unwrap();
    assert_eq!(text.lines().count(), 1, "{text}");
}

// A run that ends before the program starts (a compile error) writes no line and leaves the file
// as it was: it is emptied only at the first line.
#[test]
fn runtime_info_file_kept_without_a_run() {
    let (dir, out) = run_runtime_info(
        "runtime-info-file-kept",
        "program RuntimeInfo; begin Undefined; end.",
        &["--runtime-info=both"],
        &[("PUY_RUNTIME_INFO_FILE", "info.jsonl")],
    );
    assert_eq!(out.code, 1, "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(fs::read_to_string(dir.join("info.jsonl")).unwrap(), "");
    fs::write(dir.join("info.jsonl"), "before\n").unwrap();
    let out = run_with_env(
        &dir,
        &[
            "run".into(),
            "--runtime-info=both".into(),
            "runtime_info.pas".into(),
        ],
        b"",
        vec![("PUY_RUNTIME_INFO_FILE".into(), "info.jsonl".into())],
    );
    assert_eq!(out.code, 1);
    assert_eq!(
        fs::read_to_string(dir.join("info.jsonl")).unwrap(),
        "before\n"
    );
}

// A file that cannot be opened is F0006, and the program does not run; the file is not opened
// unless the information is asked for.
#[test]
fn runtime_info_file_that_cannot_be_opened() {
    let missing = [("PUY_RUNTIME_INFO_FILE", "no-such-dir/info.jsonl")];
    let (_, out) = run_runtime_info(
        "runtime-info-file-missing",
        RUNTIME_INFO_HALT,
        &["--runtime-info=exit"],
        &missing,
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 101, "stderr:\n{stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    assert!(
        stderr.starts_with(
            "fatal[F0006]: invalid runtime setting `PUY_RUNTIME_INFO_FILE`: cannot open `no-such-dir/info.jsonl`: "
        ),
        "{stderr}"
    );
    let (_, out) = run_runtime_info("runtime-info-file-unused", RUNTIME_INFO_HALT, &[], &missing);
    assert_eq!(out.code, 3, "{}", String::from_utf8_lossy(&out.stderr));
}

/// Whether `text` is `YYYY-MM-DDTHH:MM:SS.mmm` (digits where the letters are).
fn is_timestamp_without_zone(text: &str) -> bool {
    let pattern = "0000-00-00T00:00:00.000";
    text.len() == pattern.len()
        && text
            .chars()
            .zip(pattern.chars())
            .all(|(c, p)| if p == '0' { c.is_ascii_digit() } else { c == p })
}

// `PUY_LOG_OUTPUT` sends the runtime warnings to a file opened to append, and `PUY_LOG_TIME=utc`
// starts each record with the time in UTC (`Z`).
#[test]
fn log_output_file_with_utc_time() {
    let first = log_file_first_line("log-output-utc", "utc", &[]);
    let (time, rest) = first.split_once(' ').unwrap_or_default();
    let time = time.strip_suffix('Z').unwrap_or_default();
    assert!(is_timestamp_without_zone(time), "{first}");
    assert_eq!(
        rest,
        "WARN  puy.runtime: exception in task 1 was never retrieved: EInvalidOperation: lost code=W0030 name=unretrieved-task-exception task=1",
        "{first}"
    );
}

// `PUY_LOG_TIME=local` writes the time with the offset of the local time `TZ` gives.
#[cfg(target_os = "linux")]
#[test]
fn log_output_file_with_local_time() {
    let first = log_file_first_line("log-output-local", "local", &[("TZ", "XST-9")]);
    let (time, rest) = first.split_once(' ').unwrap_or_default();
    let time = time.strip_suffix("+09:00").unwrap_or_default();
    assert!(is_timestamp_without_zone(time), "{first}");
    assert!(rest.starts_with("WARN  puy.runtime: "), "{first}");
}

/// The output of one `Write` / `WriteLn` statement is not mixed with another task's
/// (`docs/spec/tasks.md` 11.2), even past the size the buffer is written out at and with each
/// written out on the runtime's thread while the other task runs.
#[test]
fn write_statements_of_tasks_are_not_mixed() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("write-not-mixed");
    fs::create_dir_all(&dir).unwrap();
    let program = "program WriteNotMixed;
uses System.SysUtils, Puy.Tasks;

function Writer(C: Char): ITask;
begin
  Result := TTask.Future(
    procedure
    begin
      for var I := 1 to 20 do
        WriteLn(StringOfChar(C, 10000));
    end);
end;

begin
  var A := Writer('a');
  var B := Writer('b');
  A.Wait;
  B.Wait;
end.
";
    fs::write(dir.join("mixed.pas"), program).unwrap();
    for buffering in ["none", "full"] {
        let out = run(
            &dir,
            &[
                "run".into(),
                "--stdout-buffering".into(),
                buffering.into(),
                "mixed.pas".into(),
            ],
            b"",
        );
        assert_eq!(out.code, 0, "{buffering}");
        let text = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 40, "{buffering}");
        for line in lines {
            assert!(
                line.len() == 10000
                    && (line.bytes().all(|b| b == b'a') || line.bytes().all(|b| b == b'b')),
                "{buffering}: a mixed line"
            );
        }
    }
}

/// A running `puy serve` (`docs/spec/serve.md`): the child, the scheme and address of its
/// `Serving … at http://<address>/` line, and the root that line names.
struct Served {
    process: Supervised,
    #[cfg_attr(not(unix), allow(dead_code))]
    root: String,
    scheme: String,
    address: String,
    stdout: mpsc::Receiver<String>,
    #[cfg_attr(not(unix), allow(dead_code))]
    stderr: std::sync::mpsc::Receiver<String>,
}

/// Starts `puy serve` with `args` in `target/tmp/<name>`, whose `www` holds `a.txt` and an
/// empty `sub`, and waits for the line that says it serves. The rest of the standard error
/// comes through `stderr` once the process ends.
fn start_serve(name: &str, args: &[&str]) -> Served {
    use std::io::{BufRead, Read};
    use std::time::Duration;

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("www/sub")).unwrap();
    fs::write(dir.join("www/a.txt"), "hi\n").unwrap();
    let mut child = Supervised::spawn(
        Command::new(puy())
            .arg("serve")
            .args(args)
            .current_dir(&dir)
            .env_remove("PUY_STDOUT_BUFFERING")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut errors = io::BufReader::new(child.child.stderr.take().expect("piped stderr"));
    let (first_tx, first_rx) = std::sync::mpsc::channel();
    let (rest_tx, rest_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = errors.read_line(&mut line);
        let _ = first_tx.send(line);
        let mut rest = String::new();
        let _ = errors.read_to_string(&mut rest);
        let _ = rest_tx.send(rest);
    });
    // The program is compiled at each start: a debug build takes a few seconds
    let Ok(line) = first_rx.recv_timeout(Duration::from_secs(120)) else {
        panic!("puy serve did not start within 120 seconds");
    };
    let Some((root, scheme, address)) = line
        .trim_end()
        .strip_prefix("Serving ")
        .and_then(|l| l.rsplit_once(" at "))
        .and_then(|(root, url)| {
            let (scheme, rest) = url.split_once("://")?;
            Some((root, scheme, rest.strip_suffix('/')?))
        })
    else {
        panic!("unexpected first line of puy serve: {line:?}");
    };
    Served {
        root: root.to_string(),
        scheme: scheme.to_string(),
        address: address.to_string(),
        stdout: {
            let mut output = io::BufReader::new(child.child.stdout.take().expect("piped stdout"));
            let (send, lines) = mpsc::channel();
            std::thread::spawn(move || {
                loop {
                    let mut line = String::new();
                    match output.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if send.send(line).is_err() {
                                break;
                            }
                        }
                    }
                }
            });
            lines
        },
        stderr: rest_rx,
        process: child,
    }
}

fn connect_server(address: &str, timeout: Duration) -> std::net::TcpStream {
    let address = address.parse().expect("server socket address");
    let stream =
        std::net::TcpStream::connect_timeout(&address, RUN_LIMIT).expect("connect to server");
    stream.set_read_timeout(Some(timeout)).unwrap();
    stream.set_write_timeout(Some(timeout)).unwrap();
    stream
}

/// Sends `GET <target>` with `Connection: close` and returns the whole answer.
fn http_get(address: &str, target: &str) -> String {
    let mut stream = connect_server(address, Duration::from_secs(20));
    write!(
        stream,
        "GET {target} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

/// Checks a log line of `puy serve` (`docs/spec/serve.md` 3): the local date and time, the
/// client, then `fields` (method, target, status, bytes), then the time taken.
fn check_serve_log(line: &str, fields: &[&str]) {
    let parts: Vec<&str> = line.trim_end().split(' ').collect();
    assert_eq!(parts.len(), 4 + fields.len(), "{line}");
    let date = parts[0].as_bytes();
    assert!(
        date.len() == 10 && date[4] == b'-' && date[7] == b'-',
        "{line}"
    );
    let time = parts[1].as_bytes();
    assert!(
        time.len() == 8 && time[2] == b':' && time[5] == b':',
        "{line}"
    );
    assert!(parts[2].starts_with("127.0.0.1:"), "{line}");
    assert_eq!(&parts[3..3 + fields.len()], fields, "{line}");
    let elapsed = parts[3 + fields.len()];
    let number = elapsed
        .strip_suffix("ms")
        .unwrap_or_else(|| panic!("{line}"));
    assert!(
        number.split_once('.').is_some_and(|(whole, tenths)| {
            !whole.is_empty()
                && tenths.len() == 1
                && whole
                    .bytes()
                    .chain(tenths.bytes())
                    .all(|b| b.is_ascii_digit())
        }),
        "{line}"
    );
}

/// Waits up to 20 seconds for the child to end.
#[cfg(unix)]
fn wait_with_deadline(child: &mut std::process::Child) -> Option<std::process::ExitStatus> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < deadline {
        if let Some(status) = child.try_wait().expect("wait for puy serve") {
            return Some(status);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = child.kill();
    None
}

/// `THttpServer.Run` retries accept after the child reaches its file descriptor limit and
/// serves a new request after the held connections close. Each retry logs a structured warning
/// with the delay. Linux only, for `ulimit -n`.
#[cfg(target_os = "linux")]
#[test]
fn http_server_recovers_from_accept_descriptor_exhaustion() {
    use std::io::BufRead;
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("http-server-accept-retry");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("server.pas"),
        "program AcceptRetry;
uses Puy.Net.Sockets, Puy.Net.HttpServer;
var Server: THttpServer;
begin
  var Options := THttpServerOptions.Default;
  Options.ReadHeaderTimeout := -1;
  Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Server.Shutdown;
      Result := THttpServerResponse.Text('recovered');
    end, Options);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  WriteLn(ErrOutput, Server.LocalEndPoints[0].ToString);
  Server.Run;
end.
",
    )
    .unwrap();
    let fd_limit = 32;
    let mut server = Supervised::spawn(
        Command::new("sh")
            .args([
                "-c",
                "ulimit -n \"$1\" && exec \"$0\" run server.pas",
                puy(),
                &fd_limit.to_string(),
            ])
            .current_dir(&dir)
            .env("PUY_HOME", puy_home_for(&dir))
            .env("LC_ALL", "C")
            .env("PUY_LOG_FORMAT", "json")
            .env("PUY_LOG_LEVEL", "warn")
            .env("PUY_LOG_TIME", "none")
            .env_remove("PUY_LOG_OUTPUT")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    );
    let stderr = server.child.stderr.take().expect("piped stderr");
    let (send_line, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in io::BufReader::new(stderr).lines().map_while(Result::ok) {
            if send_line.send(line).is_err() {
                break;
            }
        }
    });
    let line = lines
        .recv_timeout(Duration::from_secs(120))
        .expect("puy writes the listening address");
    let address: SocketAddr = line
        .parse()
        .unwrap_or_else(|_| panic!("expected listening address, got {line:?}"));

    // Keep sockets idle to occupy the child's descriptors. Its listener and standard I/O
    // already use some of the limit, so at least one connection will be waiting in the backlog.
    let timeout = Duration::from_secs(20);
    let held: Vec<_> = (0..fd_limit)
        .map_while(|_| TcpStream::connect_timeout(&address, timeout).ok())
        .collect();
    let warning_prefix = concat!(
        r#"{"schema":"puy.log/1","level":"warn","logger":"puy.http","#,
        r#""msg":"accept failed; retrying","#,
    );
    let error_prefix = r#""error":{"class":"ESocketError","message":"cannot accept a connection:"#;
    for delay in [5, 10, 20, 40, 80, 160, 320, 640, 1000, 1000] {
        let line = lines.recv_timeout(timeout).expect("accept error on stderr");
        assert!(
            line.starts_with(warning_prefix)
                && line.contains(error_prefix)
                && line.contains("Too many open files")
                && line.ends_with(&format!(r#","retry_ms":{delay}}}"#)),
            "expected an accept retry in {delay} ms after EMFILE, got {line:?}"
        );
    }

    drop(held);
    let response = http_get(&address.to_string(), "/");
    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
    assert!(response.ends_with("\r\n\r\nrecovered"), "{response}");
    assert_eq!(
        wait_with_deadline(&mut server.child).and_then(|s| s.code()),
        Some(0)
    );
}

/// `puy serve` serves the directory on 127.0.0.1 with `Cache-Control: no-cache` and a listing,
/// writes a log line per request to the standard output, and stops on SIGTERM with exit code 0
/// and nothing more on the standard error (`docs/spec/serve.md` 2, 3). Unix only, for `kill`.
#[cfg(unix)]
#[test]
fn serve_answers_logs_and_stops_on_sigterm() {
    let mut served = start_serve("serve-sigterm", &["--port", "0", "www"]);
    let file = http_get(&served.address, "/a.txt");
    let listing = http_get(&served.address, "/");
    let mut lines = [String::new(), String::new()];
    for line in &mut lines {
        *line = served.stdout.recv_timeout(RUN_LIMIT).expect("serve log");
    }
    let killed = Command::new("kill")
        .args(["-TERM", &served.process.child.id().to_string()])
        .status()
        .expect("spawn kill");
    let status = wait_with_deadline(&mut served.process.child);

    let www =
        fs::canonicalize(Path::new(env!("CARGO_TARGET_TMPDIR")).join("serve-sigterm/www")).unwrap();
    assert_eq!(served.root, www.display().to_string());
    assert_eq!(served.scheme, "http");
    assert!(
        served.address.starts_with("127.0.0.1:"),
        "{}",
        served.address
    );
    assert!(file.starts_with("HTTP/1.1 200 OK\r\n"), "{file}");
    assert!(file.contains("\r\nCache-Control: no-cache\r\n"), "{file}");
    assert!(file.ends_with("\r\n\r\nhi\n"), "{file}");
    assert!(listing.starts_with("HTTP/1.1 200 OK\r\n"), "{listing}");
    assert!(
        listing
            .contains("<li><a href=\"sub/\">sub/</a></li>\n<li><a href=\"a.txt\">a.txt</a></li>"),
        "{listing}"
    );
    check_serve_log(&lines[0], &["GET", "/a.txt", "200", "3"]);
    check_serve_log(&lines[1], &["GET", "/", "200", "209"]);
    assert!(killed.success());
    assert_eq!(status.map(|s| s.code()), Some(Some(0)));
    let rest = served
        .stderr
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the standard error ends");
    assert_eq!(rest, "");
}

/// `--no-listing` answers 404 for a directory without `index.html` (`docs/spec/serve.md` 2).
#[test]
fn serve_no_listing_answers_not_found_for_a_directory() {
    let mut served = start_serve("serve-no-listing", &["--port", "0", "--no-listing", "www"]);
    let listing = http_get(&served.address, "/sub/");
    let line = served.stdout.recv_timeout(RUN_LIMIT).expect("serve log");
    served.process.stop();

    assert!(
        listing.starts_with("HTTP/1.1 404 Not Found\r\n"),
        "{listing}"
    );
    check_serve_log(&line, &["GET", "/sub/", "404", "9"]);
}

/// `--serve-index-for-missing` answers the root `index.html` for a missing path without an
/// extension and 404 for one with an extension; without it, the missing path is 404 too
/// (`docs/spec/serve.md` 2).
#[test]
fn serve_index_for_missing_answers_the_index_for_a_missing_path() {
    let index = "<p>app</p>\n";
    let mut served = start_serve(
        "serve-index-for-missing",
        &["--port", "0", "--serve-index-for-missing", "www"],
    );
    fs::write(
        Path::new(env!("CARGO_TARGET_TMPDIR")).join("serve-index-for-missing/www/index.html"),
        index,
    )
    .unwrap();
    let route = http_get(&served.address, "/users/42");
    let script = http_get(&served.address, "/missing.js");
    served.process.stop();

    let mut plain = start_serve("serve-no-index-for-missing", &["--port", "0", "www"]);
    fs::write(
        Path::new(env!("CARGO_TARGET_TMPDIR")).join("serve-no-index-for-missing/www/index.html"),
        index,
    )
    .unwrap();
    let plain_route = http_get(&plain.address, "/users/42");
    plain.process.stop();

    assert!(route.starts_with("HTTP/1.1 200 OK\r\n"), "{route}");
    assert!(route.ends_with("\r\n\r\n<p>app</p>\n"), "{route}");
    assert!(script.starts_with("HTTP/1.1 404 Not Found\r\n"), "{script}");
    assert!(
        plain_route.starts_with("HTTP/1.1 404 Not Found\r\n"),
        "{plain_route}"
    );
}

/// `--tls-cert` and `--tls-key` serve HTTPS: the `Serving` line says `https://`, a client that
/// trusts the certificate gets the file with http/1.1 by ALPN, and the request is logged
/// (`docs/spec/serve.md` 1, 2). Where the native runtime has TLS.
#[cfg(not(target_family = "wasm"))]
#[test]
fn serve_tls_answers_over_https() {
    use std::io::Read;
    use std::sync::Arc;

    let identity = rcgen::generate_simple_self_signed(vec!["localhost".into()])
        .expect("a self-signed test certificate");
    let pems = Path::new(env!("CARGO_TARGET_TMPDIR")).join("serve-tls-pem");
    fs::create_dir_all(&pems).unwrap();
    let cert = pems.join("cert.pem");
    let key = pems.join("key.pem");
    fs::write(&cert, identity.cert.pem()).unwrap();
    fs::write(&key, identity.signing_key.serialize_pem()).unwrap();
    let mut served = start_serve(
        "serve-tls",
        &[
            "--port",
            "0",
            "--tls-cert",
            cert.to_str().unwrap(),
            "--tls-key",
            key.to_str().unwrap(),
            "www",
        ],
    );

    let mut roots = rustls::RootCertStore::empty();
    roots.add(identity.cert.der().clone()).unwrap();
    let mut config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let connection =
        rustls::ClientConnection::new(Arc::new(config), "localhost".try_into().unwrap()).unwrap();
    let socket = connect_server(&served.address, RUN_LIMIT);
    let mut tls = rustls::StreamOwned::new(connection, socket);
    write!(
        tls,
        "GET /a.txt HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    tls.read_to_string(&mut answer).unwrap();
    let alpn = tls.conn.alpn_protocol().map(<[u8]>::to_vec);
    let line = served.stdout.recv_timeout(RUN_LIMIT).expect("serve log");
    served.process.stop();

    assert_eq!(served.scheme, "https");
    assert!(
        served.address.starts_with("127.0.0.1:"),
        "{}",
        served.address
    );
    assert_eq!(alpn.as_deref(), Some(&b"http/1.1"[..]));
    assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
    assert!(answer.ends_with("\r\n\r\nhi\n"), "{answer}");
    check_serve_log(&line, &["GET", "/a.txt", "200", "3"]);
}

// Each template of `puy init` makes a formatted package whose tests pass and program compiles.
// Use package names that sort on both sides of the standard units.
#[test]
fn init_templates_pass_their_tests() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("init-templates");
    let _ = fs::remove_dir_all(&root);
    let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    for (template, program) in [
        ("cli", Some("bin/kit.pas")),
        ("lib", None),
        ("web", Some("bin/kit.pas")),
    ] {
        for name in ["@acme/kit", "@zeta/kit"] {
            let dir = root.join(template).join(name);
            fs::create_dir_all(&dir).unwrap();
            let made = run(
                &dir,
                &args(&["init", "--template", template, "--name", name]),
                b"",
            );
            assert_eq!(
                made.code,
                0,
                "{template} {name}: {}",
                String::from_utf8_lossy(&made.stderr)
            );
            let formatted = run(&dir, &args(&["fmt", "--check"]), b"");
            assert_eq!(
                formatted.code,
                0,
                "{template} {name}: {}{}",
                String::from_utf8_lossy(&formatted.stdout),
                String::from_utf8_lossy(&formatted.stderr)
            );
            let tested = run(&dir, &args(&["test"]), b"");
            assert_eq!(
                tested.code,
                0,
                "{template} {name}: {}{}",
                String::from_utf8_lossy(&tested.stdout),
                String::from_utf8_lossy(&tested.stderr)
            );
            assert!(
                String::from_utf8_lossy(&tested.stdout).contains("2 ok; 0 failed"),
                "{template} {name}: {}",
                String::from_utf8_lossy(&tested.stdout)
            );
            if let Some(p) = program {
                let checked = run(&dir, &args(&["check", p]), b"");
                assert_eq!(
                    checked.code,
                    0,
                    "{template} {name}: {}",
                    String::from_utf8_lossy(&checked.stderr)
                );
            }
        }
    }
}

/// Sets the modification time of `path` (a file) to `days` days ago: when an entry of the cache
/// was last used (`docs/spec/packages.md` 6.9).
fn used_days_ago(path: &Path, days: u64) {
    let t = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 24 * 60 * 60);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

/// The archives of the cache `cache`, by name.
fn cached_archives(cache: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(cache.join("archives"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// A command that prepares the dependencies removes the entries of the cache unused for
/// `cache.max-age` days (90 by default), at most once a day, and never with 0
/// (`docs/spec/packages.md` 6.9). A case in `tests/cli/` cannot age its files.
#[test]
fn unused_cache_entries_are_removed_automatically() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cache-auto");
    let _ = fs::remove_dir_all(&dir);
    copy_tree(&tests_dir().join("cli/deps_sync"), &dir);
    let lock = |what: &str| {
        let r = run(&dir, &["lock".to_string()], b"");
        assert_eq!(r.code, 0, "{what}: {}", String::from_utf8_lossy(&r.stderr));
    };
    assert_eq!(run(&dir, &["sync".to_string()], b"").code, 0);
    let cache = dir.join("puy-home/cache");
    let archives = cached_archives(&cache);
    assert_eq!(archives.len(), 2, "{archives:?}");
    // A Git repository and an HTTP index last used long ago, recorded in `.puy-used`
    for place in ["git/db/0aa1", "index/0bb2"] {
        fs::create_dir_all(cache.join(place)).unwrap();
        fs::write(cache.join(place).join(".puy-used"), "").unwrap();
        used_days_ago(&cache.join(place).join(".puy-used"), 91);
    }
    used_days_ago(&cache.join("archives").join(&archives[0]), 91);
    used_days_ago(&cache.join("archives").join(&archives[1]), 89);
    // Cleaned by `sync` just now: not again within a day
    lock("within a day");
    assert_eq!(cached_archives(&cache).len(), 2);
    used_days_ago(&cache.join("last-clean"), 2);
    lock("a day later");
    assert_eq!(cached_archives(&cache), vec![archives[1].clone()]);
    assert!(!cache.join("git/db/0aa1").exists());
    assert!(!cache.join("index/0bb2").exists());
    // `cache.max-age = 0` turns it off; a number of days replaces 90
    used_days_ago(&cache.join("last-clean"), 2);
    fs::write(dir.join("puy-home/config.toml"), "[cache]\nmax-age = 0\n").unwrap();
    lock("turned off");
    assert_eq!(cached_archives(&cache), vec![archives[1].clone()]);
    fs::write(dir.join("puy-home/config.toml"), "[cache]\nmax-age = 30\n").unwrap();
    // Also with `--offline` (no network is used)
    used_days_ago(&cache.join("last-clean"), 2);
    let r = run(&dir, &["--offline".to_string(), "lock".to_string()], b"");
    assert_eq!(r.code, 0, "offline: {}", String::from_utf8_lossy(&r.stderr));
    assert!(cached_archives(&cache).is_empty());
    // An archive read by the command is used now, and stays
    assert_eq!(run(&dir, &["sync".to_string()], b"").code, 0);
    for a in &archives {
        used_days_ago(&cache.join("archives").join(a), 91);
    }
    used_days_ago(&cache.join("last-clean"), 2);
    assert_eq!(run(&dir, &["sync".to_string()], b"").code, 0);
    assert_eq!(cached_archives(&cache), archives);
}

/// `puy cache prune --max-age <days>` removes what has not been used for that many days, and the
/// directories of the Git archives it leaves empty (`docs/spec/packages.md` 9.9).
#[test]
fn prune_removes_what_is_unused_for_the_days_given() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cache-prune");
    let _ = fs::remove_dir_all(&dir);
    let cache = dir.join("puy-home/cache");
    fs::create_dir_all(cache.join("archives")).unwrap();
    fs::create_dir_all(cache.join("git/archives/0aa1")).unwrap();
    for (file, bytes, days) in [
        ("archives/old.tar.gz", 100, 40),
        ("archives/new.tar.gz", 200, 5),
        ("git/archives/0aa1/old.tar.gz", 300, 40),
    ] {
        fs::write(cache.join(file), vec![0u8; bytes]).unwrap();
        used_days_ago(&cache.join(file), days);
    }
    let r = run(
        &dir,
        &[
            "cache".to_string(),
            "prune".to_string(),
            "--max-age".to_string(),
            "30".to_string(),
        ],
        b"",
    );
    assert_eq!(
        String::from_utf8_lossy(&r.stderr),
        "removed 2 items (400 B) from `puy-home/cache`\n"
    );
    assert_eq!(r.code, 0);
    assert_eq!(cached_archives(&cache), vec!["new.tar.gz".to_string()]);
    assert!(!cache.join("git/archives/0aa1").exists());
}

/// A package in `target/tmp/<name>` whose program `bin/hello.pas` writes the greeting of its unit
/// `src/Greet.pas`, with a test unit, for the cache of compiled programs
/// (`docs/spec/packages.md` 13).
fn cache_package(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    for (file, text) in [
        (
            "puy.toml",
            "[package]\nname = \"greet\"\nversion = \"0.1.0\"\nedition = \"2027\"\n",
        ),
        (
            "src/Greet.pas",
            "unit Greet;\ninterface\nfunction Greeting: string;\nimplementation\n\
             function Greeting: string;\nbegin\n  Result := 'Hello';\nend;\nend.\n",
        ),
        (
            "bin/hello.pas",
            "program Hello;\nuses Greet;\nbegin\n  WriteLn(Greeting);\nend.\n",
        ),
        (
            "tests/Greet_test.pas",
            "unit Greet_test;\ninterface\nimplementation\nuses Greet, Puy.Testing;\n\
             [Test] procedure GreetsWithHello;\nbegin\n  Assert(Greeting = 'Hello');\nend;\n\
             end.\n",
        ),
    ] {
        fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
        fs::write(dir.join(file), text).unwrap();
    }
    dir
}

/// The files of the entries of the cache of compiled programs in the package `dir`.
fn compiled_entries(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir.join("puy-home/cache/build"))
        .map(|entries| {
            entries
                .map(|e| e.unwrap().path().join("compiled"))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// Replaces each `from` with `to` (of the same length) in the file of each entry: a module taken from
/// the cache then shows `to`, one compiled again shows `from`.
fn tamper_entries(dir: &Path, from: &str, to: &str) {
    assert_eq!(from.len(), to.len());
    for file in compiled_entries(dir) {
        let mut bytes = fs::read(&file).unwrap();
        let mut found = false;
        while let Some(at) = bytes.windows(from.len()).position(|w| w == from.as_bytes()) {
            bytes[at..at + from.len()].copy_from_slice(to.as_bytes());
            found = true;
        }
        assert!(found, "`{from}` is not in {}", file.display());
        fs::write(&file, bytes).unwrap();
    }
}

/// Runs `puy` with `args` in `dir`: its standard output, after checking that it succeeded.
fn stdout_of(dir: &Path, args: &[&str]) -> String {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let r = run(dir, &args, b"");
    assert_eq!(
        r.code,
        0,
        "{args:?}: {}",
        String::from_utf8_lossy(&r.stderr)
    );
    String::from_utf8_lossy(&r.stdout).into_owned()
}

/// The second `puy run` of the same program takes its module from the cache, until a file it
/// read changes or a file appears where the compiler looked; then it is compiled again in the
/// same entry (`docs/spec/packages.md` 13). The module in the cache is altered to tell which ran.
#[test]
fn run_uses_the_compiled_program_until_an_input_changes() {
    let dir = cache_package("compiled-run");
    let run_hello = |extra: &[&str]| {
        let mut args = vec!["run"];
        args.extend_from_slice(extra);
        args.push("bin/hello.pas");
        stdout_of(&dir, &args)
    };
    assert_eq!(run_hello(&[]), "Hello\n");
    assert_eq!(compiled_entries(&dir).len(), 1);
    tamper_entries(&dir, "Hello", "Jello");
    assert_eq!(run_hello(&[]), "Jello\n", "taken from the cache");
    // `--no-cache` compiles, and leaves the entry as it is
    assert_eq!(run_hello(&["--no-cache"]), "Hello\n");
    assert_eq!(run_hello(&[]), "Jello\n", "the entry is kept");
    // A unit the program uses changes: compiled again, in the same entry
    let unit = dir.join("src/Greet.pas");
    let text = fs::read_to_string(&unit).unwrap();
    fs::write(&unit, text.replace("'Hello'", "'Howdy'")).unwrap();
    assert_eq!(run_hello(&[]), "Howdy\n");
    assert_eq!(compiled_entries(&dir).len(), 1);
    // A new file in `src/` (where the compiler listed the units) is a change too
    tamper_entries(&dir, "Howdy", "Jowdy");
    assert_eq!(run_hello(&[]), "Jowdy\n");
    fs::write(
        dir.join("src/Other.pas"),
        "unit Other;\ninterface\nimplementation\nend.\n",
    )
    .unwrap();
    assert_eq!(run_hello(&[]), "Howdy\n");
    // The program passed changes
    tamper_entries(&dir, "Howdy", "Jowdy");
    let program = dir.join("bin/hello.pas");
    fs::write(&program, fs::read_to_string(&program).unwrap() + "\n").unwrap();
    assert_eq!(run_hello(&[]), "Howdy\n");
    // A module that does not decode (damaged) is compiled again and replaced
    let [entry] = &compiled_entries(&dir)[..] else {
        panic!("one entry")
    };
    let bytes = fs::read(entry).unwrap();
    fs::write(entry, &bytes[..bytes.len() - 8]).unwrap();
    assert_eq!(run_hello(&[]), "Howdy\n");
    assert_eq!(fs::read(entry).unwrap(), bytes);
    // Other options of the compilation are another entry
    assert_eq!(run_hello(&["--define", "EXTRA"]), "Howdy\n");
    assert_eq!(compiled_entries(&dir).len(), 2);
}

/// A compilation with diagnostics (a warning here) is not kept, so that every run shows them
/// (`docs/spec/packages.md` 13); `puy -e` keeps nothing either.
#[test]
fn compilation_with_warnings_is_not_kept() {
    let dir = cache_package("compiled-warnings");
    let program = dir.join("bin/hello.pas");
    let text = fs::read_to_string(&program).unwrap();
    fs::write(
        &program,
        text.replace("WriteLn(Greeting);", "if True then ;"),
    )
    .unwrap();
    for _ in 0..2 {
        let r = run(&dir, &["run".to_string(), "bin/hello.pas".to_string()], b"");
        assert_eq!(r.code, 0);
        assert!(
            String::from_utf8_lossy(&r.stderr).contains("warning[W0018]"),
            "{}",
            String::from_utf8_lossy(&r.stderr)
        );
    }
    assert_eq!(stdout_of(&dir, &["-e", "WriteLn(1)"]), "1\n");
    assert!(compiled_entries(&dir).is_empty());
}

/// The second `puy test` takes the module of the tests from the cache, and `--no-cache` compiles
/// them (`docs/spec/packages.md` 13). The name of the test is altered in the cache to tell.
#[test]
fn test_uses_the_compiled_tests() {
    let dir = cache_package("compiled-test");
    let names = |out: &str| {
        out.lines()
            .filter(|l| l.starts_with("ok "))
            // Without the time the test took
            .map(|l| l.split(" (").next().unwrap_or(l).to_string())
            .collect::<Vec<_>>()
    };
    let test = |extra: &[&str]| {
        let mut args = vec!["test", "--seed", "1"];
        args.extend_from_slice(extra);
        names(&stdout_of(&dir, &args))
    };
    assert_eq!(test(&[]), vec!["ok    Greet_test.GreetsWithHello"]);
    assert_eq!(compiled_entries(&dir).len(), 1);
    tamper_entries(&dir, "GreetsWithHello", "GreetsWithJello");
    assert_eq!(test(&[]), vec!["ok    Greet_test.GreetsWithJello"]);
    assert_eq!(
        test(&["--no-cache"]),
        vec!["ok    Greet_test.GreetsWithHello"]
    );
    // The test unit changes
    let unit = dir.join("tests/Greet_test.pas");
    fs::write(&unit, fs::read_to_string(&unit).unwrap() + "\n").unwrap();
    assert_eq!(test(&[]), vec!["ok    Greet_test.GreetsWithHello"]);
}

/// Cases in `tests/cli/<name>/`. The directory is copied to `target/tmp` before running (because
/// `puy fix` rewrites files).
#[test]
fn cli_cases() {
    let root = tests_dir().join("cli");
    let tmp_root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-cases");
    let _ = fs::remove_dir_all(&tmp_root);
    let mut failures = Vec::new();
    let mut dirs: Vec<PathBuf> = fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty(), "no cases under tests/cli");
    for dir in dirs {
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        let stem = dir.join(&name);
        // A case that depends on the OS (multicast routes, for one) lists where it runs.
        if let Ok(list) = fs::read_to_string(stem.with_extension("os"))
            && !list.split_whitespace().any(|os| os == std::env::consts::OS)
        {
            eprintln!("skipped (runs on {}): {name}", list.trim());
            continue;
        }
        // A case that needs TLS (`puy serve --tls-cert`) has `<name>.tls`.
        if stem.with_extension("tls").exists() && !puy_runtime_native::TLS_AVAILABLE {
            eprintln!("skipped (tls unavailable): {name}");
            continue;
        }
        // A case that needs root has `<name>.root`; with `userns` in it, also user namespaces for
        // users without privileges; with `devices`, the right to make devices.
        let mut as_root = None;
        if let Ok(needs) = fs::read_to_string(stem.with_extension("root")) {
            assert!(
                matches!(needs.trim(), "" | "userns" | "devices"),
                "{name}: {name}.root is neither empty nor `userns` nor `devices`"
            );
            let how = AsRoot::here();
            if let AsRoot::No = how {
                report_skipped("needs root, or PUY_TEST_SUDO=1 to use sudo", &name);
                continue;
            }
            if needs.trim() == "userns" && !has_user_namespaces() {
                report_skipped("no user namespaces without privileges here", &name);
                continue;
            }
            if needs.trim() == "devices" && in_user_namespace() {
                report_skipped("root of a user namespace cannot make devices", &name);
                continue;
            }
            as_root = Some(how);
        }
        let cmd = fs::read(stem.with_extension("cmd"))
            .unwrap_or_else(|_| panic!("{name}: missing {name}.cmd"));
        let args = parse_cmd(&cmd);
        let env = read_env(&stem.with_extension("env"));
        // Copy program inputs, including subdirectories, but omit runner metadata and snapshots.
        let work = match as_root {
            Some(AsRoot::Sudo) => sudo_dir("cases").join(&name),
            _ => tmp_root.join(&name),
        };
        fs::create_dir_all(&work).unwrap();
        for entry in fs::read_dir(&dir).unwrap() {
            let p = entry.unwrap().path();
            let fname = p.file_name().unwrap().to_string_lossy().to_string();
            let is_runner_file = p.file_stem() == stem.file_name()
                && matches!(
                    p.extension().and_then(|e| e.to_str()),
                    Some(
                        "cmd"
                            | "env"
                            | "in"
                            | "os"
                            | "root"
                            | "tls"
                            | "out"
                            | "err"
                            | "code"
                            | "readonly"
                            | "xml"
                            | "dir"
                            | "timeout"
                    )
                );
            if !is_runner_file {
                copy_tree(&p, &work.join(&fname));
            }
        }
        let readonly = fs::read(stem.with_extension("readonly")).ok();
        if let Some(list) = &readonly
            && !make_readonly(&work, list, true)
        {
            make_readonly(&work, list, false);
            eprintln!("skipped (files stay writable for this user): {name}");
            continue;
        }
        // `puy build` makes executables from the runtime
        if args.iter().any(|a| a == "build") {
            ensure_runtime();
        }
        let stdin = fs::read(stem.with_extension("in")).unwrap_or_default();
        // The folder to run in, from the case's (a member of a workspace, for one)
        let cwd = match fs::read_to_string(stem.with_extension("dir")) {
            Ok(dir) => work.join(dir.trim()),
            Err(_) => work.clone(),
        };
        // The time limit, in seconds, of a case that takes longer than the others
        let limit = match fs::read_to_string(stem.with_extension("timeout")) {
            Ok(secs) => Duration::from_secs(
                secs.trim()
                    .parse()
                    .unwrap_or_else(|_| panic!("{name}: {name}.timeout is not whole seconds")),
            ),
            Err(_) => RUN_LIMIT,
        };
        let result = match as_root {
            Some(how) => how.run(&cwd, &args, &stdin, env, limit),
            None => run_limited(&cwd, &args, &stdin, env, limit),
        };
        let mut r = match result {
            Ok(r) => r,
            Err(t) => {
                failures.push(format!("[{name}]\n{}", t.message()));
                if let Some(list) = &readonly {
                    make_readonly(&work, list, false);
                }
                continue;
            }
        };
        if r.stdout.starts_with(b"{\"schema\":\"puy.test/1\"") {
            r.stdout = mask_report_times(&r.stdout, "\"duration_ms\":", "0");
        } else if r.stdout.starts_with(b"{\"schema\":\"puy.bench/1\"") {
            r.stdout = mask_bench_json(&r.stdout);
        } else if args.first().is_some_and(|a| a == "test") {
            r.stdout = mask_durations(&r.stdout);
        } else if args.first().is_some_and(|a| a == "bench") {
            r.stdout = mask_measurements(&r.stdout);
        }
        if let Some(list) = &readonly {
            make_readonly(&work, list, false);
        }
        r.stdout = mask_version(&r.stdout);
        r.stderr = mask_version(&r.stderr);
        #[cfg(windows)]
        if args.iter().any(|arg| arg == "build") {
            r.stderr = mask_windows_build_arch(&r.stderr, host_arch());
        }
        let mut f = Vec::new();
        let out_path = stem.with_extension("out");
        let err_path = stem.with_extension("err");
        let code_path = stem.with_extension("code");
        compare(
            "stdout",
            &fs::read(&out_path).unwrap_or_default(),
            &r.stdout,
            Some(&out_path),
            &mut f,
        );
        compare(
            "stderr",
            &fs::read(&err_path).unwrap_or_default(),
            &r.stderr,
            Some(&err_path),
            &mut f,
        );
        let xml_path = stem.with_extension("xml");
        if let Ok(expected) = fs::read(&xml_path) {
            let target = args
                .windows(2)
                .rfind(|pair| pair[0] == "--junit")
                .expect("the JUnit case names the output file");
            match fs::read(work.join(&target[1])) {
                Ok(actual) => compare(
                    "JUnit report",
                    &expected,
                    &mask_report_times(&actual, " time=\"", "0.000"),
                    Some(&xml_path),
                    &mut f,
                ),
                Err(e) => f.push(format!("cannot read JUnit report: {e}\n")),
            }
        }
        let want_code = fs::read(&code_path).map(|c| parse_code(&c)).unwrap_or(0);
        if r.code != want_code {
            if update() {
                if r.code == 0 {
                    let _ = fs::remove_file(&code_path);
                } else {
                    fs::write(&code_path, format!("{}\n", r.code)).unwrap();
                }
            } else {
                f.push(format!("exit code: expected {want_code}, got {}\n", r.code));
            }
        }
        // Files after the command: each `<path>.fixed.pas` is compared with `<path>.pas`, each
        // `<path>.after` with `<path>`
        let mut fixed = Vec::new();
        fixed_expectations(&dir, Path::new(""), &mut fixed);
        for rel in fixed {
            let fixed_path = dir.join(&rel);
            let expected = fs::read(&fixed_path).unwrap();
            let target = expected_target(&rel);
            let actual = mask_version(&fs::read(work.join(&target)).unwrap_or_default());
            compare(
                &format!("file {target} after the command"),
                &expected,
                &actual,
                Some(&fixed_path),
                &mut f,
            );
        }
        if !f.is_empty() {
            failures.push(format!("[{name}]\n{}", f.join("")));
        }
    }
    let _ = fs::remove_dir_all(sudo_dir("cases"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A static HTTP server for the HTTP indexes (`docs/spec/packages.md` 6.4): serves the files of
/// a directory with an `ETag`, answers 304 to a matching `If-None-Match`, and logs each request
/// as `<path> <status>`. Dropped, it stops answering (the port refuses connections).
struct IndexServer {
    address: String,
    log: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl IndexServer {
    fn start(root: PathBuf) -> IndexServer {
        use std::io::{BufRead, BufReader};
        use std::sync::atomic::Ordering;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind the index server");
        let address = listener.local_addr().expect("local address").to_string();
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (log2, stop2) = (log.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stop2.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().expect("clone the stream"));
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    continue;
                }
                let mut if_none_match = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("if-none-match")
                    {
                        if_none_match = Some(value.trim().to_string());
                    }
                }
                let path = first.split(' ').nth(1).unwrap_or("/").to_string();
                let file = root.join(path.trim_start_matches('/'));
                let (status, body, etag) = match fs::read(&file) {
                    Ok(body) => {
                        let etag = format!(
                            "\"{}-{}\"",
                            body.len(),
                            body.iter().map(|&b| u32::from(b)).sum::<u32>()
                        );
                        if if_none_match.as_deref() == Some(etag.as_str()) {
                            (304, Vec::new(), etag)
                        } else {
                            (200, body, etag)
                        }
                    }
                    Err(_) => (404, Vec::new(), String::new()),
                };
                log2.lock().unwrap().push(format!("{path} {status}"));
                let reason = match status {
                    200 => "OK",
                    304 => "Not Modified",
                    _ => "Not Found",
                };
                let mut head = format!("HTTP/1.1 {status} {reason}\r\nConnection: close\r\n");
                if !etag.is_empty() {
                    head.push_str(&format!("ETag: {etag}\r\n"));
                }
                if status != 304 {
                    head.push_str(&format!("Content-Length: {}\r\n", body.len()));
                }
                head.push_str("\r\n");
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        IndexServer {
            address,
            log,
            stop,
            thread: Some(thread),
        }
    }

    /// The requests since the last call.
    fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

impl Drop for IndexServer {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        // Wake the thread blocked in `accept`
        let _ = std::net::TcpStream::connect(&self.address);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Runs `puy` in `dir` with `args`; panics with its output unless the exit code is `code`.
fn puy_in(dir: &Path, args: &[&str], code: i32) -> Outcome {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let r = run(dir, &args, b"");
    assert_eq!(
        r.code,
        code,
        "puy {}\nstdout:\n{}\nstderr:\n{}",
        args.join(" "),
        String::from_utf8_lossy(&r.stdout),
        String::from_utf8_lossy(&r.stderr)
    );
    r
}

/// A package `app` in `dir` that uses `@acme/json` (with the dependencies of `deps`) and prints
/// `Quote('hi')`.
fn write_app(dir: &Path, sources: &str, deps: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("puy.toml"),
        format!(
            "[package]\nname = \"my-app\"\nedition = \"2027\"\n\n{sources}\n[dependencies]\n{deps}"
        ),
    )
    .unwrap();
}

/// An HTTP index (`docs/spec/packages.md` 6.4) on a local server: `puy sync` fetches
/// `index.json` and the archives; later commands read the cache and ask for `index.json` again
/// with `If-None-Match`; when the server is gone, the cached copy is used with a warning, and
/// `--offline` never asks.
#[test]
fn http_index_sources() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("http-index-sources");
    let _ = fs::remove_dir_all(&dir);
    let www = dir.join("www");
    copy_tree(&tests_dir().join("cli/deps_run/repo"), &www.join("puy"));
    let server = IndexServer::start(www);
    let url = format!("http://{}/puy", server.address);
    let app = dir.join("app");
    write_app(
        &app,
        &format!("[sources]\nweb = {{ url = \"{url}\" }}\ndefault = \"web\"\n"),
        "\"@acme/json\" = \"^1.0\"\n",
    );
    fs::write(
        app.join("main.pas"),
        "uses Acme.Json;\n\nWriteLn(Quote('hi'));\n",
    )
    .unwrap();

    // The first sync fetches the index and the archives
    let r = puy_in(&app, &["sync"], 0);
    assert_eq!(
        String::from_utf8_lossy(&r.stderr),
        "fetched @acme/json 1.2.0\nfetched @acme/text 1.0.0\nresolved 2 packages in `puy.lock`\n"
    );
    let mut log = server.take_log();
    log.sort();
    assert_eq!(
        log,
        [
            "/puy/index.json 200",
            "/puy/packages/@acme/json/1.2.0.tar.gz 200",
            "/puy/packages/@acme/text/1.0.0.tar.gz 200",
        ]
    );
    let lock = fs::read_to_string(app.join("puy.lock")).unwrap();
    assert!(
        lock.contains(&format!("source = \"{url}/\"\nsha256 = ")),
        "{lock}"
    );

    // A run whose lock file the cache gives does not go to the network
    let r = puy_in(&app, &["run", "main.pas"], 0);
    assert_eq!(String::from_utf8_lossy(&r.stdout), "\"hi!\"\n");
    assert_eq!(server.take_log(), Vec::<String>::new());

    // Without the lock file, the cache does not give it: the index is asked for again
    fs::remove_file(app.join("puy.lock")).unwrap();
    puy_in(&app, &["run", "main.pas"], 0);
    assert_eq!(server.take_log(), ["/puy/index.json 304"]);

    // `puy sync` always asks; the server answers that it has not changed
    let r = puy_in(&app, &["sync", "--format", "json"], 0);
    assert_eq!(server.take_log(), ["/puy/index.json 304"]);
    assert!(
        String::from_utf8_lossy(&r.stdout).contains("\"warnings\":[]"),
        "{}",
        String::from_utf8_lossy(&r.stdout)
    );

    // The server is gone: the copy in the cache, with a warning
    drop(server);
    let r = puy_in(&app, &["sync"], 0);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert!(
        stderr.starts_with(&format!("warning: cannot fetch `{url}/index.json`: "))
            && stderr.contains("; using the copy in the cache\n"),
        "{stderr}"
    );
    let r = puy_in(&app, &["run", "--offline", "main.pas"], 0);
    assert_eq!(String::from_utf8_lossy(&r.stdout), "\"hi!\"\n");
    // A mirror of the same contents (here a local copy) through `PUY_SOURCE_WEB`: the lock file
    // keeps the URL of `puy.toml`, so `--locked` holds
    let lock = fs::read(app.join("puy.lock")).unwrap();
    let mirror = dir.join("www/puy").to_string_lossy().into_owned();
    let r = run_with_env(
        &app,
        &["sync".to_string(), "--locked".to_string()],
        b"",
        vec![("PUY_SOURCE_WEB".to_string(), mirror)],
    );
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(fs::read(app.join("puy.lock")).unwrap(), lock);
}

/// Runs `git` with `args` in `dir` (as a fixed author), panicking when it fails.
fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Puy Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Puy Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .expect("run git (the Git sources are tested with the git command)");
    assert!(
        out.status.success(),
        "git {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Writes version `version` of the package `@acme/tz` in the repository `repo` and commits it:
/// its unit says the version.
fn commit_tz(repo: &Path, version: &str) -> String {
    fs::create_dir_all(repo.join("src/Acme")).unwrap();
    fs::write(
        repo.join("puy.toml"),
        format!("[package]\nname = \"@acme/tz\"\nversion = \"{version}\"\nedition = \"2027\"\n"),
    )
    .unwrap();
    fs::write(
        repo.join("src/Acme/Tz.pas"),
        format!(
            "unit Acme.Tz;\n\ninterface\n\nfunction Zone: string;\n\nimplementation\n\nfunction Zone: string;\nbegin\n  Result := 'tz {version}';\nend;\n\nend.\n"
        ),
    )
    .unwrap();
    git_in(repo, &["add", "."]);
    git_in(repo, &["commit", "--quiet", "-m", version]);
    git_in(repo, &["rev-parse", "HEAD"])
}

/// A Git dependency (`docs/spec/packages.md` 6.5) from a local repository: a tag, then a
/// branch, whose commit stays in the lock file until `puy lock --upgrade`; `--offline` uses the
/// repository of the cache.
#[test]
fn git_sources() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("git-sources");
    let _ = fs::remove_dir_all(&dir);
    let repo = dir.join("tz");
    fs::create_dir_all(&repo).unwrap();
    git_in(&repo, &["init", "--quiet", "--initial-branch=main"]);
    let first = commit_tz(&repo, "0.3.0");
    git_in(&repo, &["tag", "v0.3.0"]);
    let second = commit_tz(&repo, "0.4.0");
    let path = repo.to_string_lossy().replace('\\', "/");
    let url = if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    };
    let app = dir.join("app");
    write_app(&app, "", "");
    fs::write(app.join("main.pas"), "uses Acme.Tz;\n\nWriteLn(Zone);\n").unwrap();

    // `puy add` writes the tag and fetches it
    let r = puy_in(
        &app,
        &["add", "@acme/tz", "--git", &url, "--tag", "v0.3.0"],
        0,
    );
    assert_eq!(
        String::from_utf8_lossy(&r.stderr),
        format!(
            "fetched @acme/tz 0.3.0\nadded `\"@acme/tz\" = {{ git = \"{url}\", tag = \"v0.3.0\" }}` in `puy.toml`\nresolved 1 package in `puy.lock`\n"
        )
    );
    let r = puy_in(&app, &["run", "main.pas"], 0);
    assert_eq!(String::from_utf8_lossy(&r.stdout), "tz 0.3.0\n");
    assert_eq!(String::from_utf8_lossy(&r.stderr), "");
    let lock = fs::read_to_string(app.join("puy.lock")).unwrap();
    assert!(
        lock.ends_with(&format!(
            "[[package]]\nname = \"@acme/tz\"\nversion = \"0.3.0\"\nsource = \"git+{url}?tag=v0.3.0\"\ncommit = \"{first}\"\n"
        )),
        "{lock}"
    );

    // Another reference is another source: resolved again
    write_app(
        &app,
        "",
        &format!("\"@acme/tz\" = {{ git = \"{url}\", branch = \"main\" }}\n"),
    );
    let r = puy_in(&app, &["run", "main.pas"], 0);
    assert_eq!(String::from_utf8_lossy(&r.stdout), "tz 0.4.0\n");
    let lock = fs::read_to_string(app.join("puy.lock")).unwrap();
    assert!(lock.contains(&format!("commit = \"{second}\"")), "{lock}");

    // A new commit on the branch: the lock file keeps its commit until `--upgrade`
    let third = commit_tz(&repo, "0.5.0");
    let r = puy_in(&app, &["run", "main.pas"], 0);
    assert_eq!(String::from_utf8_lossy(&r.stdout), "tz 0.4.0\n");
    puy_in(&app, &["lock", "--upgrade"], 0);
    let lock = fs::read_to_string(app.join("puy.lock")).unwrap();
    assert!(lock.contains(&format!("commit = \"{third}\"")), "{lock}");
    let r = puy_in(&app, &["run", "--offline", "main.pas"], 0);
    assert_eq!(String::from_utf8_lossy(&r.stdout), "tz 0.5.0\n");

    // A reference the repository does not have
    write_app(
        &app,
        "",
        &format!("\"@acme/tz\" = {{ git = \"{url}\", tag = \"v9\" }}\n"),
    );
    let r = puy_in(&app, &["check", "main.pas"], 1);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert!(
        stderr.starts_with(&format!(
            "error[E2512]: cannot fetch the Git dependency `@acme/tz` from `{url}`: couldn't find remote ref refs/tags/v9\n"
        )),
        "{stderr}"
    );
}

/// Git may be set to refuse a bare repository it is not told of (`safe.bareRepository`): that of
/// the cache is named to it.
#[test]
fn git_sources_with_explicit_bare_repositories() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("git-explicit-bare");
    let _ = fs::remove_dir_all(&dir);
    let repo = dir.join("tz");
    fs::create_dir_all(&repo).unwrap();
    git_in(&repo, &["init", "--quiet", "--initial-branch=main"]);
    let commit = commit_tz(&repo, "0.3.0");
    let path = repo.to_string_lossy().replace('\\', "/");
    let url = format!("file:///{}", path.trim_start_matches('/'));
    let app = dir.join("app");
    let dependency = format!("\"@acme/tz\" = {{ git = \"{url}\", rev = \"{commit}\" }}\n");
    write_app(&app, "", &dependency);
    fs::write(app.join("main.pas"), "uses Acme.Tz;\n\nWriteLn(Zone);\n").unwrap();
    let env = [
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "safe.bareRepository"),
        ("GIT_CONFIG_VALUE_0", "explicit"),
    ];
    let env = env.map(|(name, value)| (name.to_string(), value.to_string()));
    let r = run_with_env(
        &app,
        &["run".to_string(), "main.pas".to_string()],
        b"",
        env.to_vec(),
    );
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(String::from_utf8_lossy(&r.stdout), "tz 0.3.0\n");
}

/// Keep writable executable descriptors out of the test process: a concurrent fork
/// could inherit one until exec and cause ETXTBSY when another test starts the file.
#[cfg(unix)]
fn copy_executable(source: impl AsRef<Path>, destination: &Path) {
    let status = Command::new("cp")
        .arg(source.as_ref())
        .arg(destination)
        .status()
        .expect("run cp");
    assert!(
        status.success(),
        "copy executable to {}",
        destination.display()
    );
}

#[cfg(unix)]
fn write_executable(path: &Path, bytes: &[u8]) {
    use std::os::unix::fs::PermissionsExt;
    let source = path.with_extension("source");
    fs::write(&source, bytes).unwrap();
    copy_executable(&source, path);
    fs::remove_file(source).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Runs a copy of `puy` next to a tool whose description differs only in its target.
#[cfg(unix)]
fn assert_build_rejects_other_target(name: &str, tool: &str, args: &[&str]) {
    use puy_core::diagnostics::json::json_string;

    ensure_runtime();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let cli = dir.join("puy");
    copy_executable(puy(), &cli);
    fs::write(dir.join("app.pas"), "WriteLn('hello');\n").unwrap();

    let tools = Path::new(puy()).parent().unwrap();
    let file = format!("puy-{tool}");
    let path = dir.join(&file);
    if tool == "stub" {
        copy_executable(tools.join("puy-runtime"), &dir.join("puy-runtime"));
    }
    let out = command_output(Command::new(tools.join(&file)).arg("--describe"));
    assert!(out.status.success(), "{out:?}");
    let host = puy_host::runtime_target();
    let other = "native-other-arch";
    let original = String::from_utf8(out.stdout).unwrap();
    let target_field = format!(r#""target":"{host}""#);
    assert!(
        original.contains(&target_field),
        "{file} --describe output has no {target_field} to replace"
    );
    let description = original.replacen(&target_field, &format!(r#""target":"{other}""#), 1);
    write_executable(
        &path,
        format!(
            "#!/bin/sh\ncat <<'JSON'\n{}\nJSON\n",
            description.trim_end()
        )
        .as_bytes(),
    );

    let out = command_output(
        Command::new(cli)
            .args(["--format", "json"])
            .args(args)
            .current_dir(&dir)
            .env("PUY_HOME", dir.join("puy-home"))
            .env("PUY_ALLOW_DEBUG_RUNTIME", "1"),
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    let message = json_string(&format!(
        "the {tool} `{}` is for `{other}`, and this build is for `{host}`",
        path.display()
    ));
    assert!(
        stderr.contains(r#""code":"E2515""#)
            && stderr.contains(&format!(r#""message":{message}"#))
            && stderr.contains(&format!(
                r#""notes":["use the {tool} of the same release and target as `puy`"]"#
            )),
        "{stderr}"
    );
    assert!(!dir.join("app").exists());
}

// `puy build` rejects a runtime of the same release and extensions for another target.
#[cfg(unix)]
#[test]
fn build_rejects_runtime_for_another_target() {
    assert_build_rejects_other_target("build-runtime-target", "runtime", &["build", "./app.pas"]);
}

// `puy build --compress` rejects a stub of the same release for another target.
#[cfg(unix)]
#[test]
fn build_rejects_stub_for_another_target() {
    assert_build_rejects_other_target(
        "build-stub-target",
        "stub",
        &["build", "--compress", "./app.pas"],
    );
}

/// A package for the tests of `puy build` in a directory of its own: `bin/app.pas` writes its
/// arguments and its build information.
#[cfg(target_os = "linux")]
fn build_package(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"app\"\nversion = \"1.2.0\"\nedition = \"2027\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("bin/app.pas"),
        "uses Puy.Runtime;\n\
         var B := TRuntime.BuildInfo;\n\
         WriteLn(B.ProgramName, ' ', B.PackageVersion, ' ', B.Kind = TBuildKind.bkRelease);\n\
         for var I := 1 to ParamCount do WriteLn(ParamStr(I));\n\
         Halt(3);\n",
    )
    .unwrap();
    ensure_runtime();
    dir
}

// `puy build` warns once (W0044) when the runtime it makes executables from is a debug build, as
// `cargo build` without `--release` makes it, unless `PUY_ALLOW_DEBUG_RUNTIME` is set to other
// than empty or `0` (`docs/spec/build.md` 2.5). The runtime of the tests has their profile.
#[cfg(target_os = "linux")]
#[test]
fn debug_runtime_is_warned_about() {
    let dir = build_package("build-debug-runtime");
    for (idx, allow) in ["", "0"].into_iter().enumerate() {
        let r = run_with_env(
            &dir,
            &["build".into()],
            b"",
            vec![("PUY_ALLOW_DEBUG_RUNTIME".into(), allow.into())],
        );
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert_eq!(r.code, 0, "{idx}: {stderr}");
        if cfg!(debug_assertions) {
            assert!(
                stderr.starts_with("warning[W0044]: the runtime `"),
                "{idx}: {stderr}"
            );
            assert!(
                stderr.contains(&format!(
                    "puy-runtime{}` is a debug build (debug-runtime)\n",
                    std::env::consts::EXE_SUFFIX
                )),
                "{idx}: {stderr}"
            );
            assert!(
                stderr.contains("= note: disable with `PUY_ALLOW_DEBUG_RUNTIME=1`\n"),
                "{idx}: {stderr}"
            );
            assert_eq!(stderr.matches("W0044").count(), 1, "{idx}: {stderr}");
        } else {
            assert!(!stderr.contains("W0044"), "{idx}: {stderr}");
        }
        assert!(stderr.contains("built `dist/"), "{idx}: {stderr}");
    }
}

// The executable `puy build` makes runs its program with every argument the program's (even
// the runtime's own `--describe`), and carries a release build's information
// (`docs/spec/build.md` 1.5, 2.1).
#[cfg(target_os = "linux")]
#[test]
fn built_executable_runs_its_program() {
    let dir = build_package("build-runs");
    let r = run(&dir, &["build".into()], b"");
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(
        String::from_utf8_lossy(&r.stderr),
        format!(
            "building release for linux-{0}\nbuilt `dist/linux-{0}/app`\n{1}",
            host_arch(),
            notices_note("")
        )
    );
    let exe = dir.join(format!("dist/linux-{}/app", host_arch()));
    let out = command_output(
        Command::new(&exe)
            .args(["--describe", "run", "-- x"])
            .env_remove("PUY_RUNTIME_INFO"),
    );
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "app 1.2.0 TRUE\n--describe\nrun\n-- x\n"
    );
    assert!(
        out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// The executable `puy build` makes starts itself again with the executable alone
// (`TRuntime.SelfCommand`; `docs/spec/stdlib/Puy.Runtime/README.md` 7): the child runs the same
// program and gets every argument, even the runtime's own `--describe`.
#[cfg(target_os = "linux")]
#[test]
fn built_executable_starts_itself() {
    let dir = build_package("build-self-command");
    fs::write(
        dir.join("bin/app.pas"),
        "uses Puy.OS, Puy.Process, Puy.Runtime;\n\
         if ParamStr(1) = 'child' then\n\
         begin\n\
         \x20 WriteLn('child ', ParamCount, ' ', ParamStr(2));\n\
         \x20 Halt(0);\n\
         end;\n\
         var C := TRuntime.SelfCommand;\n\
         WriteLn(Length(C), ' ', C[0] = GetExecutablePath);\n\
         Write(TCommand.CreateSelf.Args(['child', '--describe']).Output.StdoutText);\n",
    )
    .unwrap();
    let r = run(&dir, &["build".into()], b"");
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    let exe = dir.join(format!("dist/linux-{}/app", host_arch()));
    let out = command_output(Command::new(&exe).env_remove("PUY_RUNTIME_INFO"));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "1 TRUE\nchild 2 --describe\n"
    );
    assert!(
        out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0));
}

// The same input builds the same bytes, the runtime with the `.puyc` attached after it
// (`docs/spec/build.md` 2.5, 2.8).
#[cfg(target_os = "linux")]
#[test]
fn build_is_reproducible() {
    let dir = build_package("build-reproducible");
    let build = |output: &str, debug: bool| {
        let mut args: Vec<String> = vec!["build".into(), "app".into(), "-o".into(), output.into()];
        if debug {
            args.push("--debug".into());
        }
        let r = run(&dir, &args, b"");
        assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
        fs::read(dir.join(output)).unwrap()
    };
    let first = build("one", false);
    assert_eq!(first, build("two", false));
    assert_ne!(first, build("three", true), "a debug build differs");
    let runtime = fs::read(Path::new(puy()).parent().unwrap().join("puy-runtime")).unwrap();
    assert_eq!(&first[..runtime.len()], &runtime[..]);
    assert_eq!(&first[first.len() - 32..first.len() - 24], b"PUYPAYLD");
    let start = runtime.len().next_multiple_of(8);
    assert_eq!(&first[start..start + 4], b"PUYC");
}

// The executable reads the files `resources` named from itself, not from the disk (they are
// removed before it runs), and the handler of static files on them answers with the SHA-256 as a
// strong entity tag, serves the index file for a missing path with ServeIndexForMissing, and gives
// OnMissing the embedded file system (`docs/spec/build.md` 5.2, 5.4).
#[cfg(target_os = "linux")]
#[test]
fn built_executable_reads_its_resources() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build-resources");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::create_dir_all(dir.join("static")).unwrap();
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"@acme/app\"\nedition = \"2027\"\nresources = [\"static/*\"]\n",
    )
    .unwrap();
    fs::write(dir.join("static/hello.txt"), "hello").unwrap();
    fs::write(dir.join("static/index.html"), "<p>app</p>").unwrap();
    fs::write(
        dir.join("bin/app.pas"),
        r#"program App;
uses System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer, Puy.Resources;
type
  TDuplex = class(TStream)
  public
    Input, Output: TBytesStream;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;
function TDuplex.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('no seeking');
end;
function TDuplex.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Input.Read(Buffer, Offset, Count);
end;
function TDuplex.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Output.Write(Buffer, Offset, Count);
end;
procedure Serve(const Handler: THttpHandler; const Target, Fields: string);
begin
  var D := TDuplex.Create;
  D.Input := TBytesStream.Create(TEncoding.UTF8.GetBytes('GET ' + Target + ' HTTP/1.1'#13#10'Host: h'#13#10 + Fields + 'Connection: close'#13#10#13#10));
  D.Output := TBytesStream.Create;
  THttpServer.Create(Handler).ServeConnection(D, TIPEndPoint.Parse('192.0.2.7:1'));
  var Text := TEncoding.UTF8.GetString(D.Output.Bytes, 0, D.Output.Size);
  for var Line in Text.Split([#13#10]) do
    if Line.StartsWith('HTTP/') or Line.StartsWith('ETag') or Line.StartsWith('Last-Modified') or Line.StartsWith('Content-Range') then
      WriteLn(Line);
  WriteLn(Copy(Text, Pos(#13#10#13#10, Text) + 4, Length(Text)));
end;
procedure Get(const Fields: string);
begin
  Serve(THttpFileHandler.Create(TResources.FileSystem, 'static'), '/hello.txt', Fields);
end;
function Hook(const Missing: THttpFileMissing): THttpServerResponse;
begin
  if Missing.Kind = THttpFileMissingKind.mkNotFound then
    Exit(THttpServerResponse.Text('missing ' + Missing.Path, THttpStatus.NotFound));
  var Names := '';
  for var Entry in Missing.FileSystem.ListDirectory(IncludeTrailingPathDelimiter(Missing.Root) + Missing.Path) do
    Names := Names + ' ' + Entry.Name;
  Result := THttpServerResponse.Text('listing' + Names);
end;
begin
  WriteLn(TResources.ReadAllText('static/hello.txt'), ' ', TResources.ReadAllText('@acme/app/static/hello.txt'));
  Get('');
  Get('If-None-Match: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"'#13#10);
  Get('Range: bytes=1-2'#13#10'If-Range: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"'#13#10);
  Get('Range: bytes=1-2'#13#10'If-Range: "other"'#13#10);
  var Options := THttpFileHandlerOptions.Default;
  Options.ServeIndexForMissing := True;
  Serve(THttpFileHandler.Create(TResources.FileSystem, 'static', Options), '/users/42', '');
  Serve(THttpFileHandler.Create(TResources.FileSystem, 'static', Options), '/missing.js', '');
  Options := THttpFileHandlerOptions.Default;
  Options.IndexFile := '';
  Options.OnMissing := Hook;
  Serve(THttpFileHandler.Create(TResources.FileSystem, 'static', Options), '/', '');
  Serve(THttpFileHandler.Create(TResources.FileSystem, 'static', Options), '/users/42', '');
end.
"#,
    )
    .unwrap();
    ensure_runtime();
    let r = run(&dir, &["build".into()], b"");
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    fs::remove_dir_all(dir.join("static")).unwrap();
    let exe = dir.join(format!("dist/linux-{}/app", host_arch()));
    let out = command_output(Command::new(&exe).env_remove("PUY_RUNTIME_INFO"));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "hello hello\n\
         HTTP/1.1 200 OK\n\
         ETag: \"2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824\"\n\
         hello\n\
         HTTP/1.1 304 Not Modified\n\
         ETag: \"2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824\"\n\
         \n\
         HTTP/1.1 206 Partial Content\n\
         Content-Range: bytes 1-2/5\n\
         ETag: \"2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824\"\n\
         el\n\
         HTTP/1.1 200 OK\n\
         ETag: \"2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824\"\n\
         hello\n\
         HTTP/1.1 200 OK\n\
         ETag: \"fa6746f825ab14d41abb4df2cbb6b8077199dae27059bf9d74d4b8181b320a84\"\n\
         <p>app</p>\n\
         HTTP/1.1 404 Not Found\n\
         Not Found\n\
         HTTP/1.1 200 OK\n\
         listing hello.txt index.html\n\
         HTTP/1.1 404 Not Found\n\
         missing users/42\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0));
}

// A file `resources-gzip` names is kept only as gzip when that makes it small enough: the
// build reports it, `TResources` reads its contents, the file system's handles seek in them, and
// the handler of static files sends its gzip bytes to a request that accepts gzip (ranges in
// them) and decompresses it for the others, with `Vary`; a file that does not shrink enough is
// kept as it is (`docs/spec/build.md` 5.5).
#[cfg(target_os = "linux")]
#[test]
fn built_executable_serves_gzip_resources() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build-resources-gzip");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::create_dir_all(dir.join("site")).unwrap();
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"@acme/site\"\nedition = \"2027\"\nresources = [\"site/**\"]\n\
         resources-gzip = [\"**/*.js\", \"**/*.bin\"]\n",
    )
    .unwrap();
    // 4480 bytes that shrink well, 3000 bytes that do not, and a file not named
    fs::write(
        dir.join("site/app.js"),
        "console.log(\"hello, gzip\");\n".repeat(160),
    )
    .unwrap();
    let mut seed = 12345u32;
    let noise: Vec<u8> = (0..3000)
        .map(|_| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as u8
        })
        .collect();
    fs::write(dir.join("site/logo.bin"), noise).unwrap();
    fs::write(dir.join("site/plain.txt"), "plain").unwrap();
    fs::write(
        dir.join("bin/app.pas"),
        r#"program App;
uses System.SysUtils, System.Classes, System.ZLib, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer, Puy.Resources;
type
  TDuplex = class(TStream)
  public
    Input, Output: TBytesStream;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;
function TDuplex.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('no seeking');
end;
function TDuplex.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Input.Read(Buffer, Offset, Count);
end;
function TDuplex.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Output.Write(Buffer, Offset, Count);
end;
var
  Contents: TBytes;
  Entry: TResourceEntry;
function Same(const A, B: TBytes): Boolean;
begin
  Result := Length(A) = Length(B);
  if Result then
    for var I := 0 to High(A) do
      if A[I] <> B[I] then
        Exit(False);
end;
function Hex(const B: TBytes): string;
begin
  Result := '';
  for var I := 0 to High(B) do
    Result := Result + IntToHex(B[I], 2);
end;
procedure Get(const Target, Fields: string);
begin
  var D := TDuplex.Create;
  D.Input := TBytesStream.Create(TEncoding.UTF8.GetBytes('GET ' + Target + ' HTTP/1.1'#13#10'Host: h'#13#10 + Fields + 'Connection: close'#13#10#13#10));
  D.Output := TBytesStream.Create;
  THttpServer.Create(THttpFileHandler.Create(TResources.FileSystem, 'site')).ServeConnection(D, TIPEndPoint.Parse('192.0.2.7:1'));
  var Raw := D.Output.Bytes;
  var Size := Integer(D.Output.Size);
  var Ends := 0;
  while (Ends + 3 < Size) and not ((Raw[Ends] = 13) and (Raw[Ends + 1] = 10) and (Raw[Ends + 2] = 13) and (Raw[Ends + 3] = 10)) do
    Inc(Ends);
  var Body: TBytes;
  SetLength(Body, Size - Ends - 4);
  for var I := 0 to High(Body) do
    Body[I] := Raw[Ends + 4 + I];
  var Gzip := False;
  for var Line in TEncoding.UTF8.GetString(Raw, 0, Ends).Split([#13#10]) do
    if Line.StartsWith('Content-Range') then
      WriteLn(Line.Replace('/' + IntToStr(Entry.StoredSize), '/stored'))
    else if Line.StartsWith('HTTP/') or Line.StartsWith('Content-Encoding') or Line.StartsWith('Vary') then
    begin
      WriteLn(Line);
      Gzip := Gzip or (Line = 'Content-Encoding: gzip');
    end
    else if Line = 'Content-Length: ' + IntToStr(Entry.StoredSize) then
      WriteLn('Content-Length: stored')
    else if Line.StartsWith('Content-Length') then
      WriteLn(Line)
    else if Line = 'ETag: "' + Entry.StoredDigest + '"' then
      WriteLn('ETag: stored')
    else if Line = 'ETag: "' + Entry.Digest + '"' then
      WriteLn('ETag: contents')
    else if Line.StartsWith('ETag: "') then
      WriteLn('ETag: another strong tag');
  if Gzip and (Length(Body) = Entry.StoredSize) then
  begin
    var Plain := TMemoryStream.Create;
    var Source := TZDecompressionStream.Create(TBytesStream.Create(Body), 31);
    var Buffer: TBytes;
    SetLength(Buffer, 1000);
    repeat
      var N := Source.Read(Buffer, 0, 1000);
      if N = 0 then
        Break;
      Plain.WriteBuffer(Buffer, N);
    until False;
    if Same(Plain.ToBytes, Contents) then
      WriteLn('body: gzip of the contents')
    else
      WriteLn('body: other gzip');
  end
  else if Same(Body, Contents) then
    WriteLn('body: the contents')
  else if Length(Body) <= 8 then
    WriteLn('body: ', Hex(Body))
  else
    WriteLn('body: ', Length(Body), ' bytes');
end;
begin
  Contents := TResources.ReadAllBytes('site/app.js');
  WriteLn(Length(Contents), ' ', Copy(TResources.ReadAllText('site/app.js'), 1, 27));
  for var E in TResources.Catalog('site') do
    WriteLn(E.Name, ' ', E.Size, ' ', Ord(E.Encoding), ' ', E.StoredSize < E.Size, ' ', Length(E.Digest), ' ', E.Digest = E.StoredDigest);
  Entry := TResourceFileSystem(TResources.FileSystem as TObject).Entry('site/app.js');
  var H := TResources.FileSystem.OpenFile('site/app.js', TFileOpenMode.omRead);
  WriteLn(H.GetSize, ' ', H.Seek(-6, TFileSeekOrigin.fsoEnd));
  WriteLn(TEncoding.UTF8.GetString(H.Read(100)), '|', H.Seek(0, TFileSeekOrigin.fsoBeginning));
  WriteLn(TEncoding.UTF8.GetString(H.Read(7)), ' ', Length(H.Read(10000)));
  var S := TResourceFileSystem(TResources.FileSystem as TObject).OpenStored('site/app.js');
  WriteLn(S.GetSize = Entry.StoredSize, ' ', Hex(S.Read(2)));
  Get('/app.js', 'Accept-Encoding: br, gzip'#13#10);
  Get('/app.js', 'Accept-Encoding: gzip'#13#10'Range: bytes=0-1'#13#10);
  Get('/app.js', '');
  Get('/app.js', 'Range: bytes=4470-'#13#10);
  Get('/app.js', 'Accept-Encoding: gzip;q=0, *'#13#10);
  Get('/app.js', 'Accept-Encoding: *'#13#10);
  Get('/app.js', 'Accept-Encoding: br, *;q=0.000'#13#10);
  Get('/app.js', 'Accept-Encoding: gzip'#13#10'If-None-Match: "' + Entry.StoredDigest + '"'#13#10);
  Get('/app.js', 'Accept-Encoding: gzip'#13#10'If-None-Match: "' + Entry.Digest + '"'#13#10);
  Get('/app.js', 'Accept-Encoding: gzip'#13#10'Range: bytes=99999-'#13#10);
  Get('/app.js', 'Range: bytes=99999-'#13#10);
  Get('/logo.bin', 'Accept-Encoding: gzip'#13#10'Range: bytes=0-1'#13#10);
  Get('/plain.txt', 'Accept-Encoding: gzip'#13#10);
end.
"#,
    )
    .unwrap();
    ensure_runtime();
    let r = run(&dir, &["build".into()], b"");
    let report = String::from_utf8_lossy(&r.stderr).to_string();
    assert_eq!(r.code, 0, "{report}");
    assert!(
        report.contains("  resources: 3 files, 7485 bytes (stored: "),
        "{report}"
    );
    assert!(
        report.contains("\n    gzip site/app.js: 4480 -> "),
        "{report}"
    );
    assert!(
        report.contains("\n    not gzipped site/logo.bin: 3000 -> "),
        "{report}"
    );
    assert!(!report.contains("plain.txt"), "{report}");
    let json = run(
        &dir,
        &[
            "build".into(),
            "--format".into(),
            "json".into(),
            "-o".into(),
            "again".into(),
        ],
        b"",
    );
    assert_eq!(json.code, 0, "{}", String::from_utf8_lossy(&json.stderr));
    let json = String::from_utf8_lossy(&json.stdout).to_string();
    assert!(
        json.contains(r#""name":"site/app.js","size":4480,"sha256":""#)
            && json.contains(r#""gzip":{"size":"#),
        "{json}"
    );
    assert!(
        json.contains(r#""name":"site/logo.bin","size":3000,"#)
            && json.contains(r#""gzip":null,"gzip_skipped":true"#)
            && json.contains(r#""gzip":null,"gzip_skipped":false"#),
        "{json}"
    );
    fs::remove_dir_all(dir.join("site")).unwrap();
    let exe = dir.join(format!("dist/linux-{}/app", host_arch()));
    let out = command_output(Command::new(&exe).env_remove("PUY_RUNTIME_INFO"));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "4480 console.log(\"hello, gzip\");\n\
         site/app.js 4480 1 TRUE 64 FALSE\n\
         site/logo.bin 3000 0 FALSE 64 TRUE\n\
         site/plain.txt 5 0 FALSE 64 TRUE\n\
         4480 4474\n\
         ip\");\n\
         |0\n\
         console 4473\n\
         TRUE 1F8B\n\
         HTTP/1.1 200 OK\n\
         Content-Encoding: gzip\n\
         Vary: Accept-Encoding\n\
         ETag: stored\n\
         Content-Length: stored\n\
         body: gzip of the contents\n\
         HTTP/1.1 206 Partial Content\n\
         Content-Range: bytes 0-1/stored\n\
         Content-Encoding: gzip\n\
         Vary: Accept-Encoding\n\
         ETag: stored\n\
         Content-Length: 2\n\
         body: 1F8B\n\
         HTTP/1.1 200 OK\n\
         Vary: Accept-Encoding\n\
         ETag: contents\n\
         Content-Length: 4480\n\
         body: the contents\n\
         HTTP/1.1 206 Partial Content\n\
         Content-Range: bytes 4470-4479/4480\n\
         Vary: Accept-Encoding\n\
         ETag: contents\n\
         Content-Length: 10\n\
         body: 10 bytes\n\
         HTTP/1.1 200 OK\n\
         Vary: Accept-Encoding\n\
         ETag: contents\n\
         Content-Length: 4480\n\
         body: the contents\n\
         HTTP/1.1 200 OK\n\
         Content-Encoding: gzip\n\
         Vary: Accept-Encoding\n\
         ETag: stored\n\
         Content-Length: stored\n\
         body: gzip of the contents\n\
         HTTP/1.1 200 OK\n\
         Vary: Accept-Encoding\n\
         ETag: contents\n\
         Content-Length: 4480\n\
         body: the contents\n\
         HTTP/1.1 304 Not Modified\n\
         Vary: Accept-Encoding\n\
         ETag: stored\n\
         Content-Length: stored\n\
         body: \n\
         HTTP/1.1 200 OK\n\
         Content-Encoding: gzip\n\
         Vary: Accept-Encoding\n\
         ETag: stored\n\
         Content-Length: stored\n\
         body: gzip of the contents\n\
         HTTP/1.1 416 Range Not Satisfiable\n\
         Content-Range: bytes */stored\n\
         Vary: Accept-Encoding\n\
         Content-Length: 21\n\
         body: 21 bytes\n\
         HTTP/1.1 416 Range Not Satisfiable\n\
         Content-Range: bytes */4480\n\
         Vary: Accept-Encoding\n\
         Content-Length: 21\n\
         body: 21 bytes\n\
         HTTP/1.1 206 Partial Content\n\
         Content-Range: bytes 0-1/3000\n\
         ETag: another strong tag\n\
         Content-Length: 2\n\
         body: DC04\n\
         HTTP/1.1 200 OK\n\
         ETag: another strong tag\n\
         Content-Length: 5\n\
         body: 706C61696E\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0));
}

// The executable reads the files of a path dependency from itself, with the application's file
// of `overrides/` in place of the one it replaces, after the dependency, its files and
// `overrides/` are removed from the disk (`docs/spec/packages.md` 10.2, 10.3).
#[cfg(target_os = "linux")]
#[test]
fn built_executable_reads_dependency_resources() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build-dependency-resources");
    let _ = fs::remove_dir_all(&dir);
    for sub in [
        "app/bin",
        "app/overrides/@acme/ui/templates",
        "ui/src/Acme",
        "ui/templates",
    ] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    fs::write(
        dir.join("app/puy.toml"),
        "[package]\nname = \"@acme/app\"\nedition = \"2027\"\n\n[dependencies]\n\"@acme/ui\" = { path = \"../ui\" }\n",
    )
    .unwrap();
    fs::write(
        dir.join("ui/puy.toml"),
        "[package]\nname = \"@acme/ui\"\nversion = \"0.1.0\"\nedition = \"2027\"\nresources = [\"templates/*\"]\n",
    )
    .unwrap();
    fs::write(dir.join("ui/templates/page.html"), "library page").unwrap();
    fs::write(dir.join("ui/templates/footer.html"), "library footer").unwrap();
    fs::write(
        dir.join("app/overrides/@acme/ui/templates/page.html"),
        "application page",
    )
    .unwrap();
    fs::write(
        dir.join("ui/src/Acme/Ui.pas"),
        "unit Acme.Ui;\ninterface\nfunction Render: string;\nimplementation\nuses Puy.Resources;\nfunction Render: string;\nbegin\n  Result := TResources.ReadAllText('templates/page.html') + ' ' + TResources.ReadAllText('templates/footer.html');\nend;\nend.\n",
    )
    .unwrap();
    fs::write(
        dir.join("app/bin/app.pas"),
        "program App;\nuses Puy.Resources, Acme.Ui;\nbegin\n  WriteLn(Render);\n  WriteLn(TResources.ReadAllText('@acme/ui/templates/page.html'));\n  WriteLn(Length(TResources.List('@acme/ui')));\nend.\n",
    )
    .unwrap();
    ensure_runtime();
    let r = run(&dir.join("app"), &["build".into()], b"");
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    fs::remove_dir_all(dir.join("ui")).unwrap();
    fs::remove_dir_all(dir.join("app/overrides")).unwrap();
    let exe = dir.join(format!("app/dist/linux-{}/app", host_arch()));
    let out = command_output(Command::new(&exe).env_remove("PUY_RUNTIME_INFO"));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "application page library footer\napplication page\n2\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0));
}

// A built executable registers the translations of `[translations]` it embeds, the program's and
// a dependency package's, without the folders on the disk (docs/spec/packages.md 10.4).
#[cfg(target_os = "linux")]
#[test]
fn built_executable_reads_embedded_translations() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build-translations");
    let _ = fs::remove_dir_all(&dir);
    for sub in ["app/bin", "app/locales", "ui/src/Acme", "ui/po"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    fs::write(
        dir.join("app/puy.toml"),
        "[package]\nname = \"@acme/app\"\nedition = \"2027\"\n\n[dependencies]\n\"@acme/ui\" = { path = \"../ui\" }\n\n[translations]\n",
    )
    .unwrap();
    fs::write(
        dir.join("ui/puy.toml"),
        "[package]\nname = \"@acme/ui\"\nversion = \"0.1.0\"\nedition = \"2027\"\n\n[translations]\ndir = \"po\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("ui/src/Acme/Ui.pas"),
        "unit Acme.Ui;\ninterface\nresourcestring\n  SOk = 'OK';\nimplementation\nend.\n",
    )
    .unwrap();
    fs::write(
        dir.join("ui/po/ja.po"),
        "msgctxt \"Acme.Ui.SOk\"\nmsgid \"OK\"\nmsgstr \"了解\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("app/locales/ja.po"),
        "msgctxt \"App.SHello\"\nmsgid \"Hello\"\nmsgstr \"こんにちは\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("app/bin/app.pas"),
        "program App;\nuses Puy.Translations, Acme.Ui;\nresourcestring\n  SHello = 'Hello';\nbegin\n  TTranslations.DefaultLanguage := 'ja';\n  WriteLn(SHello, ' ', SOk);\nend.\n",
    )
    .unwrap();
    ensure_runtime();
    let r = run(&dir.join("app"), &["build".into()], b"");
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    fs::remove_dir_all(dir.join("ui")).unwrap();
    fs::remove_dir_all(dir.join("app/locales")).unwrap();
    let exe = dir.join(format!("app/dist/linux-{}/app", host_arch()));
    let out = command_output(Command::new(&exe).env_remove("PUY_RUNTIME_INFO"));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "こんにちは 了解\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0));
}

/// The name of this computer's CPU in a target name (`docs/spec/build.md` 2.4).
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn host_arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        _ => "x64",
    }
}

// The macOS executable `puy build` makes runs its program from the section `__PUY,__payload`
// (grown past its reserved page by a large embedded file, so that `__LINKEDIT` moves), with every
// argument the program's, and carries an ad-hoc signature that `codesign` accepts. The keys of
// `[executable]` for Windows are skipped without a warning (`docs/spec/build.md` 2.6, 4).
#[cfg(target_os = "macos")]
#[test]
fn macos_executable_runs_and_is_signed() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build-macos");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"app\"\nversion = \"1.2.3\"\nedition = \"2027\"\n\
         resources = [\"data/*\"]\n\n[executable]\nicon = \"assets/missing.png\"\n\
         company = \"Acme\"\ndpi-aware = false\n",
    )
    .unwrap();
    fs::write(dir.join("data/big.txt"), "x".repeat(100_000)).unwrap();
    fs::write(
        dir.join("bin/app.pas"),
        "uses Puy.Runtime, Puy.Resources;\n\
         WriteLn(TRuntime.BuildInfo.ProgramName, ' ', Length(TResources.ReadAllText('data/big.txt')));\n\
         for var I := 1 to ParamCount do WriteLn(ParamStr(I));\n\
         Halt(3);\n",
    )
    .unwrap();
    ensure_runtime();
    let r = run(
        &dir,
        &["build".into(), "--icon".into(), "none.ico".into()],
        b"",
    );
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    let target = format!("macos-{}", host_arch());
    let shown = format!("dist/{target}/app");
    assert_eq!(
        String::from_utf8_lossy(&r.stderr),
        format!(
            "building release for {target}\nbuilt `{shown}`\n  \
             executable keys not used for {target}: icon, dpi-aware, company\n  \
             resources: 1 files, 100000 bytes\n"
        ) + &notices_note("")
    );
    fs::remove_dir_all(dir.join("data")).unwrap();
    let exe = dir.join(&shown);
    let out = command_output(
        Command::new(&exe)
            .args(["--describe", "x y"])
            .env_remove("PUY_RUNTIME_INFO"),
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "app 100000\n--describe\nx y\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(3));
    let verify = Command::new("codesign")
        .args(["--verify", "--strict", "--verbose=2"])
        .arg(&exe)
        .output()
        .expect("run codesign");
    assert!(
        verify.status.success(),
        "{}",
        String::from_utf8_lossy(&verify.stderr)
    );
    let display = Command::new("codesign")
        .args(["--display", "--verbose=2"])
        .arg(&exe)
        .output()
        .expect("run codesign");
    let text = String::from_utf8_lossy(&display.stderr);
    assert!(
        text.contains("Identifier=app\n") && text.contains("Signature=adhoc\n"),
        "{text}"
    );
}

/// Runs the compressed executable `exe` with the arguments `--describe` and `x y`, with the cache
/// of unpacked runtimes in `cache_home` (`docs/spec/build.md` 7.4), and checks what its program
/// writes and its exit code.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn run_compressed(exe: &Path, cache_home: &Path) {
    let mut command = Command::new(exe);
    command
        .args(["--describe", "x y"])
        .env_remove("PUY_RUNTIME_INFO")
        .env("XDG_CACHE_HOME", cache_home)
        .env("LOCALAPPDATA", cache_home);
    if cfg!(target_os = "macos") {
        command.env("HOME", cache_home);
    }
    let out = command_output(&mut command);
    let name = exe.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        format!("app 100000\n{name}\nTRUE\n--describe\nx y\n"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(3));
}

/// Builds the package of the tests of `puy build --compress` in `dir` and returns the
/// executable: `bin/app.pas` writes its name, the length of an embedded file, the name of
/// `GetExecutablePath`, whether `PUY_PAYLOAD_FROM` is gone and its arguments; the embedded files
/// are removed after the build.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn build_compressed(dir: &Path) -> PathBuf {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"app\"\nversion = \"1.2.3\"\nedition = \"2027\"\n\
         resources = [\"data/*\"]\n",
    )
    .unwrap();
    fs::write(dir.join("data/big.txt"), "x".repeat(100_000)).unwrap();
    fs::write(
        dir.join("bin/app.pas"),
        "uses Puy.Runtime, Puy.Resources, Puy.OS, System.SysUtils;\n\
         WriteLn(TRuntime.BuildInfo.ProgramName, ' ', Length(TResources.ReadAllText('data/big.txt')));\n\
         WriteLn(ExtractFileName(GetExecutablePath));\n\
         WriteLn(GetEnvironmentVariable('PUY_PAYLOAD_FROM') = '');\n\
         for var I := 1 to ParamCount do WriteLn(ParamStr(I));\n\
         Halt(3);\n",
    )
    .unwrap();
    ensure_runtime();
    let r = run(dir, &["build".into(), "--compress".into()], b"");
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    let os = match std::env::consts::OS {
        "macos" => "macos",
        "windows" => "windows",
        _ => "linux",
    };
    let target = format!("{os}-{}", host_arch());
    let shown = format!("dist/{target}/app{}", std::env::consts::EXE_SUFFIX);
    assert_eq!(
        String::from_utf8_lossy(&r.stderr),
        format!(
            "building release for {target} (compressed)\nbuilt `{shown}`\n  \
             resources: 1 files, 100000 bytes\n"
        ) + &notices_note("")
    );
    fs::remove_dir_all(dir.join("data")).unwrap();
    let exe = dir.join(&shown);
    let runtime = Path::new(puy())
        .parent()
        .unwrap()
        .join(format!("puy-runtime{}", std::env::consts::EXE_SUFFIX));
    assert!(
        fs::metadata(&exe).unwrap().len() < fs::metadata(&runtime).unwrap().len(),
        "the compressed executable is smaller than the runtime"
    );
    exe
}

// The executable `puy build --compress` makes unpacks its runtime into memory and runs its
// program, which reads its embedded files from the compressed executable, gets every argument
// and `ParamStr(0)` as given, and sees the compressed executable as `GetExecutablePath`; a
// broken compressed runtime is F0004 (`docs/spec/build.md` 7).
#[cfg(target_os = "linux")]
#[test]
fn compressed_executable_runs_from_memory() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build-compressed");
    let exe = build_compressed(&dir);
    let cache = dir.join("cache");
    run_compressed(&exe, &cache);
    assert!(
        !cache.exists(),
        "the runtime runs from memory, not the cache"
    );

    // A byte of the compressed runtime changed: the bundle is at the offset of the footer, and
    // the compressed runtime at the offset its header gives
    let mut bytes = fs::read(&exe).unwrap();
    let word = |b: &[u8], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap()) as usize;
    let bundle = word(&bytes, bytes.len() - 24);
    let packed = bundle + word(&bytes, bundle + 56);
    bytes[packed + 1000] ^= 0xFF;
    let broken = dir.join("broken");
    write_executable(&broken, &bytes);
    let out = command_output(&mut Command::new(&broken));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!(
            "fatal[F0004]: cannot read the program attached to `{}`: the compressed runtime is broken\n",
            broken.display()
        )
    );
    assert_eq!(out.status.code(), Some(101));
}

// Where the runtime cannot run from memory and the cache cannot be used either, the compressed
// executable says why it used the cache and how to get past it: a folder that can be written or
// whose programs can run, or an executable built without `--compress` (`docs/spec/build.md`
// 7.3). Four open files are too few for the file in memory (the standard ones and the stub's
// own file take them), and a limit of 512 bytes on the size of a file cuts it short.
#[cfg(target_os = "linux")]
#[test]
fn compressed_executable_without_memory_or_cache_explains() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build-compressed-no-cache");
    let exe = build_compressed(&dir);
    let file = dir.join("not-a-folder");
    fs::write(&file, b"").unwrap();
    let start = |limit: &str, cache: Option<&Path>| {
        let mut command = Command::new("sh");
        command
            .args(["-c", &format!("trap '' XFSZ; {limit} && exec \"$0\"")])
            .arg(&exe)
            .env_remove("HOME")
            .env_remove("XDG_CACHE_HOME");
        if let Some(cache) = cache {
            command.env("XDG_CACHE_HOME", cache);
        }
        let out = command_output(&mut command);
        assert_eq!(out.status.code(), Some(101));
        assert!(out.stdout.is_empty());
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let notes = "  = note: the runtime cannot run from memory here (Too many open files (os error 24)), \
                 so it is unpacked into a folder\n  \
                 = note: set `XDG_CACHE_HOME` to a writable folder, or build the executable \
                 without `--compress`\n";
    assert_eq!(
        start("ulimit -n 4", Some(&file)),
        format!(
            "fatal[F0008]: cannot start the compressed executable `{}`: cannot write `{}`: \
             Not a directory (os error 20)\n{notes}",
            exe.display(),
            file.join("puy").join("unpacked").display()
        )
    );
    assert_eq!(
        start("ulimit -n 4", None),
        format!(
            "fatal[F0008]: cannot start the compressed executable `{}`: there is no folder to \
             unpack the runtime into (`HOME` is not set)\n{notes}",
            exe.display()
        )
    );

    // The runtime already in the cache, under the name of its SHA-256 (from the header of the
    // bundle at the offset of the footer), but not allowed to run
    let bytes = fs::read(&exe).unwrap();
    let word = |b: &[u8], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap()) as usize;
    let bundle = word(&bytes, bytes.len() - 24);
    let name: String = bytes[bundle + 24..bundle + 56]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let cache = dir.join("cache");
    let unpacked = cache.join("puy").join("unpacked");
    fs::create_dir_all(&unpacked).unwrap();
    let runtime = Path::new(puy()).parent().unwrap().join("puy-runtime");
    let cached = unpacked.join(&name);
    fs::copy(&runtime, &cached).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&cached, fs::Permissions::from_mode(0o644)).unwrap();
    }
    assert_eq!(
        start("ulimit -f 1", Some(&cache)),
        format!(
            "fatal[F0008]: cannot start the compressed executable `{}`: cannot run `{}`: \
             permission denied\n  \
             = note: the runtime cannot run from memory here (File too large (os error 27)), so \
             it is unpacked into a folder\n  \
             = note: set `XDG_CACHE_HOME` to a folder where programs can run, or build the \
             executable without `--compress`\n",
            exe.display(),
            cached.display()
        )
    );
}

// On macOS and Windows the executable `puy build --compress` makes unpacks its runtime once into
// the cache, under the name of its SHA-256, runs it from there, and unpacks it again when the
// file in the cache has changed (`docs/spec/build.md` 7.4).
#[cfg(any(target_os = "macos", windows))]
#[test]
fn compressed_executable_runs_from_the_cache() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build-compressed");
    let exe = build_compressed(&dir);
    let home = dir.join("cache");
    run_compressed(&exe, &home);
    let unpacked = if cfg!(windows) {
        home.join("puy").join("unpacked")
    } else {
        home.join("Library/Caches/puy/unpacked")
    };
    let files: Vec<PathBuf> = fs::read_dir(&unpacked)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let name = files[0].file_name().unwrap().to_string_lossy().into_owned();
    let stem = name.strip_suffix(std::env::consts::EXE_SUFFIX).unwrap();
    assert!(
        stem.len() == 64 && stem.bytes().all(|b| b.is_ascii_hexdigit()),
        "{name}"
    );
    let first = fs::read(&files[0]).unwrap();

    // Changed in place, with its length kept: unpacked again
    let mut changed = first.clone();
    let at = changed.len() / 2;
    changed[at] ^= 0xFF;
    fs::write(&files[0], &changed).unwrap();
    run_compressed(&exe, &home);
    assert!(fs::read(&files[0]).unwrap() == first, "unpacked again");
}

/// The bytes of a PNG of `width`×`height` pixels of one color, made with the stored (not
/// compressed) blocks of zlib so that the test needs no compressor.
#[cfg(windows)]
fn png(width: u32, height: u32) -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for b in bytes {
            crc ^= u32::from(*b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    // Each row: the filter `None`, then the pixels
    let row: Vec<u8> = std::iter::once(0)
        .chain((0..width).flat_map(|_| [0x20, 0x80, 0xE0, 0xFF]))
        .collect();
    let raw = row.repeat(height as usize);
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for x in &raw {
        a = (a + u32::from(*x)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

// The Windows executable `puy build` makes runs its program from the section `.puy`, with every
// argument the program's, and carries the version information Windows reads from
// `[package]` and `[executable]` (`docs/spec/build.md` 3).
#[cfg(windows)]
#[test]
fn windows_executable_runs_and_has_its_version() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build-windows");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"app\"\nversion = \"1.2.3-beta.1\"\nedition = \"2027\"\n\
         description = \"An app\"\n\n[executable]\nicon = \"assets/common.ico\"\n\
         company = \"Acme\"\ncopyright = \"(c) Acme\"\n\n\
         [executable.app]\nicon = \"assets/program.ico\"\ndpi-aware = false\n",
    )
    .unwrap();
    fs::write(dir.join("assets/app.png"), png(256, 256)).unwrap();
    fs::write(
        dir.join("bin/app.pas"),
        "uses Puy.Runtime;\n\
         WriteLn(TRuntime.BuildInfo.ProgramName);\n\
         for var I := 1 to ParamCount do WriteLn(ParamStr(I));\n\
         Halt(3);\n",
    )
    .unwrap();
    ensure_runtime();
    let r = run(
        &dir,
        &["build".into(), "--icon".into(), "assets/app.png".into()],
        b"",
    );
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    let target = format!("windows-{}", host_arch());
    let shown = format!("dist/{target}/app.exe");
    assert_eq!(
        String::from_utf8_lossy(&r.stderr),
        format!(
            "building release for {target}\nbuilt `{shown}`\n  \
             icon = \"assets/app.png\" (--icon)\n  \
             dpi-aware = false (puy.toml [executable.app])\n  \
             company = \"Acme\" (puy.toml [executable])\n  \
             copyright = \"(c) Acme\" (puy.toml [executable])\n"
        ) + &notices_note("")
    );
    let exe = dir.join(&shown);
    let out = command_output(
        Command::new(&exe)
            .args(["--describe", "x y"])
            .env_remove("PUY_RUNTIME_INFO"),
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "app\n--describe\nx y\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(3));
    // Windows' own reader of the version information
    let script = format!(
        "$v = (Get-Item -LiteralPath '{}').VersionInfo; \
         $v.FileMajorPart, $v.FileMinorPart, $v.FileBuildPart, $v.FilePrivatePart, \
         $v.FileVersion, $v.ProductVersion, $v.ProductName, $v.FileDescription, \
         $v.CompanyName, $v.LegalCopyright, $v.OriginalFilename, $v.InternalName",
        exe.display()
    );
    let info = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .expect("run powershell");
    assert_eq!(
        String::from_utf8_lossy(&info.stdout).replace("\r\n", "\n"),
        "1\n2\n3\n0\n1.2.3-beta.1\n1.2.3-beta.1\napp\nAn app\nAcme\n(c) Acme\napp.exe\napp\n",
        "{}",
        String::from_utf8_lossy(&info.stderr)
    );
}

/// Runs `puy` in `dir` for the test with Cargo: the cache in `home`, the crates of puy from this
/// repository (`PUY_SOURCE_DIR`).
fn run_custom(dir: &Path, home: &Path, args: &[&str]) -> std::process::Output {
    command_output(
        Command::new(puy())
            .args(args)
            .current_dir(dir)
            .env("PUY_HOME", home)
            .env(
                "PUY_SOURCE_DIR",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
            )
            .env_remove("PUY_DELEGATED")
            .env("PUY_STDOUT_BUFFERING", "full")
            .env("NO_COLOR", "1"),
    )
}

/// Sets the modification time of every file under `dir` to a minute ago, so that a build right
/// after copying sees them as older than 2 seconds before its start and records the state
/// (`docs/spec/build.md` 6.5): the next run then needs no Cargo.
fn age_tree(dir: &Path) {
    let t = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    for entry in fs::read_dir(dir).expect("read the folder") {
        let p = entry.expect("an entry").path();
        if p.is_dir() {
            age_tree(&p);
        } else {
            fs::File::options()
                .write(true)
                .open(&p)
                .expect("open the copied file")
                .set_modified(t)
                .expect("set the modification time");
        }
    }
}

// An application with an extension crate (`tests/custom-runtime/`) runs with the custom puy that
// Cargo builds, uses it again without Cargo, builds an executable with the custom runtime, lists
// the crate, and is built again when the crate changes (`docs/spec/build.md` 6). Cargo takes
// minutes and crates.io, so only with `PUY_TEST_CARGO=1` (CI: on `main`).
#[test]
fn custom_runtime_with_cargo() {
    if std::env::var("PUY_TEST_CARGO").as_deref() != Ok("1") {
        eprintln!("skipped: set PUY_TEST_CARGO=1 to build the custom puy with Cargo");
        return;
    }
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let dir = tmp.join("custom-runtime");
    let _ = fs::remove_dir_all(&dir);
    copy_tree(&tests_dir().join("custom-runtime"), &dir);
    age_tree(&dir);
    // Kept between runs, so that Cargo's `target` is reused
    let home = tmp.join("custom-runtime-home");
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let building = "building the custom puy";

    let out = run_custom(&dir, &home, &["run", "bin/hello.pas"]);
    assert_eq!(
        text(&out.stdout),
        "Hello, Puy, from Rust\n",
        "{}",
        text(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(dir.join("puy-extensions.lock").is_file());

    // Nothing changed: no Cargo
    let out = run_custom(&dir, &home, &["run", "bin/hello.pas"]);
    assert_eq!(text(&out.stdout), "Hello, Puy, from Rust\n");
    assert!(
        !text(&out.stderr).contains(building),
        "{}",
        text(&out.stderr)
    );

    let out = run_custom(&dir, &home, &["--format", "json", "extensions"]);
    let json = text(&out.stdout);
    assert!(
        json.contains(
            r#"{"unit":"Demo.Greet","crate":{"name":"greet","version":"0.1.0","source":"path","path":"native/greet"},"capabilities":["fs"]}"#
        ),
        "{json}"
    );

    // The declarations made from the Rust, with their comments (`docs/spec/doc-comments.md` 1)
    let out = run_custom(&dir, &home, &["doc", "Demo.Greet.Greeting"]);
    assert_eq!(
        text(&out.stdout),
        "# Demo.Greet.Greeting\n\n```pascal\nfunction Greeting(const Name: string): string; native;\n```\n\nThe greeting for `name`.\n",
        "{}",
        text(&out.stderr)
    );

    let out = run_custom(&dir, &home, &["build", "-o", "hello-exe"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(
        stderr
            .lines()
            .any(|line| line.starts_with("building release for ")
                && line.ends_with(" (extensions: greet)")),
        "{stderr}"
    );
    let exe = dir.join(format!("hello-exe{}", std::env::consts::EXE_SUFFIX));
    let ran = command_output(&mut Command::new(&exe));
    assert_eq!(text(&ran.stdout), "Hello, Puy, from Rust\n");

    // A change to the crate builds the custom puy again
    let lib = dir.join("native/greet/src/lib.rs");
    let source = fs::read_to_string(&lib).expect("read lib.rs");
    fs::write(&lib, source.replace("Hello, {name}", "Hi, {name}")).expect("write lib.rs");
    let out = run_custom(&dir, &home, &["run", "bin/hello.pas"]);
    assert_eq!(
        text(&out.stdout),
        "Hi, Puy, from Rust\n",
        "{}",
        text(&out.stderr)
    );
    assert!(text(&out.stderr).contains(building));
}

// The example with a Rust extension (`examples/expr_calc/`) prints what it should with the custom
// puy that Cargo builds: a function, a class, an exception and a callback of the extension
// (`docs/spec/extensions.md` 7). Only with `PUY_TEST_CARGO=1`, as `custom_runtime_with_cargo`.
#[test]
fn examples_expr_calc_with_cargo() {
    if std::env::var("PUY_TEST_CARGO").as_deref() != Ok("1") {
        eprintln!("skipped: set PUY_TEST_CARGO=1 to build the custom puy with Cargo");
        return;
    }
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let dir = tmp.join("expr-calc");
    let _ = fs::remove_dir_all(&dir);
    copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/expr_calc"),
        &dir,
    );
    age_tree(&dir);
    // Kept between runs, so that Cargo's `target` is reused
    let home = tmp.join("expr-calc-home");
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let out = run_custom(&dir, &home, &["run", "main.pas"]);
    assert_eq!(
        text(&out.stdout),
        "1 + 2 * 3 = 7.00\n\
         (1 + 2) * 3 = 9.00\n\
         -2.5 * (4 - 10) / 3 = 5.00\n\
         2 * (3 + ) -> ECalcError: unexpected `)` at column 10, expected a number, a name or `(`\n\
         1 / (2 - 2) -> ECalcError: division by zero\n\
         price * 2 -> ECalcError: `price` is a variable: use TExpression to give it a value\n\
         expression: (price - discount) * qty\n\
         variables: price discount qty\n\
         total: 31.50\n\
         total: 105.00\n\
         lookup failed: EArgumentException: no price for discount\n",
        "{}",
        text(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    // Built: the next run writes nothing to stderr, as the other examples
    let out = run_custom(&dir, &home, &["run", "main.pas"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr), "");
}

// Without `[extensions]`, `puy extensions` lists the units of the standard library, as text in
// columns and as `puy.extensions/1` (`docs/spec/build.md` 6.6).
#[test]
fn extensions_lists_the_standard_library() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("extensions-list");
    fs::create_dir_all(&dir).expect("make the folder");
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let out = run(&dir, &["extensions".to_string()], b"");
    assert_eq!(out.code, 0, "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    let mut lines = stdout.lines();
    let heading = lines.next().expect("a heading");
    assert!(heading.starts_with("unit "), "{heading}");
    assert!(
        heading.ends_with("  crate                                capabilities"),
        "{heading}"
    );
    assert!(
        stdout.lines().any(|l| l.starts_with("Puy.Runtime.Native ")
            && l.ends_with("  standard library (through puy-host)  -")),
        "{stdout}"
    );
    let out = run(
        &dir,
        &[
            "--format".to_string(),
            "json".to_string(),
            "extensions".to_string(),
        ],
        b"",
    );
    let json = text(&out.stdout);
    assert!(
        json.starts_with(r#"{"schema":"puy.extensions/1","extensions":[{"unit":""#),
        "{json}"
    );
    assert!(
        json.contains(r#"{"unit":"Puy.Runtime.Native","crate":null,"capabilities":[]}"#),
        "{json}"
    );
}

/// The CRC-32 of gzip (RFC 1952) of `bytes`.
fn crc32(bytes: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (n, slot) in t.iter_mut().enumerate() {
            let mut c = n as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *slot = c;
        }
        t
    });
    !bytes.iter().fold(!0u32, |c, &b| {
        table[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8)
    })
}

/// A `.tar.gz` of `files` (ustar, the DEFLATE blocks stored): the form of the archives of the
/// runtimes of the releases (`docs/spec/build.md` 8.5), quick to make of a runtime built in debug.
fn tar_gz(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut tar = Vec::new();
    for (path, data) in files {
        let mut h = [0u8; 512];
        h[..path.len()].copy_from_slice(path.as_bytes());
        h[100..108].copy_from_slice(b"0000755\0");
        h[108..116].copy_from_slice(b"0000000\0");
        h[116..124].copy_from_slice(b"0000000\0");
        h[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        h[136..148].copy_from_slice(b"00000000000\0");
        h[156] = b'0';
        h[257..263].copy_from_slice(b"ustar\0");
        h[263..265].copy_from_slice(b"00");
        h[148..156].copy_from_slice(b"        ");
        let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        tar.extend_from_slice(&h);
        tar.extend_from_slice(data);
        tar.resize(tar.len().div_ceil(512) * 512, 0);
    }
    tar.resize(tar.len() + 1024, 0);
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    let mut blocks = tar.chunks(65535).peekable();
    while let Some(block) = blocks.next() {
        gz.push(u8::from(blocks.peek().is_none()));
        let len = block.len() as u16;
        gz.extend(len.to_le_bytes());
        gz.extend((!len).to_le_bytes());
        gz.extend_from_slice(block);
    }
    gz.extend(crc32(&tar).to_le_bytes());
    gz.extend((tar.len() as u32).to_le_bytes());
    gz
}

/// The SHA-256 of `bytes` in lowercase hexadecimal.
fn sha256_hex(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The description (`--describe`) of the runtime of the tests, with `described` for its target
/// (as the runtime of another target would describe itself).
fn runtime_description(described: &str) -> String {
    ensure_runtime();
    let tools = Path::new(puy()).parent().unwrap();
    let out = command_output(
        Command::new(tools.join(format!("puy-runtime{}", std::env::consts::EXE_SUFFIX)))
            .arg("--describe"),
    );
    assert!(out.status.success(), "{out:?}");
    let own = format!(r#""target":"{}""#, puy_host::runtime_target());
    String::from_utf8(out.stdout)
        .unwrap()
        .replacen(&own, &format!(r#""target":"{described}""#), 1)
}

/// The name of the archive of the runtime of `target` of this release.
fn runtime_archive_name(target: &str) -> String {
    format!("puy-runtime-{}-{target}.tar.gz", puy_core::VERSION)
}

/// The notices in the folder `folder` of the archive of a runtime, which name it.
fn notice_files(folder: &str) -> [(String, Vec<u8>); 3] {
    ["LICENSE", "NOTICE", "THIRD-PARTY-NOTICES"].map(|name| {
        let text = match name {
            "LICENSE" => "license\n".to_string(),
            _ => format!("{name} of {folder}\n"),
        };
        (format!("{folder}/{name}"), text.into_bytes())
    })
}

/// The archive of the runtime of `target` as the releases make it (`docs/spec/build.md` 8.5).
fn runtime_archive(target: &str, runtime: &[u8], stub: &[u8], description: &str) -> Vec<u8> {
    let folder = format!("puy-runtime-{}-{target}", puy_core::VERSION);
    let exe = if target.starts_with("windows-") {
        ".exe"
    } else {
        ""
    };
    tar_gz(
        &[
            (
                format!("{folder}/describe.json"),
                description.as_bytes().to_vec(),
            ),
            (format!("{folder}/puy-runtime{exe}"), runtime.to_vec()),
            (format!("{folder}/puy-stub{exe}"), stub.to_vec()),
        ]
        .into_iter()
        .chain(notice_files(&folder))
        .collect::<Vec<_>>(),
    )
}

/// The archive of a runtime of Linux that loads shared libraries, linked with `libc` (`musl` or
/// `gnu`): with a `puy`, and for musl its loader. `described` is its target as it describes it.
fn linked_runtime_archive(target: &str, described: &str, libc: &str) -> Vec<u8> {
    let folder = format!("puy-runtime-{}-{target}", puy_core::VERSION);
    let own = puy_host::runtime_libc()
        .map(|own| format!(r#","libc":"{own}""#))
        .unwrap_or_default();
    let target_only = format!(r#""target":"{described}""#);
    let description = runtime_description(described).replacen(
        &format!("{target_only}{own}"),
        &format!(r#"{target_only},"libc":"{libc}""#),
        1,
    );
    let mut files = vec![
        ("describe.json", description.into_bytes()),
        ("puy", b"the puy".to_vec()),
        ("puy-runtime", b"the runtime".to_vec()),
        ("puy-stub", b"the stub".to_vec()),
    ];
    if target.ends_with("-musl") {
        files.push(("ld-musl.so", b"the loader".to_vec()));
    }
    let files: Vec<(String, Vec<u8>)> = files
        .into_iter()
        .map(|(name, bytes)| (format!("{folder}/{name}"), bytes))
        .chain(notice_files(&folder))
        .collect();
    tar_gz(&files)
}

/// The archive of the runtime of `web` as the releases make it (`docs/spec/build.md` 8.5): the
/// runtime `wasm`, the unpacker `WEB_STUB`, the glue and the template of the page `page`.
fn web_runtime_archive(wasm: &[u8], page: &str) -> Vec<u8> {
    let folder = format!("puy-runtime-{}-web", puy_core::VERSION);
    tar_gz(
        &[
            (
                format!("{folder}/describe.json"),
                runtime_description("web").into_bytes(),
            ),
            (format!("{folder}/puy-runtime.wasm"), wasm.to_vec()),
            (format!("{folder}/puy-stub.wasm"), WEB_STUB.to_vec()),
            (format!("{folder}/puy.js"), b"// the glue\n".to_vec()),
            (format!("{folder}/index.html"), page.as_bytes().to_vec()),
            (
                format!("{folder}/standalone.html"),
                WEB_STANDALONE.as_bytes().to_vec(),
            ),
        ]
        .into_iter()
        .chain(notice_files(&folder))
        .collect::<Vec<_>>(),
    )
}

/// Writes a mirror of the releases in `dir` (`download/v<version>/`, as `PUY_TOOLCHAIN_MIRROR`
/// takes it) with the archives by name and their `SHA256SUMS`.
fn write_mirror(dir: &Path, archives: &[(String, Vec<u8>)]) {
    let release = dir.join(format!("download/v{}", puy_core::VERSION));
    fs::create_dir_all(&release).unwrap();
    let mut sums = String::new();
    for (name, bytes) in archives {
        fs::write(release.join(name), bytes).unwrap();
        sums.push_str(&format!("{}  {name}\n", sha256_hex(bytes)));
    }
    fs::write(release.join("SHA256SUMS"), sums).unwrap();
}

/// A target of the releases that is not the one of this computer, with the target its runtime
/// describes itself with: its executables are ELF, which `puy build` makes on any computer.
fn other_linux_target() -> (&'static str, &'static str) {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        ("linux-arm64", "native-linux-aarch64")
    } else {
        ("linux-x64", "native-linux-x86_64")
    }
}

/// A fresh directory for a test of the toolchains, with `app.pas`.
fn toolchain_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("app.pas"), "WriteLn('hello');\n").unwrap();
    dir
}

/// Runs `puy` in `dir` with `PUY_HOME` and the mirror in it.
fn run_with_mirror(dir: &Path, args: &[&str]) -> Outcome {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    run_with_env(
        dir,
        &args,
        b"",
        vec![("PUY_TOOLCHAIN_MIRROR".into(), "mirror".into())],
    )
}

// `puy build --target` of a target whose runtime is not installed fetches its archive from the
// mirror, checks it against `SHA256SUMS`, unpacks it into the toolchains of `PUY_HOME` and makes
// the executable of the runtime there (`docs/spec/build.md` 8.6); `--compress` takes its stub.
#[test]
fn build_fetches_runtime_of_other_target() {
    let (target, described) = other_linux_target();
    let dir = toolchain_dir("toolchain-build-other");
    let archive = runtime_archive(
        target,
        b"FAKE RUNTIME",
        b"FAKE STUB",
        &runtime_description(described),
    );
    write_mirror(
        &dir.join("mirror"),
        &[(runtime_archive_name(target), archive)],
    );

    let r = run_with_mirror(&dir, &["build", "--target", target, "./app.pas"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        format!("building release for {target}\nbuilt `app`\n")
            + &notices_note(&format!(" --target {target} ./app.pas"))
    );
    let installed = dir
        .join("puy-home/toolchains")
        .join(puy_core::VERSION)
        .join(target);
    assert_eq!(
        fs::read(installed.join("puy-runtime")).unwrap(),
        b"FAKE RUNTIME"
    );
    assert_eq!(fs::read(installed.join("LICENSE")).unwrap(), b"license\n");
    let built = fs::read(dir.join("app")).unwrap();
    assert!(built.starts_with(b"FAKE RUNTIME"), "{:?}", &built[..16]);
    assert_eq!(&built[built.len() - 32..built.len() - 24], b"PUYPAYLD");

    // The runtime installed is used again, and its stub for `--compress`
    fs::remove_dir_all(dir.join("mirror")).unwrap();
    // (which counts as a use, for `puy toolchain prune`)
    let last_used = installed.with_file_name("last-used");
    fs::remove_file(&last_used).unwrap();
    let r = run_with_mirror(
        &dir,
        &["build", "--compress", "--target", target, "./app.pas"],
    );
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert!(last_used.is_file());
    let built = fs::read(dir.join("app")).unwrap();
    assert!(built.starts_with(b"FAKE STUB"), "{:?}", &built[..16]);
}

// The runtime of this computer is fetched too when there is none next to `puy` (as a `puy`
// installed alone with `cargo install puy`), and checked with `--describe` as one next to `puy`
// (`docs/spec/build.md` 2.5, 8.6).
#[cfg(unix)]
#[test]
fn build_fetches_runtime_of_this_computer() {
    ensure_runtime();
    let target = match puy_host::runtime_target().as_str() {
        "native-linux-x86_64" => "linux-x64",
        "native-linux-aarch64" => "linux-arm64",
        "native-macos-x86_64" => "macos-x64",
        "native-macos-aarch64" => "macos-arm64",
        _ => return,
    };
    let dir = toolchain_dir("toolchain-build-host");
    let cli = dir.join("puy");
    copy_executable(puy(), &cli);
    let tools = Path::new(puy()).parent().unwrap();
    let archive = runtime_archive(
        target,
        &fs::read(tools.join("puy-runtime")).unwrap(),
        &fs::read(tools.join("puy-stub")).unwrap(),
        &runtime_description(&puy_host::runtime_target()),
    );
    write_mirror(
        &dir.join("mirror"),
        &[(runtime_archive_name(target), archive)],
    );
    let out = command_output(
        Command::new(&cli)
            .args(["build", "./app.pas"])
            .current_dir(&dir)
            .env("PUY_HOME", "puy-home")
            .env("PUY_TOOLCHAIN_MIRROR", "mirror")
            .env("PUY_ALLOW_DEBUG_RUNTIME", "1"),
    );
    assert!(out.status.success(), "{out:?}");
    let run = command_output(&mut Command::new(dir.join("app")));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "hello\n");
}

// `puy licenses --with-text --include-toolchain --target` writes the notices of the runtime that
// `puy build` makes the executables of, from its archive (`docs/spec/packages.md` 11.3), and in a
// folder without a package only those.
#[test]
fn licenses_of_the_runtime_of_other_target() {
    let (target, described) = other_linux_target();
    let dir = toolchain_dir("licenses-other-target");
    let archive = runtime_archive(target, b"", b"", &runtime_description(described));
    let web = web_runtime_archive(b"\0asm", "");
    write_mirror(
        &dir.join("mirror"),
        &[
            (runtime_archive_name(target), archive),
            (runtime_archive_name("web"), web),
        ],
    );
    for (given, runtime) in [(target, target), ("web", "web"), ("web-standalone", "web")] {
        let args = [
            "licenses",
            "--with-text",
            "--include-toolchain",
            "--target",
            given,
        ];
        let r = run_with_mirror(&dir, &args);
        assert_eq!(String::from_utf8_lossy(&r.stderr), "", "{given}");
        assert_eq!(r.code, 0, "{given}");
        let v = puy_core::VERSION;
        let rule = "=".repeat(72);
        let folder = format!("puy-runtime-{v}-{runtime}");
        assert_eq!(
            String::from_utf8_lossy(&r.stdout),
            format!(
                "{rule}\npuy ({runtime}) {v}\nLicense: MIT\n{rule}\n\n\
                 --- LICENSE ---\n\nlicense\n\n\
                 --- NOTICE ---\n\nNOTICE of {folder}\n\n\
                 --- THIRD-PARTY-NOTICES ---\n\nTHIRD-PARTY-NOTICES of {folder}\n\n"
            ),
            "{given}"
        );
    }
    let args = [
        "licenses",
        "--include-toolchain",
        "--format",
        "json",
        "--target",
        "web",
    ];
    let out = run_with_mirror(&dir, &args).stdout;
    let out = String::from_utf8_lossy(&out).into_owned();
    let expected = format!(
        r#""packages":[],"toolchain":{{"version":"{}","target":"web","license":"MIT","files":["LICENSE","NOTICE","THIRD-PARTY-NOTICES"],"may_differ":false}},"not_included":[],"#,
        puy_core::VERSION
    );
    assert!(out.contains(&expected), "{out}");

    // Cargo builds the runtime of a project with extension crates on this computer
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"app\"\nedition = \"2027\"\n\n[extensions]\ngreet = \"1.0\"\n",
    )
    .unwrap();
    let out = run_with_mirror(&dir, &args).stdout;
    let out = String::from_utf8_lossy(&out).into_owned();
    let expected = r#""may_differ":true},"not_included":["greet"],"#;
    assert!(out.contains(expected), "{out}");
}

// The report names the notices of each runtime once, also when programs with the same one are not
// next to each other: `a` and `c` have the static one, `c` as it asks for musl
// (`docs/spec/build.md` 2.7).
#[test]
fn build_names_the_notices_of_each_runtime_once() {
    let (target, described) = other_linux_target();
    let gnu = format!("{target}-gnu");
    let dir = toolchain_dir("build-notices-of-runtimes");
    fs::create_dir_all(dir.join("bin")).unwrap();
    for name in ["a", "b", "c"] {
        fs::write(dir.join(format!("bin/{name}.pas")), "WriteLn(1);\n").unwrap();
    }
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"app\"\nedition = \"2027\"\n\n\
         [executable.b]\nlinux-libc = \"gnu\"\n\n[executable.c]\nlinux-libc = \"musl\"\n",
    )
    .unwrap();
    let archive = runtime_archive(target, b"", b"", &runtime_description(described));
    write_mirror(
        &dir.join("mirror"),
        &[
            (runtime_archive_name(target), archive),
            (
                runtime_archive_name(&gnu),
                linked_runtime_archive(&gnu, described, "gnu"),
            ),
        ],
    );
    let r = run_with_mirror(&dir, &["build", "--target", target]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    let notes: String = stderr
        .split_inclusive('\n')
        .filter(|line| line.starts_with("note: to distribute it"))
        .collect();
    let expected = [target, &gnu].map(|t| notices_note(&format!(" --target {t}")));
    assert_eq!(notes, expected.concat());
}

// A `puy` with no notices in it (built with Cargo) takes those of the release for this computer,
// and says that they may differ from the runtime next to it (`docs/spec/packages.md` 11.3).
#[test]
fn licenses_of_the_release_for_a_runtime_built_with_cargo() {
    ensure_runtime();
    let described = puy_host::runtime_target();
    let target = match described.as_str() {
        "native-linux-x86_64" => "linux-x64",
        "native-linux-aarch64" => "linux-arm64",
        "native-macos-x86_64" => "macos-x64",
        "native-macos-aarch64" => "macos-arm64",
        "native-windows-x86_64" => "windows-x64",
        "native-windows-aarch64" => "windows-arm64",
        _ => return,
    };
    let dir = toolchain_dir("licenses-this-computer");
    let archive = runtime_archive(target, b"", b"", &runtime_description(&described));
    write_mirror(
        &dir.join("mirror"),
        &[(runtime_archive_name(target), archive)],
    );
    let r = run_with_mirror(&dir, &["licenses", "--include-toolchain", "app.pas"]);
    assert_eq!(
        String::from_utf8_lossy(&r.stderr),
        format!(
            "note: the notices of `puy ({target})` are those of the release; a runtime built with \
             Cargo may hold other versions of the software\n"
        )
    );
    assert_eq!(
        String::from_utf8_lossy(&r.stdout),
        format!(
            "puy ({target})  {}  MIT  LICENSE, NOTICE, THIRD-PARTY-NOTICES\n",
            puy_core::VERSION
        )
    );
}

// A toolchain put in place by hand without its notices is an error that says how to get them
// (`docs/spec/build.md` 8.6), not a document without them.
#[test]
fn licenses_of_a_toolchain_without_notices() {
    let (target, _) = other_linux_target();
    let dir = toolchain_dir("licenses-no-notices");
    let toolchain = dir
        .join("puy-home/toolchains")
        .join(puy_core::VERSION)
        .join(target);
    fs::create_dir_all(&toolchain).unwrap();
    fs::write(toolchain.join("puy-runtime"), "").unwrap();
    let args = [
        "licenses",
        "--with-text",
        "--include-toolchain",
        "--target",
        target,
    ];
    let r = run_with_mirror(&dir, &args);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 1, "{stderr}");
    assert!(r.stdout.is_empty());
    assert!(
        stderr.starts_with("error[E2515]: cannot read the notices `"),
        "{stderr}"
    );
    let how = format!("install it again with `puy toolchain install --target {target}`\n");
    assert!(stderr.ends_with(&how), "{stderr}");
}

// `puy toolchain install --target all` fetches the runtime of every target of the releases, and
// again finds them installed; `puy toolchain list` shows them (`docs/spec/build.md` 8.7).
#[test]
fn toolchain_install_all_and_list() {
    let dir = toolchain_dir("toolchain-install-all");
    let targets = [
        ("linux-x64", "native-linux-x86_64"),
        ("linux-arm64", "native-linux-aarch64"),
        ("macos-x64", "native-macos-x86_64"),
        ("macos-arm64", "native-macos-aarch64"),
        ("windows-x64", "native-windows-x86_64"),
        ("windows-arm64", "native-windows-aarch64"),
    ];
    let mut archives: Vec<(String, Vec<u8>)> = targets
        .iter()
        .map(|(t, d)| {
            let archive = runtime_archive(t, t.as_bytes(), b"stub", &runtime_description(d));
            (runtime_archive_name(t), archive)
        })
        .collect();
    let linked = [
        ("linux-x64-musl", "native-linux-x86_64", "musl"),
        ("linux-arm64-musl", "native-linux-aarch64", "musl"),
        ("linux-x64-gnu", "native-linux-x86_64", "gnu"),
        ("linux-arm64-gnu", "native-linux-aarch64", "gnu"),
    ];
    archives.extend(linked.map(|(t, d, libc)| {
        let archive = linked_runtime_archive(t, d, libc);
        (runtime_archive_name(t), archive)
    }));
    archives.push((
        runtime_archive_name("web"),
        web_runtime_archive(b"web", "page"),
    ));
    write_mirror(&dir.join("mirror"), &archives);
    let v = puy_core::VERSION;

    let r = run_with_mirror(&dir, &["toolchain", "install", "--target", "all"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    let expected: String = targets
        .iter()
        .map(|(t, _)| *t)
        .chain(linked.map(|(t, ..)| t))
        .chain(["web"])
        .map(|t| format!("installed the runtime for `{t}` in `puy-home/toolchains/{v}/{t}`\n"))
        .collect();
    assert_eq!(stderr, expected);
    let exe = dir.join(format!(
        "puy-home/toolchains/{v}/windows-x64/puy-runtime.exe"
    ));
    assert_eq!(fs::read(exe).unwrap(), b"windows-x64");
    let wasm = dir.join(format!("puy-home/toolchains/{v}/web/puy-runtime.wasm"));
    assert_eq!(fs::read(wasm).unwrap(), b"web");

    let r = run_with_mirror(
        &dir,
        &[
            "toolchain",
            "install",
            "--target",
            "macos-arm64",
            "--format",
            "json",
        ],
    );
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(
        String::from_utf8_lossy(&r.stdout),
        format!(
            "{{\"schema\":\"puy.toolchain/1\",\"command\":\"install\",\"version\":\"{v}\",\"targets\":[{{\"target\":\"macos-arm64\",\"path\":\"puy-home/toolchains/{v}/macos-arm64\",\"fetched\":false}}]}}\n"
        )
    );

    // An older version is listed after this one, and a directory without a runtime not at all
    fs::create_dir_all(dir.join("puy-home/toolchains/0.0.1/linux-x64")).unwrap();
    fs::write(
        dir.join("puy-home/toolchains/0.0.1/linux-x64/puy-runtime"),
        "",
    )
    .unwrap();
    fs::create_dir_all(dir.join("puy-home/toolchains/0.0.2/linux-x64")).unwrap();
    let r = run_with_mirror(&dir, &["toolchain", "list"]);
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(
        String::from_utf8_lossy(&r.stdout),
        format!(
            "toolchains `puy-home/toolchains`\n  {v} (this puy): puy, linux-x64, linux-arm64, macos-x64, macos-arm64, windows-x64, windows-arm64, linux-x64-musl, linux-arm64-musl, \
             linux-x64-gnu, linux-arm64-gnu, web\n  0.0.1: no puy, linux-x64\n\
             chosen here: {v} (this puy, a development build)\n"
        )
    );
}

// An archive that does not match its SHA-256 in `SHA256SUMS`, or whose description is of
// another target, is refused with E2515 and nothing is installed (`docs/spec/build.md` 8.6).
#[test]
fn toolchain_install_refuses_bad_archives() {
    let (target, described) = other_linux_target();
    let v = puy_core::VERSION;
    let name = runtime_archive_name(target);
    for (idx, (description, sums, why)) in [
        (
            described,
            Some(format!("{}  {name}\n", "0".repeat(64))),
            format!("`{name}` does not match its SHA-256 in `SHA256SUMS`"),
        ),
        (
            "native-windows-x86_64",
            None,
            format!(
                "`{name}`: its `describe.json` does not describe the runtime of puy {v} for `{target}`"
            ),
        ),
        (
            described,
            Some(String::new()),
            format!("`SHA256SUMS` has no line for `{name}`"),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let dir = toolchain_dir(&format!("toolchain-bad-archive-{idx}"));
        let archive = runtime_archive(target, b"x", b"y", &runtime_description(description));
        write_mirror(&dir.join("mirror"), &[(name.clone(), archive)]);
        if let Some(sums) = sums {
            fs::write(dir.join(format!("mirror/download/v{v}/SHA256SUMS")), sums).unwrap();
        }
        let r = run_with_mirror(&dir, &["toolchain", "install", "--target", target]);
        assert_eq!(r.code, 1, "{idx}");
        assert_eq!(
            String::from_utf8_lossy(&r.stderr),
            format!(
                "error[E2515]: cannot fetch the runtime for `{target}` from `mirror`: {why}\n  = note: `PUY_TOOLCHAIN_MIRROR` names where the runtimes are fetched from (a URL or a directory)\n"
            ),
            "{idx}"
        );
        let toolchains = dir.join(format!("puy-home/toolchains/{v}"));
        let left: Vec<_> = fs::read_dir(&toolchains)
            .map(|d| d.filter_map(Result::ok).map(|e| e.file_name()).collect())
            .unwrap_or_default();
        assert!(left.is_empty(), "{idx}: {left:?}");
    }
}

// The runtime of another target is checked with the description installed next to it, as
// `--describe` checks the runtime of this computer: one of other extensions is refused
// (`docs/spec/build.md` 2.5, 8.6).
#[test]
fn build_checks_description_of_other_target() {
    let (target, described) = other_linux_target();
    let dir = toolchain_dir("toolchain-other-extensions");
    let installed = dir
        .join("puy-home/toolchains")
        .join(puy_core::VERSION)
        .join(target);
    fs::create_dir_all(&installed).unwrap();
    fs::write(installed.join("puy-runtime"), "FAKE").unwrap();
    let description = runtime_description(described);
    let at = description
        .find(r#""fingerprint":""#)
        .expect("a fingerprint")
        + 15;
    // A digit other than the first one of the fingerprint
    let digit = if &description[at..=at] == "0" {
        "1"
    } else {
        "0"
    };
    let other = format!("{}{digit}{}", &description[..at], &description[at + 1..]);
    fs::write(installed.join("describe.json"), other).unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", target, "./app.pas"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 1, "{stderr}");
    assert!(
        stderr.starts_with("error[E2515]: the runtime `")
            && stderr.contains("` has other extensions than this puy\n"),
        "{stderr}"
    );
    assert!(!dir.join("app").exists());
}

/// The unpacker in the archives of `web` of the tests (`docs/spec/build.md` 7.5).
const WEB_STUB: &[u8] = b"FAKE UNPACKER";

/// The template of the page of the tests of `web`: its two placeholders on lines of their own.
const WEB_PAGE: &str = "<title>{{title}}</title>\n<script>load(\"{{file}}.wasm\")</script>\n";

/// The template of the page that opens from `file://` of the tests of `web-standalone`: each mark
/// between `|`.
const WEB_STANDALONE: &str =
    "<title>{{title}}</title>|{{glue}}|{{wasm}}|{{payload}}|{{unpacker}}\n";

/// A fresh package for a test of `web` with the programs `app` and `tool` in `bin/`, and a mirror
/// with the archive of `web` (the template of the page `WEB_PAGE`).
fn web_package(name: &str) -> PathBuf {
    let dir = toolchain_dir(name);
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"site\"\nversion = \"1.0.0\"\nedition = \"2027\"\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(dir.join("bin/app.pas"), "WriteLn('app');\n").unwrap();
    fs::write(dir.join("bin/tool.pas"), "WriteLn('tool');\n").unwrap();
    write_mirror(
        &dir.join("mirror"),
        &[(
            runtime_archive_name("web"),
            web_runtime_archive(b"FAKE WASM", WEB_PAGE),
        )],
    );
    dir
}

// `puy build --target web` fetches the archive of `web` and writes the folder of each program of
// the package to `dist/web/<name>/`: the runtime as it is, the program, the glue and the page
// made from the template (`docs/spec/build.md` 2.2, 2.9).
#[test]
fn build_web_writes_the_folder_of_each_program() {
    let dir = web_package("build-web-package");
    let r = run_with_mirror(&dir, &["build", "--target", "web"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        "building release for web\nbuilt `dist/web/app/`\n  wasm: 9 bytes\nbuilt `dist/web/tool/`\n  wasm: 9 bytes\n".to_string() + &notices_note(" --target web")
    );
    for name in ["app", "tool"] {
        let out = dir.join("dist/web").join(name);
        let mut files: Vec<String> = fs::read_dir(&out)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        let mut expected = [
            format!("{name}.puyc"),
            format!("{name}.wasm"),
            "index.html".into(),
            "puy.js".into(),
        ];
        expected.sort();
        assert_eq!(files, expected, "{name}");
        assert_eq!(
            fs::read(out.join(format!("{name}.wasm"))).unwrap(),
            b"FAKE WASM",
            "{name}"
        );
        assert_eq!(
            fs::read(out.join("puy.js")).unwrap(),
            b"// the glue\n",
            "{name}"
        );
        assert_eq!(
            fs::read_to_string(out.join("index.html")).unwrap(),
            format!("<title>{name}</title>\n<script>load(\"{name}.wasm\")</script>\n"),
            "{name}"
        );
        assert!(
            fs::read(out.join(format!("{name}.puyc")))
                .unwrap()
                .starts_with(b"PUYC"),
            "{name}"
        );
    }
}

// A later build keeps the page the user changed and writes the rest again; `--format json`
// reports the folder and the size of the runtime (`docs/spec/build.md` 2.7, 2.9).
#[test]
fn build_web_keeps_the_page() {
    let dir = web_package("build-web-keep-page");
    fs::create_dir_all(dir.join("dist/web/app")).unwrap();
    fs::write(dir.join("dist/web/app/index.html"), "mine").unwrap();
    fs::write(dir.join("dist/web/app/puy.js"), "old").unwrap();
    let r = run_with_mirror(
        &dir,
        &["build", "--target", "web", "app", "--format", "json"],
    );
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(
        fs::read_to_string(dir.join("dist/web/app/index.html")).unwrap(),
        "mine"
    );
    assert_eq!(
        fs::read(dir.join("dist/web/app/puy.js")).unwrap(),
        b"// the glue\n"
    );
    let stdout = String::from_utf8_lossy(&r.stdout);
    assert!(
        stdout.contains(r#""target":"web","emit":"executable""#)
            && stdout.contains(r#""path":"dist/web/app/""#)
            && stdout
                .contains(r#""wasm":9,"web_unused":false,"prebuilt":[],"linux_runtime":null}"#),
        "{stdout}"
    );
}

// A debug build of `web` goes to `dist/web/debug/<name>/` (`docs/spec/build.md` 2.2).
#[test]
fn build_web_debug_folder() {
    let dir = web_package("build-web-debug");
    let r = run_with_mirror(&dir, &["build", "--target", "web", "--debug", "tool"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        "building debug for web\nbuilt `dist/web/debug/tool/`\n  wasm: 9 bytes\n"
    );
    assert!(dir.join("dist/web/debug/tool/tool.wasm").is_file());
}

// Outside a package the folder is `<name>/` in the working directory, or the one `-o` names;
// the name in the page is written as text of HTML and as a part of a URL
// (`docs/spec/build.md` 2.2, 2.9).
#[test]
fn build_web_outside_a_package() {
    let dir = toolchain_dir("build-web-file");
    fs::write(dir.join("a b&c.pas"), "WriteLn('x');\n").unwrap();
    write_mirror(
        &dir.join("mirror"),
        &[(
            runtime_archive_name("web"),
            web_runtime_archive(b"FAKE WASM", WEB_PAGE),
        )],
    );
    let r = run_with_mirror(&dir, &["build", "--target", "web", "./a b&c.pas"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        "building release for web\nbuilt `a b&c/`\n  wasm: 9 bytes\n".to_string()
            + &notices_note(" --target web \"./a b&c.pas\"")
    );
    assert_eq!(
        fs::read_to_string(dir.join("a b&c/index.html")).unwrap(),
        "<title>a b&amp;c</title>\n<script>load(\"a%20b%26c.wasm\")</script>\n"
    );
    assert!(dir.join("a b&c/a b&c.wasm").is_file());

    let r = run_with_mirror(
        &dir,
        &["build", "--target", "web", "-o", "site", "./a b&c.pas"],
    );
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        "building release for web\nbuilt `site/`\n  wasm: 9 bytes\n".to_string()
            + &notices_note(" --target web \"./a b&c.pas\"")
    );
    assert!(dir.join("site/a b&c.puyc").is_file());
}

// `--compress` compresses the runtime and the program of each folder with Zstandard under the
// same names, and adds the unpacker of the archive; the page is the same, and the report gives
// the size of the compressed runtime (`docs/spec/build.md` 2.7, 7.5).
#[test]
fn build_web_compress_packs_the_runtime_and_the_program() {
    let dir = web_package("build-web-compress");
    let r = run_with_mirror(&dir, &["build", "--target", "web", "--compress"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        "building release for web (compressed)\nbuilt `dist/web/app/`\n  wasm: 26 bytes\nbuilt `dist/web/tool/`\n  wasm: 26 bytes\n".to_string() + &notices_note(" --target web")
    );
    for name in ["app", "tool"] {
        let out = dir.join("dist/web").join(name);
        let mut files: Vec<String> = fs::read_dir(&out)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        let mut expected = [
            format!("{name}.puyc"),
            format!("{name}.wasm"),
            "index.html".into(),
            "puy-stub.wasm".into(),
            "puy.js".into(),
        ];
        expected.sort();
        assert_eq!(files, expected, "{name}");
        let unpack = |file: String| {
            let bytes = fs::read(out.join(file)).unwrap();
            assert!(bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]), "{name}");
            shiguredo_zstd::decoder::decode(&bytes).unwrap()
        };
        assert_eq!(unpack(format!("{name}.wasm")), b"FAKE WASM", "{name}");
        assert!(
            unpack(format!("{name}.puyc")).starts_with(b"PUYC"),
            "{name}"
        );
        assert_eq!(
            fs::read(out.join("puy-stub.wasm")).unwrap(),
            WEB_STUB,
            "{name}"
        );
        assert_eq!(
            fs::read_to_string(out.join("index.html")).unwrap(),
            format!("<title>{name}</title>\n<script>load(\"{name}.wasm\")</script>\n"),
            "{name}"
        );
    }
    // The same input makes the same bytes (`docs/spec/build.md` 2.8)
    let first = fs::read(dir.join("dist/web/app/app.puyc")).unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", "web", "--compress", "app"]);
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(fs::read(dir.join("dist/web/app/app.puyc")).unwrap(), first);
}

// `--compress` for `web` needs the unpacker next to the runtime; nothing is written without it
// (`docs/spec/build.md` 7.5).
#[test]
fn build_web_compress_needs_the_unpacker() {
    let dir = toolchain_dir("build-web-compress-no-unpacker");
    let installed = dir
        .join("puy-home/toolchains")
        .join(puy_core::VERSION)
        .join("web");
    fs::create_dir_all(&installed).unwrap();
    fs::write(installed.join("puy-runtime.wasm"), "FAKE").unwrap();
    fs::write(installed.join("describe.json"), runtime_description("web")).unwrap();
    fs::write(installed.join("puy.js"), "// the glue\n").unwrap();
    fs::write(installed.join("index.html"), WEB_PAGE).unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", "web", "./app.pas"]);
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert!(!dir.join("app/puy-stub.wasm").exists());
    fs::remove_dir_all(dir.join("app")).unwrap();
    let r = run_with_mirror(
        &dir,
        &["build", "--target", "web", "--compress", "./app.pas"],
    );
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 1, "{stderr}");
    assert!(
        stderr.starts_with("error[E2515]: cannot read `")
            && stderr.contains("puy-stub.wasm` of the runtime: file not found\n"),
        "{stderr}"
    );
    assert!(!dir.join("app").exists());
}

// A runtime of `web` without the glue next to it is refused before anything is written
// (`docs/spec/build.md` 2.9).
#[test]
fn build_web_needs_the_glue() {
    let dir = toolchain_dir("build-web-no-glue");
    let installed = dir
        .join("puy-home/toolchains")
        .join(puy_core::VERSION)
        .join("web");
    fs::create_dir_all(&installed).unwrap();
    fs::write(installed.join("puy-runtime.wasm"), "FAKE").unwrap();
    fs::write(installed.join("describe.json"), runtime_description("web")).unwrap();
    fs::write(installed.join("index.html"), WEB_PAGE).unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", "web", "./app.pas"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 1, "{stderr}");
    assert!(
        stderr.starts_with("error[E2515]: cannot read `")
            && stderr.contains("puy.js` of the runtime: file not found\n"),
        "{stderr}"
    );
    assert!(!dir.join("app").exists());
}

/// The bytes of the Base64 `text` (RFC 4648, with padding).
fn from_base64(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes().filter(|&c| c != b'=') {
        let value = ALPHABET
            .iter()
            .position(|&a| a == c)
            .expect("a Base64 digit");
        acc = (acc << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// The parts of a page made from `WEB_STANDALONE`: the title, the glue, and the runtime and the
/// program unpacked and the unpacker from their Base64.
fn standalone_parts(page: &str) -> (String, String, Vec<u8>, Vec<u8>, Vec<u8>) {
    let parts: Vec<&str> = page.trim_end().split('|').collect();
    assert_eq!(parts.len(), 5, "{page}");
    let unpack = |text: &str| {
        let bytes = from_base64(text);
        assert!(bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]), "{page}");
        shiguredo_zstd::decoder::decode(&bytes).unwrap()
    };
    (
        parts[0].to_string(),
        parts[1].to_string(),
        unpack(parts[2]),
        unpack(parts[3]),
        from_base64(parts[4]),
    )
}

// `puy build --target web-standalone` writes one page per program to
// `dist/web-standalone/<name>.html`: the template `standalone.html` of the archive of `web` filled
// with the glue, the compressed runtime and program and the unpacker in Base64; it is always
// compressed, and the report gives the size of the compressed runtime (`docs/spec/build.md` 2.2,
// 2.7, 2.10).
#[test]
fn build_web_standalone_writes_one_page_per_program() {
    let dir = web_package("build-web-standalone");
    let r = run_with_mirror(&dir, &["build", "--target", "web-standalone"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        "building release for web-standalone (compressed)\nbuilt `dist/web-standalone/app.html`\n  wasm: 26 bytes\nbuilt `dist/web-standalone/tool.html`\n  wasm: 26 bytes\n".to_string() + &notices_note(" --target web-standalone")
    );
    assert_eq!(
        files_under(&dir.join("dist")),
        ["web-standalone/app.html", "web-standalone/tool.html"]
    );
    for name in ["app", "tool"] {
        let page =
            fs::read_to_string(dir.join(format!("dist/web-standalone/{name}.html"))).unwrap();
        let (title, glue, wasm, program, unpacker) = standalone_parts(&page);
        assert_eq!(title, format!("<title>{name}</title>"), "{name}");
        assert_eq!(glue, "// the glue\n", "{name}");
        assert_eq!(wasm, b"FAKE WASM", "{name}");
        assert!(program.starts_with(b"PUYC"), "{name}");
        assert_eq!(unpacker, WEB_STUB, "{name}");
    }
}

// `--compress` changes nothing for `web-standalone`, which is always compressed
// (`docs/spec/build.md` 2.10).
#[test]
fn build_web_standalone_compress_changes_nothing() {
    let dir = web_package("build-web-standalone-compress");
    let r = run_with_mirror(&dir, &["build", "--target", "web-standalone", "app"]);
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    let first = fs::read(dir.join("dist/web-standalone/app.html")).unwrap();
    let r = run_with_mirror(
        &dir,
        &["build", "--target", "web-standalone", "--compress", "app"],
    );
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(
        fs::read(dir.join("dist/web-standalone/app.html")).unwrap(),
        first
    );
}

// The program in the page is the one `--target web` writes, compressed (`docs/spec/build.md` 2.8,
// 2.10).
#[test]
fn build_web_standalone_holds_the_program_of_web() {
    let dir = web_package("build-web-standalone-program");
    let r = run_with_mirror(&dir, &["build", "--target", "web-standalone", "app"]);
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    let first = fs::read(dir.join("dist/web-standalone/app.html")).unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", "web", "app"]);
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    let (_, _, _, program, _) = standalone_parts(&String::from_utf8(first).unwrap());
    assert_eq!(
        fs::read(dir.join("dist/web/app/app.puyc")).unwrap(),
        program
    );
}

// A debug build goes to `dist/web-standalone/debug/<name>.html` (`docs/spec/build.md` 2.2).
#[test]
fn build_web_standalone_debug_page() {
    let dir = web_package("build-web-standalone-debug");
    let r = run_with_mirror(
        &dir,
        &["build", "--target", "web-standalone", "--debug", "tool"],
    );
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        "building debug for web-standalone (compressed)\nbuilt `dist/web-standalone/debug/tool.html`\n  wasm: 26 bytes\n"
    );
}

// Outside a package the page is `<name>.html` in the working directory (`docs/spec/build.md`
// 2.2).
#[test]
fn build_web_standalone_outside_a_package_goes_to_the_working_directory() {
    let dir = toolchain_dir("build-web-standalone-file");
    fs::write(dir.join("a b&c.pas"), "WriteLn('x');\n").unwrap();
    write_mirror(
        &dir.join("mirror"),
        &[(
            runtime_archive_name("web"),
            web_runtime_archive(b"FAKE WASM", WEB_PAGE),
        )],
    );
    let r = run_with_mirror(
        &dir,
        &["build", "--target", "web-standalone", "./a b&c.pas"],
    );
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        "building release for web-standalone (compressed)\nbuilt `a b&c.html`\n  wasm: 26 bytes\n"
            .to_string()
            + &notices_note(" --target web-standalone \"./a b&c.pas\"")
    );
    assert!(dir.join("a b&c.html").is_file());
}

// The name of the program in the title of the page is text of HTML (`docs/spec/build.md` 2.10).
#[test]
fn build_web_standalone_title_is_text_of_html() {
    let dir = toolchain_dir("build-web-standalone-title");
    fs::write(dir.join("a b&c.pas"), "WriteLn('x');\n").unwrap();
    write_mirror(
        &dir.join("mirror"),
        &[(
            runtime_archive_name("web"),
            web_runtime_archive(b"FAKE WASM", WEB_PAGE),
        )],
    );
    let r = run_with_mirror(
        &dir,
        &["build", "--target", "web-standalone", "./a b&c.pas"],
    );
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    let page = fs::read_to_string(dir.join("a b&c.html")).unwrap();
    assert_eq!(standalone_parts(&page).0, "<title>a b&amp;c</title>");
}

// `-o` names the file of the page as it is, without adding `.html` (`docs/spec/build.md` 2.2).
#[test]
fn build_web_standalone_output_names_the_file() {
    let dir = toolchain_dir("build-web-standalone-output");
    fs::write(dir.join("a b&c.pas"), "WriteLn('x');\n").unwrap();
    write_mirror(
        &dir.join("mirror"),
        &[(
            runtime_archive_name("web"),
            web_runtime_archive(b"FAKE WASM", WEB_PAGE),
        )],
    );
    let r = run_with_mirror(
        &dir,
        &[
            "build",
            "--target",
            "web-standalone",
            "-o",
            "out/page.htm",
            "./a b&c.pas",
        ],
    );
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        "building release for web-standalone (compressed)\nbuilt `out/page.htm`\n  wasm: 26 bytes\n"
            .to_string() + &notices_note(" --target web-standalone \"./a b&c.pas\"")
    );
    assert!(dir.join("out/page.htm").is_file());
}

// The page in one file does not use the package's `web/` nor `output` of `[web]`: the report says
// that `web/` is not used, in text and as `web_unused` in JSON (`docs/spec/build.md` 2.7, 2.10).
#[test]
fn build_web_standalone_does_not_use_the_web_folder() {
    let dir = web_package("build-web-standalone-web-folder");
    fs::create_dir_all(dir.join("web")).unwrap();
    fs::write(dir.join("web/index.html"), "mine").unwrap();
    fs::write(dir.join("web/app.css"), "body {}").unwrap();
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"site\"\nversion = \"1.0.0\"\nedition = \"2027\"\n\n[web]\noutput = \"public\"\n",
    )
    .unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", "web-standalone", "app"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        "building release for web-standalone (compressed)\nbuilt `dist/web-standalone/app.html`\n  wasm: 26 bytes\n  web/ not used for web-standalone: the page in one file cannot load its files\n".to_string() + &notices_note(" --target web-standalone")
    );
    assert_eq!(files_under(&dir.join("dist")), ["web-standalone/app.html"]);
    assert!(!dir.join("public").exists());
    let r = run_with_mirror(
        &dir,
        &[
            "build",
            "--target",
            "web-standalone",
            "app",
            "--format",
            "json",
        ],
    );
    let stdout = String::from_utf8_lossy(&r.stdout);
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert!(
        stdout.contains(r#""target":"web-standalone","emit":"executable","compressed":true"#)
            && stdout.contains(r#""path":"dist/web-standalone/app.html""#)
            && stdout
                .contains(r#""wasm":26,"web_unused":true,"prebuilt":[],"linux_runtime":null}"#),
        "{stdout}"
    );
    // Without `web/` there is nothing to say
    fs::remove_dir_all(dir.join("web")).unwrap();
    let r = run_with_mirror(
        &dir,
        &[
            "build",
            "--target",
            "web-standalone",
            "app",
            "--format",
            "json",
        ],
    );
    let stdout = String::from_utf8_lossy(&r.stdout);
    assert!(
        stdout.contains(r#""wasm":26,"web_unused":false,"prebuilt":[],"linux_runtime":null}"#),
        "{stdout}"
    );
}

// The template of the page that opens from `file://` is one of the files the archive of `web` must
// have (`docs/spec/build.md` 8.5, 8.6); one installed without it is refused when the page is built
// (2.10).
#[test]
fn build_web_standalone_needs_the_template() {
    let dir = toolchain_dir("build-web-standalone-no-template");
    let folder = format!("puy-runtime-{}-web", puy_core::VERSION);
    let archive = tar_gz(&[
        (
            format!("{folder}/describe.json"),
            runtime_description("web").into_bytes(),
        ),
        (format!("{folder}/puy-runtime.wasm"), b"FAKE".to_vec()),
        (format!("{folder}/puy-stub.wasm"), WEB_STUB.to_vec()),
        (format!("{folder}/puy.js"), b"// the glue\n".to_vec()),
        (format!("{folder}/index.html"), WEB_PAGE.as_bytes().to_vec()),
    ]);
    write_mirror(
        &dir.join("mirror"),
        &[(runtime_archive_name("web"), archive)],
    );
    let r = run_with_mirror(&dir, &["toolchain", "install", "--target", "web"]);
    assert_eq!(r.code, 1);
    assert_eq!(
        String::from_utf8_lossy(&r.stderr),
        format!(
            "error[E2515]: cannot fetch the runtime for `web` from `mirror`: `{}` has no `{folder}/standalone.html`\n  = note: `PUY_TOOLCHAIN_MIRROR` names where the runtimes are fetched from (a URL or a directory)\n",
            runtime_archive_name("web")
        )
    );

    let installed = dir
        .join("puy-home/toolchains")
        .join(puy_core::VERSION)
        .join("web");
    fs::create_dir_all(&installed).unwrap();
    fs::write(installed.join("puy-runtime.wasm"), "FAKE").unwrap();
    fs::write(installed.join("describe.json"), runtime_description("web")).unwrap();
    fs::write(installed.join("puy.js"), "// the glue\n").unwrap();
    fs::write(installed.join("index.html"), WEB_PAGE).unwrap();
    fs::write(installed.join("puy-stub.wasm"), WEB_STUB).unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", "web-standalone", "./app.pas"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 1, "{stderr}");
    assert!(
        stderr.starts_with("error[E2515]: cannot read `")
            && stderr.contains("standalone.html` of the runtime: file not found\n"),
        "{stderr}"
    );
    assert!(!dir.join("app.html").exists());
}

/// The files under the folder `dir`, as paths from it with `/`, sorted.
fn files_under(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{rel}{}", entry.file_name().into_string().unwrap());
            if entry.file_type().unwrap().is_dir() {
                walk(&entry.path(), &format!("{name}/"), out);
            } else {
                out.push(name);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out);
    out.sort();
    out
}

// The files of the package's `web/` are copied to the folder of each program as they are, with
// their folders; its `index.html` replaces the page of the template, also over one the folder
// has (`docs/spec/build.md` 2.9).
#[test]
fn build_web_copies_the_web_folder() {
    let dir = web_package("build-web-copies-web");
    fs::create_dir_all(dir.join("web/css")).unwrap();
    fs::create_dir_all(dir.join("web/img/icons")).unwrap();
    fs::create_dir_all(dir.join("web/.well-known")).unwrap();
    fs::write(dir.join("web/index.html"), "<p>my page {{title}}</p>\n").unwrap();
    fs::write(dir.join("web/css/site.css"), "p { color: red; }\n").unwrap();
    fs::write(
        dir.join("web/img/icons/a.png"),
        [0x89, b'P', b'N', b'G', 0, 0xff],
    )
    .unwrap();
    fs::write(dir.join("web/.well-known/security.txt"), "Contact: x\n").unwrap();
    fs::create_dir_all(dir.join("dist/web/app")).unwrap();
    fs::write(dir.join("dist/web/app/index.html"), "old").unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", "web"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    for name in ["app", "tool"] {
        let out = dir.join("dist/web").join(name);
        let mut expected = [
            ".well-known/security.txt".to_string(),
            format!("{name}.puyc"),
            format!("{name}.wasm"),
            "css/site.css".into(),
            "img/icons/a.png".into(),
            "index.html".into(),
            "puy.js".into(),
        ];
        expected.sort();
        assert_eq!(files_under(&out), expected, "{name}");
        assert_eq!(
            fs::read_to_string(out.join("index.html")).unwrap(),
            "<p>my page {{title}}</p>\n",
            "{name}"
        );
        assert_eq!(
            fs::read(out.join("img/icons/a.png")).unwrap(),
            [0x89, b'P', b'N', b'G', 0, 0xff],
            "{name}"
        );
        assert_eq!(
            fs::read_to_string(out.join("css/site.css")).unwrap(),
            "p { color: red; }\n",
            "{name}"
        );
    }
}

// A `web/` without `index.html` is copied, and the page is made from the template and kept when
// the folder has one, as without `web/`; also with `--compress` (`docs/spec/build.md` 2.9, 7.5).
#[test]
fn build_web_folder_without_a_page() {
    let dir = web_package("build-web-without-page");
    fs::create_dir_all(dir.join("web/pages")).unwrap();
    fs::write(dir.join("web/app.js"), "start();\n").unwrap();
    fs::write(dir.join("web/pages/index.html"), "<p>about</p>\n").unwrap();
    fs::create_dir_all(dir.join("dist/web/tool")).unwrap();
    fs::write(dir.join("dist/web/tool/index.html"), "mine").unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", "web", "--compress"]);
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(
        files_under(&dir.join("dist/web/app")),
        [
            "app.js",
            "app.puyc",
            "app.wasm",
            "index.html",
            "pages/index.html",
            "puy-stub.wasm",
            "puy.js"
        ]
    );
    assert_eq!(
        fs::read_to_string(dir.join("dist/web/app/index.html")).unwrap(),
        "<title>app</title>\n<script>load(\"app.wasm\")</script>\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("dist/web/app/pages/index.html")).unwrap(),
        "<p>about</p>\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("dist/web/tool/index.html")).unwrap(),
        "mine"
    );
    assert_eq!(
        fs::read_to_string(dir.join("dist/web/tool/app.js")).unwrap(),
        "start();\n"
    );
}

// A file at the top of `web/` with the name of a file puy writes in the folder is refused before
// anything is written, also the unpacker without `--compress`; one in a folder of `web/` is
// copied (`docs/spec/build.md` 2.9).
#[test]
fn build_web_refuses_the_names_of_puy_in_web() {
    let dir = web_package("build-web-name-clash");
    fs::create_dir_all(dir.join("web/js")).unwrap();
    fs::write(dir.join("web/js/puy.js"), "mine").unwrap();
    fs::write(dir.join("web/Tool.wasm"), "mine").unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", "web"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 1, "{stderr}");
    assert_eq!(
        stderr,
        "error[E2515]: `web/Tool.wasm` has the name of a file `puy build` writes for `tool`\n  = note: rename it: `tool.wasm`, `tool.puyc`, `puy.js` and `puy-stub.wasm` are the files of puy, and the page is `index.html`\n"
    );
    assert!(!dir.join("dist").exists());

    fs::remove_file(dir.join("web/Tool.wasm")).unwrap();
    fs::write(dir.join("web/puy-stub.wasm"), "mine").unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", "web", "app"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 1, "{stderr}");
    assert!(
        stderr.starts_with(
            "error[E2515]: `web/puy-stub.wasm` has the name of a file `puy build` writes for `app`\n"
        ),
        "{stderr}"
    );
    assert!(!dir.join("dist").exists());
    fs::remove_file(dir.join("web/puy-stub.wasm")).unwrap();
    let r = run_with_mirror(&dir, &["build", "--target", "web", "app"]);
    assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(
        fs::read_to_string(dir.join("dist/web/app/js/puy.js")).unwrap(),
        "mine"
    );
    assert_eq!(
        fs::read(dir.join("dist/web/app/puy.js")).unwrap(),
        b"// the glue\n"
    );
}

// `output` of `[web]` puts the folders of `web` under another folder from the root of the
// package, which can be outside it; `--debug` adds `debug/` under it, and `-o` names the folder
// instead (`docs/spec/build.md` 2.2).
#[test]
fn build_web_output_of_the_package() {
    let dir = toolchain_dir("build-web-output-key");
    let site = dir.join("site");
    fs::create_dir_all(site.join("bin")).unwrap();
    fs::create_dir_all(site.join("web")).unwrap();
    fs::write(
        site.join("puy.toml"),
        "[package]\nname = \"site\"\nedition = \"2027\"\n\n[web]\noutput = \"../front/public/puy/\"\n",
    )
    .unwrap();
    fs::write(site.join("bin/app.pas"), "WriteLn('app');\n").unwrap();
    fs::write(site.join("web/style.css"), "body {}\n").unwrap();
    write_mirror(
        &dir.join("mirror"),
        &[(
            runtime_archive_name("web"),
            web_runtime_archive(b"FAKE WASM", WEB_PAGE),
        )],
    );
    let run = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let r = run_with_env(
            &site,
            &args,
            b"",
            vec![("PUY_TOOLCHAIN_MIRROR".into(), "../mirror".into())],
        );
        assert_eq!(r.code, 0, "{}", String::from_utf8_lossy(&r.stderr));
        String::from_utf8_lossy(&r.stderr).into_owned()
    };
    assert_eq!(
        run(&["build", "--target", "web"]),
        "building release for web\nbuilt `../front/public/puy/app/`\n  wasm: 9 bytes\n".to_string()
            + &notices_note(" --target web")
    );
    assert_eq!(
        files_under(&dir.join("front/public/puy/app")),
        ["app.puyc", "app.wasm", "index.html", "puy.js", "style.css"]
    );
    assert_eq!(
        run(&["build", "--target", "web", "--debug"]),
        "building debug for web\nbuilt `../front/public/puy/debug/app/`\n  wasm: 9 bytes\n"
    );
    assert!(dir.join("front/public/puy/debug/app/style.css").is_file());
    assert_eq!(
        run(&["build", "--target", "web", "-o", "out"]),
        "building release for web\nbuilt `out/`\n  wasm: 9 bytes\n".to_string()
            + &notices_note(" --target web")
    );
    assert!(site.join("out/style.css").is_file());
    // The key is for `web` only
    run(&["build", "--emit", "bytecode"]);
    assert!(site.join("dist/app.puyc").is_file());
    assert!(!site.join("dist/web").exists());
}

// In a workspace, `output` of `[web]` of a member is from the member's root; the programs of
// the other members go to the `dist/` of the root, and each folder gets its member's `web/`.
// Two members' programs of one name do not clash when their folders differ
// (`docs/spec/build.md` 2.2, `docs/spec/packages.md` 8.3).
#[test]
fn build_web_output_of_a_member() {
    let dir = toolchain_dir("build-web-output-member");
    fs::write(
        dir.join("puy.toml"),
        "[workspace]\nmembers = [\"front\", \"tools\"]\n",
    )
    .unwrap();
    for (member, program) in [("front", "app"), ("tools", "app")] {
        fs::create_dir_all(dir.join(member).join("bin")).unwrap();
        fs::create_dir_all(dir.join(member).join("web")).unwrap();
        fs::write(
            dir.join(member).join(format!("bin/{program}.pas")),
            "WriteLn('x');\n",
        )
        .unwrap();
        fs::write(dir.join(member).join("web/from.txt"), member).unwrap();
    }
    fs::write(
        dir.join("front/puy.toml"),
        "[package]\nname = \"front\"\nedition = \"2027\"\n\n[web]\noutput = \"public\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("tools/puy.toml"),
        "[package]\nname = \"tools\"\nedition = \"2027\"\n",
    )
    .unwrap();
    write_mirror(
        &dir.join("mirror"),
        &[(
            runtime_archive_name("web"),
            web_runtime_archive(b"FAKE WASM", WEB_PAGE),
        )],
    );
    let r = run_with_mirror(&dir, &["build", "--target", "web"]);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert_eq!(
        stderr,
        "building release for web\nbuilt `front/public/app/`\n  wasm: 9 bytes\nbuilt `dist/web/app/`\n  wasm: 9 bytes\n".to_string() + &notices_note(" --target web")
    );
    assert_eq!(
        fs::read_to_string(dir.join("front/public/app/from.txt")).unwrap(),
        "front"
    );
    assert_eq!(
        fs::read_to_string(dir.join("dist/web/app/from.txt")).unwrap(),
        "tools"
    );
}
