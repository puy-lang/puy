//! The file system and the OS information of the native runtime (`docs/design/stdlib.md` 3.4.1),
//! through the `HostSet` it builds. File system tests work in a directory of their own under the
//! temporary directory, by absolute paths, so they can run in parallel.

// WASI has no temporary directory to work in, and no process ID
#![cfg(not(target_os = "wasi"))]

use std::task::{Context, Poll, Waker};

use puy_host::{
    Capability, FileTimes, FileType, HostError, HostErrorKind, HostFuture, HostSet, OpenOptions,
    SeekFrom,
};

/// The result of a `HostFuture`, which the native runtime completes at once.
fn done<T>(mut fut: HostFuture<T>) -> Result<T, HostError> {
    match fut.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(r) => r,
        Poll::Pending => panic!("the native runtime completes host futures at once"),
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

/// A fresh directory for one test, removed with everything in it when dropped.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("puy-host-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create the scratch directory");
        Scratch(dir)
    }

    /// The absolute path of `name` inside the directory.
    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Held by the tests that read or change the working directory, which is one per process.
static WORKING_DIR: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn host() -> HostSet {
    let reactor = puy_runtime_native::Reactor::new().expect("native reactor");
    puy_runtime_native::host_set(Some(&reactor))
}

#[cfg(target_os = "linux")]
mod service {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixDatagram};
    use std::time::Duration;

    use super::{Scratch, host};

    fn receive(socket: &UnixDatagram) -> String {
        socket
            .set_read_timeout(Some(Duration::from_secs(1)))
            .expect("set receive timeout");
        let mut bytes = [0; 256];
        let len = socket.recv(&mut bytes).expect("receive service datagram");
        String::from_utf8(bytes[..len].to_vec()).expect("UTF-8 state")
    }

    // A pathname socket receives the complete multi-line state in one datagram.
    #[test]
    fn service_path_datagram() {
        let scratch = Scratch::new("notify");
        let path = scratch.path("notify.sock");
        let receiver = UnixDatagram::bind(&path).expect("bind notification socket");
        let mut host = host();
        let process = host.process().expect("process host");
        assert!(process.notify_service(&path, "READY=1\nSTATUS=x").unwrap());
        assert_eq!(receive(&receiver), "READY=1\nSTATUS=x");
    }

    // The leading @ names an abstract socket rather than a filesystem path.
    #[test]
    fn service_abstract_datagram() {
        let name = format!("puy-test-{}", std::process::id());
        let addr = SocketAddr::from_abstract_name(&name).expect("abstract socket address");
        let receiver = UnixDatagram::bind_addr(&addr).expect("bind abstract notification socket");
        let mut host = host();
        let process = host.process().expect("process host");
        assert!(
            process
                .notify_service(&format!("@{name}"), "READY=1")
                .unwrap()
        );
        assert_eq!(receive(&receiver), "READY=1");
    }

    // Reloading includes a monotonic timestamp on a second line of the datagram.
    #[test]
    fn service_reload_timestamp() {
        let scratch = Scratch::new("notify-reload");
        let path = scratch.path("notify.sock");
        let receiver = UnixDatagram::bind(&path).expect("bind notification socket");
        let mut host = host();
        let process = host.process().expect("process host");
        assert!(process.notify_service(&path, "RELOADING=1").unwrap());
        let message = receive(&receiver);
        let stamp = message
            .strip_prefix("RELOADING=1\nMONOTONIC_USEC=")
            .expect("reload state followed by monotonic time");
        assert!(stamp.parse::<u64>().is_ok(), "{stamp}");
    }

    // Managed queries support without queueing a datagram.
    #[test]
    fn service_empty_state_does_not_send() {
        let scratch = Scratch::new("notify-empty");
        let path = scratch.path("notify.sock");
        let receiver = UnixDatagram::bind(&path).expect("bind notification socket");
        receiver.set_nonblocking(true).expect("check receive queue");
        let mut host = host();
        let process = host.process().expect("process host");
        assert!(process.notify_service(&path, "").unwrap());
        assert_eq!(
            receiver.recv(&mut [0; 1]).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    // The host reports a failure if the pathname has no listening socket.
    #[test]
    fn service_missing_socket_errors() {
        let scratch = Scratch::new("notify-missing");
        let mut host = host();
        let process = host.process().expect("process host");
        assert!(
            process
                .notify_service(&scratch.path("missing.sock"), "READY=1")
                .is_err()
        );
    }
}

// Getting a host independently of the isolate loop leaves its I/O backend unspecified.
#[test]
fn standalone_isolate_host_has_no_backend() {
    let host = host();
    let isolates = host.isolates.expect("native isolate host");
    assert_eq!(
        isolates.host_set().io_backend,
        puy_host::IoBackend::Unavailable
    );
}

// Every capability of the native runtime is there.
#[test]
fn native_host_set_has_every_capability() {
    let host = host();
    for cap in Capability::ALL {
        assert_eq!(host.absent(cap), None, "{cap:?}");
    }
}

// The OS resolver returns at least one loopback address for localhost.
#[test]
fn localhost_resolves_to_loopback() {
    let mut host = host();
    let addresses = ok(host.net().unwrap().resolve("localhost"));
    assert!(addresses.iter().any(std::net::IpAddr::is_loopback));
}

// These strings also appear in the Pascal IP address golden case.
#[test]
fn ipv6_display_uses_canonical_form() {
    for (input, expected) in [
        ("::", "::"),
        ("::1", "::1"),
        ("2001:DB8:0:0:1:0:0:1", "2001:db8::1:0:0:1"),
        ("2001:db8:0:0:0:0:2:1", "2001:db8::2:1"),
        ("::ffff:192.0.2.1", "::ffff:192.0.2.1"),
        ("1:0:0:2:0:0:0:3", "1:0:0:2::3"),
        ("1:0:2:3:4:5:6:7", "1:0:2:3:4:5:6:7"),
        ("2001:db8:0:0:0:0:0:0", "2001:db8::"),
        ("::192.0.2.1", "::c000:201"),
        ("1:2:3:4:5:6:192.0.2.1", "1:2:3:4:5:6:c000:201"),
    ] {
        assert_eq!(
            input.parse::<std::net::Ipv6Addr>().unwrap().to_string(),
            expected,
            "{input}"
        );
    }
}

// A file written through `File` reads back the same, and the position, the length and the
// attributes follow the writes.
#[test]
fn file_write_seek_read() {
    let dir = Scratch::new("file_write_seek_read");
    let mut host = host();
    let fs = host.fs().unwrap();
    let path = dir.path("a.bin");
    let mut f = ok(fs.open(&path, OpenOptions::create()));
    ok(f.write(b"hello, world"));
    ok(f.flush());
    ok(f.sync());
    assert_eq!(ok(f.seek(SeekFrom::Current(0))), 12);
    assert_eq!(ok(f.seek(SeekFrom::End(-5))), 7);
    ok(f.write(b"WORLD"));
    ok(f.set_len(10));
    let m = ok(f.metadata());
    assert_eq!(
        (m.file_type, m.len, m.readonly),
        (FileType::File, 10, false)
    );
    assert!(m.modified.is_some());
    drop(f);

    let mut f = ok(fs.open(&path, OpenOptions::read()));
    assert_eq!(ok(f.read(4)), b"hell");
    assert_eq!(ok(f.read(100)), b"o, WOR");
    assert_eq!(ok(f.read(100)), b"");
    assert_eq!(ok(f.seek(SeekFrom::Start(7))), 7);
    assert_eq!(ok(f.read(100)), b"WOR");
}

// `append` writes at the end whatever the position, and `create_new` refuses an existing file.
#[test]
fn file_append_and_create_new() {
    let dir = Scratch::new("file_append_and_create_new");
    let mut host = host();
    let fs = host.fs().unwrap();
    let path = dir.path("log.txt");
    let new = OpenOptions {
        write: true,
        create_new: true,
        ..OpenOptions::default()
    };
    ok(ok(fs.open(&path, new)).write(b"one\n"));
    assert_eq!(kind(fs.open(&path, new)), HostErrorKind::AlreadyExists);
    let append = OpenOptions {
        append: true,
        ..OpenOptions::default()
    };
    let mut f = ok(fs.open(&path, append));
    ok(f.seek(SeekFrom::Start(0)));
    ok(f.write(b"two\n"));
    drop(f);
    assert_eq!(std::fs::read(&path).unwrap(), b"one\ntwo\n");
}

// Someone who looks at a file or a directory while it is created never sees a permission bit that
// was not asked for. (The usual umask lets everyone read, so setting the permissions after
// creating would show here, though not in every run.)
#[cfg(unix)]
#[test]
fn created_with_permissions_from_the_start() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Scratch::new("created_with_permissions_from_the_start");
    let paths: Vec<String> = (0..500).map(|i| dir.path(&format!("n{i}"))).collect();
    let watched = paths.clone();
    let watcher = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        for path in watched {
            let mode = loop {
                if let Ok(m) = std::fs::symlink_metadata(&path) {
                    break m.permissions().mode() & 0o7777;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "{path} was not created"
                );
            };
            assert_eq!(mode & !0o700, 0, "{path}: {mode:o}");
        }
    });
    let mut host = host();
    let fs = host.fs().unwrap();
    let new = OpenOptions {
        write: true,
        create_new: true,
        permissions: Some(0o600),
        ..OpenOptions::default()
    };
    for (i, path) in paths.iter().enumerate() {
        if i % 2 == 0 {
            drop(ok(fs.open(path, new)));
        } else {
            ok(fs.create_dir_with_permissions(path, 0o700));
        }
    }
    watcher
        .join()
        .expect("no permission that was not asked for");
}

