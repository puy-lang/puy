const
  // The statements a connection keeps prepared (docs/spec/stdlib/Puy.Data/README.md 4.4)
  DbStatementCacheSize = 32;
  DbClosedDatabase = 'the database is closed';

var
  // The host does not permit the clock: the limits of time do not apply
  DbNoClock: Boolean;

// The monotonic clock in ticks of TTimeSpan (TStopwatch: the virtual clock in tests), or 0 when
// the host does not permit it.
function DbClock: Int64;
begin
  if DbNoClock then
    Exit(0);
  try
    Result := TStopwatch.GetTimeStamp;
  except
    on ENotSupportedException do
    begin
      DbNoClock := True;
      Result := 0;
    end;
  end;
end;

function DbCount(N: Integer; const Noun: string): string;
begin
  Result := IntToStr(N) + ' ' + Noun;
  if N <> 1 then
    Result := Result + 's';
end;

{ TDbPoolOptions }

class function TDbPoolOptions.Default: TDbPoolOptions;
begin
  Result := System.Default(TDbPoolOptions);
  Result.MaxOpen := 10;
  Result.MaxIdle := 2;
  Result.IdleTimeout := TTimeSpan.FromMinutes(5);
  Result.MaxLifetime := TTimeSpan.Zero;
end;

{ TDbPooledConnection }

function TDbPooledConnection.Take(const SQL: string): TDbCachedStatement;
var
  I, J: Integer;
  Same: Boolean;
begin
  Same := False;
  for I := FCacheCount - 1 downto 0 do
    if FCache[I].SQL = SQL then
    begin
      Result := FCache[I];
      if Result.Busy then
      begin
        // In use by rows not read to the end: another statement, closed after its use
        Same := True;
        Break;
      end;
      // The one used last goes to the end
      for J := I to FCacheCount - 2 do
        FCache[J] := FCache[J + 1];
      FCache[FCacheCount - 1] := Result;
      Result.Busy := True;
      Exit;
    end;
  Result := TDbCachedStatement.Create;
  Result.SQL := SQL;
  Result.Statement := Driver.Prepare(SQL);
  Result.Busy := True;
  if Same then
    Exit;
  if FCacheCount = DbStatementCacheSize then
  begin
    // The one used longest ago and not in use leaves the cache
    I := 0;
    while (I < FCacheCount) and FCache[I].Busy do
      Inc(I);
    if I = FCacheCount then
      Exit;
    FCache[I].Cached := False;
    try
      FCache[I].Statement.Close;
    except
      // A statement that cannot be closed leaves the connection unusable
      Broken := True;
    end;
    FCache[I].Statement := nil;
    for J := I to FCacheCount - 2 do
      FCache[J] := FCache[J + 1];
    Dec(FCacheCount);
  end;
  if FCacheCount = Length(FCache) then
    SetLength(FCache, DbStatementCacheSize);
  FCache[FCacheCount] := Result;
  Inc(FCacheCount);
  Result.Cached := True;
end;

procedure TDbPooledConnection.Give(const S: TDbCachedStatement);
begin
  S.Busy := False;
  if S.Statement = nil then
    Exit;
  try
    if S.Cached then
      S.Statement.Reset
    else
    begin
      S.Statement.Close;
      S.Statement := nil;
    end;
  except
    // A statement that cannot be reset leaves the connection unusable
    Broken := True;
  end;
end;

procedure TDbPooledConnection.CloseAll;
var
  I: Integer;
begin
  for I := 0 to FCacheCount - 1 do
  begin
    FCache[I].Cached := False;
    if FCache[I].Statement <> nil then
      try
        FCache[I].Statement.Close;
      except
      end;
    FCache[I].Statement := nil;
  end;
  FCache := nil;
  FCacheCount := 0;
  try
    Driver.Close;
  except
  end;
end;

{ TDbLease }

destructor TDbLease.Destroy;
begin
  if Pool <> nil then
    Pool.GiveBack(Conn);
  inherited;
end;

{ TDbPool }

constructor TDbPool.Create(const Driver: TDbDriver; const ConnectionString: string);
begin
  inherited Create;
  FDriver := Driver;
  FConnectionString := ConnectionString;
  FOptions := TDbPoolOptions.Default;
  FDriverMax := Driver.MaxConnections(ConnectionString);
end;

function TDbPool.Limit: Integer;
begin
  Result := FOptions.MaxOpen;
  if (FDriverMax > 0) and ((Result <= 0) or (FDriverMax < Result)) then
    Result := FDriverMax;
  if Result < 0 then
    Result := 0;
