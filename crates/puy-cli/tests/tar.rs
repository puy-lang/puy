//! `Puy.Tar` (`docs/spec/stdlib/Puy.Tar/README.md` chapters 3 and 5) on the file system of the
//! OS. The formats and the refusals are in `tests/golden/runtime/tar_*.pas` and
//! `tests/golden/host/tar_extract*.pas`.

#![cfg(not(target_os = "wasi"))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir(name: &str, program: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("in/sub/empty")).expect("create the test directory");
    fs::write(dir.join("app.pas"), program).expect("write the program");
    fs::write(dir.join("in/file"), "abc").expect("write the file");
    // Larger than what is read at a time
    fs::write(dir.join("in/sub/large"), vec![b'x'; 200_000]).expect("write the large file");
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

/// Packs `in` into a `.tar.gz` file, prints its entries and extracts it to `out`.
const ROUND_TRIP: &str = "program RoundTrip;
uses System.SysUtils, System.Classes, System.IOUtils, System.ZLib, Puy.Tar;
begin
  var Target := TFile.Create('a.tar.gz');
  var Gzip := TZCompressionStream.Create(Target, TZCompressionLevel.zcDefault, 31);
  var Writer := TTarWriter.Create(Gzip);
  Writer.AddDirectoryContents('in');
  Writer.Close;
  Gzip.Close;
  Target.Close;
  for var Pass := 1 to 2 do
  begin
    var Source := TFile.OpenRead('a.tar.gz');
    var Reader := TTarReader.Create(TZDecompressionStream.Create(Source, 31));
    if Pass = 1 then
      while Reader.Next do
        WriteLn(Ord(Reader.Entry.Kind), ' ', Reader.Entry.Name, ' ', Reader.Entry.LinkTarget)
    else
      Reader.ExtractAll('out');
    Source.Close;
  end;
end.
";

// Files and directories come back with their content and their time in whole seconds, on every
// OS.
#[test]
fn files_come_back_from_a_compressed_archive() {
    let dir = dir("tar_round_trip", ROUND_TRIP);
    assert_eq!(run(&dir), "0 file \n1 sub \n1 sub/empty \n0 sub/large \n");
    assert_eq!(fs::read(dir.join("out/file")).unwrap(), b"abc");
    assert_eq!(
        fs::read(dir.join("out/sub/large")).unwrap(),
        vec![b'x'; 200_000]
    );
    assert!(dir.join("out/sub/empty").is_dir());
    let seconds = |path: &str| {
        let time = fs::metadata(dir.join(path)).unwrap().modified().unwrap();
        time.duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    for name in ["file", "sub", "sub/large"] {
        assert_eq!(
            seconds(&format!("in/{name}")),
            seconds(&format!("out/{name}")),
            "{name}"
        );
    }
}

// On Unix the permissions come back but for the unsafe ones, in directories that cannot be
// written to as well; a second name of a file is a hard link in the archive and after
// it, and links are kept as links.
#[cfg(unix)]
#[test]
fn permissions_and_links_come_back() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    let dir = dir("tar_permissions", ROUND_TRIP);
    let set = |path: &str, mode: u32| {
        fs::set_permissions(dir.join(path), fs::Permissions::from_mode(mode)).unwrap();
    };
    let mode = |path: &str| fs::metadata(dir.join(path)).unwrap().mode() & 0o7777;
    fs::hard_link(dir.join("in/file"), dir.join("in/second")).unwrap();
    symlink("../file", dir.join("in/sub/link")).unwrap();
    symlink("/nowhere", dir.join("in/sub/dangling")).unwrap();
    set("in/file", 0o4777);
    set("in/sub/large", 0o440);
    set("in/sub", 0o555);

    let out = run(&dir);
    let read_only = mode("out/sub");
    // So that the next run can delete them
    set("in/sub", 0o755);
    set("out/sub", 0o755);

    assert_eq!(
        out,
        "0 file \n3 second file\n1 sub \n2 sub/dangling /nowhere\n1 sub/empty \n0 sub/large \n\
         2 sub/link ../file\n"
    );
    assert_eq!(read_only, 0o555);
    assert_eq!(mode("out/file"), 0o755);
    assert_eq!(mode("out/second"), 0o755);
    assert_eq!(mode("out/sub/large"), 0o440);
    assert_eq!(fs::read(dir.join("out/second")).unwrap(), b"abc");
    let inode = |path: &str| fs::metadata(dir.join(path)).unwrap().ino();
    assert_eq!(inode("out/file"), inode("out/second"));
    assert_ne!(inode("in/file"), inode("out/file"));
    assert_eq!(
        fs::read_link(dir.join("out/sub/link")).unwrap(),
        Path::new("../file")
    );
    assert_eq!(
        fs::read_link(dir.join("out/sub/dangling")).unwrap(),
        Path::new("/nowhere")
    );
}