// The permissions are only for a file that is created, so that they cannot be given in vain.
#[test]
fn permissions_need_create_new() {
    let dir = Scratch::new("permissions_need_create_new");
    let mut host = host();
    let fs = host.fs().unwrap();
    let path = dir.path("f");
    let options = OpenOptions {
        permissions: Some(0o600),
        ..OpenOptions::create()
    };
    assert_eq!(kind(fs.open(&path, options)), HostErrorKind::Unsupported);
    assert!(std::fs::symlink_metadata(&path).is_err());
}

// Opening a missing file is `NotFound`, and opening a directory is `IsDirectory` on every OS.
#[test]
fn open_errors_by_kind() {
    let dir = Scratch::new("open_errors_by_kind");
    let mut host = host();
    let fs = host.fs().unwrap();
    assert_eq!(
        kind(fs.open(&dir.path("missing"), OpenOptions::read())),
        HostErrorKind::NotFound
    );
    // With and without a separator at the end, and opened for writing
    let sub = dir.path("sub");
    ok(fs.create_dir(&sub, false));
    for path in [sub.clone(), dir.path("")] {
        for options in [OpenOptions::read(), OpenOptions::create()] {
            assert_eq!(
                kind(fs.open(&path, options)),
                HostErrorKind::IsDirectory,
                "{path} {options:?}"
            );
        }
    }
    assert_eq!(
        kind(fs.metadata(&dir.path("missing"), true)),
        HostErrorKind::NotFound
    );
}