end;

function TDbPool.HasRoom: Boolean;
begin
  Result := (Limit = 0) or (FInUse < Limit);
end;

procedure TDbPool.RemoveWaiter(const W: TSemaphore);
var
  I, J: Integer;
begin
  for I := 0 to FWaiterCount - 1 do
    if FWaiters[I] = W then
    begin
      for J := I to FWaiterCount - 2 do
        FWaiters[J] := FWaiters[J + 1];
      Dec(FWaiterCount);
      FWaiters[FWaiterCount] := nil;
      Exit;
    end;
end;

// Wakes the first waiters while there is room (all of them once the pool is closed).
procedure TDbPool.Grant;
var
  W: TSemaphore;
begin
  while (FWaiterCount > 0) and (HasRoom or FClosed) do
  begin
    W := FWaiters[0];
    RemoveWaiter(W);
    Inc(FInUse);
    W.Release;
  end;
end;

procedure TDbPool.ReleasePermit;
begin
  Dec(FInUse);
  Grant;
end;

procedure TDbPool.CloseConnection(const C: TDbPooledConnection);
begin
  Dec(FOpen);
  C.CloseAll;
end;

// Closes the idle connections past IdleTimeout or MaxLifetime.
procedure TDbPool.DropExpired;
var
  I, N: Integer;
  Now: Int64;
  C: TDbPooledConnection;
begin
  if (FOptions.IdleTimeout <= TTimeSpan.Zero) and (FOptions.MaxLifetime <= TTimeSpan.Zero) then
    Exit;
  Now := DbClock;
  if DbNoClock then
    Exit;
  N := 0;
  for I := 0 to FIdleCount - 1 do
  begin
    C := FIdle[I];
    if (FOptions.MaxLifetime > TTimeSpan.Zero) and (Now - C.Created >= FOptions.MaxLifetime.Ticks) then
    begin
      Inc(FStats.LifetimeClosed);
      CloseConnection(C);
    end
    else if (FOptions.IdleTimeout > TTimeSpan.Zero) and
      (Now - C.LastUsed >= FOptions.IdleTimeout.Ticks) then
    begin
      Inc(FStats.IdleTimeoutClosed);
      CloseConnection(C);
    end
    else
    begin
      FIdle[N] := C;
      Inc(N);
    end;
  end;
  for I := N to FIdleCount - 1 do
    FIdle[I] := nil;
  FIdleCount := N;
end;

function TDbPool.Acquire: TDbLease;
var
  W: TSemaphore;
  Start: Int64;
  C: TDbPooledConnection;
begin
  if FClosed then
    raise EDbError.Create(DbClosedDatabase);
  if HasRoom and (FWaiterCount = 0) then
    Inc(FInUse)
  else
  begin
    Inc(FStats.WaitCount);
    Start := DbClock;
    W := TSemaphore.Create(0);
    if FWaiterCount = Length(FWaiters) then
      SetLength(FWaiters, FWaiterCount * 2 + 4);
    FWaiters[FWaiterCount] := W;
    Inc(FWaiterCount);
    try
      W.Acquire;
    except
      // A deadline or a cancellation: no connection was given to this task
      RemoveWaiter(W);
      FStats.WaitDuration := FStats.WaitDuration + TTimeSpan.Create(DbClock - Start);
      raise;
    end;
    // Grant counted this task in FInUse
    FStats.WaitDuration := FStats.WaitDuration + TTimeSpan.Create(DbClock - Start);
    if FClosed then
    begin
      ReleasePermit;
      raise EDbError.Create(DbClosedDatabase);
    end;
  end;
  try
    DropExpired;
    if FIdleCount > 0 then
    begin
      // The one used last: the others reach IdleTimeout and close
      Dec(FIdleCount);
      C := FIdle[FIdleCount];
      FIdle[FIdleCount] := nil;
    end
    else
    begin
      C := TDbPooledConnection.Create;
      C.Driver := FDriver.Connect(FConnectionString);
      C.Created := DbClock;
      Inc(FOpen);
    end;
  except
    ReleasePermit;
    raise;
  end;
  Result := TDbLease.Create;
  Result.Pool := Self;
  Result.Conn := C;
end;

procedure TDbPool.GiveBack(const C: TDbPooledConnection);
var
  Broken: Boolean;
