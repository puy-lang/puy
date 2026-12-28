//! `TFile.CreateSymLink`, `GetSymLinkTarget` and `CreateHardLink`
//! (`docs/spec/stdlib/System.IOUtils/TFile.md` chapters 6 and 7) on the file
//! system of the OS. The rest is in `tests/golden/host/file_links.pas`.

#![cfg(not(target_os = "wasi"))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir(name: &str, program: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("dir")).expect("create the test directory");
    fs::write(dir.join("app.pas"), program).expect("write the program");
    fs::write(dir.join("dir/file"), "abc").expect("write the file");
    dir
}

/// What the program of `dir` prints.
fn run(dir: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_puy"))
        .args(["run", "app.pas"])
        .current_dir(dir)
        .env("PUY_HOME", dir.join("puy-home"))
        .output()
        .expect("run puy");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}

/// Whether the user may create links: Windows wants the Developer Mode or a privilege. On CI
/// they must be allowed, or the Windows code would go untested while the tests pass.
fn links_are_allowed(dir: &Path) -> bool {
    #[cfg(windows)]
    {
        // ERROR_PRIVILEGE_NOT_HELD
        let probe = std::os::windows::fs::symlink_file("x", dir.join("probe"));
        let allowed = !probe.is_err_and(|e| e.raw_os_error() == Some(1314));
        assert!(
            allowed || std::env::var_os("CI").is_none(),
            "the CI runner cannot create symbolic links"
        );
        allowed
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        true
    }
}

// A link to a file, one to a directory and one to nothing are created, read back as written
// (Windows with its own separator) and followed; deleting them leaves what they point to.
#[test]
fn links_are_created_read_and_deleted() {
    let dir = dir(
        "file_links_created",
        "program Links;
uses System.SysUtils, System.IOUtils;
begin
  TFile.CreateSymLink('to-file', 'dir/file');
  TFile.CreateSymLink('dir/to-dir', '../dir');
  TFile.CreateSymLink('dangling', 'none/../missing');
  for var Name in ['to-file', 'dir/to-dir', 'dangling'] do
    WriteLn(TFile.GetSymLinkTarget(Name));
  WriteLn(TFile.ReadAllText('to-file'), ' ', TFile.ReadAllText('dir/to-dir/file'));
  WriteLn(TDirectory.Exists('dir/to-dir'), ' ', TFile.Exists('dangling'));
  TFile.Delete('to-file');
  TFile.Delete('dir/to-dir');
  TFile.Delete('dangling');
  WriteLn(Length(TDirectory.GetFileSystemEntries('dir')), ' ', TFile.ReadAllText('dir/file'));
end.
",
    );
    if !links_are_allowed(&dir) {
        return;
    }
    let targets = "dir/file\n../dir\nnone/../missing\n";
    let targets = if cfg!(windows) {
        targets.replace('/', "\\")
    } else {
        targets.to_string()
    };
    assert_eq!(run(&dir), format!("{targets}abc abc\nTRUE FALSE\n1 abc\n"));
}

// Deleting a tree deletes the links in it, not the directories they point to.
#[test]
fn a_tree_with_links_is_deleted() {
    let dir = dir(
        "file_links_tree",
        "program Tree;
uses System.SysUtils, System.IOUtils;
begin
  TDirectory.CreateDirectory('tree');
  TFile.CreateSymLink('tree/link', '../dir');
  TDirectory.Delete('tree', True);
  WriteLn(TDirectory.Exists('tree'), ' ', TFile.ReadAllText('dir/file'));
end.
",
    );
    if links_are_allowed(&dir) {
        assert_eq!(run(&dir), "FALSE abc\n");
    }
}

