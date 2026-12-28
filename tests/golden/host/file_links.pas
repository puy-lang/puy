// puy-test: test-fs, clock=42
program FileLinks;

// TFile.CreateSymLink, GetSymLinkTarget and CreateHardLink, and how TMemoryFileSystem follows the
// links. The host's file system of this test has no links (as in the browser), and an installed
// file system without IFileSystemLinks can neither create nor read them. The file system of an OS
// is in crates/puy-cli/tests/file_links.rs.

uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Paths, Puy.Testing;

type
  // Only the methods of IFileSystem, as one written before IFileSystemLinks.
  TPlainFs = class(TRefObject, IFileSystem)
  private
    FInner: IFileSystem;
  public
    constructor Create(const Inner: IFileSystem);
    function OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
    function GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
    function ListDirectory(const Path: string): TArray<TFileSystemEntry>;
    procedure CreateDirectory(const Path: string; Recursive: Boolean);
    procedure RemoveDirectory(const Path: string);
    procedure RemoveFile(const Path: string);
    procedure Rename(const OldPath, NewPath: string);
    procedure CopyFile(const Source, Dest: string);
    procedure SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
    procedure SetReadOnly(const Path: string; ReadOnly: Boolean);
    function Canonicalize(const Path: string): string;
  end;

constructor TPlainFs.Create(const Inner: IFileSystem);
begin
  inherited Create;
  FInner := Inner;
end;

function TPlainFs.OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
begin
  Result := FInner.OpenFile(Path, Mode);
end;

function TPlainFs.GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
begin
  Result := FInner.GetInfo(Path, FollowLink);
end;

function TPlainFs.ListDirectory(const Path: string): TArray<TFileSystemEntry>;
begin
  Result := FInner.ListDirectory(Path);
end;

procedure TPlainFs.CreateDirectory(const Path: string; Recursive: Boolean);
begin
  FInner.CreateDirectory(Path, Recursive);
end;

procedure TPlainFs.RemoveDirectory(const Path: string);
begin
  FInner.RemoveDirectory(Path);
end;

procedure TPlainFs.RemoveFile(const Path: string);
begin
  FInner.RemoveFile(Path);
end;

procedure TPlainFs.Rename(const OldPath, NewPath: string);
begin
  FInner.Rename(OldPath, NewPath);
end;

procedure TPlainFs.CopyFile(const Source, Dest: string);
begin
  FInner.CopyFile(Source, Dest);
end;

procedure TPlainFs.SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
begin
  FInner.SetTime(Path, Kind, Nanos);
end;

procedure TPlainFs.SetReadOnly(const Path: string; ReadOnly: Boolean);
begin
  FInner.SetReadOnly(Path, ReadOnly);
end;

function TPlainFs.Canonicalize(const Path: string): string;
begin
  Result := FInner.Canonicalize(Path);
end;

procedure Attempt(const What: string; const Work: TProc);
begin
  try
    Work();
    WriteLn(What, ': done');
  except
    on E: EInOutError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: EStreamError do
      WriteLn(What, ': ', E.ClassName);
    on E: ENotSupportedException do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: EArgumentException do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure Link(const Path, Target: string);
begin
  Attempt('link ' + Path, procedure begin TFile.CreateSymLink(Path, Target) end);
end;

procedure HardLink(const Path, Target: string);
begin
  Attempt('hard link ' + Path, procedure begin TFile.CreateHardLink(Path, Target) end);
end;

procedure ReadIt(const Path: string);
begin
  Attempt('read ' + Path, procedure begin WriteLn(TFile.GetSymLinkTarget(Path)) end);
end;

procedure Resolve(const Path: string);
begin
  Attempt('resolve ' + Path, procedure begin WriteLn(TFilePath(Path).Resolve.ToString) end);
end;

procedure Show(const Path: string);
begin
  var Info := TFile.GetInfo(Path, False);
  WriteLn(Path, ': ', Info.Kind, ' ', Info.Size, ' ', Info.ReadOnly);
end;