begin
  Broken := C.Broken;
  if not Broken then
    try
      Broken := C.Driver.IsBroken;
      if not Broken and not FClosed then
        C.Driver.ResetSession;
    except
      Broken := True;
    end;
  if Broken then
  begin
    Inc(FStats.BrokenClosed);
    CloseConnection(C);
  end
  else if FClosed then
    CloseConnection(C)
  else if (FOptions.MaxLifetime > TTimeSpan.Zero) and
    (DbClock - C.Created >= FOptions.MaxLifetime.Ticks) then
  begin
    Inc(FStats.LifetimeClosed);
    CloseConnection(C);
  end
  else if FIdleCount >= FOptions.MaxIdle then
  begin
    Inc(FStats.MaxIdleClosed);
    CloseConnection(C);
  end
  else
  begin
    C.LastUsed := DbClock;
    if FIdleCount = Length(FIdle) then
      SetLength(FIdle, FIdleCount * 2 + 4);
    FIdle[FIdleCount] := C;
    Inc(FIdleCount);
  end;
  ReleasePermit;
end;

procedure TDbPool.SetOptions(const Options: TDbPoolOptions);
begin
  if Options.MaxOpen < 0 then
    raise EArgumentOutOfRangeException.Create('TDatabase.SetPoolOptions: MaxOpen ' +
      IntToStr(Options.MaxOpen) + ' is negative');
  if Options.MaxIdle < 0 then
    raise EArgumentOutOfRangeException.Create('TDatabase.SetPoolOptions: MaxIdle ' +
      IntToStr(Options.MaxIdle) + ' is negative');
  if (Options.IdleTimeout < TTimeSpan.Zero) or (Options.MaxLifetime < TTimeSpan.Zero) then
    raise EArgumentOutOfRangeException.Create(
      'TDatabase.SetPoolOptions: a negative IdleTimeout or MaxLifetime');
  FOptions := Options;
  while FIdleCount > FOptions.MaxIdle do
  begin
    // The ones used longest ago go first
    Inc(FStats.MaxIdleClosed);
    CloseConnection(FIdle[0]);
    for var I := 0 to FIdleCount - 2 do
      FIdle[I] := FIdle[I + 1];
    Dec(FIdleCount);
    FIdle[FIdleCount] := nil;
  end;
  DropExpired;
  Grant;
end;

procedure TDbPool.Close;
var
  I: Integer;
begin
  if FClosed then
    Exit;
  FClosed := True;
  for I := 0 to FIdleCount - 1 do
  begin
    CloseConnection(FIdle[I]);
    FIdle[I] := nil;
  end;
  FIdleCount := 0;
  Grant;
end;

function TDbPool.Stats: TDbStats;
begin
  Result := FStats;
  Result.MaxOpen := Limit;
  Result.Open := FOpen;
  Result.InUse := FInUse;
  Result.Idle := FIdleCount;
  Result.Waiting := FWaiterCount;
end;

{ TDbRows }

constructor TDbRows.Create(const Lease: TDbLease; const Entry: TDbCachedStatement;
  const Rows: TDbDriverRows; const Names: TArray<string>);
begin
  inherited Create;
  FLease := Lease;
  FEntry := Entry;
  FRows := Rows;
  FNames := Names;
end;

destructor TDbRows.Destroy;
begin
  // Given up before the end: the statement closes before the connection goes back
  if not FClosed then
    try
      Close;
    except
      if FLease <> nil then
        FLease.Conn.Broken := True;
    end;
  inherited;
end;

function TDbRows.Next: Boolean;
begin
  if FClosed then
    Exit(False);
  // No current row while the driver moves, nor after it raised
  FOnRow := False;
  FOnRow := FRows.Next;
  if not FOnRow then
    Close;
  Result := FOnRow;
end;

procedure TDbRows.Close;
begin
  if FClosed then
    Exit;
  FClosed := True;
  FOnRow := False;
  try
    try
      FRows.Close;
    except
      FLease.Conn.Broken := True;
      raise;
    end;
  finally
    FLease.Conn.Give(FEntry);
    FRows := nil;
    FEntry := nil;
    FLease := nil;
  end;
end;

function TDbRows.ColumnCount: Integer;
begin
  Result := Length(FNames);
end;

function TDbRows.ColumnName(Index: Integer): string;
begin
  if (Index < 0) or (Index >= Length(FNames)) then
    raise EDbError.Create('column index ' + IntToStr(Index) + ' is out of range (the rows have ' +
      DbCount(Length(FNames), 'column') + ')');
  Result := FNames[Index];
end;

