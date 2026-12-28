//! A directory held open on the file system of the OS (`docs/design/directory-scope.md` 7.1,
//! 7.2), in both ways of looking names up on Linux. What the names and the links mean is in
//! `tests/golden/host/directory_scope.pas`; here is what a Pascal program cannot show.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use puy_host::{
    DirScope, FileTimes, FileType, Fs, HostError, HostErrorKind, HostFuture, OpenOptions,
    OwnedOsHandle, ScopeLinks,
};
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

fn kind<T>(fut: HostFuture<T>) -> HostErrorKind {
    match done(fut) {
        Ok(_) => panic!("the operation should fail"),
        Err(e) => e.kind,
    }
}

/// A fresh directory with `in` and `out/secret`, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("puy-scope-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("in")).expect("create the directory");
        std::fs::create_dir_all(dir.join("out")).expect("create the outside");
        std::fs::write(dir.join("out/secret"), "SECRET").expect("write the secret");
        Scratch(dir)
    }

    /// `in` held open by the two ways, each with its name.
    fn scopes(&self, links: ScopeLinks) -> [(&'static str, Box<dyn DirScope>); 2] {
        let path = self.0.join("in");
        let path = path.to_str().expect("a UTF-8 path");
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

fn read(scope: &mut Box<dyn DirScope>, name: &str) -> Result<String, HostError> {
    let mut file = done(scope.open(name, OpenOptions::read()))?;
    let bytes = done(file.read(100))?;
    Ok(String::from_utf8(bytes).expect("the text of a test"))
}

/// Sets the flag when dropped.
struct End<'a>(&'a AtomicBool);

impl Drop for End<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Drops what an operation gives, with a name for it.
fn tried<T>(name: &'static str, fut: HostFuture<T>) -> (&'static str, Result<(), HostErrorKind>) {
    (name, done(fut).map(drop).map_err(|e| e.kind))
}

/// Every operation on a name in `d`, in an order that leaves `d` as it was, and what came of it.
fn use_all(scope: &mut Box<dyn DirScope>) -> Vec<(&'static str, Result<(), HostErrorKind>)> {
    let new = OpenOptions {
        write: true,
        create_new: true,
        permissions: Some(0o604),
        ..OpenOptions::default()
    };
    let times = FileTimes {
        modified: Some(7),
        ..FileTimes::default()
    };
    vec![
        tried("open", scope.open("d/secret", OpenOptions::read())),
        tried("create", scope.open("d/made", OpenOptions::create())),
        tried("rename", scope.rename("d/made", "d/named")),
        tried("remove_file", scope.remove_file("d/named")),
        tried("create_new", scope.open("d/new", new)),
        tried("create_new left", scope.remove_file("d/new")),
        tried("create_symlink", scope.create_symlink("d/l", "secret")),
        tried("read_link", scope.read_link("d/l")),
        tried(
            "create_hard_link",
            scope.create_hard_link("d/h", "d/secret"),
        ),
        tried("create_hard_link left", scope.remove_file("d/h")),
        tried("create_symlink left", scope.remove_file("d/l")),
        tried("create_dir", scope.create_dir("d/x", false)),
        tried("remove_dir", scope.remove_dir("d/x")),
        tried(
            "create_dir_with_permissions",
            scope.create_dir_with_permissions("d/x", 0o707),
        ),
        tried("create_dir left", scope.remove_dir("d/x")),
        tried("open_scope", scope.open_scope("d/sub")),
        tried("read_dir", scope.read_dir("d/sub")),
        tried("metadata", scope.metadata("d/sub", true)),
        tried("set_times", scope.set_times("d/secret", times)),
        tried("set_permissions", scope.set_permissions("d/secret", 0o600)),
        tried("set_owner", scope.set_owner("d/secret", None, None, true)),
        tried("os_target", scope.os_target("d/sub")),
        tried("os_parent", scope.os_parent("d/sub")),
    ]
}

// While another thread keeps replacing a directory with a link that leads out, and back, no
// operation ever reaches the outside.
#[test]
fn a_replaced_directory_does_not_lead_out() {
    let dir = Scratch::new("race");
    let inside = dir.0.join("in");
    std::fs::create_dir_all(inside.join("d/sub")).expect("create the directory");
    std::fs::write(inside.join("d/secret"), "inside").expect("write the file");
    symlink("../out", inside.join("link")).expect("create the link");
    let outside = std::fs::metadata(dir.0.join("out/secret")).expect("the secret");
    // All of them work while nothing is replaced
    for (way, mut scope) in dir.scopes(ScopeLinks::InsideOnly) {
        for (name, result) in use_all(&mut scope) {
            assert_eq!(result, Ok(()), "{way} {name}");
        }
    }
    let over = AtomicBool::new(false);
    std::thread::scope(|threads| {
        // Also after a failure, or the thread would go on for ever
        let _end = End(&over);
        threads.spawn(|| {
            let [d, link, held] = ["d", "link", "held"].map(|n| inside.join(n));
            while !over.load(Ordering::Relaxed) {
                // `d` is the directory, nothing, the link, nothing, the directory
                std::fs::rename(&d, &held).expect("take the directory away");
                std::fs::rename(&link, &d).expect("put the link there");
                std::fs::rename(&d, &link).expect("take the link away");
                std::fs::rename(&held, &d).expect("put the directory back");
            }
        });
        for (way, mut scope) in dir.scopes(ScopeLinks::InsideOnly) {
            let until = Instant::now() + Duration::from_secs(1);
            // How often each operation succeeded and was refused
            let mut seen = BTreeMap::<&str, [u32; 2]>::new();
            // Each way must have met both the directory and the link; which operation does is a
            // matter of time
            while Instant::now() < until
                || (0..2).any(|n| seen.values().all(|counts| counts[n] == 0))
            {
                assert!(
                    Instant::now() < until + Duration::from_secs(20),
                    "{way}: {seen:?}"
                );
                if let Ok(text) = read(&mut scope, "d/secret") {
                    assert_eq!(text, "inside", "{way}");
                }
                if done(scope.create_hard_link("h", "d/secret")).is_ok() {
                    assert_eq!(read(&mut scope, "h").as_deref(), Ok("inside"), "{way}");
                    ok(scope.remove_file("h"));
                }
                if let Ok(info) = done(scope.metadata("d/secret", true)) {
                    assert_eq!(info.len, 6, "{way}");
                    assert_ne!(info.identity.map(|i| i.inode), Some(outside.ino()), "{way}");
                }
                for (name, result) in use_all(&mut scope) {
                    let counts = seen.entry(name).or_default();
                    match result {
                        Ok(()) => counts[0] += 1,
                        Err(HostErrorKind::PathEscapes) => counts[1] += 1,
                        // Taken away at that moment, or left by an operation refused before
                        Err(HostErrorKind::NotFound | HostErrorKind::AlreadyExists) => {}
                        Err(e) => panic!("{way} {name}: {e:?}"),
                    }
                }
            }
        }
    });
    let left: Vec<_> = std::fs::read_dir(dir.0.join("out"))
        .expect("list the outside")
        .map(|e| e.expect("an entry").file_name())
        .collect();
    assert_eq!(left, ["secret"]);
    let secret = std::fs::metadata(dir.0.join("out/secret")).expect("the secret");
    assert_eq!(secret.mode(), outside.mode());
    // A link to it, removed again or not, would have changed this too
    let changed = |m: &std::fs::Metadata| (m.ctime(), m.ctime_nsec());
    assert_eq!(changed(&secret), changed(&outside));
    assert_eq!(secret.modified().ok(), outside.modified().ok());
}

// The scope goes on with its directory when that is renamed, whatever is at its path then.
#[test]
fn a_scope_follows_its_directory() {
    let dir = Scratch::new("renamed");
    std::fs::write(dir.0.join("in/f"), "mine").expect("write the file");
    let scopes = dir.scopes(ScopeLinks::InsideOnly);
    std::fs::rename(dir.0.join("in"), dir.0.join("moved")).expect("rename the directory");
    symlink("out", dir.0.join("in")).expect("put a link there");
    for (way, mut scope) in scopes {
        assert!(scope.is_race_free(), "{way}");
        assert_eq!(read(&mut scope, "f").expect("the file"), "mine", "{way}");
        assert_eq!(
            kind(scope.metadata("secret", true)),
            HostErrorKind::NotFound,
            "{way}"
        );
    }
}

// A link put at the target after it was found is not followed: it gets the second name itself, so
// that no file outside gets one inside.
#[test]
fn a_hard_link_to_a_link_is_to_the_link_itself() {
    let dir = Scratch::new("hard-link");
    symlink("../out/secret", dir.0.join("in/evil")).expect("create the link");
    let outside = dir.0.join("out/secret");
    for links in [
        ScopeLinks::InsideOnly,
        ScopeLinks::NoLinks,
        ScopeLinks::FollowOutside,
    ] {
        for (way, mut scope) in dir.scopes(links) {
            ok(scope.create_hard_link("second", "evil"));
            let info = ok(scope.metadata("second", false));
            assert_eq!(info.file_type, FileType::Symlink, "{links:?} {way}");
            assert_eq!(info.identity.map(|i| i.links), Some(2), "{links:?} {way}");
            ok(scope.remove_file("second"));
        }
    }
    assert_eq!(std::fs::metadata(outside).expect("the secret").nlink(), 1);
}

// `..` goes back over more directories than a walk keeps open, and a name of any depth leaves no
// descriptor open.
#[test]
fn going_back_far_reaches_the_right_directory() {
    let dir = Scratch::new("deep");
    let down = "d/".repeat(100);
    std::fs::create_dir_all(dir.0.join("in").join(&down)).expect("create the directories");
    std::fs::write(dir.0.join("in/d/f"), "at 1").expect("write the file");
    std::fs::write(dir.0.join("in").join("d/".repeat(50)).join("f"), "at 50").expect("write");
    for (way, mut scope) in dir.scopes(ScopeLinks::InsideOnly) {
        for (back, text) in [(99, "at 1"), (50, "at 50")] {
            let name = format!("{down}{}f", "../".repeat(back));
            assert_eq!(
                read(&mut scope, &name).expect("the file"),
                text,
                "{way} {back}"
            );
        }
        let out = format!("{down}{}f", "../".repeat(101));
        let e = read(&mut scope, &out).expect_err("leads out");
        assert_eq!(e.kind, HostErrorKind::PathEscapes, "{way}");
    }
}

// The attributes are those the file system gives by path, the ones only Unix keeps included.
#[test]
fn attributes_are_those_by_path() {
    let dir = Scratch::new("attributes");
    std::fs::write(dir.0.join("in/f"), "12345").expect("write the file");
    symlink("f", dir.0.join("in/link")).expect("create the link");
    let path = |name: &str| {
        let path = dir.0.join("in").join(name);
        path.to_str().expect("a UTF-8 path").to_string()
    };
    for (way, mut scope) in dir.scopes(ScopeLinks::InsideOnly) {
        for (name, follow) in [("f", true), ("link", true), ("link", false), (".", true)] {
            let by_path = ok(StdFs::default().metadata(&path(name), follow));
            assert_eq!(
                ok(scope.metadata(name, follow)),
                by_path,
                "{way} {name} {follow}"
            );
        }
    }
}

// Files and directories are created with exactly the permissions asked for, and changing them goes
// through a link inside.
#[test]
fn permissions_are_exact() {
    let dir = Scratch::new("permissions");
    let mode = |name: &str| {
        let info = std::fs::symlink_metadata(dir.0.join("in").join(name)).expect("the entry");
        info.permissions().mode() & 0o7777
    };
    for (n, (way, mut scope)) in (0..).zip(dir.scopes(ScopeLinks::InsideOnly)) {
        for asked in [0o777, 0o600, 0o000] {
            let (file, sub) = (format!("f{n}-{asked:o}"), format!("d{n}-{asked:o}"));
            let options = OpenOptions {
                write: true,
                create_new: true,
                permissions: Some(asked),
                ..OpenOptions::default()
            };
            ok(scope.open(&file, options));
            assert_eq!(mode(&file), asked, "{way}");
            assert_eq!(
                kind(scope.open(&file, options)),
                HostErrorKind::AlreadyExists,
                "{way}"
            );
            ok(scope.create_dir_with_permissions(&sub, asked));
            assert_eq!(mode(&sub), asked, "{way}");
            let link = format!("link{n}-{asked:o}");
            ok(scope.create_symlink(&link, &file));
            ok(scope.set_permissions(&link, 0o640));
            assert_eq!(mode(&file), 0o640, "{way}");
        }
    }
}

// A directory that may be gone through but not listed is no obstacle.
#[test]
fn a_directory_without_the_right_to_list_it_is_gone_through() {
    // SAFETY: always callable.
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("skipped: root may list every directory");
        return;
    }
    let dir = Scratch::new("search");
    let sub = dir.0.join("in/sub");
    std::fs::create_dir(&sub).expect("create the directory");
    std::fs::write(sub.join("f"), "text").expect("write the file");
    std::fs::set_permissions(&sub, PermissionsExt::from_mode(0o100)).expect("set the mode");
    for (way, mut scope) in dir.scopes(ScopeLinks::InsideOnly) {
        assert_eq!(
            read(&mut scope, "sub/f").expect("the file"),
            "text",
            "{way}"
        );
        assert_eq!(
            kind(scope.read_dir("sub")),
            HostErrorKind::PermissionDenied,
            "{way}"
        );
    }
    std::fs::set_permissions(&sub, PermissionsExt::from_mode(0o700)).expect("set the mode");
}

