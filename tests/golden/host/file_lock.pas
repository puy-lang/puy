// puy-test: test-fs, clock=0
program FileLocks;

// TFileLock within one process, on the host's file system of this test (as in the browser), on
// TMemoryFileSystem and on an installed file system without IFileSystemLocks. Several processes on
// the file system of an OS are in crates/puy-cli/tests/file_lock.rs.

uses
  System.SysUtils, System.IOUtils, Puy.Paths, Puy.Tasks, Puy.Testing;

type
  // Only the methods of IFileSystem, as one written before IFileSystemLocks.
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

function Taken(const Path: string; Shared: Boolean = False): Boolean;
begin
  var Lock: TFileLock;
  if Shared then
    Result := TFileLock.TryAcquireShared(Path, Lock)
  else
    Result := TFileLock.TryAcquire(Path, Lock);
  if Result <> (Lock <> nil) then
    WriteLn('the result and the lock differ');
end;

procedure Attempt(const Path: string; Shared: Boolean = False);
begin
  try
    WriteLn('  ', Path, ': ', Taken(Path, Shared));
  except
    on E: EInOutError do
      WriteLn('  ', Path, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: ENotSupportedException do
      WriteLn('  ', Path, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: EArgumentException do
      WriteLn('  ', Path, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure HoldAndLeave;
begin
  var Lock := TFileLock.Acquire('a.lock');
  WriteLn('  held: ', Taken('a.lock'));
end;

procedure Check;
begin
  WriteLn('alone');
  var First: TFileLock;
  WriteLn('  ', TFileLock.TryAcquire('a.lock', First), ' ', First.Path);
  WriteLn('  ', Taken('a.lock'), ' ', Taken('a.lock', True), ' ', Taken('b.lock'));
  First.Release;
  First.Release;
  WriteLn('  released: ', Taken('a.lock'), ' ', TFile.Exists('a.lock'));
  // The end of the last reference releases it
  HoldAndLeave;
  WriteLn('  after the reference: ', Taken('a.lock'));

  WriteLn('shared');
  var One := TFileLock.AcquireShared('a.lock');
  var Two := TFileLock.AcquireShared('a.lock');
  WriteLn('  ', Taken('a.lock', True), ' ', Taken('a.lock'));
  One.Release;
  WriteLn('  one is left: ', Taken('a.lock'));
  Two.Release;
  WriteLn('  none is left: ', Taken('a.lock'));

  WriteLn('files');
  TFile.WriteAllText('data', 'abc');
  First := TFileLock.Acquire('data');
  WriteLn('  ', TFile.ReadAllText('data'));
  First.Release;
  TFile.SetAttributes('data', [TFileAttribute.faReadOnly]);
  Attempt('data');
  Attempt('data', True);
  TDirectory.CreateDirectory('dir');
  Attempt('dir');
  Attempt('dir', True);
  Attempt('none/a.lock');
  Attempt('none/a.lock', True);
  Attempt('');

  WriteLn('names');
  // The lock belongs to the file, not to its name
  First := TFileLock.Acquire('old');
  TFile.Move('old', 'new');
  WriteLn('  ', Taken('old'), ' ', Taken('new'));
  First.Release;
  WriteLn('  ', Taken('new'));

  WriteLn('waiting');
  First := TFileLock.Acquire('a.lock');
  try
    TTask.WithTimeout(20, procedure begin TFileLock.Acquire('a.lock') end);
  except
    on E: ETimeoutError do
      WriteLn('  timed out');
  end;
  var Waiter := TTask.Future<string>(function: string
    begin
      Result := TFileLock.Acquire('a.lock').Path;
    end);
  Sleep(20);
  WriteLn('  still waiting: ', not Waiter.IsDone);
  First.Release;
  WriteLn('  ', Waiter.Value);
  // One who gave up left nothing behind
  WriteLn('  ', Taken('a.lock'));
end;

begin
  WriteLn('== host');
  Check;

  WriteLn('== memory');
  var Memory := TMemoryFileSystem.Create('/work');
  TFileSystem.Install(Memory);
  Check;
  // A link stands for its file
  TFile.CreateSymLink('link', 'a.lock');
  var Lock := TFileLock.Acquire('link');
  WriteLn('through a link: ', Taken('a.lock'));

  WriteLn('== without IFileSystemLocks');
  TFileSystem.Install(TPlainFs.Create(Memory));
  Attempt('new.lock');
  WriteLn(TFile.Exists('new.lock'));
end.
