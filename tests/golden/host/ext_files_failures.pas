// puy-test: test-ext, no-fs, clock=0, mono=0, mono-step=0
program ExtFilesFailures;

// The failures of the files of an extension (docs/spec/extensions.md 5.11): the extension tells
// the kind of one of the file system, and passes it on with its message, kind and code; any other
// exception comes out as the same object. A deadline and a file system that waits: the operation is
// a task of the call, whose time and cycle are seen.

uses
  System.SysUtils, Puy.Tasks, Puy.Testing, TestExt.Files;

type
  EOdd = class(Exception);

  THandle = class(TRefObject, IFileHandle)
  public
    function Read(Count: Integer): TArray<Byte>;
    procedure Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
    function Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
    function GetSize: Int64;
    procedure SetSize(const Size: Int64);
    procedure Flush;
    procedure Close;
  end;

  // Fails or waits as the path says.
  TPicky = class(TRefObject, IFileSystem)
  public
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

var
  Caller: ITask;

function THandle.Read(Count: Integer): TArray<Byte>;
begin
  SetLength(Result, Count + 1);
end;

procedure THandle.Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
begin
  WriteLn('  write ', Count);
  if Count = 1 then
    raise EInOutError.Create('disk full');
end;

function THandle.Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
begin
  Result := Offset;
end;

function THandle.GetSize: Int64;
begin
  Result := 0;
end;

procedure THandle.SetSize(const Size: Int64);
begin
end;

procedure THandle.Flush;
begin
  WriteLn('  flush');
  raise EInOutError.Create('cannot flush');
end;

procedure THandle.Close;
begin
  WriteLn('  close');
end;

function TPicky.OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
begin
  if Path = 'odd' then
    raise EOdd.Create('odd path');
  if Path = 'nil' then
    Exit(nil);
  if Path = 'coded' then
  begin
    var E := EInOutError.Create('coded path');
    E.ErrorKind := TIOErrorKind.ekPermissionDenied;
    E.ErrorCode := 13;
    raise E;
  end;
  if Path = 'slow' then
    Sleep(60000);
  if Path = 'cycle' then
    Caller.Wait;
  Result := THandle.Create;
end;

function TPicky.GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
begin
  Result := Default(TFileSystemInfo);
  Result.Size := -1;
end;

function TPicky.ListDirectory(const Path: string): TArray<TFileSystemEntry>;
begin
  Result := nil;
end;

procedure TPicky.CreateDirectory(const Path: string; Recursive: Boolean);
begin
end;

procedure TPicky.RemoveDirectory(const Path: string);
begin
end;

procedure TPicky.RemoveFile(const Path: string);
begin
end;

procedure TPicky.Rename(const OldPath, NewPath: string);
begin
end;

procedure TPicky.CopyFile(const Source, Dest: string);
begin
end;

procedure TPicky.SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
begin
end;

procedure TPicky.SetReadOnly(const Path: string; ReadOnly: Boolean);
begin
end;

function TPicky.Canonicalize(const Path: string): string;
begin
  Result := Path;
end;

procedure Attempt(const Path: string);
begin
  try
    WriteLn(Path, ': ', Length(Load(Path)));
  except
    on E: EInOutError do
      WriteLn(Path, ': ', E.ClassName, ' ', E.Message, ' ', E.ErrorKind, ' ', E.ErrorCode);
    on E: Exception do
      WriteLn(Path, ': ', E.ClassName, ' ', E.Message);
  end;
end;

procedure AttemptSave(const Data: TBytes);
begin
  try
    Save('saved', Data);
  except
    on E: EInOutError do
      WriteLn(E.Message);
  end;
end;

begin
  // No file system at all
  Attempt('any');
  WriteLn(OpenKind('any'));

  TFileSystem.Install(TPicky.Create);
  WriteLn(OpenKind('coded'));
  Attempt('coded');
  Attempt('odd');
  Attempt('nil');
  // The file is closed when reading it fails
  Attempt('too much');

  // Let go of without `Close`: closed, and the failure is not told
  var K := Keep('kept');
  K.Write([1, 2]);
  K := nil;
  WriteLn('let go');
  GiveUp('given up');
  Sleep(1);
  // Told when the operation is asked for closing; the failure to write is not hidden by that
  AttemptSave([]);
  AttemptSave([1]);
  // A size no file has
  try
    Describe('any', True);
  except
    on E: EInOutError do
      WriteLn(E.Message);
  end;

  TTestClock.Freeze;
  try
    TTask.WithTimeout(1000, procedure begin Load('slow') end);
  except
    on E: ETimeoutError do
      WriteLn('timeout');
  end;
  Caller := TTask.Future(procedure begin Attempt('cycle') end);
  Caller.Wait;
  TFileSystem.Uninstall;
end.
