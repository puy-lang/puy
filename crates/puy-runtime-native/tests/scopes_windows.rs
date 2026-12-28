//! A directory held open on the file system of Windows (`docs/design/directory-scope.md` 7.3):
//! junctions, mounted volumes and the other reparse points, and what other programs do meanwhile.
//! What the names and the links mean is in `tests/golden/host/directory_scope.pas`.

#![cfg(windows)]

use std::collections::BTreeMap;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{FileTypeExt, OpenOptionsExt, symlink_dir, symlink_file};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use puy_host::{
    DirScope, FileTimes, FileType, Fs, HostError, HostErrorKind, HostFuture, OpenOptions,
    ScopeLinks,
};
use puy_runtime_native::StdFs;
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FileDispositionInfo, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
    SetFileInformationByHandle,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::FSCTL_SET_REPARSE_POINT;

const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;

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

fn error<T>(fut: HostFuture<T>) -> HostError {
    match done(fut) {
        Ok(_) => panic!("the operation should fail"),
        Err(e) => e,
    }
}

/// A fresh directory with `in`, `out/secret` and `out/sub/marker`, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("puy-scope-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("in")).expect("create the directory");
        std::fs::create_dir_all(dir.join("out/sub")).expect("create the outside");
        std::fs::write(dir.join("out/sub/marker"), "").expect("write the marker");
        std::fs::write(dir.join("out/secret"), "SECRET").expect("write the secret");
        Scratch(dir)
    }

    fn inside(&self, name: &str) -> PathBuf {
        self.0.join("in").join(name)
    }

    fn scope(&self, links: ScopeLinks) -> Box<dyn DirScope> {
        let path = self.0.join("in");
        let path = path.to_str().expect("a UTF-8 path");
        ok(StdFs::default().open_scope(path, links))
    }

    /// Nothing outside was created, removed or written.
    fn check_outside(&self) {
        for (path, expected) in [("out", &["secret", "sub"][..]), ("out/sub", &["marker"])] {
            let entries = std::fs::read_dir(self.0.join(path)).expect("list the outside");
            let mut left: Vec<_> = entries.map(|e| e.expect("an entry").file_name()).collect();
            left.sort();
            assert_eq!(left, expected);
        }
        let text = std::fs::read_to_string(self.0.join("out/secret")).expect("the secret");
        assert_eq!(text, "SECRET");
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

/// Whether this user may create symbolic links; the CI must.
fn can_link(dir: &Scratch) -> bool {
    let probe = dir.0.join("probe");
    match symlink_file("x", &probe) {
        Ok(()) => {
            std::fs::remove_file(probe).expect("remove the link");
            true
        }
        Err(e) if e.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD) => {
            assert!(
                std::env::var_os("CI").is_none(),
                "the CI runner cannot create symbolic links"
            );
            eprintln!("skipped: this user may not create symbolic links");
            false
        }
        Err(e) => panic!("{e}"),
    }
}