// A listing comes in batches of at most `max`, ends with an empty batch, and gives each entry's
// name and type.
#[test]
fn read_dir_in_batches() {
    let dir = Scratch::new("read_dir_in_batches");
    let mut host = host();
    let fs = host.fs().unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        std::fs::write(dir.path(name), name).unwrap();
    }
    ok(fs.create_dir(&dir.path("sub"), false));
    let mut r = ok(fs.read_dir(&dir.path("")));
    let mut sizes = Vec::new();
    let mut entries = Vec::new();
    loop {
        let batch = ok(r.next_batch(2));
        sizes.push(batch.len());
        if batch.is_empty() {
            break;
        }
        entries.extend(batch.into_iter().map(|e| (e.name, e.file_type)));
    }
    assert_eq!(sizes, [2, 2, 1, 0]);
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let f = FileType::File;
    assert_eq!(
        entries,
        [
            ("a.txt".to_string(), f),
            ("b.txt".to_string(), f),
            ("c.txt".to_string(), f),
            ("d.txt".to_string(), f),
            ("sub".to_string(), FileType::Dir),
        ]
    );
    assert_eq!(
        kind(fs.read_dir(&dir.path("missing"))),
        HostErrorKind::NotFound
    );
}

// Directories are made (with their parents when recursive) and removed; files are renamed,
// copied and removed.
#[test]
fn create_rename_copy_remove() {
    let dir = Scratch::new("create_rename_copy_remove");
    let mut host = host();
    let fs = host.fs().unwrap();
    let deep = dir.path("x/y/z");
    assert_eq!(kind(fs.create_dir(&deep, false)), HostErrorKind::NotFound);
    ok(fs.create_dir(&deep, true));
    ok(fs.create_dir(&deep, true));
    assert_eq!(
        kind(fs.create_dir(&deep, false)),
        HostErrorKind::AlreadyExists
    );
    assert_eq!(ok(fs.metadata(&deep, true)).file_type, FileType::Dir);

    let a = dir.path("a.txt");
    std::fs::write(&a, "abc").unwrap();
    let b = dir.path("x/b.txt");
    ok(fs.rename(&a, &b));
    assert_eq!(kind(fs.metadata(&a, true)), HostErrorKind::NotFound);
    assert_eq!(ok(fs.copy(&b, &a)), 3);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "abc");
    ok(fs.remove_file(&a));
    assert_eq!(kind(fs.remove_file(&a)), HostErrorKind::NotFound);

    ok(fs.remove_dir(&deep));
    assert_eq!(kind(fs.metadata(&deep, true)), HostErrorKind::NotFound);
    // Not empty
    assert!(done(fs.remove_dir(&dir.path("x"))).is_err());
}

