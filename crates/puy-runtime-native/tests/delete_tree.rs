//! The deletion of a tree in a directory held open (`docs/design/directory-scope.md` 5) on Unix,
//! in both ways of looking names up on Linux: what a Pascal program cannot show. What goes and
//! what stays is in `tests/golden/host/directory_scope_delete_tree.pas`.

#![cfg(unix)]

#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use puy_host::HostErrorKind;
use puy_host::{DirScope, Fs, HostError, HostFuture, ScopeLinks};
use puy_runtime_native::StdFs;

/// The result of an operation, which waits for a thread of the runtime.
fn done<T>(mut fut: HostFuture<T>) -> Result<T, HostError> {
    loop {
        if let Poll::Ready(r) = fut.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            return r;
        }
        std::thread::yield_now();
    }
}

fn ok<T>(fut: HostFuture<T>) -> T {
    done(fut).expect("host operation")
}

/// Deletes the tree `name`, a few entries at a time.
fn delete(scope: &mut Box<dyn DirScope>, name: &str, cross: bool) -> Result<(), HostError> {
    let mut deletion = done(scope.delete_tree(name, cross))?;
    while !done(deletion.step(7))? {}
    Ok(())
}

/// A fresh directory with `in/t` and `out/secret`, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("puy-tree-{}-{test}", std::process::id()));
        std::fs::create_dir_all(dir.join("in/t")).expect("create the directory");
        std::fs::create_dir_all(dir.join("out")).expect("create the outside");
        std::fs::write(dir.join("out/secret"), "SECRET").expect("write the secret");
        Scratch(dir)
    }

    fn inside(&self, name: &str) -> PathBuf {
        self.0.join("in").join(name)
    }

    /// `in` held open by the two ways, each with its name.
    fn scopes(&self) -> [(&'static str, Box<dyn DirScope>); 2] {
        let path = self.0.join("in");
        let path = path.to_str().expect("a UTF-8 path");
        let links = ScopeLinks::InsideOnly;
        [
            ("at once", ok(StdFs::default().open_scope(path, links))),
            (
                "part by part",
                ok(StdFs::default().walking_scopes().open_scope(path, links)),
            ),
        ]
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).expect("list the directory");
    let mut names: Vec<_> = entries
        .map(|e| e.expect("an entry").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Lets the process have only few descriptors.
fn allow_few_descriptors() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: zeros are a valid `rlimit`.
        let mut limit = unsafe { std::mem::zeroed::<libc::rlimit>() };
        // SAFETY: `limit` is writable, then readable.
        let result = unsafe {
            libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit);
            limit.rlim_cur = 100;
            libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit)
        };
        assert_eq!(result, 0);
    });
}

// A tree far deeper than the descriptors allowed and than a path of the OS can be goes, with
// something to delete at every depth on the way back.
#[test]
fn a_deep_tree_goes() {
    // Longer than a path of macOS (1024 bytes) and of Linux (4096); macOS takes minutes for as
    // many as Linux
    const DEPTH: usize = if cfg!(target_os = "macos") { 600 } else { 3000 };
    allow_few_descriptors();
    let dir = Scratch::new("deep");
    for (way, mut scope) in dir.scopes() {
        let mut at = ok(scope.open_scope("."));
        ok(at.create_dir("t", true));
        at = ok(at.open_scope("t"));
        for _ in 0..DEPTH {
            // One is listed before `d` or after it
            for name in ["a", "d", "z"] {
                ok(at.create_dir(name, false));
            }
            at = ok(at.open_scope("d"));
        }
        drop(at);
        delete(&mut scope, "t", false).expect("delete the tree");
        assert!(names(&dir.0.join("in")).is_empty(), "{way}");
    }
}

