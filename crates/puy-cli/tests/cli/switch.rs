//! The version of `puy` that does a command (`docs/spec/build.md` 8.8). The `puy` of the other
//! versions is a small program that writes what it was given. This `puy` is a development build,
//! which chooses as a released one with `PUY_TEST_AS_RELEASED=1`. The releases to fetch are in a
//! directory (`PUY_TOOLCHAIN_MIRROR`), never on the network.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use super::{Outcome, RUN_LIMIT, command_limited, puy, puy_command, sha256_hex, tar_gz};

/// Writes the arguments and the environment of the choice, then what it reads; ends with the exit
/// code `FAKE_CODE`. As a `puy-runtime`, describes itself with the version `FAKE_DESCRIBES`, else that
/// of its folder; not without the choice that keeps a `puy` there from fetching itself for ever.
const FAKE: &str = r#"
use std::io::Read;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let var = |name: &str| std::env::var(name).unwrap_or("-".into());
    let exe = std::env::current_exe().unwrap();
    let version = exe.ancestors().nth(2).unwrap().file_name().unwrap().to_str().unwrap();
    if args.get(1).is_some_and(|a| a == "--describe") {
        assert_eq!(var("PUY_TOOLCHAIN"), "local");
        let version = std::env::var("FAKE_DESCRIBES").unwrap_or(version.into());
        let (os, cpu) = (std::env::consts::OS, env!("FAKE_ARCH"));
        println!("{{\"version\":\"{version}\",\"target\":\"native-{os}-{cpu}\"}}");
        return;
    }
    println!("program {}", args[0]);
    println!("args {:?}", &args[1..]);
    println!("toolchain {}", var("PUY_TOOLCHAIN"));
    println!("switched {}", var("PUY_SWITCHED").split(':').next().unwrap());
    println!("entry {}", var("PUY_ENTRY_VERSION"));
    println!("process {}", std::process::id());
    println!("folder {}", std::env::current_dir().unwrap().file_name().unwrap().to_str().unwrap());
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).unwrap();
    println!("stdin {text}");
    eprintln!("puy {version}");
    std::process::exit(var("FAKE_CODE").parse().unwrap_or(0));
}
"#;

/// The file of the fake `puy`, compiled once.
fn fake() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("switch-fake");
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("fake.rs");
        fs::write(&source, FAKE).unwrap();
        let file = dir.join(format!("fake{}", std::env::consts::EXE_SUFFIX));
        // `rustc` compiles for its own host, which is not the target of the tests when they are
        // cross-compiled (x86_64 macOS on Apple Silicon): the fake takes the CPU of the tests.
        let status = Command::new("rustc")
            .env("FAKE_ARCH", std::env::consts::ARCH)
            .args(["--edition", "2024", "-o"])
            .args([&file, &source])
            .status()
            .expect("run rustc");
        assert!(status.success(), "cannot compile the fake puy");
        file
    })
}

/// The name of this computer in the toolchains.
fn host() -> String {
    let os = std::env::consts::OS;
    let cpu = match std::env::consts::ARCH {
        "x86_64" => "x64",
        _ => "arm64",
    };
    format!("{os}-{cpu}")
}

/// A directory of a test.
struct Dir(PathBuf);

