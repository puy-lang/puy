const
  // The batches of rows when the options give 0, and the bounds of the options
  SqliteFetchRows = 256;
  SqliteFetchBytes = 64 * 1024;
  SqliteMaxFetchRows = 65536;
  SqliteMinFetchBytes = 1024;
  SqliteMaxFetchBytes = 64 * 1024 * 1024;
  // The limit of a database of ssInMemory when the options give 0, and its bounds
  SqliteInMemoryLimit = 64 * 1024 * 1024;
  SqliteMinInMemoryLimit = 64 * 1024;
  SqliteMaxInMemoryLimit = 1024 * 1024 * 1024;

  // SQLite's result codes the driver gives itself
  SqliteIoErr = 10;
  SqliteFull = 13;

{ TSqliteOptions }

class function TSqliteOptions.Default: TSqliteOptions;
begin
  Result := System.Default(TSqliteOptions);
  Result.BusyTimeout := TTimeSpan.FromSeconds(5);
  Result.JournalMode := TSqliteJournalMode.jmDefault;
  Result.ForeignKeys := True;
  Result.ReadOnly := False;
  Result.CreateIfMissing := True;
  Result.TransactionMode := TSqliteTransactionMode.tmImmediate;
  Result.FetchRows := SqliteFetchRows;
  Result.FetchBytes := SqliteFetchBytes;
  Result.Storage := TSqliteStorage.ssDirect;
  Result.InMemoryLimit := SqliteInMemoryLimit;
end;

const
  SqliteTxInterrupted = 'the transaction was rolled back by an interrupt';

  // HostFileSystem: the host's file system is not the OS's (an embedder's)
  SqliteHostOther = 2;

  // The requests of the VFS puy-fs (TSqliteNativeResult.Request; docs/design/data.md 7.2)
  SqliteRequestOpen = 1;
  SqliteRequestRead = 2;
  SqliteRequestWrite = 3;
  SqliteRequestTruncate = 4;
  SqliteRequestSync = 5;
  SqliteRequestSize = 6;
  SqliteRequestClose = 7;
  SqliteRequestDelete = 8;
  SqliteRequestAccess = 9;

  // The answers to a request: done, failed, failed for a missing file
  SqliteAnswerOk = 0;
  SqliteAnswerFailed = 1;
  SqliteAnswerNotFound = 2;

  // SQLite's open flags a request of Open reads
  SqliteOpenReadOnly = $1;
  SqliteOpenCreate = $4;