// What is not a link, what is missing and what is already there are the exceptions of TFile.
#[test]
fn failures_are_exceptions() {
    let dir = dir(
        "file_links_failures",
        "program Failures;
uses System.SysUtils, System.IOUtils;
procedure Attempt(const Work: TProc);
begin
  try
    Work();
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
end;
begin
  Attempt(procedure begin TFile.GetSymLinkTarget('dir/file') end);
  Attempt(procedure begin TFile.GetSymLinkTarget('dir') end);
  Attempt(procedure begin TFile.GetSymLinkTarget('none') end);
  TFile.CreateSymLink('dangling', 'x');
  TFile.CreateSymLink('to-dir', 'dir');
  for var Name in ['dir', 'dir/file', 'dangling', 'to-dir'] do
    Attempt(procedure begin TFile.CreateSymLink(Name, 'x') end);
  Attempt(procedure begin TFile.CreateSymLink('none/link', 'x') end);
end.
",
    );
    if links_are_allowed(&dir) {
        assert_eq!(
            run(&dir),
            "EInOutError ekOther: cannot read link 'dir/file': not a symbolic link
EInOutError ekOther: cannot read link 'dir': not a symbolic link
EFileNotFoundException ekNotFound: cannot read link 'none': file not found
EInOutError ekAlreadyExists: cannot create link 'dir': already exists
EInOutError ekAlreadyExists: cannot create link 'dir/file': already exists
EInOutError ekAlreadyExists: cannot create link 'dangling': already exists
EInOutError ekAlreadyExists: cannot create link 'to-dir': already exists
EDirectoryNotFoundException ekNotFound: cannot create link 'none/link': directory not found
"
        );
    }
}

// A hard link is the file under another name, and its failures are those of TFile. No OS wants a
// right for it.
#[test]
fn hard_links_are_other_names_of_a_file() {
    let dir = dir(
        "file_links_hard",
        "program HardLinks;
uses System.SysUtils, System.IOUtils;
procedure Attempt(const Link, Target: string);
begin
  try
    TFile.CreateHardLink(Link, Target);
    WriteLn('done');
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
end;
begin
  Attempt('second', 'dir/file');
  TFile.WriteAllText('second', 'changed');
  WriteLn(TFile.ReadAllText('dir/file'));
  TFile.Delete('dir/file');
  WriteLn(TFile.ReadAllText('second'));
  Attempt('second', 'second');
  Attempt('third', 'dir');
  Attempt('third', 'none');
  Attempt('none/third', 'second');
end.
",
    );
    assert_eq!(
        run(&dir),
        "done
changed
changed
EInOutError ekAlreadyExists: cannot create hard link 'second' to 'second': already exists
EInOutError ekIsDirectory: cannot create hard link 'third' to 'dir': is a directory
EFileNotFoundException ekNotFound: cannot link to 'none': file not found
EDirectoryNotFoundException ekNotFound: cannot create hard link 'none/third': directory not found
"
    );
}

// A symbolic link gets the second name itself, on every OS.
#[test]
fn a_hard_link_to_a_link_is_to_the_link_itself() {
    let dir = dir(
        "file_links_hard_to_link",
        "program HardLinkToLink;
uses System.SysUtils, System.IOUtils;
begin
  TFile.CreateSymLink('link', 'dir/file');
  TFile.CreateHardLink('second', 'link');
  WriteLn(TFile.GetInfo('second', False).Kind, ' ', TFile.ReadAllText('second'));
end.
",
    );
    if links_are_allowed(&dir) {
        assert_eq!(run(&dir), "fkSymLink abc\n");
    }
}

// Copying a file onto itself is an error that keeps the contents, by the same name and through
// links: the OS would empty the destination before the source is read.
#[test]
fn a_file_is_not_copied_onto_itself() {
    let dir = dir(
        "file_links_copy",
        "program CopyOntoItself;
uses System.SysUtils, System.IOUtils;
procedure Attempt(const Source, Dest: string);
begin
  try
    TFile.Copy(Source, Dest, True);
    WriteLn('copied');
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  WriteLn(TFile.ReadAllText(Source));
end;
begin
  TFile.CreateHardLink('hard', 'dir/file');
  TFile.CreateSymLink('soft', 'dir/file');
  Attempt('dir/file', 'dir/file');
  Attempt('dir/file', 'dir/../hard');
  Attempt('dir/file', 'soft');
  Attempt('soft', 'hard');
  Attempt('dir/file', 'other');
  Attempt('dir/file', 'other');
end.
",
    );
    if !links_are_allowed(&dir) {
        return;
    }
    let refused = |from: &str, to: &str| {
        format!(
            "EInOutError ekOther: cannot copy file '{from}' to '{to}': \
             the source and the destination are the same file\nabc\n"
        )
    };
    assert_eq!(
        run(&dir),
        [
            refused("dir/file", "dir/file"),
            refused("dir/file", "dir/../hard"),
            refused("dir/file", "soft"),
            refused("soft", "hard"),
            "copied\nabc\ncopied\nabc\n".to_string(),
        ]
        .concat()
    );
}