impl Dir {
    /// An empty one, with the program `app.pas`.
    fn new(name: &str) -> Dir {
        let dir = Dir(Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("switch")
            .join(name));
        let _ = fs::remove_dir_all(&dir.0);
        dir.write("app.pas", "WriteLn('here');\n");
        dir
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn puy_of(&self, version: &str) -> PathBuf {
        self.0
            .join("puy-home/toolchains")
            .join(version)
            .join(host())
            .join(format!("puy{}", std::env::consts::EXE_SUFFIX))
    }

    /// Puts `file` as the `puy` of `version`.
    fn install(&self, version: &str, file: &Path) {
        let path = self.puy_of(version);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // A debug build is large: a link, but on Windows, where a link to a file that runs elsewhere
        // cannot be removed
        if cfg!(windows) || fs::hard_link(file, &path).is_err() {
            fs::copy(file, &path).unwrap();
        }
    }

    fn command(&self, args: &[&str], env: &[(&str, &str)]) -> Command {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let env = env
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect();
        puy_command(&self.0, &args, env)
    }

    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Outcome {
        let out = command_limited(&mut self.command(args, env), Some(b"typed"), RUN_LIMIT);
        Outcome::of(out.unwrap_or_else(|t| panic!("{}", t.message())))
    }

    /// The version of the fake `puy` that did the command of a released `puy`, or `here`.
    fn chosen(&self, args: &[&str]) -> String {
        let r = self.run(args, &[("PUY_TEST_AS_RELEASED", "1")]);
        let stderr = text(&r.stderr);
        match stderr.strip_prefix("puy ") {
            Some(version) => version.trim().to_string(),
            None if r.code == 0 && text(&r.stdout).contains("here") => "here".to_string(),
            None => format!("{} {stderr}", r.code),
        }
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn package(toolchain: &str) -> String {
    format!(
        "[package]\nname = \"@acme/app\"\nversion = \"1.0.0\"\nedition = \"2027\"\ntoolchain = \"{toolchain}\"\n"
    )
}

fn lock(toolchain: &str) -> String {
    format!("version = 1\ntoolchain = \"{toolchain}\"\n")
}

// The arguments (without `+<version>`), the standard input and the exit code are those of the
// chosen `puy`, which is this process where the system can do that.
#[test]
fn command_is_handed_over_whole() {
    let dir = Dir::new("whole");
    dir.install("0.0.1", fake());
    let args = ["+0.0.1", "run", "app.pas", "a b", "", "c\"d\\", "+1"];
    let mut command = dir.command(&args, &[("FAKE_CODE", "42")]);
    command.stdin(std::process::Stdio::piped());
    command.stdout(std::process::Stdio::piped());
    command.stderr(std::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"typed").unwrap();
    let id = child.id();
    let r = Outcome::of(child.wait_with_output().unwrap());
    let out = text(&r.stdout);
    let expected = [
        format!("program {}", puy()),
        r#"args ["run", "app.pas", "a b", "", "c\"d\\", "+1"]"#.to_string(),
        "toolchain 0.0.1".to_string(),
        "switched 1".to_string(),
        "folder whole".to_string(),
        "stdin typed".to_string(),
    ];
    for line in expected {
        assert!(out.lines().any(|l| l == line), "{line}\n--- in ---\n{out}");
    }
    assert_eq!(r.code, 42);
    if cfg!(unix) {
        assert!(out.contains(&format!("process {id}\n")), "{id} in {out}");
    }
}

// A signal that ends the chosen `puy` ends the process the user started.
#[cfg(unix)]
#[test]
fn signal_ends_the_command() {
    use std::os::unix::process::ExitStatusExt;
    let dir = Dir::new("signal");
    dir.install("0.0.1", fake());
    let mut command = dir.command(&["+0.0.1", "run", "app.pas"], &[]);
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    // It started once it wrote a line, and waits for its standard input
    let mut line = String::new();
    let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
    std::io::BufRead::read_line(&mut out, &mut line).unwrap();
    // SAFETY: the process is a child that was not waited for.
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    assert_eq!(child.wait().unwrap().signal(), Some(libc::SIGTERM));
}

// The version named on the spot counts first, then the lock file, then the newest version at hand
// that `toolchain` allows.
#[test]
fn order_of_the_choice() {
    let dir = Dir::new("order");
    for version in ["0.0.1", "0.0.2", "99.0.0", "99.1.0", "99.2.0-rc.1"] {
        dir.install(version, fake());
    }
    // Only the runtime: not a version of `puy`
    let runtime = dir.puy_of("99.3.0").with_file_name("puy-runtime");
    dir.write(runtime.to_str().unwrap(), "");
    let run = &["run", "app.pas"][..];
    assert_eq!(dir.chosen(run), "here", "no package");
    dir.write("puy.toml", &package("0.0.1"));
    assert_eq!(dir.chosen(run), "99.1.0", "the newest");
    dir.write("puy.toml", &package("99.0.0"));
    assert_eq!(dir.chosen(run), "99.1.0", "the newest again");
    dir.write("puy.toml", &package("0.0.1"));
    dir.write("puy.lock", &lock("0.0.2"));
    assert_eq!(dir.chosen(run), "0.0.2", "the lock file");
    dir.write("puy.toml", &package("99.0.0"));
    assert_eq!(dir.chosen(run), "99.1.0", "a lock file that is too old");
    dir.write("puy.lock", "toolchain = [");
    dir.write("puy.toml", &package("0.0.1"));
    // This `puy` reports the lock file that cannot be read
    let error = "1 error[E2512]: invalid `puy.lock`";
    assert!(dir.chosen(run).starts_with(error), "{}", dir.chosen(run));

    dir.write("puy.lock", &lock("0.0.2"));
    let env = |value| [("PUY_TOOLCHAIN", value), ("PUY_TEST_AS_RELEASED", "1")];
    let r = dir.run(run, &env("0.0.1"));
    assert_eq!(text(&r.stderr), "puy 0.0.1\n");
    let r = dir.run(&["+99.0.0", "run", "app.pas"], &env("0.0.1"));
    assert_eq!(text(&r.stderr), "puy 99.0.0\n");
    assert!(text(&r.stdout).contains("toolchain 99.0.0\n"));
    let r = dir.run(&["+local", "run", "app.pas"], &env("0.0.1"));
    assert_eq!(text(&r.stdout), "here\n", "{}", text(&r.stderr));
    // Without the version on the spot, the variable is not made up. (The run above left the version
    // in the lock file)
    let r = dir.run(run, &[("PUY_TEST_AS_RELEASED", "1")]);
    assert!(text(&r.stdout).contains("toolchain -\n"));
}

// In a workspace, the lock file is that of the root and the lowest version the highest of the
// members', whichever of them the command is about.
#[test]
fn workspace_chooses_as_one() {
    let dir = Dir::new("workspace");
    for version in ["0.0.1", "99.0.0", "99.1.0"] {
        dir.install(version, fake());
    }
    let root =
        "[workspace]\nmembers = [\"a\", \"b\"]\n\n[workspace.package]\ntoolchain = \"0.0.1\"\n";
    dir.write("puy.toml", root);
    dir.write("a/app.pas", "WriteLn('here');\n");
    let shared = package("0.0.1").replace("toolchain = \"0.0.1\"", "toolchain.workspace = true");
    dir.write("a/puy.toml", &shared);
    dir.write("b/puy.toml", &package("0.0.1").replace("app", "b"));
    dir.write("puy.lock", &lock("0.0.1"));
    assert_eq!(dir.chosen(&["run", "a/app.pas"]), "0.0.1");
    dir.write("b/puy.toml", &package("99.0.0").replace("app", "b"));
    assert_eq!(dir.chosen(&["run", "a/app.pas"]), "99.1.0");
    assert_eq!(dir.chosen(&["sync"]), "99.1.0");
}

// A script takes the version of the lock file next to it, else that of its metadata; writing the
// lock file takes that of the metadata.
#[test]
fn scripts_choose_by_their_own() {
    let dir = Dir::new("script");
    for version in ["0.0.1", "0.0.2"] {
        dir.install(version, fake());
    }
    let script = "(*! puy\ntoolchain = \"0.0.1\"\n*)\nWriteLn('here');\n";
    dir.write("tool.pas", script);
    dir.write("tool_test.pas", "");
    assert_eq!(dir.chosen(&["run", "tool.pas"]), "0.0.1");
    assert_eq!(dir.chosen(&["test", "tool.pas"]), "0.0.1");
    assert_eq!(dir.chosen(&["test", "tool_test.pas"]), "0.0.1");
    assert_eq!(dir.chosen(&["test", "."]), "0.0.1", "the folder");
    dir.write("tool.pas.lock", &lock("0.0.2"));
    assert_eq!(dir.chosen(&["run", "tool.pas"]), "0.0.2");
    assert_eq!(dir.chosen(&["tool.pas"]), "0.0.2");
    assert_eq!(dir.chosen(&["lock", "tool.pas"]), "0.0.1");
    // The program of `-e` is about the working directory
    assert_eq!(dir.chosen(&["-e", "WriteLn('here')", "tool.pas"]), "here");
}

/// A script whose metadata names another puy than its lock file, which has this one.
fn script_locked_with_this_puy(name: &str) -> Dir {
    let dir = Dir::new(name);
    let script = "(*! puy\ntoolchain = \"0.0.1\"\n*)\nWriteLn('here');\n";
    dir.write("tool.pas", script);
    dir.write("tool.pas.lock", &lock(env!("CARGO_PKG_VERSION")));
    dir
}

// A script runs with the puy of the lock file next to it, whatever its metadata names.
#[test]
fn script_runs_with_the_puy_of_its_lock_file() {
    let dir = script_locked_with_this_puy("script-lock-run");
    let r = dir.run(&["run", "tool.pas"], &[]);
    assert_eq!(text(&r.stdout), "here\n", "{}", text(&r.stderr));
}

// The commands that write the version of the metadata elsewhere (the lock file, `puy.toml`) check
// it, not that of the lock file.
#[test]
fn metadata_counts_where_it_is_written() {
    let dir = script_locked_with_this_puy("script-lock-write");
    for args in [&["lock", "tool.pas"][..], &["init", "--from", "tool.pas"]] {
        let r = dir.run(args, &[]);
        let stderr = text(&r.stderr);
        assert_eq!(r.code, 1, "{args:?}: {stderr}");
        for part in [
            "error[E2514]: toolchain `0.0.1` is older",
            "= note: this script needs puy `0.0.1`\n",
        ] {
            assert!(stderr.contains(part), "{args:?}: {stderr}");
        }
    }
}

/// A script whose metadata starts with `toolchain`, with a dependency that needs puy 99.0.0.
fn script_with_a_dependency(toolchain: &str) -> String {
    format!("(*! puy\n{toolchain}[dependencies]\n\"@acme/app\" = {{ path = \"app\" }}\n*)\n")
}

// A script that names its puy has to name the one its dependency needs: `puy lock` alone would
// refuse it. Its lock file is written again only when it has one.
#[test]
fn script_with_a_toolchain_changes_it_for_a_dependency() {
    let dir = Dir::new("script-dependency");
    let own = env!("CARGO_PKG_VERSION");
    let script = script_with_a_dependency(&format!("toolchain = \"{own}\"\n"));
    dir.write("tool.pas", &script);
    dir.write("app/puy.toml", &package("99.0.0"));
    let metadata = "   = note: write `toolchain = \"99.0.0\"` in the inline metadata\n";
    let write = "   = note: `puy +99.0.0 lock tool.pas` writes puy `99.0.0` into `tool.pas.lock`; \
                 run the command again after it\n";
    let stderr = text(&dir.run(&["run", "tool.pas"], &[]).stderr);
    assert!(stderr.contains(&format!("{metadata}\n")), "{stderr}");
    dir.write("tool.pas.lock", &lock(own));
    let stderr = text(&dir.run(&["run", "tool.pas"], &[]).stderr);
    assert!(stderr.contains(&format!("{metadata}{write}\n")), "{stderr}");
    // To write the lock file, that it has a puy that would do does not help
    dir.write("tool.pas.lock", &lock("99.0.0"));
    let stderr = text(&dir.run(&["lock", "tool.pas"], &[]).stderr);
    let write = write.replace("; run the command again after it", "");
    assert!(stderr.contains(&format!("{metadata}{write}\n")), "{stderr}");
}

// A script whose metadata was raised already only has its lock file written again, with that puy.
#[test]
fn raised_metadata_is_not_lowered_for_a_dependency() {
    let dir = Dir::new("script-raised");
    let script = script_with_a_dependency("toolchain = \"99.1.0\"\n");
    dir.write("tool.pas", &script);
    dir.write("app/puy.toml", &package("99.0.0"));
    dir.write("tool.pas.lock", &lock(env!("CARGO_PKG_VERSION")));
    let stderr = text(&dir.run(&["run", "tool.pas"], &[]).stderr);
    let expected = "   = note: this package needs puy `99.0.0` or newer\n   = note: `puy +99.1.0 lock \
                    tool.pas` writes puy `99.1.0` into `tool.pas.lock`; run the command again after it\n\n";
    assert!(stderr.contains(expected), "{stderr}");
}

// The script of `-e` has no lock file to write: only the puy that runs it is named.
#[test]
fn script_without_a_file_has_no_lock_file() {
    let dir = Dir::new("script-eval");
    dir.write("app/puy.toml", &package("99.0.0"));
    let stderr = text(&dir.run(&["-e", &script_with_a_dependency("")], &[]).stderr);
    let expected = "   = note: this package needs puy `99.0.0` or newer\n   = note: `puy +99.0.0 …` runs \
                    the command with puy `99.0.0`\n\n";
    assert!(stderr.contains(expected), "{stderr}");
}

// The project is that of the file, also among options only the chosen version knows.
#[test]
fn project_of_the_file() {
    let dir = Dir::new("file");
    dir.install("0.0.1", fake());
    dir.write("other/puy.toml", &package("0.0.1"));
    dir.write("other/puy.lock", &lock("0.0.1"));
    dir.write("other/x.pas", "WriteLn('here');\n");
    for args in [
        &["check", "other/x.pas"][..],
        &["fmt", "other"],
        &["fmt", "--check", "other/x.pas"],
        &["build", "other/x.pas"],
        &["run", "--of-a-newer-puy", "value", "other/x.pas"],
        &["--of-a-newer-puy", "other/x.pas", "--", "app.pas"],
    ] {
        assert_eq!(dir.chosen(args), "0.0.1", "{args:?}");
    }
    assert_eq!(dir.chosen(&["run", "app.pas"]), "here");
    // For this version, the usage error stays
    let args = ["run", "--of-a-newer-puy", "app.pas"];
    assert!(dir.chosen(&args).starts_with("2 error: unknown option"));
}

// The commands about no project follow only what is named on the spot, and the internal ones and
// `toolchain` not even that.
#[test]
fn commands_that_stay() {
    let dir = Dir::new("stay");
    dir.install("0.0.1", fake());
    dir.write("puy.toml", &package("0.0.1"));
    dir.write("puy.lock", &lock("0.0.1"));
    let named = [("PUY_TOOLCHAIN", "0.0.1"), ("PUY_TEST_AS_RELEASED", "1")];
    let is_fake = |r: &Outcome| text(&r.stderr) == "puy 0.0.1\n";
    for args in [
        &["--version"][..],
        &["explain", "E2515"],
        &["cache", "info"],
    ] {
        assert!(!is_fake(&dir.run(args, &named[1..])), "{args:?}");
        assert!(is_fake(&dir.run(args, &named)), "{args:?}");
    }
    for args in [
        &["toolchain", "list"][..],
        &["__fetch"],
        &["__describe-extension", "none"],
    ] {
        assert!(!is_fake(&dir.run(args, &named)), "{args:?}");
    }
    // Those that the chosen version hands the command over to
    let this = puy();
    for (variable, value, chosen) in [
        ("PUY_DELEGATED", this, "here\n"),
        ("PUY_HANDED_OVER_BY", "other", "here\n"),
        ("PUY_DELEGATED", "other", ""),
    ] {
        let r = dir.run(&["run", "app.pas"], &[named[1], (variable, value)]);
        assert_eq!(is_fake(&r), chosen.is_empty(), "{variable}={value}");
        assert!(text(&r.stdout).contains(chosen), "{variable}={value}");
    }
    // A development build follows the project only for the tests
    let r = dir.run(&["run", "app.pas"], &[]);
    assert_eq!(text(&r.stdout), "here\n", "{}", text(&r.stderr));
    assert!(is_fake(&dir.run(&["run", "app.pas"], &named[..1])));
}

// A `puy` does not hand a command over for ever: here every version is this `puy`, which is never
// the version its folder says. The program sees nothing of it, and starts the same `puy` again.
#[test]
fn handed_over_at_most_twice() {
    let dir = Dir::new("twice");
    let program = "program App;\nuses System.SysUtils, Puy.OS, Puy.Runtime;\nbegin\n\
         \x20 WriteLn(GetExecutablePath);\n\
         \x20 WriteLn('switched [', GetEnvironmentVariable('PUY_SWITCHED'), ']');\nend.\n";
    dir.write("app.pas", program);
    dir.write("puy.toml", &package("0.0.1"));
    dir.write("puy.lock", &lock("0.0.1"));
    for version in ["0.0.1", "0.0.2"] {
        dir.install(version, Path::new(puy()));
    }
    let released = ("PUY_TEST_AS_RELEASED", "1");
    let r = dir.run(&["run", "app.pas"], &[released]);
    let out = text(&r.stdout);
    let mut lines = out.lines();
    let path = |line: Option<&str>| fs::canonicalize(line.unwrap_or_default()).ok();
    let expected = fs::canonicalize(dir.puy_of("0.0.1")).ok();
    assert_eq!(path(lines.next()), expected, "{out}{}", text(&r.stderr));
    assert_eq!(lines.next(), Some("switched []"));

    // Handed over twice already: it goes on, whatever is named
    let own = fs::canonicalize(puy()).unwrap();
    let run = |times: &str| {
        let switched = format!("{times}:{}", own.display());
        dir.run(
            &["run", "app.pas"],
            &[("PUY_SWITCHED", &switched), ("PUY_TOOLCHAIN", "0.0.2")],
        )
    };
    let first = |r: Outcome| path(text(&r.stdout).lines().next());
    assert_eq!(first(run("2")), Some(own.clone()));
    assert_eq!(first(run("1")), fs::canonicalize(dir.puy_of("0.0.2")).ok());
}

// A file that is no executable is an error, rather than a script of the shell: an empty one would
// succeed, and one that starts `puy` would be started again for ever.
#[test]
fn broken_puy_is_an_error() {
    let dir = Dir::new("broken");
    let file = dir.puy_of("0.0.1");
    let script = format!("#!/bin/sh\nexec '{}' \"$@\"\n", puy());
    for content in ["", "exit 0\n", &script] {
        dir.write(file.to_str().unwrap(), content);
        #[cfg(unix)]
        fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let r = dir.run(&["+0.0.1", "run", "app.pas"], &[]);
        assert_eq!(r.code, 1, "{content:?}");
        let expected = format!(
            "error[E2515]: cannot run puy `0.0.1` (`puy-home/toolchains/0.0.1/{}/puy{}`, required by \
             `+0.0.1`): it is not an executable of this system\n",
            host(),
            std::env::consts::EXE_SUFFIX
        );
        let stderr = text(&r.stderr);
        assert!(stderr.starts_with(&expected), "{content:?}: {stderr}");
    }
}

// The system's reason is given for an executable that it does not start.
#[cfg(unix)]
#[test]
fn puy_that_may_not_run_is_an_error() {
    let dir = Dir::new("no-permission");
    let file = dir.puy_of("0.0.1");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::copy(fake(), &file).unwrap();
    fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    let r = dir.run(&["+0.0.1", "run", "app.pas"], &[]);
    assert_eq!(r.code, 1);
    let stderr = text(&r.stderr);
    assert!(
        stderr.contains("`+0.0.1`): permission denied\n"),
        "{stderr}"
    );
}

/// The files of the archive of `version` for this computer, all but the notices the fake `puy`.
fn release_files(version: &str) -> Vec<(String, Vec<u8>)> {
    let bytes = fs::read(fake()).unwrap();
    let folder = format!("puy-{version}-{}", host());
    let file = |name: &str, bytes: &[u8]| (format!("{folder}/{name}"), bytes.to_vec());
    let exe = std::env::consts::EXE_SUFFIX;
    vec![
        file("LICENSE", b"license\n"),
        file(&format!("puy{exe}"), &bytes),
        file(&format!("puy-runtime{exe}"), &bytes),
        file(&format!("puy-stub{exe}"), b"the stub"),
    ]
}

fn release_name(version: &str) -> String {
    let suffix = if cfg!(windows) { ".zip" } else { ".tar.gz" };
    format!("puy-{version}-{}{suffix}", host())
}

/// A ZIP archive of `files`, stored.
fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let at = out.len() as u32;
        let mut header = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        header.extend(puy_stdlib_ext::gzip::crc32(data).to_le_bytes());
        header.extend((data.len() as u32).to_le_bytes());
        header.extend((data.len() as u32).to_le_bytes());
        header.extend((name.len() as u32).to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&header);
        out.extend(name.as_bytes());
        out.extend(data);
        list.extend(b"PK\x01\x02\x14\0");
        list.extend(&header);
        list.extend([0; 10]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

impl Dir {
    /// Puts the release of `version`, with `files`, in the mirror; it is the latest one.
    fn release(&self, version: &str, files: &[(String, Vec<u8>)]) {
        let name = release_name(version);
        let archive = if cfg!(windows) {
            zip(files)
        } else {
            tar_gz(files)
        };
        let sums = format!("{}  {name}\n", sha256_hex(&archive));
        self.write(&format!("mirror/download/v{version}/SHA256SUMS"), &sums);
        self.write("mirror/latest/download/SHA256SUMS", &sums);
        fs::write(
            self.0.join(format!("mirror/download/v{version}/{name}")),
            archive,
        )
        .unwrap();
    }

    /// Runs a released `puy` with the mirror.
    fn fetch(&self, args: &[&str], env: &[(&str, &str)]) -> Outcome {
        let mut all = vec![
            ("PUY_TEST_AS_RELEASED", "1"),
            ("PUY_TOOLCHAIN_MIRROR", "mirror"),
        ];
        all.extend(env);
        self.run(args, &all)
    }

    /// The names in the folder of `version` for this computer, or of what is in the toolchains.
    fn names(&self, path: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.0.join("puy-home/toolchains").join(path)) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

/// The names of an installed version.
fn installed_names() -> Vec<String> {
    let exe = std::env::consts::EXE_SUFFIX;
    let mut names = ["puy", "puy-runtime", "puy-stub"]
        .map(|n| format!("{n}{exe}"))
        .to_vec();
    names.extend(["LICENSE", "describe.json"].map(str::to_string));
    names.sort();
    names
}

// The version the project needs is fetched when it is not there, and the command goes on with it;
// the next one finds it. The JSON of a command stays alone on the standard error.
#[test]
fn missing_version_is_fetched() {
    let dir = Dir::new("fetched");
    dir.release("0.0.1", &release_files("0.0.1"));
    dir.write("puy.toml", &package("0.0.1"));
    dir.write("puy.lock", &lock("0.0.1"));
    let run = &["run", "app.pas"][..];
    let r = dir.fetch(run, &[]);
    let downloading = format!(
        "downloading puy 0.0.1 for `{}` (required by `puy.lock`)\n",
        host()
    );
    assert_eq!(text(&r.stderr), format!("{downloading}puy 0.0.1\n"));
    assert_eq!(r.code, 0);
    assert_eq!(
        dir.names("0.0.1"),
        ["last-used".to_string(), host()],
        "nothing is left over"
    );
    assert_eq!(dir.names(&format!("0.0.1/{}", host())), installed_names());
    let r = dir.run(run, &[("PUY_TEST_AS_RELEASED", "1")]);
    assert_eq!(text(&r.stderr), "puy 0.0.1\n");

    fs::remove_dir_all(dir.0.join("puy-home")).unwrap();
    let r = dir.fetch(&["check", "--format", "json", "app.pas"], &[]);
    assert_eq!(text(&r.stderr), "puy 0.0.1\n");
    // A directory is no network
    fs::remove_dir_all(dir.0.join("puy-home")).unwrap();
    let r = dir.fetch(run, &[("PUY_OFFLINE", "1")]);
    assert_eq!(text(&r.stderr), format!("{downloading}puy 0.0.1\n"));
}

// Without a version at hand that `toolchain` allows, the lowest one is fetched, not the latest.
#[test]
fn lowest_version_is_fetched() {
    let dir = Dir::new("lowest");
    dir.release("99.0.0", &release_files("99.0.0"));
    dir.release("99.1.0", &release_files("99.1.0"));
    dir.write("puy.toml", &package("99.0.0"));
    let r = dir.fetch(&["run", "app.pas"], &[]);
    let stderr = text(&r.stderr);
    assert!(stderr.ends_with("`puy.toml`)\npuy 99.0.0\n"), "{stderr}");
}

// `latest` is the version the mirror says, and the `puy` of the command names that version.
#[test]
fn latest_version_is_looked_up() {
    let dir = Dir::new("latest");
    dir.release("0.0.1", &release_files("0.0.1"));
    dir.release("0.0.2", &release_files("0.0.2"));
    for (args, env) in [
        (&["+latest", "run", "app.pas"][..], None),
        (&["run", "app.pas"], Some(("PUY_TOOLCHAIN", "latest"))),
    ] {
        let r = dir.fetch(args, env.as_slice());
        let stderr = text(&r.stderr);
        assert!(stderr.ends_with("puy 0.0.2\n"), "{stderr}");
        assert!(text(&r.stdout).contains("toolchain 0.0.2\n"));
    }
    // It is this one
    dir.release(puy_core::VERSION, &[]);
    let r = dir.fetch(&["+latest", "run", "app.pas"], &[]);
    assert_eq!(text(&r.stdout), "here\n", "{}", text(&r.stderr));
}

// An archive that is not the one of `SHA256SUMS`, or not of that version for this computer, installs
// nothing, and the command is not done.
#[test]
fn bad_releases_install_nothing() {
    let name = release_name("0.0.1");
    let folder = format!("puy-0.0.1-{}", host());
    let runtime = format!("puy-runtime{}", std::env::consts::EXE_SUFFIX);
    let without = |file: &str| {
        let mut files = release_files("0.0.1");
        files.retain(|(n, _)| !n.ends_with(&format!("/{file}")));
        files
    };
    let mut outside = release_files("0.0.1");
    outside.push(("other/x".to_string(), Vec::new()));
    for (idx, (files, damage, describes, why)) in [
        (
            release_files("0.0.1"),
            true,
            "0.0.1",
            format!("`{name}` does not match its SHA-256 in `SHA256SUMS`"),
        ),
        (
            without(&runtime),
            false,
            "0.0.1",
            format!("`{name}` has no `{folder}/{runtime}`"),
        ),
        (
            outside,
            false,
            "0.0.1",
            format!("`{name}` has `other/x` outside the folder `{folder}/`"),
        ),
        (
            release_files("0.0.1"),
            false,
            "0.0.2",
            format!(
                "`{name}`: its `{runtime} --describe` does not describe the runtime of puy 0.0.1 for `{}`",
                host()
            ),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let dir = Dir::new(&format!("bad-release-{idx}"));
        dir.release("0.0.1", &files);
        if damage {
            let path = dir.0.join(format!("mirror/download/v0.0.1/{name}"));
            let mut bytes = fs::read(&path).unwrap();
            bytes.push(0);
            fs::write(&path, bytes).unwrap();
        }
        let env = [("FAKE_DESCRIBES", describes)];
        let r = dir.fetch(&["+0.0.1", "run", "app.pas"], &env);
        assert_eq!(r.code, 1, "{idx}");
        let stderr = text(&r.stderr);
        let expected = format!(
            "error[E2515]: puy `0.0.1` is not installed (required by `+0.0.1`), and it cannot be \
             fetched from `mirror`: {why}\n"
        );
        assert!(stderr.contains(&expected), "{idx}: {stderr}");
        assert_eq!(text(&r.stdout), "", "{idx}");
        assert_eq!(dir.names(""), [""; 0], "{idx}");
        let r = dir.fetch(&["toolchain", "install", "0.0.1"], &env);
        assert_eq!(r.code, 1, "{idx}");
        let expected = format!("error[E2515]: cannot fetch puy `0.0.1` from `mirror`: {why}\n");
        assert!(text(&r.stderr).starts_with(&expected), "{idx}: {}", text(&r.stderr));
    }
}

// A folder with the runtime, which `puy build` may be using, is completed: its files stay.
#[test]
fn puy_is_added_to_the_runtime() {
    let dir = Dir::new("added");
    dir.release("0.0.1", &release_files("0.0.1"));
    let runtime = dir
        .puy_of("0.0.1")
        .with_file_name(format!("puy-runtime{}", std::env::consts::EXE_SUFFIX));
    dir.write(runtime.to_str().unwrap(), "in use");
    dir.write(
        runtime.with_file_name("describe.json").to_str().unwrap(),
        "{}",
    );
    let r = dir.fetch(&["+0.0.1", "run", "app.pas"], &[]);
    assert!(
        text(&r.stderr).ends_with("puy 0.0.1\n"),
        "{}",
        text(&r.stderr)
    );
    assert_eq!(fs::read(&runtime).unwrap(), b"in use");
    assert_eq!(dir.names(&format!("0.0.1/{}", host())), installed_names());
    assert_eq!(dir.names("0.0.1"), ["last-used".to_string(), host()]);
}

// What a fetch that was stopped left in the folder is replaced.
#[test]
fn leftovers_are_replaced() {
    let dir = Dir::new("leftovers");
    dir.release("0.0.1", &release_files("0.0.1"));
    let left = dir.puy_of("0.0.1").with_file_name("LICENSE");
    dir.write(left.to_str().unwrap(), "old");
    let r = dir.fetch(&["+0.0.1", "run", "app.pas"], &[]);
    assert!(
        text(&r.stderr).ends_with("puy 0.0.1\n"),
        "{}",
        text(&r.stderr)
    );
    assert_eq!(fs::read(&left).unwrap(), b"license\n");
    assert_eq!(dir.names(&format!("0.0.1/{}", host())), installed_names());
}

// Commands that fetch the same version at the same time all go on with it, also next to a runtime
// that is there.
#[test]
fn version_fetched_at_the_same_time() {
    for with_runtime in [false, true] {
        let dir = Dir::new(&format!("same-time-{with_runtime}"));
        dir.release("0.0.1", &release_files("0.0.1"));
        if with_runtime {
            let runtime = format!("puy-runtime{}", std::env::consts::EXE_SUFFIX);
            let path = dir.puy_of("0.0.1").with_file_name(runtime);
            dir.write(path.to_str().unwrap(), "in use");
        }
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let r = dir.fetch(&["+0.0.1", "run", "app.pas"], &[]);
                    let stderr = text(&r.stderr);
                    assert!(stderr.ends_with("puy 0.0.1\n"), "{with_runtime}: {stderr}");
                    assert_eq!(r.code, 0);
                });
            }
        });
        assert_eq!(
            dir.names("0.0.1"),
            ["last-used".to_string(), host()],
            "{with_runtime}"
        );
        assert_eq!(dir.names(&format!("0.0.1/{}", host())), installed_names());
    }
}

// `puy toolchain install` puts a version there ahead of time, whatever `PUY_TOOLCHAIN_FETCH` says.
#[test]
fn install_a_version() {
    let dir = Dir::new("install");
    dir.release("0.0.1", &release_files("0.0.1"));
    let off = ("PUY_TOOLCHAIN_FETCH", "0");
    let r = dir.fetch(&["+0.0.1", "run", "app.pas"], &[off]);
    assert_eq!(r.code, 1);
    let folder = format!("puy-home/toolchains/0.0.1/{}", host());
    let r = dir.fetch(&["toolchain", "install", "0.0.1"], &[off]);
    assert_eq!(
        text(&r.stderr),
        format!("installed puy `0.0.1` in `{folder}`\n")
    );
    let r = dir.fetch(&["toolchain", "install", "latest"], &[off]);
    assert_eq!(
        text(&r.stderr),
        format!("puy `0.0.1` is already in `{folder}`\n")
    );
    let r = dir.fetch(
        &["toolchain", "install", "0.0.1", "--format", "json"],
        &[off],
    );
    let expected = format!(
        "{{\"schema\":\"puy.toolchain/1\",\"command\":\"install\",\"version\":\"0.0.1\",\
         \"targets\":[{{\"target\":\"{}\",\"path\":\"{folder}\",\"fetched\":false}}]}}\n",
        host()
    );
    assert_eq!(text(&r.stdout), expected);
    let r = dir.fetch(&["+0.0.1", "run", "app.pas"], &[off]);
    assert_eq!(text(&r.stderr), "puy 0.0.1\n");
}

// The runtime of another version is installed for its `puy`, and only what makes it one is asked of
// the archive: that version knows what else it needs.
#[test]
fn install_the_runtime_of_a_version() {
    let dir = Dir::new("install-runtime");
    let folder = "puy-runtime-0.0.1-web";
    let archive = tar_gz(&[
        (
            format!("{folder}/describe.json"),
            br#"{"version":"0.0.1","target":"web"}"#.to_vec(),
        ),
        (format!("{folder}/puy-runtime.wasm"), b"wasm".to_vec()),
    ]);
    let sums = format!("{}  {folder}.tar.gz\n", sha256_hex(&archive));
    dir.write("mirror/download/v0.0.1/SHA256SUMS", &sums);
    let path = format!("mirror/download/v0.0.1/{folder}.tar.gz");
    fs::write(dir.0.join(path), archive).unwrap();
    let r = dir.fetch(&["toolchain", "install", "0.0.1", "--target", "web"], &[]);
    assert_eq!(
        text(&r.stderr),
        "installed the runtime of puy `0.0.1` for `web` in `puy-home/toolchains/0.0.1/web`\n"
    );
    assert_eq!(
        dir.names("0.0.1/web"),
        ["describe.json", "puy-runtime.wasm"]
    );
    assert_eq!(dir.names("0.0.1"), ["last-used", "web"]);
    // Of `all`, those the release has
    let r = dir.fetch(&["toolchain", "install", "0.0.1", "--target", "all"], &[]);
    assert_eq!(
        text(&r.stderr),
        "the runtime of puy `0.0.1` for `web` is already in `puy-home/toolchains/0.0.1/web`\n"
    );
    assert_eq!(r.code, 0);
}

// The runtime for `puy build` is added to a folder with a `puy`, which may be the one that runs.
#[test]
fn runtime_is_added_to_the_puy() {
    let dir = Dir::new("runtime-added");
    dir.install(puy_core::VERSION, fake());
    let exe = std::env::consts::EXE_SUFFIX;
    let folder = format!("puy-runtime-{}-{}", puy_core::VERSION, host());
    let (os, cpu) = (std::env::consts::OS, std::env::consts::ARCH);
    let description = format!(
        "{{\"version\":\"{}\",\"target\":\"native-{os}-{cpu}\"}}",
        puy_core::VERSION
    );
    let file = |name: &str, data: &[u8]| (format!("{folder}/{name}"), data.to_vec());
    let archive = tar_gz(&[
        file("describe.json", description.as_bytes()),
        file(&format!("puy-runtime{exe}"), b"runtime"),
        file(&format!("puy-stub{exe}"), b"stub"),
    ]);
    let release = format!("mirror/download/v{}", puy_core::VERSION);
    let sums = format!("{}  {folder}.tar.gz\n", sha256_hex(&archive));
    dir.write(&format!("{release}/SHA256SUMS"), &sums);
    fs::write(dir.0.join(format!("{release}/{folder}.tar.gz")), archive).unwrap();
    let r = dir.fetch(&["toolchain", "install", "--target", &host()], &[]);
    assert_eq!(r.code, 0, "{}", text(&r.stderr));
    let mut expected = installed_names();
    expected.retain(|n| n != "LICENSE");
    let names = dir.names(&format!("{}/{}", puy_core::VERSION, host()));
    assert_eq!(names, expected);
}

/// What a released `puy` writes for `puy toolchain list`, but the first line.
fn list(dir: &Dir, env: &[(&str, &str)]) -> String {
    let mut all = vec![("PUY_TEST_AS_RELEASED", "1")];
    all.extend(env);
    let r = dir.run(&["toolchain", "list"], &all);
    assert_eq!((r.code, text(&r.stderr)), (0, String::new()));
    let out = text(&r.stdout);
    let first = "toolchains `puy-home/toolchains`\n";
    out.strip_prefix(first).expect(&out).to_string()
}

// The versions are listed with what they have, and the last line says which one the working directory
// is for, and why; one that is not at hand is not fetched.
#[test]
fn list_shows_the_versions_and_the_choice() {
    let dir = Dir::new("list");
    let v = puy_core::VERSION;
    let this = format!("  {v} (this puy): puy\n");
    assert_eq!(
        list(&dir, &[]),
        format!("{this}chosen here: {v} (this puy)\n")
    );
    dir.install("0.0.1", fake());
    dir.install("99.0.0", fake());
    dir.write("puy-home/toolchains/0.0.1/web/puy-runtime.wasm", "");
    dir.write("puy-home/toolchains/0.0.3/web/puy-runtime.wasm", "");
    // Nothing of a version
    fs::create_dir_all(dir.0.join("puy-home/toolchains/0.0.4/web")).unwrap();
    let versions = format!("  99.0.0: puy\n{this}  0.0.3: no puy, web\n  0.0.1: puy, web\n");
    dir.write("puy.toml", &package("0.0.1"));
    let chosen = |env: &[(&str, &str)]| {
        let out = list(&dir, env);
        let line = out.strip_prefix(&versions).expect(&out);
        line.trim_end().to_string()
    };
    assert_eq!(chosen(&[]), "chosen here: 99.0.0 (required by `puy.toml`)");
    dir.write("puy.lock", &lock("0.0.1"));
    assert_eq!(chosen(&[]), "chosen here: 0.0.1 (required by `puy.lock`)");
    dir.write("puy.lock", &lock(v));
    assert_eq!(
        chosen(&[]),
        format!("chosen here: {v} (required by `puy.lock`)")
    );
    // Its runtime is not its `puy`; and the release is there to fetch
    dir.release("0.0.3", &release_files("0.0.3"));
    dir.write("puy.lock", &lock("0.0.3"));
    let mirror = ("PUY_TOOLCHAIN_MIRROR", "mirror");
    assert_eq!(
        chosen(&[mirror]),
        "chosen here: 0.0.3 (required by `puy.lock`), not installed"
    );
    assert_eq!(
        chosen(&[mirror, ("PUY_TOOLCHAIN", "latest")]),
        "chosen here: latest (required by `PUY_TOOLCHAIN=latest`), not looked up"
    );
    assert_eq!(
        chosen(&[("PUY_TOOLCHAIN", "local")]),
        format!("chosen here: {v} (required by `PUY_TOOLCHAIN=local`)")
    );
    assert_eq!(dir.names("0.0.3"), ["web"]);
}

// The JSON of the list says the same; the version of `latest` is not known.
#[test]
fn list_as_json() {
    let dir = Dir::new("list-json");
    let v = puy_core::VERSION;
    dir.install("0.0.1", fake());
    dir.write("puy-home/toolchains/0.0.2/web/puy-runtime.wasm", "");
    dir.write("puy.toml", &package("0.0.1"));
    dir.write("puy.lock", &lock("0.0.2"));
    for (choice, chosen) in [
        (
            "",
            r#"{"version":"0.0.2","by":"puy.lock","installed":false}"#,
        ),
        (
            "0.0.1",
            r#"{"version":"0.0.1","by":"PUY_TOOLCHAIN=0.0.1","installed":true}"#,
        ),
        (
            "latest",
            r#"{"version":null,"by":"PUY_TOOLCHAIN=latest","installed":null}"#,
        ),
    ] {
        let env = [("PUY_TEST_AS_RELEASED", "1"), ("PUY_TOOLCHAIN", choice)];
        let r = dir.run(&["toolchain", "list", "--format", "json"], &env);
        let expected = format!(
            "{{\"schema\":\"puy.toolchain/1\",\"command\":\"list\",\"toolchains\":\"puy-home/toolchains\",\
             \"versions\":[{{\"version\":\"{v}\",\"current\":true,\"puy\":true,\"targets\":[]}},\
             {{\"version\":\"0.0.2\",\"current\":false,\"puy\":false,\"targets\":[\"web\"]}},\
             {{\"version\":\"0.0.1\",\"current\":false,\"puy\":true,\"targets\":[]}}],\
             \"chosen\":{chosen}}}\n"
        );
        assert_eq!(text(&r.stdout), expected, "{choice}");
    }
}

/// The versions with a folder in the toolchains.
fn folders(dir: &Dir) -> Vec<String> {
    dir.names("")
}

// The versions named are removed whole, with their runtimes, and with what an earlier removal left.
#[test]
fn remove_versions() {
    let dir = Dir::new("remove");
    for version in ["0.0.1", "0.0.2", "0.0.3-rc.1"] {
        dir.write(
            &format!("puy-home/toolchains/{version}/web/puy-runtime.wasm"),
            "wasm",
        );
    }
    dir.write("puy-home/toolchains/.0.0.9.del12/web/puy-stub.wasm", "");
    dir.write("puy-home/toolchains/.0.0.9.other", "");
    let args = ["toolchain", "remove", "0.0.1", "0.0.3-rc.1", "0.0.1"];
    let r = dir.run(&args, &[]);
    assert_eq!(
        text(&r.stderr),
        "removed `0.0.1` (4 B) from `puy-home/toolchains`\n\
         removed `0.0.3-rc.1` (4 B) from `puy-home/toolchains`\n"
    );
    assert_eq!(r.code, 0);
    assert_eq!(folders(&dir), [".0.0.9.other", "0.0.2"]);
    let r = dir.run(&["toolchain", "remove", "0.0.2", "--format", "json"], &[]);
    assert_eq!(
        text(&r.stdout),
        "{\"schema\":\"puy.toolchain/1\",\"command\":\"remove\",\"toolchains\":\"puy-home/toolchains\",\
         \"removed\":[{\"version\":\"0.0.2\",\"bytes\":4}]}\n"
    );
    assert_eq!(folders(&dir), [".0.0.9.other"]);
}

// Nothing is removed when one of the versions is not there, or is that of this puy.
#[test]
fn remove_all_or_nothing() {
    let dir = Dir::new("remove-nothing");
    let v = puy_core::VERSION;
    for version in ["0.0.1", "0.0.2", v] {
        dir.write(
            &format!("puy-home/toolchains/{version}/web/puy-runtime.wasm"),
            "",
        );
    }
    let r = dir.run(&["toolchain", "remove", "0.0.1", "0.0.3"], &[]);
    let missing = format!(
        "error[E2515]: cannot remove `0.0.3` from `puy-home/toolchains`: it is not there\n  \
         = note: the versions there are `{v}`, `0.0.2`, `0.0.1`\n"
    );
    assert_eq!((r.code, text(&r.stderr)), (1, missing));
    let r = dir.run(&["toolchain", "remove", "0.0.1", v], &[]);
    let this = format!(
        "error[E2515]: cannot remove `{v}` from `puy-home/toolchains`: it is the version of this puy\n"
    );
    assert_eq!((r.code, text(&r.stderr)), (1, this));
    assert_eq!(folders(&dir), ["0.0.1", "0.0.2", v]);
}

// The version of the `puy` the user started is told to the chosen one, and by it to what it starts,
// and stays as that of this puy does.
#[test]
fn version_of_the_entry_stays() {
    let dir = Dir::new("entry");
    dir.install("0.0.1", fake());
    let entry = |env: &[(&str, &str)]| {
        let out = text(&dir.run(&["+0.0.1", "run", "app.pas"], env).stdout);
        let line = out.lines().find_map(|l| l.strip_prefix("entry "));
        line.expect(&out).to_string()
    };
    assert_eq!(entry(&[]), puy_core::VERSION);
    let env = [("PUY_ENTRY_VERSION", "0.0.2")];
    assert_eq!(entry(&env), "0.0.2");

    for version in ["0.0.1", "0.0.2"] {
        let used = format!("puy-home/toolchains/{version}/last-used");
        dir.write(&used, "");
        days_ago(&dir.0.join(used), 100);
    }
    let r = dir.run(&["toolchain", "remove", "0.0.2"], &env);
    let expected = "error[E2515]: cannot remove `0.0.2` from `puy-home/toolchains`: it is the version of \
                    the puy that started this one\n";
    assert_eq!((r.code, text(&r.stderr)), (1, expected.to_string()));
    assert_eq!(dir.run(&["toolchain", "prune"], &env).code, 0);
    assert_eq!(folders(&dir), ["0.0.2"]);
}

// A version whose `puy` runs is removed. Windows keeps the file of what runs: it stays under another
// name, which is said, until the next removal.
#[test]
fn remove_a_version_that_runs() {
    let dir = Dir::new("remove-running");
    dir.install("0.0.1", fake());
    let mut command = dir.command(&["+0.0.1", "run", "app.pas"], &[]);
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    // It started once it wrote a line, and waits for its standard input
    let mut line = String::new();
    let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
    std::io::BufRead::read_line(&mut out, &mut line).unwrap();
    let r = dir.run(&["toolchain", "remove", "0.0.1"], &[]);
    drop(child.stdin.take());
    std::io::Read::read_to_string(&mut out, &mut line).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(0));
    let stderr = text(&r.stderr);
    assert_eq!(r.code, 0, "{stderr}");
    assert!(stderr.starts_with("removed `0.0.1` ("), "{stderr}");
    let note = "  = note: files of `0.0.1` that are in use stay until the next `puy toolchain remove` or \
                `prune`\n";
    assert_eq!(stderr.ends_with(note), cfg!(windows), "{stderr}");
    let versions = folders(&dir).into_iter().filter(|n| !n.starts_with('.'));
    assert_eq!(versions.collect::<Vec<_>>(), [""; 0]);
    // The system may look at the file for a moment after the end
    for _ in 0..50 {
        assert_eq!(dir.run(&["toolchain", "prune"], &[]).code, 0);
        if folders(&dir).is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(folders(&dir), [""; 0], "nothing is left");
}

// A version that cannot be removed stays whole, and the others are removed all the same.
#[cfg(windows)]
#[test]
fn remove_a_version_with_an_open_file() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Dir::new("remove-open");
    for version in ["0.0.1", "0.0.2"] {
        let runtime = format!("puy-home/toolchains/{version}/web/puy-runtime.wasm");
        dir.write(&runtime, "wasm");
    }
    let runtime = dir.0.join("puy-home/toolchains/0.0.1/web/puy-runtime.wasm");
    // For others to read only
    const FILE_SHARE_READ: u32 = 1;
    let mut options = fs::File::options();
    let open = options.read(true).share_mode(FILE_SHARE_READ);
    let open = open.open(&runtime).unwrap();
    let r = dir.run(&["toolchain", "remove", "0.0.1", "0.0.2"], &[]);
    drop(open);
    let stderr = text(&r.stderr);
    assert_eq!(r.code, 1, "{stderr}");
    let error = "error[E2515]: cannot remove `0.0.1` from `puy-home/toolchains`: ";
    assert!(stderr.starts_with(error), "{stderr}");
    let rest = "  = note: Windows does not move a folder with an open file: end what uses it, and try \
                again\nremoved `0.0.2` (4 B) from `puy-home/toolchains`\n";
    assert!(stderr.ends_with(rest), "{stderr}");
    assert!(runtime.is_file());
    assert_eq!(folders(&dir), ["0.0.1"]);
}

