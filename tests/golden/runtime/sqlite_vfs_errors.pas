// puy-test: native-only, no-fs, clock=0
program SqliteVfsErrors;

// The failures of an installed file system under SQLite (the VFS puy-fs;
// docs/spec/stdlib/Puy.Data.Sqlite/README.md 1.1): an EInOutError is SQLite's disk I/O error,
// another exception goes through as it is, and a deadline that comes while the file system
// waits gives the operation up; after each, the connection goes on and the file is whole.

uses
  System.SysUtils, Puy.Tasks, Puy.Data, Puy.Data.Sqlite, Puy.Testing;

type
  TFault = (fNone, fInOut, fOther, fSlow);

var
  Fault: TFault = TFault.fNone;

type
  // An open file that fails its writes as Fault says.
  TFaultyFile = class(TRefObject, IFileHandle)
  private
    FInner: IFileHandle;
  public
    constructor Create(const Inner: IFileHandle);
    function Read(Count: Integer): TArray<Byte>;
    procedure Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
    function Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
    function GetSize: Int64;
    procedure SetSize(const Size: Int64);
    procedure Flush;
    procedure Close;
  end;

  // A file system in memory whose files fail their writes as Fault says.
  TFaultyFs = class(TRefObject, IFileSystem)
  private
    FInner: IFileSystem;
  public
    constructor Create;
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

constructor TFaultyFile.Create(const Inner: IFileHandle);
begin
  inherited Create;
  FInner := Inner;
end;

function TFaultyFile.Read(Count: Integer): TArray<Byte>;
begin
  Result := FInner.Read(Count);
end;

procedure TFaultyFile.Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
begin
  case Fault of
    TFault.fInOut:
      begin
        var E := EInOutError.Create('the disk is full');
        E.ErrorKind := TIOErrorKind.ekOther;
        raise E;
      end;
    TFault.fOther: raise EInvalidOperation.Create('the file system gave up');
    TFault.fSlow: Sleep(1000);
  end;
  FInner.Write(Bytes, Offset, Count);
end;

function TFaultyFile.Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
begin
  Result := FInner.Seek(Offset, Origin);
end;

function TFaultyFile.GetSize: Int64;
begin
  Result := FInner.GetSize;
end;

procedure TFaultyFile.SetSize(const Size: Int64);
begin
  FInner.SetSize(Size);
end;

procedure TFaultyFile.Flush;
begin
  FInner.Flush;
end;

procedure TFaultyFile.Close;
begin
  FInner.Close;
end;

constructor TFaultyFs.Create;
begin
  inherited Create;
  FInner := TMemoryFileSystem.Create;
end;

function TFaultyFs.OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
begin
  Result := TFaultyFile.Create(FInner.OpenFile(Path, Mode));
end;

function TFaultyFs.GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
begin
  Result := FInner.GetInfo(Path, FollowLink);
end;

function TFaultyFs.ListDirectory(const Path: string): TArray<TFileSystemEntry>;
begin
  Result := FInner.ListDirectory(Path);
end;

procedure TFaultyFs.CreateDirectory(const Path: string; Recursive: Boolean);
begin
  FInner.CreateDirectory(Path, Recursive);
end;

procedure TFaultyFs.RemoveDirectory(const Path: string);
begin
  FInner.RemoveDirectory(Path);
end;

procedure TFaultyFs.RemoveFile(const Path: string);
begin
  FInner.RemoveFile(Path);
end;

procedure TFaultyFs.Rename(const OldPath, NewPath: string);
begin
  FInner.Rename(OldPath, NewPath);
end;

procedure TFaultyFs.CopyFile(const Source, Dest: string);
begin
  FInner.CopyFile(Source, Dest);
end;

procedure TFaultyFs.SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
begin
  FInner.SetTime(Path, Kind, Nanos);
end;

procedure TFaultyFs.SetReadOnly(const Path: string; ReadOnly: Boolean);
begin
  FInner.SetReadOnly(Path, ReadOnly);
end;

function TFaultyFs.Canonicalize(const Path: string): string;
begin
  Result := FInner.Canonicalize(Path);
end;

procedure Show(const Db: TDatabase; const Title: string);
begin
  var Rows := Db.Query('select group_concat(x, '','') from t');
  Rows.Next;
  WriteLn(Title, ': ', Rows.GetString(0));
  Rows.Close;
end;

procedure Insert(const Db: TDatabase; X: Integer);
begin
  try
    Db.Exec('insert into t values (?)', [X]);
    WriteLn('inserted ', X);
  except
    on E: ESqliteError do
      WriteLn(X, ': ', E.ClassName, ' (', E.Code, '): ', E.Message);
    on E: Exception do
      WriteLn(X, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  TTestClock.Freeze;
  TFileSystem.Install(TFaultyFs.Create);
  var Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');
  Db.Exec('create table t(x integer)');
  Insert(Db, 1);

  Fault := TFault.fInOut;
  Insert(Db, 2);
  Fault := TFault.fOther;
  Insert(Db, 3);
  Fault := TFault.fNone;
  Insert(Db, 4);
  Show(Db, 'after the failures');

  // A deadline while the file system waits: the operation is given up
  Fault := TFault.fSlow;
  try
    TTask.WithTimeout(500,
      procedure
      begin
        Db.Exec('insert into t values (5)');
        WriteLn('not reached');
      end);
  except
    on E: ETimeoutError do
      WriteLn('5: ', E.ClassName);
  end;
  Fault := TFault.fNone;
  Insert(Db, 6);
  Show(Db, 'after the deadline');

  Db.Close;
  Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');
  Show(Db, 'opened again');
  var Rows := Db.Query('pragma integrity_check');
  Rows.Next;
  WriteLn('integrity: ', Rows.GetString(0));
  Rows.Close;
  Db.Close;
end.