// A deletion that nobody goes on with leaves the rest.
#[test]
fn a_deletion_stops_between_steps() {
    let dir = Scratch::new("steps");
    for (way, mut scope) in dir.scopes() {
        ok(scope.create_dir("t", true));
        for n in 0..20 {
            std::fs::write(dir.inside(&format!("t/{n}")), "").expect("write the file");
        }
        let mut deletion = ok(scope.delete_tree("t", false));
        // Going into the tree, listing 20 entries and their end, and then 3 of them
        assert!(!ok(deletion.step(25)), "{way}");
        drop(deletion);
        assert_eq!(names(&dir.inside("t")).len(), 17, "{way}");
    }
}

// What another program deletes meanwhile is no failure, however deep it is.
#[test]
fn two_deletions_at_once_succeed() {
    let dir = Scratch::new("twice");
    for (way, _) in dir.scopes() {
        for _ in 0..20 {
            let mut path = dir.inside("t");
            for _ in 0..40 {
                path.push("d");
                std::fs::create_dir_all(path.join("sub")).expect("create the directories");
                std::fs::write(path.join("f"), "").expect("write the file");
            }
            std::thread::scope(|threads| {
                let deletions = [0, 1].map(|_| {
                    threads.spawn(|| {
                        let mut scopes = dir.scopes();
                        let (_, scope) = scopes.iter_mut().find(|(w, _)| *w == way).expect("it");
                        delete(scope, "t", false)
                    })
                });
                for deletion in deletions {
                    match deletion.join().expect("the thread") {
                        // Started after the end of the other
                        Err(e) if e.kind == puy_host::HostErrorKind::NotFound => {}
                        result => result.expect(way),
                    }
                }
            });
            assert!(!dir.inside("t").exists(), "{way}");
        }
    }
}

// A name that is no Unicode text is deleted as the OS has it. macOS allows none.
#[cfg(target_os = "linux")]
#[test]
fn names_of_any_bytes_go() {
    let dir = Scratch::new("bytes");
    for (way, mut scope) in dir.scopes() {
        let name = std::ffi::OsStr::from_bytes(b"\xff\xfe");
        std::fs::create_dir_all(dir.inside("t").join(name)).expect("create the directory");
        std::fs::write(dir.inside("t").join(name).join(name), "").expect("write the file");
        delete(&mut scope, "t", false).expect(way);
        assert!(!dir.inside("t").exists(), "{way}");
    }
}

/// Sets the flag when dropped.
struct End<'a>(&'a AtomicBool);

impl Drop for End<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

// While another thread keeps replacing directories of the tree with links that lead out, and back,
// nothing outside is ever deleted.
#[test]
fn a_replaced_directory_does_not_lead_out() {
    let dir = Scratch::new("race");
    let out: Vec<_> = (0..20).map(|n| format!("f{n:02}")).collect();
    for name in &out {
        std::fs::write(dir.0.join("out").join(name), "").expect("write a file outside");
    }
    let mut expected = out.clone();
    expected.push("secret".to_string());
    let over = AtomicBool::new(false);
    // How often the link was in the place of the directory
    let swaps = AtomicUsize::new(0);
    std::thread::scope(|threads| {
        // Also after a failure, or the thread would go on for ever
        let _end = End(&over);
        threads.spawn(|| {
            let [d, held] = ["t/d", "held"].map(|n| dir.inside(n));
            while !over.load(Ordering::Relaxed) {
                // Any of them may be deleted at any moment
                let _ = std::fs::rename(&d, &held);
                if symlink("../../out", &d).is_ok() {
                    swaps.fetch_add(1, Ordering::Relaxed);
                }
                let _ = std::fs::remove_file(&d);
                let _ = std::fs::rename(&held, &d);
            }
        });
        for (way, mut scope) in dir.scopes() {
            let until = Instant::now() + Duration::from_secs(1);
            let mut gone = 0;
            let before = swaps.load(Ordering::Relaxed);
            while Instant::now() < until {
                // With both of them there, the other thread could replace nothing any more
                let _ = std::fs::remove_dir_all(dir.inside("held"));
                let _ = std::fs::create_dir_all(dir.inside("t/d/sub"));
                for name in &out {
                    let _ = std::fs::write(dir.inside("held").join(name), "");
                    let _ = std::fs::write(dir.inside("t/d/sub").join(name), "");
                }
                if delete(&mut scope, "t", false).is_ok() {
                    gone += 1;
                }
                // What the writes above put there while `d` was the link
                let left = names(&dir.0.join("out"));
                let missing: Vec<_> = expected.iter().filter(|n| !left.contains(n)).collect();
                assert!(missing.is_empty(), "{way}: {missing:?}");
            }
            assert!(gone > 0, "{way}");
            let swapped = swaps.load(Ordering::Relaxed) - before;
            assert!(swapped > 100, "{way}: {swapped}");
        }
    });
}