type
  // A connection of the driver: the native connection, whose lane runs SQLite.
  TSqliteConnection = class(TDbDriverConnection)
  private
    FNative: TSqliteNativeConnection;
    // The file system of a database of puy-fs (nil: the OS's files), and the files SQLite has
    // opened on it by their numbers
    FFs: IFileSystem;
    FFileIds: TArray<Int64>;
    FFiles: TArray<IFileHandle>;
    FTransactionMode: TSqliteTransactionMode;
    // A read-only transaction is open: query_only is on until it ends
    FQueryOnly: Boolean;
    // BeginTx has begun a transaction that Commit or Rollback has not ended
    FInTx: Boolean;
    // The database is in memory and written back to FPath on FFs at each commit (ssInMemory;
    // docs/spec/stdlib/Puy.Data.Sqlite/README.md 1.2), and the database taken out after a
    // commit that could not be written back yet
    FInMemory: Boolean;
    FPath: string;
    FImage: TBytes;
    FUnwritten: Boolean;
    // An operation of the transaction was given up (a deadline or a cancel), and the
    // transaction was rolled back (docs/spec/stdlib/Puy.Data.Sqlite/README.md 5)
    FTxBroken: Boolean;
    procedure Run(const SQL: string);
    procedure EndQueryOnly;
    // Called when a wait for the native connection raised (it gave the operation up): in a
    // transaction, rolls it back on the connection's thread and marks it broken.
    procedure GaveUp;
    // Raises EDbError when the transaction was rolled back by an interrupt.
    procedure CheckTx;
    // For ssInMemory, writes the database a commit took out back to the file. Force: writes the
    // database that could not be written back before even when no commit took one out (Close).
    procedure WriteBack(Force: Boolean = False);
    // Carries out the requests of puy-fs an operation gives until it ends, and returns its
    // result. An exception other than EInOutError gives the operation up. ToEnd: the
    // operation runs to its end (Rollback, Close), and a deadline or a cancel does not stop
    // the waits for it.
    function Serve(const First: TSqliteNativeResult; ToEnd: Boolean = False): TSqliteNativeResult;
    // Carries out one request on FFs: Code is an answer (SqliteAnswerOk, …).
    procedure Carry(
      const R: TSqliteNativeResult;
      out Code: Integer;
      out Value: Int64;
      out Data: TBytes
    );
    // The index of the file Id in FFiles (-1: none); SQLite has a few files open at most.
    function FileIndex(const Id: Int64): Integer;
    function FileOf(const Id: Int64): IFileHandle;
  public
    function Prepare(const SQL: string): TDbDriverStatement; override;
    procedure BeginTx(const Options: TDbTxOptions); override;
    procedure Commit; override;
    procedure Rollback; override;
    procedure ResetSession; override;
    procedure Close; override;
  end;

  // A prepared statement, by its number in the native connection.
  TSqliteStatement = class(TDbDriverStatement)
  private
    FConn: TSqliteConnection;
    FNative: TSqliteNativeConnection;
    FId: Int64;
    FParamCount: Integer;
    procedure BindValue(Index: Integer; const Name: string; const Value: TDbValue);
  public
    function ParamCount: Integer; override;
    procedure Bind(Index: Integer; const Value: TDbValue); override;
    procedure BindName(const Name: string; const Value: TDbValue); override;
    function Execute: TDbExecResult; override;
    function Query: TDbDriverRows; override;
    procedure Reset; override;
    procedure Close; override;
  end;

  // The rows of a query: the batch the native connection read last, and the next batches as
  // Next needs them.
  TSqliteRows = class(TDbDriverRows)
  private
    FConn: TSqliteConnection;
    FNative: TSqliteNativeConnection;
    FId: Int64;
    // The current row in the batch, the rows of the batch, and whether no batch follows it
    FRow: Integer;
    FRows: Integer;
    FLast: Boolean;
  public
    function ColumnCount: Integer; override;
    function ColumnName(Index: Integer): string; override;
    function Next: Boolean; override;
    function Value(Index: Integer): TDbValue; override;
    procedure Close; override;
  end;

{ TSqliteConnection }

procedure TSqliteConnection.Run(const SQL: string);
var
  R: TSqliteNativeResult;
begin
  try
    // A deadline already past raises before the statement is put on the connection's thread,
    // which could otherwise run it before the wait for it raises
    TTask.CheckCanceled;
    R := Serve(FNative.ExecSql(SQL));
  except
    GaveUp;
    raise;
  end;
  SqliteCheck(R);
end;

procedure TSqliteConnection.GaveUp;
begin
  if not FInTx or FTxBroken then
    Exit;
  // Whether SQLite rolled the transaction back itself or not, it is rolled back after the
  // operation given up, without waiting
  FTxBroken := True;
  FNative.RollbackLater(FQueryOnly);
  FQueryOnly := False;
end;

procedure TSqliteConnection.CheckTx;
begin
  if FTxBroken then
    raise EDbError.Create(SqliteTxInterrupted);
end;