// Of a version that is a link, only the link is removed.
#[cfg(unix)]
#[test]
fn remove_a_link() {
    let dir = Dir::new("remove-link");
    dir.write("mine/web/puy-runtime.wasm", "wasm");
    fs::create_dir_all(dir.0.join("puy-home/toolchains")).unwrap();
    let link = dir.0.join("puy-home/toolchains/0.0.1");
    std::os::unix::fs::symlink(dir.0.join("mine"), &link).unwrap();
    let r = dir.run(&["toolchain", "remove", "0.0.1"], &[]);
    assert_eq!(r.code, 0, "{}", text(&r.stderr));
    assert_eq!(folders(&dir), [""; 0]);
    let kept = fs::read(dir.0.join("mine/web/puy-runtime.wasm")).unwrap();
    assert_eq!(kept, b"wasm");
}

/// Sets the time of the file `path` to `days` days ago.
fn days_ago(path: &Path, days: u64) {
    let t = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 24 * 60 * 60);
    let mut file = fs::File::options();
    // The time of a folder is set through a handle to read on Unix
    if path.is_dir() {
        file.read(true);
    } else {
        file.write(true);
    }
    file.open(path).unwrap().set_modified(t).unwrap();
}

// The versions not used for the days given are removed, whatever they have, but never the runtimes
// of this puy.
#[test]
fn prune_removes_the_unused_versions() {
    let dir = Dir::new("prune");
    let v = puy_core::VERSION;
    for (version, days) in [("0.0.1", 91), ("0.0.2", 89), ("0.0.3", 20), (v, 400)] {
        let folder = format!("puy-home/toolchains/{version}");
        dir.write(&format!("{folder}/web/puy-runtime.wasm"), "wasm");
        dir.write(&format!("{folder}/last-used"), "");
        days_ago(&dir.0.join(format!("{folder}/last-used")), days);
    }
    let r = dir.run(&["toolchain", "prune"], &[]);
    assert_eq!(
        text(&r.stderr),
        "removed `0.0.1` (4 B) from `puy-home/toolchains`\n"
    );
    assert_eq!(r.code, 0);
    let args = ["toolchain", "prune", "--max-age", "30", "--format", "json"];
    assert_eq!(
        text(&dir.run(&args, &[]).stdout),
        "{\"schema\":\"puy.toolchain/1\",\"command\":\"prune\",\"toolchains\":\"puy-home/toolchains\",\
         \"removed\":[{\"version\":\"0.0.2\",\"bytes\":4}]}\n"
    );
    assert_eq!(folders(&dir), ["0.0.3", v]);
}

