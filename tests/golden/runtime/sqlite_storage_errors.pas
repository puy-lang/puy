// puy-test: native-only, no-fs, clock=0
program SqliteStorageErrors;

// The failures of writing back a database of ssInMemory and of reading it
// (docs/spec/stdlib/Puy.Data.Sqlite/README.md 1.2): an EInOutError of the file system is an
// ESqliteError (10) of the operation that committed, which stays committed in memory and is
// written again at the next commit or at Close; another exception and a deadline go through as
// they are; the temporary file is not left, unless it is the only copy left; a file system
// without Rename has the file overwritten; and a file that cannot be read fails Connect.

uses
  System.SysUtils, Puy.Tasks, Puy.Data, Puy.Data.Sqlite, Puy.Testing;

type
  TFault = (fNone, fInOut, fOther, fSlow, fRead);

var
  Fault: TFault = TFault.fNone;
  NoRename: Boolean = False;
  // Rename fails when its target is missing (after the target was removed for it)
  FailRetry: Boolean = False;
  // The file system under the faulty one, to look at the files
  Inner: IFileSystem;

type
  // An open file that fails its reads and writes as Fault says.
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

  // A file system in memory whose files fail as Fault says, and whose Rename may be missing.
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
  if Fault = TFault.fRead then
  begin
    var E := EInOutError.Create('the disk cannot be read');
    E.ErrorKind := TIOErrorKind.ekOther;
    raise E;
  end;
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
  FInner := Inner;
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
  if NoRename then
    raise ENotSupportedException.Create('the file system cannot rename');
  if FailRetry and not FileExists(NewPath) then
  begin
    var E := EInOutError.Create('the rename failed');
    E.ErrorKind := TIOErrorKind.ekOther;
    raise E;
  end;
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

function InMemory: TSqliteOptions;
begin
  Result := TSqliteOptions.Default;
  Result.Storage := TSqliteStorage.ssInMemory;
end;

procedure Report(const Title: string; const E: Exception);
begin
  if E is ESqliteError then
    WriteLn(Title, ': ', E.ClassName, ' (', ESqliteError(E).Code, '): ', E.Message)
  else
    WriteLn(Title, ': ', E.ClassName, ': ', E.Message);
end;

procedure Insert(const Db: TDatabase; X: Integer);
begin
  try
    Db.Exec('insert into t values (?)', [X]);
    WriteLn('inserted ', X);
  except
    on E: Exception do
      Report(IntToStr(X), E);
  end;
end;

function Scalar(const Db: TDatabase; const SQL: string): string;
begin
  var Rows := Db.Query(SQL);
  Rows.Next;
  Result := Rows.GetValue(0).ToString;
  Rows.Close;
end;

// The rows of the file, as ssDirect reads it.
procedure ShowFile(const Title: string);
begin
  var Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');
  WriteLn(Title, ': ', Scalar(Db, 'select group_concat(x, '','') from t'), ', temporary file: ',
    FileExists('app.db.puy-tmp'));
  Db.Close;
end;

begin
  TTestClock.Freeze;
  Inner := TMemoryFileSystem.Create;
  TFileSystem.Install(TFaultyFs.Create);
  var Db := TDatabase.Open(TSqliteDriver.Create(InMemory), 'app.db');
  Db.Exec('create table t(x integer)');
  Insert(Db, 1);

  // Not written back: committed in memory all the same, and written at the next commit
  Fault := TFault.fInOut;
  Insert(Db, 2);
  WriteLn('in memory: ', Scalar(Db, 'select group_concat(x, '','') from t'));
  Fault := TFault.fNone;
  ShowFile('file after the failure');
  Insert(Db, 3);
  ShowFile('file after the next commit');

  // Commit reports it, and Puy.Data takes the transaction for rolled back
  Fault := TFault.fInOut;
  var Tx := Db.BeginTransaction;
  Tx.Exec('insert into t values (4)');
  try
    Tx.Commit;
    WriteLn('committed');
  except
    on E: Exception do
      Report('commit', E);
  end;
  Fault := TFault.fNone;
  WriteLn('in memory: ', Scalar(Db, 'select group_concat(x, '','') from t'));

  // Another exception goes through; Close writes the database that was not written back
  Fault := TFault.fOther;
  Insert(Db, 5);
  Fault := TFault.fNone;
  ShowFile('file before Close');
  Db.Close;
  ShowFile('file after Close');

  // A deadline while the file system waits goes through as it is
  Db := TDatabase.Open(TSqliteDriver.Create(InMemory), 'app.db');
  Fault := TFault.fSlow;
  try
    TTask.WithTimeout(500,
      procedure
      begin
        Db.Exec('insert into t values (6)');
        WriteLn('not reached');
      end);
  except
    on E: ETimeoutError do
      WriteLn('6: ', E.ClassName);
  end;
  Fault := TFault.fNone;
  Insert(Db, 7);
  ShowFile('file after the deadline');

  // A file system without Rename: the file is overwritten
  NoRename := True;
  Insert(Db, 8);
  NoRename := False;
  ShowFile('file without Rename');

  // The file removed for the temporary one, whose Rename then fails: the temporary file stays
  FailRetry := True;
  Insert(Db, 9);
  FailRetry := False;
  WriteLn('file: ', FileExists('app.db'), ', temporary file: ', FileExists('app.db.puy-tmp'));
  Insert(Db, 10);
  ShowFile('file after the next commit');
  Db.Close;

  // Not written back when the last batch of a query of an automatic transaction ends: its rows
  // are kept, and Next goes on reading them
  var Options := InMemory;
  Options.FetchRows := 2;
  Db := TDatabase.Open(TSqliteDriver.Create(Options), 'app.db');
  var Rows := Db.Query('insert into t values (11), (12), (13) returning x');
  Fault := TFault.fInOut;
  try
    while Rows.Next do
      WriteLn('returning: ', Rows.GetInt64(0));
  except
    on E: Exception do
      Report('next', E);
  end;
  Fault := TFault.fNone;
  while Rows.Next do
    WriteLn('returning after the failure: ', Rows.GetInt64(0));
  Rows.Close;
  WriteLn('in memory: ', Scalar(Db, 'select group_concat(x, '','') from t'));
  Db.Close;
  ShowFile('file after Close');

  // A file that cannot be read
  Fault := TFault.fRead;
  try
    TDatabase.Open(TSqliteDriver.Create(InMemory), 'app.db').Ping;
    WriteLn('opened');
  except
    on E: Exception do
      Report('read', E);
  end;
  Fault := TFault.fNone;
end.