// Writes Image as the file Path of Fs: into Path.puy-tmp first, which then takes the place of
// Path (docs/spec/stdlib/Puy.Data.Sqlite/README.md 1.2). A file system whose Rename does not
// replace a file (ekAlreadyExists) has Path removed first; one without Rename has Path
// overwritten.
procedure SqliteStore(const Fs: IFileSystem; const Path: string; const Image: TBytes);
var
  Temp: string;
  // Path was removed for Temp to take its place: Temp is then the only copy, and stays
  Replacing: Boolean;

  procedure WriteFile(const Name: string);
  var
    H: IFileHandle;
  begin
    H := Fs.OpenFile(Name, TFileOpenMode.omCreate);
    if H = nil then
      raise EInOutError.Create('the file system gave no file for ''' + Name + '''');
    try
      H.Write(Image, 0, Length(Image));
      H.Flush;
    finally
      H.Close;
    end;
  end;

begin
  Temp := Path + '.puy-tmp';
  Replacing := False;
  try
    WriteFile(Temp);
    try
      Fs.Rename(Temp, Path);
    except
      on E: EInOutError do
        if E.ErrorKind = TIOErrorKind.ekAlreadyExists then
        begin
          Fs.RemoveFile(Path);
          Replacing := True;
          Fs.Rename(Temp, Path);
        end
        else
          raise;
      on ENotSupportedException do
      begin
        Fs.RemoveFile(Temp);
        WriteFile(Path);
      end;
    end;
  except
    // The temporary file is not left behind (it may not be there: what fails removing it is
    // dropped for the failure that came first), unless Path is gone and it holds the database
    if not Replacing then
      try
        Fs.RemoveFile(Temp);
      except
      end;
    raise;
  end;
end;

procedure TSqliteConnection.WriteBack(Force: Boolean);
begin
  if not FInMemory then
    Exit;
  if FNative.HasImage then
  begin
    FImage := FNative.TakeImage;
    FUnwritten := True;
  end
  else if not (Force and FUnwritten) then
    Exit;
  try
    SqliteStore(FFs, FPath, FImage);
  except
    on E: EInOutError do
      raise SqliteException(
        'the transaction was committed in memory, but writing it back to ''' + FPath +
            ''' failed: ' + E.Message,
        SqliteIoErr,
        SqliteIoErr
      );
  end;
  FUnwritten := False;
  FImage := nil;
end;

function TSqliteConnection.Prepare(const SQL: string): TDbDriverStatement;
var
  R: TSqliteNativeResult;
  S: TSqliteStatement;
begin
  CheckTx;
  try
    TTask.CheckCanceled;
    R := Serve(FNative.Prepare(SQL));
  except
    GaveUp;
    raise;
  end;
  SqliteCheck(R);
  S := TSqliteStatement.Create;
  S.FConn := Self;
  S.FNative := FNative;
  S.FId := R.Id;
  S.FParamCount := R.ParamCount;
  Result := S;
end;

procedure TSqliteConnection.BeginTx(const Options: TDbTxOptions);
begin
  case Options.Isolation of
    TDbIsolationLevel.ilReadCommitted:
      raise EDbError.Create('SQLite does not support the isolation level ilReadCommitted');
    TDbIsolationLevel.ilRepeatableRead:
      raise EDbError.Create('SQLite does not support the isolation level ilRepeatableRead');
  end;
  FTxBroken := False;
  try
    if Options.ReadOnly then
    begin
      // A transaction that only reads takes no lock to write
      Run('BEGIN DEFERRED');
      FQueryOnly := True;
      Run('PRAGMA query_only = ON');
    end
    else
      case FTransactionMode of
        TSqliteTransactionMode.tmDeferred: Run('BEGIN DEFERRED');
        TSqliteTransactionMode.tmImmediate: Run('BEGIN IMMEDIATE');
        TSqliteTransactionMode.tmExclusive: Run('BEGIN EXCLUSIVE');
      end;
  except
    // Not begun as far as Puy.Data knows: whatever ran (a BEGIN given up may run all the same)
    // is undone on the connection's thread, without waiting
    FNative.RollbackLater(FQueryOnly);
    FQueryOnly := False;
    raise;
  end;
  FInTx := True;
end;

procedure TSqliteConnection.EndQueryOnly;
begin
  if not FQueryOnly then
    Exit;
  FQueryOnly := False;
  Run('PRAGMA query_only = OFF');
end;

procedure TSqliteConnection.Commit;
var
  R: TSqliteNativeResult;
begin
  CheckTx;
  try
    TTask.CheckCanceled;
    R := Serve(FNative.ExecSql('COMMIT'));
  except
    // Given up: the COMMIT may have run all the same. This handler is the cleanup of the
    // exception, so the wait for the answer runs (docs/spec/tasks.md 5.3); a commit that was
    // made returns normally, and the deadline or the cancel is raised at the next wait.
    if not Serve(FNative.InTransaction, True).InTransaction then
    begin
      FInTx := False;
      EndQueryOnly;
      WriteBack;
      Exit;
    end;
    GaveUp;
    raise;
  end;
  // A COMMIT that fails leaves the transaction open, for Puy.Data to roll back
  SqliteCheck(R);
  FInTx := False;
  EndQueryOnly;
  WriteBack;
end;

procedure TSqliteConnection.Rollback;
begin
  FInTx := False;
  if FTxBroken then
  begin
    // Rolled back already when the operation was given up
    FTxBroken := False;
    Exit;
  end;
  try
    SqliteCheck(Serve(FNative.Rollback, True));
  finally
    EndQueryOnly;
  end;
end;

procedure TSqliteConnection.ResetSession;
begin
  FInTx := False;
  FTxBroken := False;
  EndQueryOnly;
end;

procedure TSqliteConnection.Close;
var
  R: TSqliteNativeResult;
begin
  R := Serve(FNative.Close, True);
  // A commit that closing made (a statement finalized), and a database that could not be
  // written back before. A failure to write back is raised before the error of closing (if
  // any), as it loses committed data
  WriteBack(True);
  SqliteCheck(R);
end;

function TSqliteConnection.Serve(
  const First: TSqliteNativeResult;
  ToEnd: Boolean
): TSqliteNativeResult;
var
  Code: Integer;
  Value: Int64;
  Data: TBytes;
begin
  Result := First;
  while Result.Request <> 0 do
  begin
    try
      Carry(Result, Code, Value, Data);
    except
      // The request fails, and the operation stops
      FNative.Abandon;
      raise;
    end;
    if ToEnd then
      Result := FNative.AnswerToEnd(Code, Value, Data)
    else
      Result := FNative.Answer(Code, Value, Data);
  end;
end;

function TSqliteConnection.FileIndex(const Id: Int64): Integer;
begin
  for var I := 0 to High(FFileIds) do
    if FFileIds[I] = Id then
      Exit(I);
  Result := -1;
end;

function TSqliteConnection.FileOf(const Id: Int64): IFileHandle;
var
  I: Integer;
begin
  I := FileIndex(Id);
  if I < 0 then
    raise EInvalidOperation.Create('SQLite has no open file ' + IntToStr(Id));
  Result := FFiles[I];
end;

procedure TSqliteConnection.Carry(
  const R: TSqliteNativeResult;
  out Code: Integer;
  out Value: Int64;
  out Data: TBytes
);
var
  H: IFileHandle;
  Part: TBytes;
  N: Integer;
begin
  Code := SqliteAnswerOk;
  Value := 0;
  Data := nil;
  try
    case R.Request of
      SqliteRequestOpen:
      begin
        if (R.Flags and SqliteOpenReadOnly) <> 0 then
          H := FFs.OpenFile(R.Path, TFileOpenMode.omRead)
        else
          try
            H := FFs.OpenFile(R.Path, TFileOpenMode.omReadWrite);
          except
            on E: EInOutError do
              if (E.ErrorKind = TIOErrorKind.ekNotFound) and
                  ((R.Flags and SqliteOpenCreate) <> 0) then
                // Not omCreate: another program may have created the file by now
                H := FFs.OpenFile(R.Path, TFileOpenMode.omOpenOrCreate)
              else
                raise;
          end;
        if H = nil then
          Code := SqliteAnswerFailed
        else
        begin
          N := Length(FFiles);
          SetLength(FFileIds, N + 1);
          SetLength(FFiles, N + 1);
          FFileIds[N] := R.FileId;
          FFiles[N] := H;
        end;
      end;
      SqliteRequestRead:
      begin
        H := FileOf(R.FileId);
        H.Seek(R.Offset, TFileSeekOrigin.fsoBeginning);
        // A read may give fewer bytes before the end of the file
        while Length(Data) < R.Size do
        begin
          Part := H.Read(R.Size - Length(Data));
          if Length(Part) = 0 then
            Break;
          if Data = nil then
            Data := Part
          else
          begin
            N := Length(Data);
            SetLength(Data, N + Length(Part));
            for var I := 0 to High(Part) do
              Data[N + I] := Part[I];
          end;
        end;
      end;
      SqliteRequestWrite:
      begin
        H := FileOf(R.FileId);
        H.Seek(R.Offset, TFileSeekOrigin.fsoBeginning);
        H.Write(R.Data, 0, Length(R.Data));
      end;
      SqliteRequestTruncate: FileOf(R.FileId).SetSize(R.Size);
      SqliteRequestSync: FileOf(R.FileId).Flush;
      SqliteRequestSize: Value := FileOf(R.FileId).GetSize;
      SqliteRequestClose:
      begin
        N := FileIndex(R.FileId);
        if N >= 0 then
        begin
          H := FFiles[N];
          // The last file takes the place of the one closed
          FFileIds[N] := FFileIds[High(FFileIds)];
          FFiles[N] := FFiles[High(FFiles)];
          SetLength(FFileIds, Length(FFileIds) - 1);
          SetLength(FFiles, Length(FFiles) - 1);
          H.Close;
        end;
      end;
      SqliteRequestDelete: FFs.RemoveFile(R.Path);
      SqliteRequestAccess:
        try
          FFs.GetInfo(R.Path, True);
          Value := 1;
        except
          on EInOutError do
            Value := 0;
        end;
    end;
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        Code := SqliteAnswerNotFound
      else
        Code := SqliteAnswerFailed;
  end;
end;

{ TSqliteStatement }

function TSqliteStatement.ParamCount: Integer;
begin
  Result := FParamCount;
end;

procedure TSqliteStatement.BindValue(Index: Integer; const Name: string; const Value: TDbValue);
begin
  case Value.Kind of
    TDbValueKind.dvNull: FNative.BindNull(FId, Index, Name);
    TDbValueKind.dvInteger: FNative.BindInt64(FId, Index, Name, Value.AsInt64);
    TDbValueKind.dvFloat: FNative.BindDouble(FId, Index, Name, Value.AsDouble);
    TDbValueKind.dvText: FNative.BindText(FId, Index, Name, Value.AsString);
    TDbValueKind.dvBlob: FNative.BindBlob(FId, Index, Name, Value.AsBytes);
  end;
end;

procedure TSqliteStatement.Bind(Index: Integer; const Value: TDbValue);
begin
  BindValue(Index, '', Value);
end;

procedure TSqliteStatement.BindName(const Name: string; const Value: TDbValue);
begin
  if Name = '' then
    raise EArgumentException.Create('TSqliteStatement.BindName: the name is empty');
  BindValue(0, Name, Value);
end;

function TSqliteStatement.Execute: TDbExecResult;
var
  R: TSqliteNativeResult;
begin
  FConn.CheckTx;
  try
    TTask.CheckCanceled;
    R := FConn.Serve(FNative.Execute(FId));
  except
    FConn.GaveUp;
    raise;
  end;
  SqliteCheck(R);
  FConn.WriteBack;
  Result := Default(TDbExecResult);
  Result.RowsAffected := R.Changes;
  Result.LastInsertId := R.LastInsertId;
end;

function TSqliteStatement.Query: TDbDriverRows;
var
  R: TSqliteNativeResult;
  Rows: TSqliteRows;
begin
  FConn.CheckTx;
  try
    TTask.CheckCanceled;
    R := FConn.Serve(FNative.Query(FId));
  except
    FConn.GaveUp;
    raise;
  end;
  SqliteCheck(R);
  // A query of an automatic transaction that writes (RETURNING) commits when its rows end
  FConn.WriteBack;
  Rows := TSqliteRows.Create;
  Rows.FConn := FConn;
  Rows.FNative := FNative;
  Rows.FId := FId;
  Rows.FRow := -1;
  Rows.FRows := FNative.RowCount(FId);
  Rows.FLast := FNative.Done(FId);
  Result := Rows;
end;

procedure TSqliteStatement.Reset;
begin
  FNative.Reset(FId);
end;

procedure TSqliteStatement.Close;
begin
  FNative.Finalize(FId);
end;

{ TSqliteRows }

function TSqliteRows.ColumnCount: Integer;
begin
  Result := FNative.ColumnCount(FId);
end;

function TSqliteRows.ColumnName(Index: Integer): string;
begin
  Result := FNative.ColumnName(FId, Index);
end;

function TSqliteRows.Next: Boolean;
var
  R: TSqliteNativeResult;
begin
  // The rows of a transaction rolled back by an interrupt end with it
  FConn.CheckTx;
  Inc(FRow);
  while FRow >= FRows do
  begin
    if FLast then
    begin
      FRow := FRows;
      Exit(False);
    end;
    try
      TTask.CheckCanceled;
      R := FConn.Serve(FNative.Fetch(FId));
    except
      FConn.GaveUp;
      raise;
    end;
    SqliteCheck(R);
    // The batch is kept before writing back, and its first row stays unread if writing fails,
    // so that a Next after the failure reads it
    FRow := -1;
    FRows := FNative.RowCount(FId);
    FLast := FNative.Done(FId);
    FConn.WriteBack;
    FRow := 0;
  end;
  Result := True;
end;

function TSqliteRows.Value(Index: Integer): TDbValue;
begin
  case FNative.ValueKind(FId, FRow, Index) of
    1: Result := TDbValue.FromInt64(FNative.ValueInt64(FId, FRow, Index));
    2: Result := TDbValue.FromDouble(FNative.ValueDouble(FId, FRow, Index));
    3: Result := TDbValue.FromText(FNative.ValueText(FId, FRow, Index));
    4: Result := TDbValue.FromBlob(FNative.ValueBlob(FId, FRow, Index));
  else
    Result := TDbValue.Null;
  end;
end;

procedure TSqliteRows.Close;
begin
  // The statement's Reset ends the query (Puy.Data calls it after this)
end;

{ TSqliteDriver }

constructor TSqliteDriver.Create;
begin
  inherited Create;
  FOptions := TSqliteOptions.Default;
end;

// Raises EArgumentOutOfRangeException for options TSqliteDriver.Create does not take.
procedure SqliteCheckOptions(const Options: TSqliteOptions);
begin
  if Options.BusyTimeout < TTimeSpan.Zero then
    raise EArgumentOutOfRangeException.Create(
      'TSqliteDriver.Create: the busy timeout must not be negative'
    );
  if (Options.FetchRows < 0) or (Options.FetchRows > SqliteMaxFetchRows) then
    raise EArgumentOutOfRangeException.Create(
      'TSqliteDriver.Create: FetchRows must be 0 to ' + IntToStr(SqliteMaxFetchRows) +
          ', not ' + IntToStr(Options.FetchRows)
    );
  if (Options.FetchBytes <> 0) and
      ((Options.FetchBytes < SqliteMinFetchBytes) or
      (Options.FetchBytes > SqliteMaxFetchBytes)) then
    raise EArgumentOutOfRangeException.Create(
      'TSqliteDriver.Create: FetchBytes must be 0 or ' + IntToStr(SqliteMinFetchBytes) + ' to ' +
          IntToStr(SqliteMaxFetchBytes) + ', not ' + IntToStr(Options.FetchBytes)
    );
  if (Options.InMemoryLimit <> 0) and
      ((Options.InMemoryLimit < SqliteMinInMemoryLimit) or
      (Options.InMemoryLimit > SqliteMaxInMemoryLimit)) then
    raise EArgumentOutOfRangeException.Create(
      'TSqliteDriver.Create: InMemoryLimit must be 0 or ' + IntToStr(SqliteMinInMemoryLimit) +
          ' to ' + IntToStr(SqliteMaxInMemoryLimit) + ', not ' + IntToStr(Options.InMemoryLimit)
    );
end;

constructor TSqliteDriver.Create(const Options: TSqliteOptions);
begin
  inherited Create;
  SqliteCheckOptions(Options);
  FOptions := Options;
end;

const
  SqliteJournalNames: array[TSqliteJournalMode] of string =
      ('', 'DELETE', 'TRUNCATE', 'PERSIST', 'MEMORY', 'WAL', 'OFF');

// Reads the database file Path of Fs whole for ssInMemory (docs/spec/stdlib/Puy.Data.Sqlite/
// README.md 1.2): nil for a file that is missing and may be made (at the first commit).
function SqliteLoad(
  const Fs: IFileSystem;
  const Path: string;
  const Options: TSqliteOptions;
  Limit: Integer
): TBytes;
var
  H: IFileHandle;
  Size: Int64;
  Part: TBytes;
  N: Integer;
begin
  Result := nil;
  try
    H := Fs.OpenFile(Path, TFileOpenMode.omRead);
    if H = nil then
      raise EInOutError.Create('the file system gave no file');
    try
      Size := H.GetSize;
      if Size > Limit then
        raise SqliteException(
          'cannot open the database ''' + Path + ''': the file is ' + IntToStr(Size) +
              ' bytes, more than the limit ' + IntToStr(Limit),
          SqliteFull,
          SqliteFull
        );
      SetLength(Result, Size);
      N := 0;
      // A read may give fewer bytes; the file may also have shrunk since GetSize
      while N < Size do
      begin
        Part := H.Read(Size - N);
        if Length(Part) = 0 then
          Break;
        for var I := 0 to High(Part) do
          Result[N + I] := Part[I];
        Inc(N, Length(Part));
      end;
      SetLength(Result, N);
    finally
      H.Close;
    end;
  except
    on E: EInOutError do
      if E.ErrorKind <> TIOErrorKind.ekNotFound then
        raise SqliteException(
          'cannot open the database ''' + Path + ''': ' + E.Message,
          SqliteIoErr,
          SqliteIoErr
        )
      else if Options.CreateIfMissing and not Options.ReadOnly then
        Result := nil
      else
        raise SqliteException(
          'cannot open the database ''' + Path + ''': unable to open database file',
          SqliteCantOpen,
          SqliteCantOpen
        );
  end;
end;

// The file system a database file goes through with puy-fs: the one the program installed, or
// the host's when it is not the OS's; nil when SQLite opens the OS's files itself
// (docs/design/data.md 7.1)
function SqliteProgramFs: IFileSystem;
begin
  Result := TFileSystem.Installed;
  if (Result = nil) and (HostFileSystem = SqliteHostOther) then
    Result := TFileSystem.Host;
end;

function TSqliteDriver.Connect(const ConnectionString: string): TDbDriverConnection;
var
  N: TSqliteNativeConnection;
  R: TSqliteNativeResult;
  C: TSqliteConnection;
  FetchRows, FetchBytes, Limit: Integer;
  Fs: IFileSystem;
  InMemory: Boolean;
  Image: TBytes;
begin
  Fs := nil;
  InMemory := (FOptions.Storage = TSqliteStorage.ssInMemory) and
      not IsMemoryDatabase(ConnectionString);
  // Without the host's threads (the browser), a database file of the program's file system
  // cannot go through puy-fs, so it is read whole and written back whatever the Storage
  // (docs/spec/stdlib/Puy.Data.Sqlite/README.md 1.2)
  if not InMemory and not IsMemoryDatabase(ConnectionString) and not HostHasThreads and
      (SqliteProgramFs <> nil) then
    InMemory := True;
  Limit := FOptions.InMemoryLimit;
  if Limit = 0 then
    Limit := SqliteInMemoryLimit;
  Image := nil;
  if InMemory then
  begin
    // The file is read and written by its name on the file system the program installed, else
    // on the host's (docs/spec/stdlib/Puy.Data.Sqlite/README.md 1.2)
    if Copy(ConnectionString, 1, 5) = 'file:' then
      raise ENotSupportedException.Create(
        'a URI is not supported with ssInMemory: give the name of the file'
      );
    if FOptions.JournalMode = TSqliteJournalMode.jmWal then
      raise EDbError.Create('the journal mode jmWal cannot be used with ssInMemory');
    Fs := TFileSystem.Installed;
    if Fs = nil then
      Fs := TFileSystem.Host;
    Image := SqliteLoad(Fs, ConnectionString, FOptions, Limit);
  end
  else if not IsMemoryDatabase(ConnectionString) then
  begin
    // A database file goes through the file system the program installed, or through the
    // host's when it is not the OS's (puy-fs; docs/design/data.md 7.1)
    Fs := SqliteProgramFs;
    if (Fs <> nil) and (FOptions.JournalMode = TSqliteJournalMode.jmWal) then
      raise EDbError.Create(
        'the journal mode jmWal needs the file system of the OS, not the program''s'
      );
  end;
  FetchRows := FOptions.FetchRows;
  if FetchRows = 0 then
    FetchRows := SqliteFetchRows;
  FetchBytes := FOptions.FetchBytes;
  if FetchBytes = 0 then
    FetchBytes := SqliteFetchBytes;
  N := TSqliteNativeConnection.Create;
  C := TSqliteConnection.Create;
  C.FNative := N;
  C.FFs := Fs;
  C.FInMemory := InMemory;
  C.FPath := ConnectionString;
  C.FTransactionMode := FOptions.TransactionMode;
  R := C.Serve(
    N.Open(
      ConnectionString,
      FOptions.ReadOnly,
      FOptions.CreateIfMissing,
      Round(FOptions.BusyTimeout.TotalMilliseconds),
      FOptions.ForeignKeys,
      SqliteJournalNames[FOptions.JournalMode],
      FetchRows,
      FetchBytes,
      (Fs <> nil) and not InMemory,
      InMemory,
      Image,
      Limit
    )
  );
  if R.Code <> 0 then
    raise SqliteException(
      'cannot open the database ''' + ConnectionString + ''': ' + R.Message,
      R.Code,
      R.ExtendedCode
    );
  Result := C;
end;

function TSqliteDriver.QuoteIdentifier(const Name: string): string;
begin
  Result := '"' + StringReplace(Name, '"', '""', [TReplaceFlag.rfReplaceAll]) + '"';
end;

function TSqliteDriver.MaxConnections(const ConnectionString: string): Integer;
begin
  // A connection of puy-fs holds its database alone (docs/design/data.md 7.2), and one of
  // ssInMemory a copy of its own
  if IsMemoryDatabase(ConnectionString) or (FOptions.Storage = TSqliteStorage.ssInMemory) or
      (SqliteProgramFs <> nil) then
    Result := 1
  else
    Result := 0;
end;