// The times set are the times read back; the creation time is settable only on Windows.
#[test]
fn set_times_reads_back() {
    let dir = Scratch::new("set_times_reads_back");
    let mut host = host();
    let fs = host.fs().unwrap();
    let path = dir.path("t.txt");
    std::fs::write(&path, "t").unwrap();
    // 2001-09-09T01:46:40Z
    let when = 1_000_000_000_000_000_000;
    let times = FileTimes {
        accessed: Some(when),
        modified: Some(when + 1_000_000_000),
        created: None,
    };
    ok(fs.set_times(&path, times));
    let m = ok(fs.metadata(&path, true));
    assert_eq!(m.modified, Some(when + 1_000_000_000));
    assert_eq!(m.accessed, Some(when));
    // A directory too
    ok(fs.set_times(&dir.path(""), times));
    assert_eq!(
        ok(fs.metadata(&dir.path(""), true)).modified,
        Some(when + 1_000_000_000)
    );

    // Before the epoch: 1960-01-01T00:00:00Z
    let before = -315_619_200_000_000_000;
    let old = FileTimes {
        modified: Some(before),
        ..FileTimes::default()
    };
    ok(fs.set_times(&path, old));
    assert_eq!(ok(fs.metadata(&path, true)).modified, Some(before));

    let created = FileTimes {
        created: Some(when),
        ..FileTimes::default()
    };
    if cfg!(windows) {
        ok(fs.set_times(&path, created));
        assert_eq!(ok(fs.metadata(&path, true)).created, Some(when));
    } else {
        assert_eq!(
            kind(fs.set_times(&path, created)),
            HostErrorKind::Unsupported
        );
    }
}

// The read-only attribute is set and cleared, and a file that is read-only again takes writes.
#[test]
fn set_readonly_and_back() {
    let dir = Scratch::new("set_readonly_and_back");
    let mut host = host();
    let fs = host.fs().unwrap();
    let path = dir.path("r.txt");
    std::fs::write(&path, "r").unwrap();
    ok(fs.set_readonly(&path, true));
    assert!(ok(fs.metadata(&path, true)).readonly);
    ok(fs.set_readonly(&path, false));
    assert!(!ok(fs.metadata(&path, true)).readonly);
    ok(ok(fs.open(&path, OpenOptions::create())).write(b"w"));
}

