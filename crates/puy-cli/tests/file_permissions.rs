//! The permission bits, the owner and the other details of `TFile.GetInfo`
//! (`docs/spec/stdlib/System.IOUtils/TFile.md` chapter 5) on the file system of the OS. The rest
//! is in `tests/golden/host/file_permissions.pas`.

#![cfg(not(target_os = "wasi"))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir(name: &str, program: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create the test directory");
    fs::write(dir.join("app.pas"), program).expect("write the program");
    fs::write(dir.join("file"), "abc").expect("write the file");
    dir
}

/// What the program of `dir` prints with the parameters `args`.
fn run(dir: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_puy"))
        .args(["run", "app.pas"])
        .args(args)
        .current_dir(dir)
        .env("PUY_HOME", dir.join("puy-home"))
        .output()
        .expect("run puy");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}

/// Prints the details of the path that is the first parameter, the link itself, in one line.
#[cfg(unix)]
const DETAILS: &str = "program Details;
uses System.SysUtils, System.IOUtils;
begin
  var Info := TFile.GetInfo(ParamStr(1), False);
  var Bits := 0;
  for var P in Info.Permissions do
    Bits := Bits or (1 shl Ord(P));
  WriteLn(Info.Kind, ' ', Info.Size, ' ', Info.Modified, ' ', Bits, ' ', Info.StatusChanged, ' ',
    Info.Device, ' ', Info.Inode, ' ', Info.LinkCount, ' ', Info.UserId, ' ', Info.GroupId);
  WriteLn(Info.HasPermissions, Info.HasStatusChanged, Info.HasIdentity, Info.HasOwner);
end.
";

// `GetInfo` gives what `lstat` does, for a file with special bits and a second name, and for a
// symbolic link itself.
#[cfg(unix)]
#[test]
fn details_are_those_of_lstat() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    let dir = dir("file_permissions_details", DETAILS);
    let file = dir.join("file");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o4751)).expect("set the permissions");
    fs::hard_link(&file, dir.join("second")).expect("create the second name");
    symlink("missing", dir.join("link")).expect("create the link");
    for (name, kind) in [("file", "fkFile"), ("link", "fkSymLink")] {
        let out = run(&dir, &[name]);
        let m = fs::symlink_metadata(dir.join(name)).expect("read the attributes");
        let expected = format!(
            "{kind} {} {} {} {} {} {} {} {} {}\nTRUETRUETRUETRUE\n",
            m.len(),
            m.mtime() * 1_000_000_000 + m.mtime_nsec(),
            m.mode() & 0o7777,
            m.ctime() * 1_000_000_000 + m.ctime_nsec(),
            m.dev(),
            m.ino(),
            m.nlink(),
            m.uid(),
            m.gid()
        );
        assert_eq!(out, expected, "{name}");
    }
}

// `SetPermissions` sets the bits of a directory, and of what a link points to.
#[cfg(unix)]
#[test]
fn permissions_are_set() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = dir(
        "file_permissions_set",
        "program SetThem;
uses System.SysUtils, System.IOUtils;
begin
  TFile.SetPermissions('link', TFile.GetPermissions('link') + [TFilePermission.fpOwnerExecute]);
  TFile.SetPermissions('dir', [TFilePermission.fpOwnerRead, TFilePermission.fpOwnerWrite,
    TFilePermission.fpOwnerExecute, TFilePermission.fpSticky]);
end.
",
    );
    fs::create_dir(dir.join("dir")).expect("create the directory");
    fs::set_permissions(dir.join("file"), fs::Permissions::from_mode(0o640)).expect("set");
    symlink("file", dir.join("link")).expect("create the link");
    assert_eq!(run(&dir, &[]), "");
    for (name, mode) in [("file", 0o740), ("dir", 0o1700)] {
        let m = fs::metadata(dir.join(name)).expect("read the attributes");
        assert_eq!(m.permissions().mode() & 0o7777, mode, "{name}");
    }
}

// `SetOwner` sets the user and the group apart, of a link itself or of what it points to. Only
// root may give a file away, so for another user the test sees that it is refused.
#[cfg(unix)]
#[test]
fn owner_is_set() {
    use std::os::unix::fs::{MetadataExt, symlink};
    let dir = dir(
        "file_permissions_owner",
        "program Owner;
uses System.SysUtils, System.IOUtils;
begin
  try
    TFile.SetOwner('link', 11, 22);
    TFile.SetOwner('link', 33, 44, False);
    TFile.SetOwner('file', -1, 55);
    TFile.SetOwner('link', 66, -1, False);
    WriteLn('done');
  except
    on E: EInOutError do
      WriteLn(E.ErrorKind, ': ', E.Message);
  end;
end.
",
    );
    symlink("file", dir.join("link")).expect("create the link");
    let owner = |name: &str| {
        let m = fs::symlink_metadata(dir.join(name)).expect("read the attributes");
        (m.uid(), m.gid())
    };
    let before = owner("file");
    let out = run(&dir, &[]);
    if before.0 == 0 {
        assert_eq!(out, "done\n");
        assert_eq!((owner("file"), owner("link")), ((11, 55), (66, 44)));
    } else {
        assert_eq!(
            out,
            "ekPermissionDenied: cannot set the owner of 'link': permission denied\n"
        );
        assert_eq!(owner("file"), before);
    }
}

// A dangling link has an owner itself, but following it finds nothing.
#[cfg(unix)]
#[test]
fn owner_of_a_dangling_link() {
    let dir = dir(
        "file_permissions_dangling",
        "program Dangling;
uses System.SysUtils, System.IOUtils;
begin
  TFile.SetOwner('dangling', -1, -1, False);
  try
    TFile.SetOwner('dangling', -1, -1);
  except
    on E: EFileNotFoundException do
      WriteLn(E.Message);
  end;
end.
",
    );
    std::os::unix::fs::symlink("missing", dir.join("dangling")).expect("create the link");
    assert_eq!(
        run(&dir, &[]),
        "cannot set the owner of 'dangling': file not found\n"
    );
}

// Where the OS keeps none of this, it reads as absent and setting it is refused.
#[cfg(windows)]
#[test]
fn absent_on_windows() {
    let dir = dir(
        "file_permissions_absent",
        "program Absent;
uses System.SysUtils, System.IOUtils;
begin
  var Info := TFile.GetInfo('file');
  WriteLn(Info.Size, Info.HasPermissions, Info.HasStatusChanged, Info.HasIdentity, Info.HasOwner);
  try
    TFile.SetPermissions('file', []);
  except
    on E: ENotSupportedException do
      WriteLn(E.ErrorKind);
  end;
  try
    TFile.SetOwner('file', 0, 0);
  except
    on E: ENotSupportedException do
      WriteLn(E.ErrorKind);
  end;
end.
",
    );
    assert_eq!(
        run(&dir, &[]),
        "3FALSEFALSEFALSEFALSE\nekUnsupported\nekUnsupported\n"
    );
}
