//! `TFile.CreateNew` and `TDirectory.CreateNew` (`docs/spec/stdlib/System.IOUtils/TFile.md`
//! chapter 5) on the file system of the OS. The rest is in
//! `tests/golden/host/create_with_permissions.pas`.

#![cfg(not(target_os = "wasi"))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir(name: &str, program: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create the test directory");
    fs::write(dir.join("app.pas"), program).expect("write the program");
    dir
}

/// What `command`, which runs the program of `dir`, prints.
fn output(dir: &Path, command: &mut Command) -> String {
    let out = command
        .current_dir(dir)
        .env("PUY_HOME", dir.join("puy-home"))
        .output()
        .expect("run puy");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}

/// Creates a file and a directory for each mode given in decimal, and writes to the file.
#[cfg(unix)]
const CREATE: &str = "program CreateThem;
uses System.SysUtils, System.Classes, System.IOUtils;
begin
  for var I := 1 to ParamCount do
  begin
    var Asked: TFilePermissions := [];
    for var P := Low(TFilePermission) to High(TFilePermission) do
      if StrToInt(ParamStr(I)) and (1 shl Ord(P)) <> 0 then
        Include(Asked, P);
    var S := TFile.CreateNew('file' + ParamStr(I), Asked);
    S.WriteBuffer(TEncoding.UTF8.GetBytes('abc'), 3);
    S.Close;
    TDirectory.CreateNew('dir' + ParamStr(I), Asked);
  end;
end.
";

// The permissions are those asked for whatever the umask, also where the owner may not read or
// write what was created.
#[cfg(unix)]
#[test]
fn umask_is_not_applied() {
    use std::os::unix::fs::PermissionsExt;
    let modes = [0o600, 0o666, 0o640, 0o400, 0o000, 0o300, 0o377, 0o777];
    for umask in ["000", "022", "077"] {
        let dir = dir(&format!("create_with_permissions_{umask}"), CREATE);
        let mut command = Command::new("sh");
        command
            .args(["-c", "umask $0; exec \"$@\"", umask])
            .args([env!("CARGO_BIN_EXE_puy"), "run", "app.pas"])
            .args(modes.map(|m: u32| m.to_string()));
        assert_eq!(output(&dir, &mut command), "");
        for mode in modes {
            for name in ["file", "dir"] {
                let path = dir.join(format!("{name}{mode}"));
                let m = fs::symlink_metadata(&path).expect("look");
                // The next run of the test can only remove a directory it can open
                fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("open up");
                let got = m.permissions().mode() & 0o7777;
                assert_eq!(got, mode, "{name} {got:o} for {mode:o}, umask {umask}");
                if name == "file" {
                    assert_eq!(m.len(), 3, "{mode:o}, umask {umask}");
                }
            }
        }
    }
}

// A directory does not get the set-group-ID bit that Linux hands down from its parent.
#[cfg(unix)]
#[test]
fn set_group_id_is_not_inherited() {
    use std::os::unix::fs::PermissionsExt;
    let dir = dir(
        "create_with_permissions_group",
        "program Group;
uses System.SysUtils, System.IOUtils;
begin
  TDirectory.CreateNew('parent/dir', [TFilePermission.fpOwnerRead, TFilePermission.fpOwnerWrite,
    TFilePermission.fpOwnerExecute]);
end.
",
    );
    let parent = dir.join("parent");
    fs::create_dir(&parent).expect("create the parent");
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o2755)).expect("set");
    let mut command = Command::new(env!("CARGO_BIN_EXE_puy"));
    assert_eq!(output(&dir, command.args(["run", "app.pas"])), "");
    let m = fs::metadata(parent.join("dir")).expect("look");
    assert_eq!(m.permissions().mode() & 0o7777, 0o700);
}

// A directory can have the bits of a mode that are not about reading, writing and searching.
#[cfg(unix)]
#[test]
fn sticky_directory() {
    use std::os::unix::fs::PermissionsExt;
    let dir = dir(
        "create_with_permissions_sticky",
        "program Sticky;
uses System.SysUtils, System.IOUtils;
begin
  TDirectory.CreateNew('dir', [TFilePermission.fpOwnerRead, TFilePermission.fpOwnerWrite,
    TFilePermission.fpOwnerExecute, TFilePermission.fpOtherWrite, TFilePermission.fpSticky]);
end.
",
    );
    let mut command = Command::new(env!("CARGO_BIN_EXE_puy"));
    assert_eq!(output(&dir, command.args(["run", "app.pas"])), "");
    let m = fs::metadata(dir.join("dir")).expect("look");
    assert_eq!(m.permissions().mode() & 0o7777, 0o1702);
}

// Nothing is created through a symbolic link, and what is there keeps its permissions.
#[cfg(unix)]
#[test]
fn existing_ones_are_refused() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = dir(
        "create_with_permissions_existing",
        "program Existing;
uses System.SysUtils, System.Classes, System.IOUtils;
begin
  for var Name in ['file', 'dir', 'link', 'missing/new'] do
  begin
    try
      TFile.CreateNew(Name, []);
    except
      on E: EInOutError do
        WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    end;
    try
      TDirectory.CreateNew(Name, []);
    except
      on E: EInOutError do
        WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    end;
  end;
end.
",
    );
    fs::write(dir.join("file"), "abc").expect("write the file");
    fs::create_dir(dir.join("dir")).expect("create the directory");
    for name in ["file", "dir"] {
        fs::set_permissions(dir.join(name), fs::Permissions::from_mode(0o751)).expect("set");
    }
    symlink("target", dir.join("link")).expect("create the link");
    let mut command = Command::new(env!("CARGO_BIN_EXE_puy"));
    let mut expected = String::new();
    for name in ["file", "dir", "link"] {
        for what in ["file", "directory"] {
            expected += &format!(
                "EInOutError ekAlreadyExists: cannot create {what} '{name}': already exists\n"
            );
        }
    }
    for what in ["file", "directory"] {
        expected += &format!(
            "EDirectoryNotFoundException ekNotFound: \
             cannot create {what} 'missing/new': directory not found\n"
        );
    }
    assert_eq!(output(&dir, command.args(["run", "app.pas"])), expected);
    assert_eq!(fs::read_to_string(dir.join("file")).expect("read"), "abc");
    for name in ["file", "dir"] {
        let m = fs::metadata(dir.join(name)).expect("read the attributes");
        assert_eq!(m.permissions().mode() & 0o7777, 0o751, "{name}");
    }
    assert!(fs::symlink_metadata(dir.join("target")).is_err());
}

// Where the OS has no permission bits, nothing is created.
#[cfg(windows)]
#[test]
fn refused_on_windows() {
    let dir = dir(
        "create_with_permissions_windows",
        "program Refused;
uses System.SysUtils, System.Classes, System.IOUtils;
begin
  try
    TFile.CreateNew('new', []);
  except
    on E: ENotSupportedException do
      WriteLn(E.ErrorKind);
  end;
  try
    TDirectory.CreateNew('new', []);
  except
    on E: ENotSupportedException do
      WriteLn(E.ErrorKind);
  end;
end.
",
    );
    let mut command = Command::new(env!("CARGO_BIN_EXE_puy"));
    assert_eq!(
        output(&dir, command.args(["run", "app.pas"])),
        "ekUnsupported\nekUnsupported\n"
    );
    assert!(fs::symlink_metadata(dir.join("new")).is_err());
}