/// Makes the file or empty directory `path` a reparse point with the tag and the data given,
/// after the 8 bytes that every one starts with.
fn make_reparse_point(path: &Path, tag: u32, data: &[u8]) {
    let entry = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .expect("open the entry");
    let mut buffer = tag.to_le_bytes().to_vec();
    // The length of a third party's data does not count the GUID in front of it
    let is_microsoft = tag & 0x8000_0000 != 0;
    let len = data.len() - if is_microsoft { 0 } else { 16 };
    buffer.extend(u16::try_from(len).expect("short data").to_le_bytes());
    buffer.extend([0, 0]);
    buffer.extend(data);
    let mut returned = 0;
    // SAFETY: the handle is open and the buffer readable for its length.
    let result = unsafe {
        DeviceIoControl(
            entry.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            buffer.as_ptr().cast(),
            u32::try_from(buffer.len()).expect("short data"),
            std::ptr::null_mut(),
            0,
            &raw mut returned,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(result, 0, "{}", io::Error::last_os_error());
}

/// Creates the directory `path` as a junction to `target`, a path of the kernel (`\??\C:\a`).
fn make_mount_point(path: &Path, target: &str) {
    std::fs::create_dir(path).expect("create the directory");
    turn_into_mount_point(path, target);
}

/// Makes the empty directory `path`, which may be open, a junction as of [`make_mount_point`].
fn turn_into_mount_point(path: &Path, target: &str) {
    let text: Vec<u8> = target.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let len = u16::try_from(text.len()).expect("a short path");
    let mut data = Vec::new();
    // The path, then an empty name to show, each with a NUL
    for n in [0, len, len + 2, 0] {
        data.extend(n.to_le_bytes());
    }
    data.extend(text);
    data.extend([0; 4]);
    make_reparse_point(path, 0xA000_0003, &data);
}

fn make_junction(path: &Path, target: &Path) {
    make_mount_point(path, &format!(r"\??\{}", target.display()));
}

/// The volume that `path` is on, as `\\?\Volume{…}\`.
fn volume_of(path: &Path) -> String {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut root, mut volume) = ([0u16; 260], [0u16; 64]);
    // SAFETY: the path ends in a NUL and the buffers are writable for the lengths given.
    let found = unsafe {
        GetVolumePathNameW(path.as_ptr(), root.as_mut_ptr(), 260) != 0
            && GetVolumeNameForVolumeMountPointW(root.as_ptr(), volume.as_mut_ptr(), 64) != 0
    };
    assert!(found, "{}", io::Error::last_os_error());
    let volume = String::from_utf16_lossy(&volume);
    volume.trim_end_matches('\0').to_string()
}

/// Checks that nothing goes through the link `name` in `dir`, whose target is a directory or
/// nothing known, and that the link itself can be used.
fn check_refused(dir: &Scratch, name: &str) {
    let below = format!("{name}/secret");
    for (links, reason) in [
        (ScopeLinks::InsideOnly, "leads out of the directory"),
        (ScopeLinks::NoLinks, "is a symbolic link"),
    ] {
        let mut scope = dir.scope(links);
        assert!(scope.is_race_free());
        let refused = [
            error(scope.open(&below, OpenOptions::read())),
            error(scope.open(&below, OpenOptions::create())),
            error(scope.metadata(&below, false)),
            error(scope.metadata(name, true)),
            error(scope.open(name, OpenOptions::read())),
            error(scope.open_scope(name)),
            error(scope.read_dir(name)),
            error(scope.create_dir(&format!("{name}/x/y"), true)),
            error(scope.create_dir(&format!("{name}/x"), false)),
            error(scope.remove_file(&below)),
            error(scope.rename(&below, "got")),
            error(scope.rename("f", &format!("{name}/f"))),
            error(scope.create_symlink(&format!("{name}/l"), "secret")),
            error(scope.set_times(&below, FileTimes::default())),
        ];
        for (n, e) in refused.into_iter().enumerate() {
            assert_eq!(
                (e.kind, e.message),
                (HostErrorKind::PathEscapes, format!("'{name}' {reason}")),
                "{name} {links:?} {n}"
            );
        }
        let info = ok(scope.metadata(name, false));
        assert_eq!(info.file_type, FileType::Symlink, "{name}");
        // Not a directory, though Windows says that it is one
        assert_eq!(
            error(scope.remove_dir(name)).message,
            "not a directory",
            "{name}"
        );
        let moved = format!("{name}-moved");
        ok(scope.rename(name, &moved));
        ok(scope.rename(&moved, name));
    }
    ok(dir.scope(ScopeLinks::InsideOnly).remove_file(name));
    assert!(std::fs::symlink_metadata(dir.inside(name)).is_err());
    dir.check_outside();
}

// Junctions and mounted volumes have an absolute target, also those that lead to a place inside.
#[test]
fn mount_points_are_not_gone_through() {
    let dir = Scratch::new("mounts");
    std::fs::write(dir.inside("f"), "").expect("write the file");
    std::fs::create_dir(dir.inside("sub")).expect("create the directory");
    std::fs::write(dir.inside("sub/secret"), "").expect("write the file");
    make_junction(&dir.inside("junction"), &dir.0.join("out"));
    make_junction(&dir.inside("junction-inside"), &dir.inside("sub"));
    let volume = volume_of(&dir.0);
    make_mount_point(&dir.inside("volume"), &volume.replacen(r"\\?\", r"\??\", 1));
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    let out = dir.0.join("out");
    assert_eq!(
        ok(scope.read_link("junction")),
        out.to_str().expect("a UTF-8 path")
    );
    assert_eq!(ok(scope.read_link("volume")), volume);
    for name in ["junction", "junction-inside", "volume"] {
        check_refused(&dir, name);
    }
    assert!(dir.inside("sub/secret").exists());
}

// `\a` starts at the root of the drive, though Windows calls it relative.
#[test]
fn links_that_are_not_relative_lead_out() {
    let dir = Scratch::new("absolute");
    if !can_link(&dir) {
        return;
    }
    std::fs::write(dir.inside("f"), "").expect("write the file");
    let out = dir.0.join("out");
    let out = out.to_str().expect("a UTF-8 path");
    for (name, target) in [
        ("absolute", out),
        ("rooted", &out[2..]),
        ("drive", &format!("{}out", &out[..2])),
        ("server", r"\\localhost\none\out"),
        ("verbatim", &format!(r"\\?\{out}")),
        ("up", r"..\out"),
        ("up-by-slash", "../out"),
        ("device", "NUL"),
    ] {
        symlink_dir(target, dir.inside(name)).expect("create the link");
        check_refused(&dir, name);
    }
}

// The link of Linux programs stands for another name in a way that only they know. A tag that
// stands for no other name is a file that the OS may refuse to open, but no link.
#[test]
fn other_reparse_points_are_told_apart() {
    let dir = Scratch::new("tags");
    std::fs::write(dir.inside("f"), "").expect("write the file");
    std::fs::write(dir.inside("lx"), "").expect("write the file");
    make_reparse_point(&dir.inside("lx"), 0xA000_001D, b"\x02\0\0\0f");
    std::fs::write(dir.inside("other"), "12345").expect("write the file");
    make_reparse_point(&dir.inside("other"), 0x123, &[7; 20]);
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    let info = ok(scope.metadata("other", true));
    assert_eq!((info.file_type, info.len), (FileType::File, 5));
    let e = error(scope.open("other", OpenOptions::read()));
    // ERROR_CANT_ACCESS_FILE
    assert_eq!((e.kind, e.os_code), (HostErrorKind::Other, Some(1920)));
    let mut entries: Vec<_> = ok(ok(scope.read_dir(".")).next_batch(9))
        .into_iter()
        .map(|e| (e.name, e.file_type))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let expected = [
        ("f", FileType::File),
        ("lx", FileType::Symlink),
        ("other", FileType::File),
    ];
    assert_eq!(entries, expected.map(|(n, t)| (n.to_string(), t)));
    ok(scope.remove_file("other"));
    drop(scope);
    check_refused(&dir, "lx");
}

/// Sets the flag when dropped.
struct End<'a>(&'a AtomicBool);

impl Drop for End<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Drops what an operation gives, with a name for it.
fn tried<T>(name: &'static str, fut: HostFuture<T>) -> (&'static str, Result<(), HostError>) {
    (name, done(fut).map(drop))
}

/// Every operation on a name in `d`, in an order that leaves `d` as it was, and what came of it.
/// The links only if this user may create them; no missing parents, as that would create `d`.
fn use_all(
    scope: &mut Box<dyn DirScope>,
    links: bool,
) -> Vec<(&'static str, Result<(), HostError>)> {
    let new = OpenOptions {
        write: true,
        create_new: true,
        ..OpenOptions::default()
    };
    let times = FileTimes {
        modified: Some(700),
        ..FileTimes::default()
    };
    let mut results = vec![
        tried("open", scope.open("d/secret", OpenOptions::read())),
        tried("create", scope.open("d/made", OpenOptions::create())),
        tried("rename", scope.rename("d/made", "d/named")),
        tried("remove_file", scope.remove_file("d/named")),
        tried("create_new", scope.open("d/new", new)),
        tried("create_new left", scope.remove_file("d/new")),
        tried(
            "create_hard_link",
            scope.create_hard_link("d/h", "d/secret"),
        ),
        tried("create_hard_link left", scope.remove_file("d/h")),
        tried("create_dir", scope.create_dir("d/x", false)),
        tried("remove_dir", scope.remove_dir("d/x")),
        tried("open_scope", scope.open_scope("d/sub")),
        tried("read_dir", scope.read_dir("d/sub")),
        tried("metadata", scope.metadata("d/sub", true)),
        tried("set_times", scope.set_times("d/secret", times)),
    ];
    if links {
        results.extend([
            tried("create_symlink", scope.create_symlink("d/l", "secret")),
            tried("read_link", scope.read_link("d/l")),
            tried("create_symlink left", scope.remove_file("d/l")),
        ]);
    }
    results
}

/// Renames again and again: it fails while an operation has something open below.
fn rename_at_last(from: &Path, to: &Path) {
    let until = Instant::now() + Duration::from_secs(20);
    while let Err(e) = std::fs::rename(from, to) {
        let is_open = [ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION];
        assert!(
            e.raw_os_error().is_some_and(|code| is_open.contains(&code)) && Instant::now() < until,
            "{from:?} to {to:?}: {e}"
        );
        std::thread::yield_now();
    }
}

/// Uses the names in `d` while another thread keeps replacing `d` with `link`, which leads out,
/// and back.
fn race(dir: &Scratch, links: bool) {
    // Those of the directories change also when something is created and removed again
    let times = || {
        ["out", "out/secret", "out/sub"].map(|name| {
            let info = std::fs::metadata(dir.0.join(name)).expect("the outside");
            info.modified().expect("the time")
        })
    };
    let before = times();
    std::fs::create_dir_all(dir.inside("d/sub")).expect("create the directory");
    std::fs::write(dir.inside("d/secret"), "inside").expect("write the file");
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    // All of them work while nothing is replaced
    for (name, result) in use_all(&mut scope, links) {
        assert!(result.is_ok(), "{name}: {result:?}");
    }
    let over = AtomicBool::new(false);
    std::thread::scope(|threads| {
        // Also after a failure, or the thread would go on for ever
        let _end = End(&over);
        threads.spawn(|| {
            let [d, link, held] = ["d", "link", "held"].map(|n| dir.inside(n));
            while !over.load(Ordering::Relaxed) {
                // `d` is the directory, nothing, the link, nothing, the directory
                rename_at_last(&d, &held);
                rename_at_last(&link, &d);
                rename_at_last(&d, &link);
                rename_at_last(&held, &d);
            }
        });
        let until = Instant::now() + Duration::from_secs(1);
        // How often each operation succeeded and was refused. Some must have met the directory and
        // some the link; which ones do is a matter of time
        let mut seen = BTreeMap::<&str, [u32; 2]>::new();
        while Instant::now() < until || (0..2).any(|n| seen.values().all(|counts| counts[n] == 0)) {
            assert!(Instant::now() < until + Duration::from_secs(20), "{seen:?}");
            if let Ok(text) = read(&mut scope, "d/secret") {
                assert_eq!(text, "inside");
            }
            if done(scope.create_hard_link("h", "d/secret")).is_ok() {
                assert_eq!(read(&mut scope, "h").as_deref(), Ok("inside"));
                ok(scope.remove_file("h"));
            }
            if let Ok(info) = done(scope.metadata("d/secret", true)) {
                assert_eq!(info.len, 6);
            }
            if let Ok(mut sub) = done(scope.read_dir("d/sub")) {
                assert_eq!(done(sub.next_batch(9)).map(|list| list.len()), Ok(0));
            }
            for (name, result) in use_all(&mut scope, links) {
                let counts = seen.entry(name).or_default();
                match result.map_err(|e| (e.kind, e.os_code)) {
                    Ok(()) => counts[0] += 1,
                    Err((HostErrorKind::PathEscapes, _)) => counts[1] += 1,
                    // Taken away at that moment, or left by an operation refused before
                    Err((HostErrorKind::NotFound | HostErrorKind::AlreadyExists, _)) => {}
                    Err(e) => panic!("{name}: {e:?}"),
                }
            }
        }
    });
    dir.check_outside();
    assert_eq!(times(), before);
}

// While another thread keeps replacing a directory with a junction that leads out, and back, no
// operation ever reaches the outside.
#[test]
fn a_directory_replaced_by_a_junction_does_not_lead_out() {
    let dir = Scratch::new("race-junction");
    make_junction(&dir.inside("link"), &dir.0.join("out"));
    race(&dir, false);
}

// An empty directory can become a junction while it is open: nothing is reached through it.
#[test]
fn a_directory_turned_into_a_junction_leads_nowhere() {
    let dir = Scratch::new("turned");
    std::fs::create_dir(dir.inside("sub")).expect("create the directory");
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    let mut sub = ok(scope.open_scope("sub"));
    let mut whole = dir.scope(ScopeLinks::InsideOnly);
    let out = format!(r"\??\{}", dir.0.join("out").display());
    turn_into_mount_point(&dir.inside("sub"), &out);
    let check = |scope: &mut Box<dyn DirScope>| {
        assert!(read(scope, "secret").is_err());
        assert!(done(scope.metadata("secret", true)).is_err());
        assert!(done(scope.open("made", OpenOptions::create())).is_err());
        assert!(done(scope.create_dir("made", false)).is_err());
        assert!(done(scope.remove_file("secret")).is_err());
        assert!(done(scope.create_symlink("made", "x")).is_err());
        assert!(done(scope.rename("secret", "got")).is_err());
        dir.check_outside();
    };
    check(&mut sub);
    std::fs::remove_dir(dir.inside("sub")).expect_err("it is held");
    drop(sub);
    std::fs::remove_dir(dir.inside("sub")).expect("remove the junction");
    turn_into_mount_point(&dir.0.join("in"), &out);
    check(&mut scope);
    check(&mut whole);
}

// As above, with a symbolic link.
#[test]
fn a_directory_replaced_by_a_link_does_not_lead_out() {
    let dir = Scratch::new("race-link");
    if !can_link(&dir) {
        return;
    }
    symlink_dir(r"..\out", dir.inside("link")).expect("create the link");
    race(&dir, true);
}

// Unlike on Unix, the directory held open stays where it is.
#[test]
fn the_directory_can_be_moved_only_when_it_is_closed() {
    let dir = Scratch::new("held");
    std::fs::create_dir(dir.inside("sub")).expect("create the directory");
    let scope = dir.scope(ScopeLinks::InsideOnly);
    let [from, to] = ["in", "moved"].map(|n| dir.0.join(n));
    let code = |result: io::Result<()>| result.map_err(|e| e.raw_os_error());
    assert_eq!(
        code(std::fs::rename(&from, &to)),
        Err(Some(ERROR_SHARING_VIOLATION))
    );
    assert_eq!(
        code(std::fs::remove_dir_all(&from)),
        Err(Some(ERROR_SHARING_VIOLATION))
    );
    std::fs::create_dir(dir.inside("sub")).expect("what is in it can be removed");
    // One opened in it holds it too, whatever happens to the first
    let mut scope = scope;
    let sub = ok(scope.open_scope("sub"));
    drop(scope);
    assert_eq!(
        code(std::fs::rename(&from, &to)),
        Err(Some(ERROR_ACCESS_DENIED))
    );
    drop(sub);
    std::fs::rename(&from, &to).expect("rename the directory");
}

// `..` goes back over more directories than a walk keeps open.
#[test]
fn going_back_far_reaches_the_right_directory() {
    let dir = Scratch::new("deep");
    // Short enough for the paths of Win32, which the test uses
    let down = "d/".repeat(40);
    std::fs::create_dir_all(dir.inside(&down)).expect("create the directories");
    std::fs::write(dir.inside("d/f"), "at 1").expect("write the file");
    std::fs::write(dir.inside(&"d/".repeat(20)).join("f"), "at 20").expect("write the file");
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    for (back, text) in [(39, "at 1"), (20, "at 20")] {
        let name = format!("{down}{}f", "../".repeat(back));
        assert_eq!(read(&mut scope, &name).expect("the file"), text, "{back}");
    }
    let out = format!("{down}{}f", "../".repeat(41));
    let e = read(&mut scope, &out).expect_err("leads out");
    assert_eq!(e.kind, HostErrorKind::PathEscapes);
}

// The attributes are those the file system gives by path, of a socket too.
#[test]
fn attributes_are_those_by_path() {
    let dir = Scratch::new("attributes");
    std::fs::write(dir.inside("f"), "12345").expect("write the file");
    make_junction(&dir.inside("junction"), &dir.0.join("out"));
    std::fs::write(dir.inside("socket"), "").expect("write the file");
    make_reparse_point(&dir.inside("socket"), 0x8000_0023, &[]);
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    for (name, follow, file_type) in [
        ("f", true, FileType::File),
        ("junction", false, FileType::Symlink),
        ("socket", true, FileType::Other),
        ("socket", false, FileType::Other),
        (".", true, FileType::Dir),
    ] {
        let path = dir.inside(name);
        let path = path.to_str().expect("a UTF-8 path");
        let info = ok(scope.metadata(name, follow));
        assert_eq!(info.file_type, file_type, "{name} {follow}");
        let by_path = ok(StdFs::default().metadata(path, follow));
        assert_eq!(info, by_path, "{name} {follow}");
    }
    let e = error(scope.set_times("socket", FileTimes::default()));
    assert_eq!(e.kind, HostErrorKind::Unsupported);
}

// A new link is one that Windows follows: with `\`, to a directory where one is inside. What is
// outside is not looked at.
#[test]
fn links_are_those_of_windows() {
    let dir = Scratch::new("links");
    if !can_link(&dir) {
        return;
    }
    std::fs::create_dir_all(dir.inside("a/b")).expect("create the directories");
    std::fs::write(dir.inside("a/f"), "text").expect("write the file");
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    let out = dir.0.join("out");
    let out = out.to_str().expect("a UTF-8 path").replace('\\', "/");
    for (name, target, is_dir) in [
        ("a/to-f", "f", false),
        ("a/to-b", "b", true),
        ("a/to-a", "../a", true),
        ("a/up", "../../out", false),
        ("a/none", "none", false),
        ("a/absolute", &out, false),
        ("a/file", &format!("{out}/secret"), false),
        ("a/server", "//localhost/none", false),
        // Back inside only by a way outside
        ("a/around", "../../in/a", false),
        ("a/inside", &out.replace("/out", "/in/a"), false),
    ] {
        ok(scope.create_symlink(name, target));
        let path = dir.inside(name);
        let made = std::fs::symlink_metadata(&path)
            .expect("the link")
            .file_type();
        assert_eq!(
            (made.is_symlink_file(), made.is_symlink_dir()),
            (!is_dir, is_dir),
            "{name}"
        );
        assert_eq!(
            ok(scope.read_link(name)),
            target.replace('/', "\\"),
            "{name}"
        );
        // The OS keeps the same for the link that std creates
        let same = dir.inside("same");
        symlink_file(target.replace('/', "\\"), &same).expect("create the link");
        assert_eq!(
            std::fs::read_link(&path).expect("the target"),
            std::fs::read_link(&same).expect("the target"),
            "{name}"
        );
        std::fs::remove_file(same).expect("remove the link");
        assert_eq!(
            error(scope.create_symlink(name, target)).kind,
            HostErrorKind::AlreadyExists,
            "{name}"
        );
    }
    let by_link = |name: &str| std::fs::read_to_string(dir.inside(name)).expect("follow the link");
    assert_eq!(by_link("a/to-f"), "text");
    assert_eq!(by_link("a/to-a/f"), "text");
    assert_eq!(by_link("a/file"), "SECRET");
}

// Opening keeps the rules of std: a file is cut only when asked, appending writes at the end, a
// read-only file can be removed but not written.
#[test]
fn files_are_opened_as_by_path() {
    let dir = Scratch::new("files");
    std::fs::write(dir.inside("f"), "12345").expect("write the file");
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    let content = || std::fs::read_to_string(dir.inside("f")).expect("the file");
    let write = OpenOptions {
        write: true,
        ..OpenOptions::default()
    };
    let append = OpenOptions {
        append: true,
        ..OpenOptions::default()
    };
    let mut file = ok(scope.open("f", write));
    ok(file.write(b"ab"));
    drop(file);
    assert_eq!(content(), "ab345");
    let mut file = ok(scope.open("f", append));
    ok(file.write(b"c"));
    ok(file.write(b"d"));
    drop(file);
    assert_eq!(content(), "ab345cd");
    let mut file = ok(scope.open("f", OpenOptions::create()));
    ok(file.write(b"x"));
    drop(file);
    assert_eq!(content(), "x");
    let mut permissions = std::fs::metadata(dir.inside("f"))
        .expect("the attributes")
        .permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(dir.inside("f"), permissions).expect("make it read-only");
    assert_eq!(
        error(scope.open("f", write)).kind,
        HostErrorKind::PermissionDenied
    );
    ok(scope.remove_file("f"));
    assert!(!dir.inside("f").exists());
}

// A listing goes on over more names than the OS gives at once, in batches of the size asked for.
#[test]
fn a_long_directory_is_listed_in_batches() {
    let dir = Scratch::new("listing");
    let name = |n: usize| format!("{n:03}-{}", "x".repeat(60));
    for n in 0..400 {
        std::fs::write(dir.inside(&name(n)), "").expect("write the file");
    }
    let mut scope = dir.scope(ScopeLinks::NoLinks);
    let mut reader = ok(scope.read_dir("."));
    let mut found = Vec::new();
    loop {
        let batch = ok(reader.next_batch(150));
        if batch.is_empty() {
            break;
        }
        assert!(batch.len() == 150 || found.len() == 300);
        found.extend(batch.into_iter().map(|e| e.name));
    }
    found.sort();
    assert_eq!(found, (0..400).map(name).collect::<Vec<_>>());
}

// Names that Win32 takes for something else, and those a caller did not check, reach nothing.
#[test]
fn names_that_name_no_entry_are_refused() {
    let dir = Scratch::new("names");
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    for name in [
        "NUL", "nul.txt", "COM1", "lpt²", "f:s", "C:f", "f.", "f ", "/f", r"\f", r"C:\f",
    ] {
        let e = error(scope.open(name, OpenOptions::create()));
        assert_eq!(e.kind, HostErrorKind::PathEscapes, "{name}");
    }
    for name in ["", "a\0b"] {
        let e = error(scope.metadata(name, true));
        assert_eq!(e.kind, HostErrorKind::InvalidInput, "{name:?}");
    }
    for name in [".", "..", "a/..", r"a\."] {
        let e = error(scope.remove_dir(name));
        assert_eq!(e.kind, HostErrorKind::InvalidInput, "{name}");
    }
    let entries = ok(ok(scope.read_dir(".")).next_batch(9));
    assert!(entries.is_empty(), "{entries:?}");
}

// The standard library looks these names up by path instead.
#[test]
fn following_links_outside_is_left_to_the_library() {
    let dir = Scratch::new("outside");
    let path = dir.0.join("in");
    let path = path.to_str().expect("a UTF-8 path");
    let e = error(StdFs::default().open_scope(path, ScopeLinks::FollowOutside));
    assert_eq!(e.kind, HostErrorKind::Unsupported);
}

/// Deletes the tree `name`, a few entries at a time.
fn delete_tree(
    scope: &mut Box<dyn DirScope>,
    name: &str,
    cross_mounts: bool,
) -> Result<(), HostError> {
    let mut deletion = done(scope.delete_tree(name, cross_mounts))?;
    while !done(deletion.step(7))? {}
    Ok(())
}

// Junctions in a tree go and not what they lead to, and so do what is marked read-only and what
// has a name that is no Unicode text.
#[test]
fn a_tree_goes_with_its_junctions() {
    use std::os::windows::ffi::OsStringExt;

    let dir = Scratch::new("tree");
    std::fs::create_dir_all(dir.inside("t/a/b")).expect("create the directories");
    make_junction(&dir.inside("t/a/junction"), &dir.0.join("out"));
    make_junction(&dir.inside("junction"), &dir.0.join("out"));
    let odd = std::ffi::OsString::from_wide(&[0xD800, 0x61]);
    std::fs::create_dir(dir.inside("t").join(&odd)).expect("create the directory");
    std::fs::write(dir.inside("t").join(&odd).join(&odd), "").expect("write the file");
    for path in ["t/a/b/f", "t/a/b"] {
        let path = dir.inside(path);
        if path.ends_with("f") {
            std::fs::write(&path, "").expect("write the file");
        }
        let mut permissions = std::fs::metadata(&path).expect("the entry").permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&path, permissions).expect("mark it");
    }
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    for name in ["t", "junction"] {
        delete_tree(&mut scope, name, true).expect(name);
        assert!(
            std::fs::symlink_metadata(dir.inside(name)).is_err(),
            "{name}"
        );
    }
    dir.check_outside();
}

// A directory in a deep tree is reached again after it was closed.
#[test]
fn a_deep_tree_goes() {
    let dir = Scratch::new("deep-tree");
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    let mut at = String::from("t");
    for _ in 0..200 {
        for name in ["a", "z", "d"] {
            ok(scope.create_dir(&format!("{at}/{name}"), true));
        }
        at.push_str("/d");
    }
    delete_tree(&mut scope, "t", false).expect("delete the tree");
    assert!(std::fs::symlink_metadata(dir.inside("t")).is_err());
}

// What another program deletes meanwhile is no failure, though Windows refuses the access to it.
#[test]
fn two_deletions_of_a_tree_at_once_succeed() {
    let dir = Scratch::new("twice");
    for _ in 0..20 {
        let mut path = dir.inside("t");
        for _ in 0..20 {
            path.push("d");
            std::fs::create_dir_all(path.join("s")).expect("create the directories");
            std::fs::write(path.join("f"), "").expect("write the file");
        }
        std::thread::scope(|threads| {
            let deletions = [0, 1].map(|_| {
                threads.spawn(|| delete_tree(&mut dir.scope(ScopeLinks::InsideOnly), "t", false))
            });
            for deletion in deletions {
                match deletion.join().expect("the thread") {
                    // Started after the end of the other
                    Err(e) if e.kind == HostErrorKind::NotFound => {}
                    result => result.expect("delete the tree"),
                }
            }
        });
        assert!(std::fs::symlink_metadata(dir.inside("t")).is_err());
    }
}

// A file that is deleted but still open in another program stays in its directory until that closes
// it. The deletion waits for a moment.
#[test]
fn a_file_being_deleted_is_waited_for() {
    let dir = Scratch::new("pending");
    std::fs::create_dir_all(dir.inside("t/d")).expect("create the directories");
    let path = dir.inside("t/d/f");
    std::fs::write(&path, "").expect("write the file");
    let held = std::fs::File::open(&path).expect("open the file");
    let deleted = std::fs::OpenOptions::new()
        .access_mode(DELETE)
        .open(&path)
        .expect("open the file to delete it");
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the handle is open and `info` readable for its size.
    let result = unsafe {
        SetFileInformationByHandle(
            deleted.as_raw_handle(),
            FileDispositionInfo,
            (&raw const info).cast(),
            u32::try_from(size_of::<FILE_DISPOSITION_INFO>()).expect("a small structure"),
        )
    };
    assert_ne!(result, 0, "{}", io::Error::last_os_error());
    drop(deleted);
    std::thread::scope(|threads| {
        threads.spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(held);
        });
        delete_tree(&mut dir.scope(ScopeLinks::InsideOnly), "t", false).expect("delete the tree");
    });
    assert!(std::fs::symlink_metadata(dir.inside("t")).is_err());
}