// The handles for mounts are those of the target, and of its parent with the last part left as it
// is.
#[test]
fn handles_for_the_os_stay_inside() {
    let dir = Scratch::new("handles");
    let inside = dir.0.join("in");
    std::fs::create_dir_all(inside.join("a/b")).expect("create the directories");
    symlink("a/b", inside.join("to-b")).expect("create the link");
    symlink("../out", inside.join("evil")).expect("create the link");
    let inode = |handle: OwnedOsHandle| {
        let OwnedOsHandle::Fd(fd) = handle;
        let info = std::fs::File::from(fd).metadata().expect("the attributes");
        info.ino()
    };
    let inode_at = |name: &str| {
        let info = std::fs::metadata(inside.join(name)).expect("the entry");
        info.ino()
    };
    for (way, mut scope) in dir.scopes(ScopeLinks::InsideOnly) {
        assert_eq!(inode(ok(scope.os_target("to-b"))), inode_at("a/b"), "{way}");
        assert_eq!(
            kind(scope.os_target("evil")),
            HostErrorKind::PathEscapes,
            "{way}"
        );
        for (name, parent, last) in [("a/b", "a", "b"), ("evil", ".", "evil")] {
            let (handle, found) = ok(scope.os_parent(name));
            assert_eq!(
                (inode(handle), found.as_str()),
                (inode_at(parent), last),
                "{way}"
            );
        }
    }
    for (way, mut scope) in dir.scopes(ScopeLinks::FollowOutside) {
        let (handle, last) = ok(scope.os_parent("a/b"));
        assert_eq!(
            (inode(handle), last.as_str()),
            (inode_at("a"), "b"),
            "{way}"
        );
        assert!(!scope.is_race_free(), "{way}");
    }
}