function TDbRows.ColumnIndex(const Name: string): Integer;
var
  I: Integer;
begin
  for I := 0 to High(FNames) do
    if SameText(FNames[I], Name) then
      Exit(I);
  Result := -1;
end;

function TDbRows.Where(Index: Integer): string;
begin
  Result := 'column ''' + FNames[Index] + '''';
end;

function TDbRows.CurrentValue(Index: Integer): TDbValue;
begin
  ColumnName(Index);
  if not FOnRow then
    raise EDbError.Create('there is no current row');
  Result := FRows.Value(Index);
end;

function DbColumn(const Rows: TDbRows; const Name: string): Integer;
begin
  Result := Rows.ColumnIndex(Name);
  if Result < 0 then
    raise EDbError.Create('no column named ''' + Name + '''');
end;

function TDbRows.IsNull(Index: Integer): Boolean;
begin
  Result := CurrentValue(Index).IsNull;
end;

function TDbRows.IsNull(const Name: string): Boolean;
begin
  Result := IsNull(DbColumn(Self, Name));
end;

function TDbRows.GetValue(Index: Integer): TDbValue;
begin
  Result := CurrentValue(Index);
end;

function TDbRows.GetValue(const Name: string): TDbValue;
begin
  Result := CurrentValue(DbColumn(Self, Name));
end;

function TDbRows.GetInt64(Index: Integer): Int64;
begin
  Result := DbReadInt64(CurrentValue(Index), Where(Index));
end;

function TDbRows.GetInt64(const Name: string): Int64;
begin
  Result := GetInt64(DbColumn(Self, Name));
end;

function TDbRows.GetDouble(Index: Integer): Double;
begin
  Result := DbReadDouble(CurrentValue(Index), Where(Index));
end;

function TDbRows.GetDouble(const Name: string): Double;
begin
  Result := GetDouble(DbColumn(Self, Name));
end;

function TDbRows.GetString(Index: Integer): string;
begin
  Result := DbReadString(CurrentValue(Index), Where(Index));
end;

function TDbRows.GetString(const Name: string): string;
begin
  Result := GetString(DbColumn(Self, Name));
end;

function TDbRows.GetBytes(Index: Integer): TBytes;
begin
  Result := DbReadBytes(CurrentValue(Index), Where(Index));
end;

function TDbRows.GetBytes(const Name: string): TBytes;
begin
  Result := GetBytes(DbColumn(Self, Name));
end;

function TDbRows.GetBoolean(Index: Integer): Boolean;
begin
  Result := DbReadBoolean(CurrentValue(Index), Where(Index));
end;

function TDbRows.GetBoolean(const Name: string): Boolean;
begin
  Result := GetBoolean(DbColumn(Self, Name));
end;

function TDbRows.GetCurrency(Index: Integer): Currency;
begin
  Result := DbReadCurrency(CurrentValue(Index), Where(Index));
end;

function TDbRows.GetCurrency(const Name: string): Currency;
begin
  Result := GetCurrency(DbColumn(Self, Name));
end;

function TDbRows.GetDateTime(Index: Integer): TDateTime;
begin
  Result := DbReadDateTime(CurrentValue(Index), Where(Index));
end;

function TDbRows.GetDateTime(const Name: string): TDateTime;
begin
  Result := GetDateTime(DbColumn(Self, Name));
end;

function TDbRows.GetInstant(Index: Integer): TInstant;
begin
  Result := DbReadInstant(CurrentValue(Index), Where(Index));
end;

function TDbRows.GetInstant(const Name: string): TInstant;
begin
  Result := GetInstant(DbColumn(Self, Name));
end;

{ TDbExecutor }

// The elements of an `array of const` as values of the database.
function DbPositional(const Args: array of const): TArray<TDbValue>;
var
  I: Integer;
begin
  SetLength(Result, Length(Args));
  for I := 0 to High(Args) do
    try
      Result[I] := TDbValue.FromValue(Args[I]);
    except
      on E: EDbError do
        raise EDbError.Create('argument ' + IntToStr(I + 1) + ': ' + E.Message);
    end;
end;

// Binds the arguments to S, after checking their number against the placeholders the driver
// knows of.
procedure DbBind(const S: TDbDriverStatement; const Values: TArray<TDbValue>;
  const Named: TDbArgs);
var
  Params, Given, I: Integer;
  Verb: string;
begin
  if Named <> nil then
    Given := Named.Count
  else
    Given := Length(Values);
  Params := S.ParamCount;
  if (Params >= 0) and (Params <> Given) then
  begin
    if Given = 1 then
      Verb := ' was given'
    else
      Verb := ' were given';
    raise EDbError.Create('the statement has ' + DbCount(Params, 'placeholder') + ', but ' +
      DbCount(Given, 'argument') + Verb);
  end;
  if Named <> nil then
    for I := 0 to Named.Count - 1 do
      S.BindName(Named.Names[I], Named.Values[I])
  else
    for I := 0 to High(Values) do
      S.Bind(I + 1, Values[I]);
end;

function TDbExecutor.Run(const SQL: string; const Values: TArray<TDbValue>;
  const Named: TDbArgs): TDbExecResult;
var
  L: TDbLease;
  S: TDbCachedStatement;
begin
  L := Lease;
  S := L.Conn.Take(SQL);
  try
    DbBind(S.Statement, Values, Named);
    Result := S.Statement.Execute;
  finally
    L.Conn.Give(S);
  end;
end;

function TDbExecutor.Open(const SQL: string; const Values: TArray<TDbValue>;
  const Named: TDbArgs): TDbRows;
var
  L: TDbLease;
  S: TDbCachedStatement;
  Rows: TDbDriverRows;
  Names: TArray<string>;
  I: Integer;
begin
  L := Lease;
  S := L.Conn.Take(SQL);
  try
    DbBind(S.Statement, Values, Named);
    Rows := S.Statement.Query;
    try
      SetLength(Names, Rows.ColumnCount);
      for I := 0 to High(Names) do
        Names[I] := Rows.ColumnName(I);
    except
      try
        Rows.Close;
      except
        L.Conn.Broken := True;
      end;
      raise;
    end;
  except
    L.Conn.Give(S);
    raise;
  end;
  // From here the rows give the statement back
  Result := TDbRows.Create(L, S, Rows, Names);
end;

function TDbExecutor.Exec(const SQL: string): TDbExecResult;
begin
  Result := Run(SQL, nil, nil);
end;

function TDbExecutor.Exec(const SQL: string; const Args: array of const): TDbExecResult;
begin
  Result := Run(SQL, DbPositional(Args), nil);
end;

function TDbExecutor.Exec(const SQL: string; const Args: TDbArgs): TDbExecResult;
begin
  if Args = nil then
    raise EArgumentNilException.Create('Exec: the arguments are nil');
  Result := Run(SQL, nil, Args);
end;

function TDbExecutor.Query(const SQL: string): TDbRows;
begin
  Result := Open(SQL, nil, nil);
end;

function TDbExecutor.Query(const SQL: string; const Args: array of const): TDbRows;
begin
  Result := Open(SQL, DbPositional(Args), nil);
end;

function TDbExecutor.Query(const SQL: string; const Args: TDbArgs): TDbRows;
begin
  if Args = nil then
    raise EArgumentNilException.Create('Query: the arguments are nil');
  Result := Open(SQL, nil, Args);
end;

{ TDbTransaction }

const
  DbTxOpen = 0;
  DbTxCommitted = 1;
  DbTxRolledBack = 2;

constructor TDbTransaction.Create(const ALease: TDbLease; const Options: TDbTxOptions);
begin
  inherited Create;
  if ALease.TxOpen then
    raise EDbError.Create('the connection already has a transaction open');
  ALease.Conn.Driver.BeginTx(Options);
  ALease.TxOpen := True;
  FLease := ALease;
end;

destructor TDbTransaction.Destroy;
begin
  // Neither committed nor rolled back: rolled back without an error; a rollback that fails
  // leaves the connection out of the pool
  if (FLease <> nil) and (FState = DbTxOpen) then
  begin
    try
      FLease.Conn.Driver.Rollback;
    except
      FLease.Conn.Broken := True;
    end;
    Finish(DbTxRolledBack);
  end;
  inherited;
end;

procedure TDbTransaction.Finish(State: Integer);
begin
  FState := State;
  FLease.TxOpen := False;
  FLease := nil;
end;

function TDbTransaction.Lease: TDbLease;
begin
  case FState of
    DbTxCommitted: raise EDbError.Create('the transaction has already been committed');
    DbTxRolledBack: raise EDbError.Create('the transaction has already been rolled back');
  end;
  Result := FLease;
end;

procedure TDbTransaction.Commit;
var
  L: TDbLease;
begin
  L := Lease;
  try
    L.Conn.Driver.Commit;
  except
    // Not committed: rolled back, or the connection leaves the pool
    try
      L.Conn.Driver.Rollback;
    except
      L.Conn.Broken := True;
    end;
    Finish(DbTxRolledBack);
    raise;
  end;
  Finish(DbTxCommitted);
end;

procedure TDbTransaction.Rollback;
var
  L: TDbLease;
begin
  L := Lease;
  try
    L.Conn.Driver.Rollback;
  except
    L.Conn.Broken := True;
    Finish(DbTxRolledBack);
    raise;
  end;
  Finish(DbTxRolledBack);
end;

// Runs Proc in Tx: commits when it returns (unless it ended Tx itself), rolls back and raises
// again when it raises.
procedure DbRunInTransaction(const Tx: TDbTransaction; const Proc: TDbTxProc);
begin
  try
    Proc(Tx);
  except
    if Tx.FState = DbTxOpen then
    begin
      try
        Tx.FLease.Conn.Driver.Rollback;
      except
        Tx.FLease.Conn.Broken := True;
      end;
      Tx.Finish(DbTxRolledBack);
    end;
    raise;
  end;
  if Tx.FState = DbTxOpen then
    Tx.Commit;
end;

{ TDbConnection }

constructor TDbConnection.Create(const ALease: TDbLease);
begin
  inherited Create;
  FLease := ALease;
end;

function TDbConnection.Lease: TDbLease;
begin
  if FLease = nil then
    raise EDbError.Create('the connection is closed');
  Result := FLease;
end;

function TDbConnection.BeginTransaction: TDbTransaction;
begin
  Result := TDbTransaction.Create(Lease, Default(TDbTxOptions));
end;

function TDbConnection.BeginTransaction(const Options: TDbTxOptions): TDbTransaction;
begin
  Result := TDbTransaction.Create(Lease, Options);
end;

procedure TDbConnection.InTransaction(const Proc: TDbTxProc);
begin
  DbRunInTransaction(BeginTransaction, Proc);
end;

procedure TDbConnection.InTransaction(const Options: TDbTxOptions; const Proc: TDbTxProc);
begin
  DbRunInTransaction(BeginTransaction(Options), Proc);
end;

procedure TDbConnection.Close;
begin
  // The connection goes back once the rows and the transaction made from it are done too
  FLease := nil;
end;

{ TDatabase }

constructor TDatabase.Create(const Driver: TDbDriver; const ConnectionString: string);
begin
  inherited Create;
  FDriver := Driver;
  FPool := TDbPool.Create(Driver, ConnectionString);
end;

destructor TDatabase.Destroy;
begin
  if FPool <> nil then
    FPool.Close;
  inherited;
end;

class function TDatabase.Open(const Driver: TDbDriver; const ConnectionString: string): TDatabase;
begin
  if Driver = nil then
    raise EArgumentNilException.Create('TDatabase.Open: the driver is nil');
  Result := TDatabase.Create(Driver, ConnectionString);
end;

class function TDatabase.Open(const DriverName, ConnectionString: string): TDatabase;
var
  Driver: TDbDriver;
begin
  Driver := TDbDrivers.Find(DriverName);
  if Driver = nil then
    raise EDbError.Create('no database driver named ''' + DriverName + ''' is registered');
  Result := TDatabase.Create(Driver, ConnectionString);
end;

function TDatabase.Lease: TDbLease;
begin
  Result := FPool.Acquire;
end;

procedure TDatabase.Ping;
begin
  FPool.Acquire;
end;

function TDatabase.Connection: TDbConnection;
begin
  Result := TDbConnection.Create(FPool.Acquire);
end;

function TDatabase.BeginTransaction: TDbTransaction;
begin
  Result := TDbTransaction.Create(FPool.Acquire, Default(TDbTxOptions));
end;

function TDatabase.BeginTransaction(const Options: TDbTxOptions): TDbTransaction;
begin
  Result := TDbTransaction.Create(FPool.Acquire, Options);
end;

procedure TDatabase.InTransaction(const Proc: TDbTxProc);
begin
  DbRunInTransaction(BeginTransaction, Proc);
end;

procedure TDatabase.InTransaction(const Options: TDbTxOptions; const Proc: TDbTxProc);
begin
  DbRunInTransaction(BeginTransaction(Options), Proc);
end;

procedure TDatabase.SetPoolOptions(const Options: TDbPoolOptions);
begin
  FPool.SetOptions(Options);
end;

function TDatabase.Stats: TDbStats;
begin
  Result := FPool.Stats;
end;

procedure TDatabase.Close;
begin
  FPool.Close;
end;