// The mount of a volume stays, and the rest goes. The volume here does not exist: a test must
// not risk what is on a real one.
#[test]
fn the_mount_of_a_volume_is_left() {
    let dir = Scratch::new("volume-tree");
    std::fs::create_dir_all(dir.inside("t/a")).expect("create the directories");
    std::fs::write(dir.inside("t/a/f"), "").expect("write the file");
    std::fs::write(dir.inside("t/f"), "").expect("write the file");
    let volume = r"\??\Volume{00000000-1111-2222-3333-444444444444}\";
    make_mount_point(&dir.inside("t/a/volume"), volume);
    let mut scope = dir.scope(ScopeLinks::InsideOnly);
    for (name, cross_mounts, expected) in [
        ("t/a/volume", false, "'t/a/volume' is a mount point"),
        ("t", false, "'t/a/volume' is a mount point"),
        ("t", true, "'t/a/volume': its volume is not there"),
    ] {
        let e = delete_tree(&mut scope, name, cross_mounts).expect_err("the mount stays");
        assert_eq!(
            (e.kind, e.message.as_str()),
            (HostErrorKind::Other, expected)
        );
        assert!(std::fs::symlink_metadata(dir.inside("t/a/volume")).is_ok());
        assert_eq!(dir.inside("t/a/f").exists(), name != "t");
    }
}
