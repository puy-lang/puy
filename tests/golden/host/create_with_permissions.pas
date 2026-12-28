// puy-test: test-fs, clock=100
program CreateWithPermissions;

// TFile.CreateNew and TDirectory.CreateNew give what they create the permissions asked for, and
// refuse anything that exists: with TMemoryFileSystem, with the host's file system of this test,
// which has no permissions (as Windows and the browser), and with an installed file system
// without IFileSystemPermissions. The file system of an OS is in
// crates/puy-cli/tests/create_with_permissions.rs.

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

const
  // rw-------, r-------- and rwx------
  Secret = [TFilePermission.fpOwnerRead, TFilePermission.fpOwnerWrite];
  Frozen = [TFilePermission.fpOwnerRead];
  Private = Secret + [TFilePermission.fpOwnerExecute];

procedure Attempt(const What: string; const Work: TProc);
begin
  try
    Work();
    WriteLn(What, ': done');
  except
    on E: EInOutError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: EFCreateError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: ENotSupportedException do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: EArgumentException do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure AttemptBoth(const Path: string);
begin
  Attempt('file', procedure begin TFile.CreateNew(Path, Secret) end);
  Attempt('directory', procedure begin TDirectory.CreateNew(Path, Private) end);
end;

begin
  WriteLn('host');
  AttemptBoth('new');
  AttemptBoth('');
  WriteLn(TFile.Exists('new'), TDirectory.Exists('new'));
  var Host := TFileSystem.Host as IFileSystemPermissions;
  Attempt('host file', procedure begin Host.CreateNewFile('new', Secret) end);
  Attempt('host directory', procedure begin Host.CreateNewDirectory('new', Private) end);

  WriteLn('memory');
  var Memory := TMemoryFileSystem.Create;
  TFileSystem.Install(Memory);
  var S := TFile.CreateNew('key', Secret);
  WriteLn(S.FileName, ' ', S.Position, ' ', S.Handle = nil);
  S.WriteBuffer([1, 2, 3], 3);
  S.Position := 1;
  var Bytes: TBytes;
  SetLength(Bytes, 3);
  WriteLn(S.Read(Bytes, 0, 3), ' ', Bytes[0]);
  S.Close;
  WriteLn(Shown(TFile.GetPermissions('key')), ' ', TFile.GetSize('key'));
  // The stream that created a file nobody may write writes it; another one cannot
  S := TFile.CreateNew('frozen', Frozen);
  S.WriteBuffer([1, 2, 3], 3);
  S.Size := 2;
  Attempt('write', procedure begin TFile.WriteAllText('frozen', 'x') end);
  S.Close;
  WriteLn(Shown(TFile.GetPermissions('frozen')), ' ', TFile.GetSize('frozen'));
  TDirectory.CreateNew('dir', Private + [TFilePermission.fpSticky]);
  WriteLn(Shown(TFile.GetPermissions('dir')));
  TFile.CreateNew('dir/none', []).Close;
  WriteLn(Shown(TFile.GetPermissions('dir/none')));

  WriteLn('something is there');
  AttemptBoth('key');
  AttemptBoth('dir');
  TFile.CreateSymLink('dangling', 'missing');
  AttemptBoth('dangling');
  WriteLn(Shown(TFile.GetPermissions('key')), ' ', TFile.GetSize('key'));
  WriteLn(TFile.Exists('missing'), TDirectory.Exists('missing'));

  WriteLn('no parent');
  AttemptBoth('missing/new');

  WriteLn('without IFileSystemPermissions');
  TFileSystem.Install(TPlainFs.Create(Memory));
  AttemptBoth('new');
  WriteLn(TFile.Exists('new'), TDirectory.Exists('new'));
end.