// `canonicalize` resolves `..` to an absolute path, and a missing path is `NotFound`.
#[test]
fn canonicalize_resolves_dots() {
    let dir = Scratch::new("canonicalize_resolves_dots");
    let mut host = host();
    let fs = host.fs().unwrap();
    ok(fs.create_dir(&dir.path("sub"), false));
    std::fs::write(dir.path("f.txt"), "f").unwrap();
    let dotted = std::path::Path::new(&dir.path("sub"))
        .join("..")
        .join("f.txt");
    let canon = ok(fs.canonicalize(&dotted.to_string_lossy()));
    assert!(std::path::Path::new(&canon).is_absolute(), "{canon}");
    assert!(!canon.contains(".."), "{canon}");
    assert!(!canon.starts_with(r"\\?\"), "{canon}");
    assert!(canon.ends_with("f.txt"), "{canon}");
    assert_eq!(
        kind(fs.canonicalize(&dir.path("missing"))),
        HostErrorKind::NotFound
    );
}

// The times of a named pipe are refused instead of waiting for a writer to open it.
#[cfg(unix)]
#[test]
fn set_times_refuses_a_pipe() {
    let dir = Scratch::new("set_times_refuses_a_pipe");
    let mut host = host();
    let fs = host.fs().unwrap();
    let fifo = dir.path("fifo");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("run mkfifo");
    assert!(made.success());
    let times = FileTimes {
        modified: Some(0),
        ..FileTimes::default()
    };
    assert_eq!(kind(fs.set_times(&fifo, times)), HostErrorKind::Unsupported);
}

// A symbolic link is read as a link without following, as its target with following, and
// `read_link` gives the target as stored.
#[cfg(unix)]
#[test]
fn symlink_metadata_and_target() {
    let dir = Scratch::new("symlink_metadata_and_target");
    let mut host = host();
    let fs = host.fs().unwrap();
    std::fs::write(dir.path("target.txt"), "12345").unwrap();
    std::os::unix::fs::symlink("target.txt", dir.path("link")).unwrap();
    let link = dir.path("link");
    assert_eq!(ok(fs.metadata(&link, false)).file_type, FileType::Symlink);
    let m = ok(fs.metadata(&link, true));
    assert_eq!((m.file_type, m.len), (FileType::File, 5));
    assert_eq!(ok(fs.read_link(&link)), "target.txt");
    let names: Vec<_> = ok(ok(fs.read_dir(&dir.path(""))).next_batch(10))
        .into_iter()
        .filter(|e| e.name == "link")
        .map(|e| e.file_type)
        .collect();
    assert_eq!(names, [FileType::Symlink]);
    // Removing the link leaves the target
    ok(fs.remove_file(&link));
    assert_eq!(ok(fs.metadata(&dir.path("target.txt"), true)).len, 5);
}

// The final reparse point is a socket even when reached through a relative symlink.
#[cfg(windows)]
#[test]
fn metadata_follows_a_link_to_a_socket() {
    use std::os::windows::fs::symlink_file;

    use windows_sys::Win32::Foundation::ERROR_PRIVILEGE_NOT_HELD;

    let dir = Scratch::new("socket");
    let socket = dir.path("socket");
    let mut host = host();
    let _listener = host
        .net()
        .unwrap()
        .unix_listen(&socket, 1)
        .expect("listen on the Unix socket");
    let fs = host.fs().unwrap();
    assert_eq!(ok(fs.metadata(&socket, true)).file_type, FileType::Other);
    assert_eq!(ok(fs.metadata(&socket, false)).file_type, FileType::Other);

    let link = dir.path("link");
    let created = symlink_file("socket", &link);
    if created
        .as_ref()
        .is_err_and(|err| err.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD as i32))
    {
        // On systems without Developer Mode the caller may lack the symlink privilege.
        return;
    }
    created.unwrap();
    assert_eq!(ok(fs.metadata(&link, true)).file_type, FileType::Other);
    assert_eq!(ok(fs.metadata(&link, false)).file_type, FileType::Symlink);
}

// The values of the process are the ones std gives.
#[test]
fn os_values_of_the_process() {
    let _cwd = WORKING_DIR.lock().unwrap_or_else(|e| e.into_inner());
    let mut host = host();
    let os = host.os().unwrap();
    assert_eq!(os.process_id().unwrap(), std::process::id());
    assert!(os.cpu_count().unwrap() >= 1);
    assert_eq!(
        os.temp_dir().unwrap(),
        std::env::temp_dir().to_string_lossy()
    );
    assert_eq!(
        os.current_dir().unwrap(),
        std::env::current_dir().unwrap().to_string_lossy()
    );
    let v = os.os_version().unwrap();
    assert_eq!(v.platform, std::env::consts::OS);
    assert_eq!(v.arch, std::env::consts::ARCH);
    assert!(!v.name.is_empty());
    if cfg!(any(target_os = "linux", target_os = "macos", windows)) {
        assert!(v.major > 0, "{v:?}");
    }
}

// Changing the working directory is seen by the next read, and a missing directory is
// `NotFound`. The only test that changes it; it puts it back.
#[test]
fn set_current_dir_round_trip() {
    let _cwd = WORKING_DIR.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Scratch::new("set_current_dir_round_trip");
    let mut host = host();
    let os = host.os().unwrap();
    let before = os.current_dir().unwrap();
    os.set_current_dir(&dir.path("")).unwrap();
    let now = os.current_dir().unwrap();
    os.set_current_dir(&before).unwrap();
    assert_eq!(
        std::fs::canonicalize(&now).unwrap(),
        std::fs::canonicalize(&dir.0).unwrap()
    );
    assert_eq!(
        os.set_current_dir(&dir.path("missing")).unwrap_err().kind,
        HostErrorKind::NotFound
    );
}

// The list of environment variables is the process's.
#[test]
fn env_vars_are_the_processes() {
    let mut host = host();
    let env = host.env.as_mut().unwrap();
    let mut got = env.vars().unwrap();
    let mut want: Vec<_> = std::env::vars_os()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.to_string_lossy().into_owned(),
            )
        })
        .collect();
    got.sort();
    want.sort();
    assert_eq!(got, want);
    if let Some((name, value)) = got.first() {
        assert_eq!(env.get(name).unwrap().as_ref(), Some(value));
    }
}