// Without `last-used`, the time of the folder counts.
#[cfg(unix)]
#[test]
fn prune_by_the_time_of_the_folder() {
    let dir = Dir::new("prune-folder");
    for (version, days) in [("0.0.1", 91), ("0.0.2", 89)] {
        dir.write(
            &format!("puy-home/toolchains/{version}/web/puy-runtime.wasm"),
            "",
        );
        let folder = dir.0.join("puy-home/toolchains").join(version);
        days_ago(&folder, days);
    }
    assert_eq!(dir.run(&["toolchain", "prune"], &[]).code, 0);
    assert_eq!(folders(&dir), ["0.0.2"]);
}

// Handing a command over to a version, and installing one that is there, count as its use.
#[test]
fn use_is_recorded() {
    let dir = Dir::new("last-used");
    dir.install("0.0.1", fake());
    let used = dir.0.join("puy-home/toolchains/0.0.1/last-used");
    let is_new = || {
        let time = fs::metadata(&used).unwrap().modified().unwrap();
        time.elapsed().is_ok_and(|age| age.as_secs() < 3600)
    };
    assert_eq!(dir.run(&["+0.0.1", "run", "app.pas"], &[]).code, 0);
    assert!(is_new(), "made");
    days_ago(&used, 2);
    // The list is no use of it
    list(&dir, &[]);
    assert!(!is_new(), "list");
    assert_eq!(dir.run(&["+0.0.1", "run", "app.pas"], &[]).code, 0);
    assert!(is_new(), "run");
    days_ago(&used, 2);
    assert_eq!(dir.run(&["toolchain", "install", "0.0.1"], &[]).code, 0);
    assert!(is_new(), "install");
}