// A listing gives the kind of each entry, in batches of the size asked for.
#[test]
fn a_directory_is_listed_in_batches() {
    let dir = Scratch::new("listing");
    let inside = dir.0.join("in");
    std::fs::create_dir(inside.join("dir")).expect("create the directory");
    std::fs::write(inside.join("file"), "").expect("write the file");
    symlink("none", inside.join("link")).expect("create the link");
    for (way, mut scope) in dir.scopes(ScopeLinks::NoLinks) {
        let mut reader = ok(scope.read_dir("."));
        let first = ok(reader.next_batch(2));
        let rest = ok(reader.next_batch(2));
        assert_eq!((first.len(), rest.len()), (2, 1), "{way}");
        assert!(ok(reader.next_batch(2)).is_empty(), "{way}");
        let mut entries: Vec<_> = first
            .into_iter()
            .chain(rest)
            .map(|e| (e.name, e.file_type))
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let expected = [
            ("dir", FileType::Dir),
            ("file", FileType::File),
            ("link", FileType::Symlink),
        ];
        assert_eq!(entries, expected.map(|(n, t)| (n.to_string(), t)), "{way}");
    }
}

// Names a caller did not check are errors here as well.
#[test]
fn unchecked_names_are_errors() {
    let dir = Scratch::new("unchecked");
    for (way, mut scope) in dir.scopes(ScopeLinks::InsideOnly) {
        for name in ["", "a\0b"] {
            assert_eq!(
                kind(scope.metadata(name, true)),
                HostErrorKind::InvalidInput,
                "{way}"
            );
        }
        for name in [".", "..", "a/.."] {
            assert_eq!(
                kind(scope.remove_dir(name)),
                HostErrorKind::InvalidInput,
                "{way} {name}"
            );
        }
    }
}
