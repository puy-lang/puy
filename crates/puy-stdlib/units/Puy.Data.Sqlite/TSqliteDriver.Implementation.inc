const
  // The batches of rows when the options give 0, and the bounds of the options
  SqliteFetchRows = 256;
  SqliteFetchBytes = 64 * 1024;
  SqliteMaxFetchRows = 65536;
  SqliteMinFetchBytes = 1024;
  SqliteMaxFetchBytes = 64 * 1024 * 1024;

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
      Exit;
    end;
    GaveUp;
    raise;
  end;
  // A COMMIT that fails leaves the transaction open, for Puy.Data to roll back
  SqliteCheck(R);
  FInTx := False;
  EndQueryOnly;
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
begin
  SqliteCheck(Serve(FNative.Close, True));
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
                H := FFs.OpenFile(R.Path, TFileOpenMode.omCreate)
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
    FRow := 0;
    FRows := FNative.RowCount(FId);
    FLast := FNative.Done(FId);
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

function TSqliteDriver.Connect(const ConnectionString: string): TDbDriverConnection;
var
  N: TSqliteNativeConnection;
  R: TSqliteNativeResult;
  C: TSqliteConnection;
  FetchRows, FetchBytes: Integer;
  Fs: IFileSystem;
begin
  // A database file goes through the file system the program installed, or through the host's
  // when it is not the OS's (puy-fs; docs/design/data.md 7.1)
  Fs := nil;
  if not IsMemoryDatabase(ConnectionString) then
  begin
    Fs := TFileSystem.Installed;
    if (Fs = nil) and (HostFileSystem = SqliteHostOther) then
      Fs := TFileSystem.Host;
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
      Fs <> nil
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
  // A connection of puy-fs holds its database alone (docs/design/data.md 7.2)
  if IsMemoryDatabase(ConnectionString) or (TFileSystem.Installed <> nil) or
      (HostFileSystem = SqliteHostOther) then
    Result := 1
  else
    Result := 0;
end;