begin
  WriteLn('host');
  TFile.WriteAllText('a.txt', 'abc');
  Link('link', 'a.txt');
  ReadIt('a.txt');
  ReadIt('none');
  HardLink('hard', 'a.txt');

  WriteLn('memory');
  var Memory := TMemoryFileSystem.Create('/work');
  TFileSystem.Install(Memory);
  TDirectory.CreateDirectory('dir/sub');
  TFile.WriteAllText('dir/a.txt', 'abc');
  Link('link', 'dir/../dir//a.txt');
  ReadIt('link');
  Show('link');
  WriteLn(TFile.GetInfo('link').Kind, ' ', TFile.ReadAllText('link'));
  WriteLn(TFile.GetAttributes('link', False) = [TFileAttribute.faSymLink]);
  // A relative target starts at the directory of the link, an absolute one at the root
  Link('dir/sub/up', '../a.txt');
  Link('dir/sub/root', '/work/link');
  Link('to-dir', 'dir/sub');
  Resolve('to-dir/up');
  Resolve('to-dir/root');
  // `..` after a link to a directory is the parent of what it points to
  Resolve('to-dir/../a.txt');
  for var Name in TDirectory.GetFileSystemEntries('to-dir') do
    WriteLn(Name);
  WriteLn(Length(TDirectory.GetFiles('.', '*', TSearchOption.soAllDirectories)));

  WriteLn('through a link');
  TFile.WriteAllText('to-dir/up', 'changed');
  WriteLn(TFile.ReadAllText('dir/a.txt'));
  TFile.Copy('link', 'copy.txt');
  Show('copy.txt');
  TFile.SetAttributes('link', [TFileAttribute.faReadOnly]);
  WriteLn(TFile.GetInfo('dir/a.txt').ReadOnly, ' ', TFile.GetInfo('link', False).ReadOnly);
  TFile.SetAttributes('link', []);
  TFile.SetOwner('link', 1, 2, False);
  TFile.SetOwner('link', 3, 4);
  WriteLn(TFile.GetInfo('link', False).UserId, ' ', TFile.GetInfo('dir/a.txt').UserId);

  WriteLn('the link itself');
  TFile.Move('link', 'dir/moved');
  ReadIt('dir/moved');
  TFile.Delete('dir/moved');
  TFile.CreateSymLink('dir-link', 'dir');
  Attempt('delete as a directory', procedure begin TDirectory.Delete('dir-link', True) end);
  WriteLn(RemoveDir('dir-link'), ' ', DeleteFile('dir-link'));
  WriteLn(TFile.ReadAllText('dir/a.txt'));
  TDirectory.CreateDirectory('tree');
  TFile.CreateSymLink('tree/dir', '../dir');
  TDirectory.Delete('tree', True);
  WriteLn(TDirectory.Exists('tree'), ' ', TDirectory.Exists('dir/sub'));

  WriteLn('dangling');
  Link('dangling', 'missing/日本.txt');
  ReadIt('dangling');
  Show('dangling');
  WriteLn(TFile.Exists('dangling'), ' ', TFile.Exists('dangling', False));
  Resolve('dangling');
  Attempt('write', procedure begin TFile.WriteAllText('dangling', 'x') end);
  Attempt('make', procedure begin TDirectory.CreateDirectory('dangling/more') end);
  WriteLn(TDirectory.Exists('missing'));
  TDirectory.CreateDirectory('missing');
  Attempt('create new', procedure begin TFile.Open('dangling', TFileMode.fmCreateNew) end);
  Attempt('write', procedure begin TFile.WriteAllText('dangling', 'x') end);
  WriteLn(TFile.ReadAllText('missing/日本.txt'));

  WriteLn('loop');
  Link('one', 'two');
  Link('two', './one');
  WriteLn(TFile.Exists('one'), ' ', TFile.Exists('one', False));
  Resolve('one');

  WriteLn('limits');
  // A chain of 40 links is followed, one of 41 is not
  TFile.WriteAllText('chain0', 'end');
  for var I := 1 to 41 do
    TFile.CreateSymLink('chain' + IntToStr(I), 'chain' + IntToStr(I - 1));
  WriteLn(TFile.ReadAllText('chain40'), ' ', TFile.Exists('chain41'));
  // A name that is missing but left again by `..` does not make the directory missing
  TFile.CreateSymLink('back', 'none/../dir');
  Attempt('make', procedure begin TDirectory.CreateDirectory('back') end);
  // The working directory is protected through a link too, but not the link itself
  TFile.CreateSymLink('/top', '/');
  WriteLn(RemoveDir('/top/work'), ' ', RenameFile('/top/work', '/other'));
  TFile.CreateSymLink('/cwd', '/work');
  WriteLn(RenameFile('/cwd', '/cwd2'), ' ', DeleteFile('/cwd2'), ' ', TDirectory.Exists('/work'));
  TFile.CreateSymLink('inside', 'dir/sub');
  WriteLn(RenameFile('dir', 'inside/x'));
  // The times and the permissions are those of what a link points to
  TFile.CreateSymLink('attributes', 'chain0');
  TFile.SetLastWriteInstant('attributes', TInstant.FromUnixNanos(7));
  TFile.SetPermissions('attributes', [TFilePermission.fpOwnerRead]);
  WriteLn(
    TFile.GetInfo('chain0').Modified, ' ', TFile.GetInfo('attributes', False).Modified, ' ',
    TFile.GetPermissions('chain0') = [TFilePermission.fpOwnerRead], ' ',
    TFile.GetPermissions('attributes', False) = [TFilePermission.fpOwnerRead]
  );

  WriteLn('failures');
  Link('dir', 'x');
  Link('dangling', 'x');
  Link('/', 'x');
  Link('none/link', 'x');
  Link('', 'x');
  Link('empty', '');
  ReadIt('dir');
  ReadIt('copy.txt');
  ReadIt('none');
  ReadIt('');

  WriteLn('hard links');
  TDirectory.CreateDirectory('names');
  TFile.WriteAllText('names/a', 'abc');
  HardLink('names/b', 'names/a');
  HardLink('names/c', 'names/../names/b');
  var A := TFile.GetInfo('names/a');
  var B := TFile.GetInfo('names/b');
  WriteLn(A.Inode = B.Inode, ' ', A.LinkCount, ' ', B.LinkCount);
  // One file: the content, the times and the permissions are those of every name
  TFile.WriteAllText('names/b', 'changed');
  TFile.SetLastWriteInstant('names/b', TInstant.FromUnixNanos(9));
  TFile.SetPermissions('names/b', [TFilePermission.fpOwnerRead]);
  A := TFile.GetInfo('names/a');
  WriteLn(TFile.ReadAllText('names/a'), ' ', A.Modified, ' ', A.ReadOnly);
  // It stays under the others when a name goes or changes
  TFile.Delete('names/a');
  TFile.Move('names/b', 'names/moved');
  WriteLn(TFile.ReadAllText('names/c'), ' ', TFile.GetInfo('names/moved').LinkCount);
  // A copy is another file
  TFile.Copy('names/c', 'names/copy');
  WriteLn(TFile.GetInfo('names/copy').LinkCount);
  // To a link itself, not to what it points to
  TFile.CreateSymLink('names/link', 'c');
  HardLink('names/link2', 'names/link');
  ReadIt('names/link2');
  WriteLn(TFile.GetInfo('names/link').LinkCount, ' ', TFile.GetInfo('names/link', False).LinkCount);
  HardLink('names/none', 'names/missing');
  HardLink('none/x', 'names/c');
  HardLink('names/copy', 'names/c');
  HardLink('names/x', 'dir');
  HardLink('', 'names/c');
  HardLink('names/x', '');

  WriteLn('without IFileSystemLinks');
  TFileSystem.Install(TPlainFs.Create(Memory));
  Link('other', 'x');
  ReadIt('dangling');
  HardLink('other', 'names/c');
end.
