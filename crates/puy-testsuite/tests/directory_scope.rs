//! The names and the links of `TDirectoryScope` on the file system of the OS
//! (`docs/spec/stdlib/Puy.Paths/TDirectoryScope.md`): the programs of
//! `tests/golden/host/directory_scope.pas` and `directory_scope_delete_tree.pas`, and that of the
//! archives extracted through one (`archive_extract_links.pas`), run in a real directory must give
//! the same output as in `TMemoryFileSystem`, in each way the host looks names up.

#![cfg(not(target_family = "wasm"))]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use puy_core::source::MemorySourceProvider;
use puy_host::{Fs, HostFuture, OutStream, ready};
use puy_runtime_native::StdFs;

struct Output(Arc<Mutex<Vec<u8>>>);

impl puy_host::Console for Output {
    fn write(&mut self, _stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        self.0.lock().expect("the output").extend_from_slice(bytes);
        ready(Ok(()))
    }

    fn read(&mut self, _max: usize) -> HostFuture<Vec<u8>> {
        ready(Ok(Vec::new()))
    }
}

/// A golden case's file.
fn golden(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/host");
    let text = std::fs::read_to_string(path.join(name)).expect("the golden case");
    text.replace("\r\n", "\n")
}

/// What the program of the golden case `name` prints when it works in `root` on `fs`.
fn run(name: &str, fs: Box<dyn Fs>, root: &Path) -> String {
    let opts = puy_core::driver::CompileOptions {
        extensions: puy_runtime_native::extensions(),
        ..Default::default()
    };
    let out = puy_core::driver::compile(
        &format!("{name}.pas"),
        golden(&format!("{name}.pas")).into(),
        &mut MemorySourceProvider::new(),
        &opts,
    );
    let module = out
        .module
        .unwrap_or_else(|| panic!("{:?}", out.diagnostics));
    let module = puy_core::bytecode::Module::decode(&module, puy_core::VERSION).expect("module");
    let reactor = puy_runtime_native::Reactor::new().expect("reactor");
    let config = puy_core::vm::IsolateConfig {
        extensions: puy_runtime_native::extensions(),
        ..Default::default()
    };
    let output = Arc::new(Mutex::new(Vec::new()));
    let mut host = puy_runtime_native::host_set(Some(&reactor));
    host.console = Some(Box::new(Output(Arc::clone(&output))));
    host.fs = Some(fs);
    // `/` on Windows too, as the program joins its names
    let root = root.to_str().expect("a UTF-8 path").replace('\\', "/");
    let result = puy_runtime_native::run_module(
        Arc::new(module),
        host,
        reactor,
        config,
        std::iter::once(name.to_string())
            .chain([root])
            .chain(cfg!(windows).then(|| "without FollowOutside".to_string()))
            .collect(),
        |_| {},
        None,
    );
    let text = String::from_utf8(output.lock().expect("the output").clone()).expect("UTF-8");
    match result {
        Ok(puy_runtime_native::RunResult::Exit { program, .. }) => assert!(
            matches!(program.kind, puy_core::vm::ExitKind::Code(0)),
            "{program:?}\n{text}"
        ),
        Ok(puy_runtime_native::RunResult::Fatal(e)) => panic!("{e:?}\n{text}"),
        Err(e) => panic!("{e:?}\n{text}"),
    }
    text
}

fn work_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create the test directory");
    dir
}

/// Compares the lines of the case, up to the part that installs file systems.
fn check(fs: Box<dyn Fs>, name: &str) {
    let expected = golden("directory_scope.out");
    let expected = expected
        .split_once("=== the same without")
        .expect("the last part")
        .0;
    let (checked, rest) = expected
        .split_once("=== FollowOutside")
        .expect("the part that follows links");
    let words = rest.find("=== the words").expect("the part of the words");
    let expected = if cfg!(windows) {
        format!("{checked}{}", &rest[words..])
    } else {
        expected.to_string()
    };
    let found = run("directory_scope", fs, &work_dir(name));
    assert!(expected.lines().count() > 200);
    compare(&found, &expected);
}

/// The same for the case of `DeleteTree`.
fn check_delete_tree(fs: Box<dyn Fs>, name: &str) {
    let expected = golden("directory_scope_delete_tree.out");
    let expected = expected
        .split_once("=== the same without")
        .expect("the last part")
        .0;
    let found = run("directory_scope_delete_tree", fs, &work_dir(name));
    compare(&found, expected);
}

fn compare(found: &str, expected: &str) {
    // All that differ at once: the runs on other systems are far away
    let different: Vec<_> = (1..)
        .zip(found.lines().zip(expected.lines()))
        .filter(|(_, (found, expected))| found != expected)
        .collect();
    assert!(
        different.is_empty(),
        "line, (found, expected): {different:#?}"
    );
    assert_eq!(found.lines().count(), expected.lines().count());
}

/// Whether this user may create symbolic links, which the program needs; the CI must.
#[cfg(windows)]
fn can_link() -> bool {
    let probe = work_dir("directory_scope_probe");
    // ERROR_PRIVILEGE_NOT_HELD
    let link = std::os::windows::fs::symlink_file("x", probe.join("link"));
    if link.is_err_and(|e| e.raw_os_error() == Some(1314)) {
        assert!(
            std::env::var_os("CI").is_none(),
            "the CI runner cannot create symbolic links"
        );
        eprintln!("skipped: this user may not create symbolic links");
        return false;
    }
    true
}

// The host's own way: `openat2` on Linux, one part after the other on macOS and Windows.
#[test]
fn the_host_agrees_with_the_memory_file_system() {
    #[cfg(windows)]
    if !can_link() {
        return;
    }
    check(Box::new(StdFs::default()), "directory_scope_host");
}

// The way without `openat2`, for an older Linux and for containers that forbid the call.
#[cfg(unix)]
#[test]
fn a_lookup_part_by_part_agrees() {
    let fs = StdFs::default().walking_scopes();
    check(Box::new(fs), "directory_scope_walk");
}

// What is deleted and what stays, by the deletion of the host itself.
#[test]
fn deleting_trees_agrees() {
    #[cfg(windows)]
    if !can_link() {
        return;
    }
    check_delete_tree(Box::new(StdFs::default()), "directory_scope_delete_tree");
}

// The way without `openat2`.
#[cfg(unix)]
#[test]
fn deleting_trees_part_by_part_agrees() {
    let fs = StdFs::default().walking_scopes();
    check_delete_tree(Box::new(fs), "directory_scope_delete_tree_walk");
}

// What `System.Zip` and `Puy.Tar` write where links lead out of the directory.
#[test]
fn extracting_archives_agrees() {
    #[cfg(windows)]
    if !can_link() {
        return;
    }
    let found = run(
        "archive_extract_links",
        Box::new(StdFs::default()),
        &work_dir("archive_extract_links"),
    );
    compare(&found, &golden("archive_extract_links.out"));
}

// The way without `openat2`.
#[cfg(unix)]
#[test]
fn extracting_archives_part_by_part_agrees() {
    let fs = StdFs::default().walking_scopes();
    let found = run(
        "archive_extract_links",
        Box::new(fs),
        &work_dir("archive_extract_links_walk"),
    );
    compare(&found, &golden("archive_extract_links.out"));
}
