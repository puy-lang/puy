// puy-test: test-fs
program FilePermissions;

// The permission bits, the owner and the other details of TFile.GetInfo: TMemoryFileSystem keeps
// them, the host's file system of this test does not (as on Windows and in the browser), and an
// installed file system without IFileSystemPermissions cannot set them. The file system of an OS
// is in crates/puy-cli/tests/file_permissions.rs.

uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Testing;

type
  // Only the methods of IFileSystem, as one written before IFileSystemPermissions.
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
  WriteLn('  (info ', Path, ' ', FollowLink, ')');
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

// The permissions as `ls` writes them, with the three special bits after them.
function Shown(const Permissions: TFilePermissions): string;
const
  Letters = 'xwr';
begin
  Result := '';
  for var P := TFilePermission.fpOwnerRead downto TFilePermission.fpOtherExecute do
    if P in Permissions then
      Result := Result + Letters[Ord(P) mod 3 + 1]
    else
      Result := Result + '-';
  for var P := TFilePermission.fpSticky to TFilePermission.fpSetUserId do
    if P in Permissions then
      Result := Result + ' ' + IntToStr(Ord(P));
end;

procedure Show(const Path: string);
begin
  var Info := TFile.GetInfo(Path, False);
  Write(Path, ': ', Info.Kind, ' ', Info.Size);
  if Info.HasPermissions then
    Write(' ', Shown(Info.Permissions));
  if Info.HasStatusChanged then
    Write(' modified ', Info.Modified, ' changed ', Info.StatusChanged);
  if Info.HasIdentity then
    Write(' device ', Info.Device, ' links ', Info.LinkCount);
  if Info.HasOwner then
    Write(' owner ', Info.UserId, ':', Info.GroupId);
  WriteLn;
end;

procedure Attempt(const What: string; const Work: TProc);
begin
  try
    Work();
    WriteLn(What, ': done');
  except
    on E: EInOutError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: EFCreateError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind);
    on E: ENotSupportedException do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: EArgumentException do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure AttemptAll(const Path: string);
begin
  Attempt('get', procedure begin WriteLn(Shown(TFile.GetPermissions(Path))) end);
  Attempt('set', procedure begin TFile.SetPermissions(Path, [TFilePermission.fpOwnerRead]) end);
  Attempt('owner', procedure begin TFile.SetOwner(Path, 1, 2) end);
end;

begin
  WriteLn('host');
  TFile.WriteAllText('a.txt', 'abc');
  Show('a.txt');
  AttemptAll('a.txt');

  WriteLn('memory');
  TTestClock.Freeze(TInstant.FromUnixNanos(100));
  var Memory := TMemoryFileSystem.Create;
  TFileSystem.Install(Memory);
  TFile.WriteAllText('a.txt', 'abc');
  TDirectory.CreateDirectory('dir');
  Show('a.txt');
  Show('dir');
  WriteLn(TFile.GetInfo('a.txt').Inode <> TFile.GetInfo('dir').Inode);

  // Changing the attributes moves StatusChanged, not Modified; putting Modified back moves it too
  TTestClock.Freeze(TInstant.FromUnixNanos(200));
  TFile.SetPermissions('a.txt', TFile.GetPermissions('a.txt') + [TFilePermission.fpOwnerExecute]);
  Show('a.txt');
  TTestClock.Freeze(TInstant.FromUnixNanos(300));
  TFile.SetOwner('a.txt', 1000, -1);
  Show('a.txt');
  TFile.SetOwner('a.txt', -1, $FFFFFFFE);
  Show('a.txt');
  TTestClock.Freeze(TInstant.FromUnixNanos(400));
  TFile.WriteAllText('a.txt', 'abcd');
  Show('a.txt');
  TTestClock.Freeze(TInstant.FromUnixNanos(500));
  TFile.SetLastWriteInstant('a.txt', TInstant.FromUnixNanos(100));
  Show('a.txt');
  TTestClock.Freeze(TInstant.FromUnixNanos(600));
  var Inode := TFile.GetInfo('a.txt').Inode;
  TFile.Move('a.txt', 'dir/b.txt');
  Show('dir/b.txt');
  Show('dir');
  WriteLn(TFile.GetInfo('dir/b.txt').Inode = Inode);

  // The read-only attribute is the absence of the write bits
  TFile.SetPermissions(
    'dir/b.txt',
    [TFilePermission.fpGroupRead, TFilePermission.fpSticky, TFilePermission.fpSetUserId]
  );
  Show('dir/b.txt');
  WriteLn(TFile.GetAttributes('dir/b.txt') = [TFileAttribute.faReadOnly]);
  Attempt('write', procedure begin TFile.WriteAllText('dir/b.txt', 'x') end);
  TTestClock.Freeze(TInstant.FromUnixNanos(700));
  TFile.SetAttributes('dir/b.txt', [TFileAttribute.faNormal]);
  Show('dir/b.txt');
  TFile.SetAttributes('dir/b.txt', [TFileAttribute.faReadOnly]);
  Show('dir/b.txt');

  // A copy is a new file with the usual permissions and owner
  TFile.Copy('dir/b.txt', 'copy.txt');
  Show('copy.txt');

  WriteLn('failures');
  Attempt('info', procedure begin TFile.GetInfo('none') end);
  AttemptAll('none');
  AttemptAll('');
  Attempt('user', procedure begin TFile.SetOwner('dir', -2, 0) end);
  Attempt('group', procedure begin TFile.SetOwner('dir', 0, $FFFFFFFF) end);
  Attempt('direct', procedure begin Memory.SetOwner('dir', $FFFFFFFF, 0, True) end);
  Attempt(
    'host',
    procedure
    begin
      (TFileSystem.Host as IFileSystemPermissions).SetOwner('dir', -2, 0, True);
    end
  );
  // GetInfo of a file system keeps its own exception for a missing path
  Attempt('raw', procedure begin TFileSystem.Installed.GetInfo('none', True) end);

  // One question to the file system for one GetInfo
  WriteLn('without IFileSystemPermissions');
  TFileSystem.Install(TPlainFs.Create(Memory));
  Show('dir');
  AttemptAll('dir');
end.