/// Set for the process of [`mounts_are_left`] that has mounts of its own.
#[cfg(target_os = "linux")]
const IN_NAMESPACE: &str = "PUY_TEST_IN_MOUNT_NAMESPACE";

// What is mounted in the tree stays, also a part of the same disk, which the device number does
// not tell apart. Run again in a mount namespace of its own, so that nothing is left of it.
#[cfg(target_os = "linux")]
#[test]
fn mounts_are_left() {
    use std::io::Write;
    use std::process::Command;

    if std::env::var_os(IN_NAMESPACE).is_some() {
        return check_mounts();
    }
    let ways = [&["-m"][..], &["-U", "-r", "-m"]];
    let works = |way: &&&[&str]| {
        let tried = Command::new("unshare").args(**way).arg("true").output();
        tried.is_ok_and(|o| o.status.success())
    };
    let Some(way) = ways.iter().find(works) else {
        // Past the harness, which hides what a test that passes prints
        let _ = writeln!(
            std::io::stderr(),
            "skipped (no mount namespace here): mounts_are_left"
        );
        return;
    };
    let output = Command::new("unshare")
        .args(*way)
        .arg(std::env::current_exe().expect("this program"))
        .args(["--exact", "mounts_are_left", "--nocapture"])
        .env(IN_NAMESPACE, "1")
        .output()
        .expect("run in a namespace");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Mounts the directory or the file `source` on `target`, or a `tmpfs` without one.
#[cfg(target_os = "linux")]
fn mount(source: Option<&Path>, target: &Path) {
    let path = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).expect("no NUL");
    let (from, flags) = match source {
        Some(source) => (path(source), libc::MS_BIND),
        None => (c"none".to_owned(), 0),
    };
    // SAFETY: the paths and the kind are C strings, and there are no data.
    let result = unsafe {
        libc::mount(
            from.as_ptr(),
            path(target).as_ptr(),
            c"tmpfs".as_ptr(),
            flags,
            std::ptr::null(),
        )
    };
    assert_eq!(result, 0, "{target:?}: {}", std::io::Error::last_os_error());
}

#[cfg(target_os = "linux")]
fn unmount(target: &Path) {
    let path = std::ffi::CString::new(target.as_os_str().as_bytes()).expect("no NUL");
    // SAFETY: the path is a C string.
    let result = unsafe { libc::umount2(path.as_ptr(), 0) };
    assert_eq!(result, 0, "{target:?}: {}", std::io::Error::last_os_error());
}