// The two names of a hard link are one file, on every OS and also when extracted over an earlier
// extraction, unless copies are asked for. A name that differs only in its letters, which is the
// same one on some systems, does not lose the file.
#[test]
fn hard_links_are_one_file() {
    let dir = dir(
        "tar_hard_links",
        "program HardLinks;
uses System.SysUtils, System.Classes, System.IOUtils, Puy.Tar;

procedure Add(Writer: TTarWriter; const Name, LinkTarget: string);
begin
  var E := Default(TTarEntry);
  E.Name := Name;
  E.Permissions := [TFilePermission.fpOwnerRead, TFilePermission.fpOwnerWrite];
  E.Size := 4;
  if LinkTarget <> '' then
  begin
    E.Kind := TTarEntryKind.HardLink;
    E.LinkTarget := LinkTarget;
  end;
  Writer.AddEntry(E, TStringStream.Create('text'));
end;

begin
  var S := TBytesStream.Create;
  var W := TTarWriter.Create(S);
  Add(W, 'dir/a', '');
  Add(W, 'b', 'dir/a');
  Add(W, 'dir/A', 'dir/a');
  W.Close;
  for var Copies in [False, False, True] do
  begin
    var Options: TTarExtractOptions := [];
    if Copies then
      Options := [TTarExtractOption.CopyHardLinks];
    S.Position := 0;
    TTarReader.Create(S).ExtractAll('out', Options);
    Write(TFile.ReadAllText('out/dir/A'), ' ', TFile.ReadAllText('out/b'), ' ');
    TFile.WriteAllText('out/b', 'new');
    WriteLn(TFile.ReadAllText('out/dir/A'));
  end;
end.
",
    );
    assert_eq!(run(&dir), "text text new\ntext text new\ntext text text\n");
}

/// Extracts `closed.tar`, twice, with all the permissions.
#[cfg(unix)]
const EXTRACT_TWICE: &str = "program ExtractTwice;
uses System.SysUtils, System.Classes, System.IOUtils, Puy.Tar;

procedure Add(Writer: TTarWriter; Kind: TTarEntryKind; const Name: string;
  const Permissions: TFilePermissions; const LinkTarget: string = '');
begin
  var E := Default(TTarEntry);
  E.Kind := Kind;
  E.Name := Name;
  E.LinkTarget := LinkTarget;
  E.Permissions := Permissions;
  E.Modified := TInstant.FromUnixSeconds(1000000000);
  Writer.AddEntry(E);
end;

begin
  var S := TBytesStream.Create;
  var W := TTarWriter.Create(S);
  Add(W, TTarEntryKind.Directory, './', [TFilePermission.fpOwnerRead]);
  Add(W, TTarEntryKind.Directory, 'dir', [TFilePermission.fpOwnerExecute]);
  Add(W, TTarEntryKind.RegularFile, 'dir/none', []);
  Add(W, TTarEntryKind.HardLink, 'dir/copy', [], 'dir/none');
  W.Close;
  for var Pass := 1 to 2 do
  begin
    S.Position := 0;
    TTarReader.Create(S).ExtractAll('out', [TTarExtractOption.AllPermissions]);
  end;
end.
";

// Files and directories that their owner may not read or write, the one to extract to included,
// are extracted, and over again:
// for root this holds anyway, so root runs the program as another user.
#[cfg(unix)]
#[test]
fn closed_files_and_directories_are_extracted() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::os::unix::process::CommandExt;

    // Outside of the checkout, whose folders another user may not enter
    let dir = std::env::temp_dir().join(format!("puy-tar-closed-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create the test directory");
    fs::write(dir.join("app.pas"), EXTRACT_TWICE).expect("write the program");
    let is_root = fs::metadata(&dir).unwrap().uid() == 0;
    let mut puy = PathBuf::from(env!("CARGO_BIN_EXE_puy"));
    if is_root {
        fs::copy(&puy, dir.join("puy")).expect("copy puy");
        puy = dir.join("puy");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).unwrap();
    }
    let mut command = Command::new(puy);
    command
        .args(["run", "app.pas"])
        .current_dir(&dir)
        .env("PUY_HOME", dir.join("puy-home"));
    if is_root {
        command.uid(65534).gid(65534);
    }
    let out = command.output().expect("run puy");

    let state = |path: &str| {
        let meta = fs::symlink_metadata(dir.join(path)).ok()?;
        Some((meta.mode() & 0o7777, meta.mtime()))
    };
    let root = state("out");
    let _ = fs::set_permissions(dir.join("out"), fs::Permissions::from_mode(0o700));
    let closed = state("out/dir");
    // The files can be looked at and deleted again
    let _ = fs::set_permissions(dir.join("out/dir"), fs::Permissions::from_mode(0o700));
    let files = [state("out/dir/none"), state("out/dir/copy")];
    let _ = fs::remove_dir_all(&dir);

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert_eq!(root, Some((0o400, 1_000_000_000)));
    assert_eq!(closed, Some((0o100, 1_000_000_000)));
    assert_eq!(files, [Some((0, 1_000_000_000)); 2]);
}