#[cfg(target_os = "linux")]
fn check_mounts() {
    use std::os::unix::fs::MetadataExt;

    let message = |result: Result<(), HostError>| {
        let e = result.expect_err("a mount stays");
        assert_eq!(e.kind, HostErrorKind::Other);
        e.message
    };
    let dir = Scratch::new("mounts");
    let out = dir.0.join("out");
    for (way, mut scope) in dir.scopes() {
        for sub in ["t/a/bind/", "t/a/z", "t/disk", "t/z"] {
            std::fs::create_dir_all(dir.inside(sub)).expect("create the directory");
        }
        for file in ["t/f", "t/a/f", "t/a/z/f", "t/z/f", "t/disk/below"] {
            std::fs::write(dir.inside(file), "").expect("write the file");
        }
        mount(Some(&out), &dir.inside("t/a/bind"));
        mount(None, &dir.inside("t/disk"));
        std::fs::write(dir.inside("t/disk/f"), "").expect("write the file");
        let device = |path: &Path| std::fs::metadata(path).expect("the attributes").dev();
        assert_eq!(
            device(&dir.inside("t/a/bind")),
            device(&dir.inside("t/a")),
            "the case that the device number does not show"
        );

        // The mount itself, by its name: nothing goes
        assert_eq!(
            message(delete(&mut scope, "t/a/bind", false)),
            "'t/a/bind' is a mount point",
            "{way}"
        );
        assert_eq!(names(&dir.inside("t/a")), ["bind", "f", "z"], "{way}");

        // Below the tree: the rest goes
        let left = message(delete(&mut scope, "t", false));
        assert!(
            ["'t/a/bind' is a mount point", "'t/disk' is a mount point"].contains(&left.as_str()),
            "{way}: {left}"
        );
        assert_eq!(names(&dir.inside("t")), ["a", "disk"], "{way}");
        assert_eq!(names(&dir.inside("t/a")), ["bind"], "{way}");
        assert_eq!(names(&dir.inside("t/disk")), ["f"], "{way}");
        assert_eq!(names(&out), ["secret"], "{way}");

        // A name that goes through a mount: only what is mounted below that is left
        std::fs::create_dir_all(out.join("sub/x")).expect("create the directory");
        delete(&mut scope, "t/a/bind/sub", false).expect(way);
        assert_eq!(names(&out), ["secret"], "{way}");

        // With the contents of the mounts, here a copy of its own
        unmount(&dir.inside("t/a/bind"));
        std::fs::create_dir_all(dir.0.join("copy/sub")).expect("create the directory");
        std::fs::write(dir.0.join("copy/sub/f"), "").expect("write the file");
        mount(Some(&dir.0.join("copy")), &dir.inside("t/a/bind"));
        let left = message(delete(&mut scope, "t", true));
        assert!(left.ends_with("is a mount point"), "{way}: {left}");
        assert_eq!(names(&dir.inside("t")), ["a", "disk"], "{way}");
        assert_eq!(names(&dir.inside("t/a")), ["bind"], "{way}");
        assert!(names(&dir.inside("t/disk")).is_empty(), "{way}");
        assert!(names(&dir.0.join("copy")).is_empty(), "{way}");
        assert_eq!(names(&out), ["secret"], "{way}");

        // A single file mounted on another
        unmount(&dir.inside("t/a/bind"));
        std::fs::write(dir.inside("t/a/bind/file"), "").expect("write the file");
        mount(Some(&out.join("secret")), &dir.inside("t/a/bind/file"));
        unmount(&dir.inside("t/disk"));
        assert_eq!(
            message(delete(&mut scope, "t", true)),
            "'t/a/bind/file' is a mount point",
            "{way}"
        );
        unmount(&dir.inside("t/a/bind/file"));
        delete(&mut scope, "t", false).expect(way);
        assert!(names(&dir.0.join("in")).is_empty(), "{way}");
        assert_eq!(names(&out), ["secret"], "{way}");
    }

    // Without `/proc`, the way without `openat2` does not know the mounts: nothing goes
    mount(None, Path::new("/proc"));
    for (way, mut scope) in dir.scopes() {
        std::fs::create_dir_all(dir.inside("t/sub")).expect("create the directory");
        std::fs::write(dir.inside("t/f"), "").expect("write the file");
        let deleted = delete(&mut scope, "t", false).map_err(|e| e.kind);
        if way == "at once" {
            assert_eq!(deleted, Ok(()));
        } else {
            assert_eq!(deleted, Err(HostErrorKind::Unsupported));
            assert_eq!(names(&dir.inside("t")), ["f", "sub"]);
            // The contents go in either case
            assert_eq!(delete(&mut scope, "t", true), Ok(()));
        }
    }
}
