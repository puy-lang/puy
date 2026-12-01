program DataTx;

// The transactions of Puy.Data over a fake driver (docs/spec/stdlib/Puy.Data/README.md 5):
// Commit, Rollback, the rollback when the last reference goes, a failing rollback that takes
// the connection out of the pool, InTransaction ending both ways, the calls after the end, the
// options, and a transaction on a fixed connection.

uses
  System.SysUtils, Puy.Data;

type
  TFakeRows = class(TDbDriverRows)
  public
    function ColumnCount: Integer; override;
    function ColumnName(Index: Integer): string; override;
    function Next: Boolean; override;
    function Value(Index: Integer): TDbValue; override;
    procedure Close; override;
  end;

  // Runs nothing: logs what it is asked, with the number of its connection
  TFakeStatement = class(TDbDriverStatement)
  private
    FId: Integer;
    FSQL: string;
  public
    constructor Create(Id: Integer; const SQL: string);
    procedure Bind(Index: Integer; const Value: TDbValue); override;
    procedure BindName(const Name: string; const Value: TDbValue); override;
    function Execute: TDbExecResult; override;
    function Query: TDbDriverRows; override;
    procedure Reset; override;
    procedure Close; override;
  end;

  TFakeConnection = class(TDbDriverConnection)
  private
    FId: Integer;
  public
    constructor Create(Id: Integer);
    function Prepare(const SQL: string): TDbDriverStatement; override;
    procedure BeginTx(const Options: TDbTxOptions); override;
    procedure Commit; override;
    procedure Rollback; override;
    procedure Close; override;
  end;

  TFakeDriver = class(TDbDriver)
  public
    function Connect(const ConnectionString: string): TDbDriverConnection; override;
    function QuoteIdentifier(const Name: string): string; override;
  end;

var
  Connections: Integer;
  FailCommit, FailRollback: Boolean;

procedure Log(Id: Integer; const S: string);
begin
  WriteLn('  [conn ', Id, '] ', S);
end;

function TFakeRows.ColumnCount: Integer;
begin
  Result := 0;
end;

function TFakeRows.ColumnName(Index: Integer): string;
begin
  Result := '';
end;

function TFakeRows.Next: Boolean;
begin
  Result := False;
end;

function TFakeRows.Value(Index: Integer): TDbValue;
begin
  Result := TDbValue.Null;
end;

procedure TFakeRows.Close;
begin
end;

constructor TFakeStatement.Create(Id: Integer; const SQL: string);
begin
  inherited Create;
  FId := Id;
  FSQL := SQL;
end;

procedure TFakeStatement.Bind(Index: Integer; const Value: TDbValue);
begin
end;

procedure TFakeStatement.BindName(const Name: string; const Value: TDbValue);
begin
end;

function TFakeStatement.Execute: TDbExecResult;
begin
  Log(FId, FSQL);
  Result := Default(TDbExecResult);
end;

function TFakeStatement.Query: TDbDriverRows;
begin
  Log(FId, FSQL);
  Result := TFakeRows.Create;
end;

procedure TFakeStatement.Reset;
begin
end;

procedure TFakeStatement.Close;
begin
end;

constructor TFakeConnection.Create(Id: Integer);
begin
  inherited Create;
  FId := Id;
end;

function TFakeConnection.Prepare(const SQL: string): TDbDriverStatement;
begin
  Result := TFakeStatement.Create(FId, SQL);
end;

procedure TFakeConnection.BeginTx(const Options: TDbTxOptions);
const
  Levels: array[TDbIsolationLevel] of string = ('default', 'read committed', 'repeatable read',
    'serializable');
begin
  if Options.Isolation = TDbIsolationLevel.ilRepeatableRead then
    raise EDbError.Create('the fake driver has no repeatable read');
  if Options.ReadOnly then
    Log(FId, 'begin read only, ' + Levels[Options.Isolation])
  else
    Log(FId, 'begin ' + Levels[Options.Isolation]);
end;

procedure TFakeConnection.Commit;
begin
  if FailCommit then
  begin
    Log(FId, 'commit fails');
    raise EDbConstraintError.Create('a deferred constraint failed');
  end;
  Log(FId, 'commit');
end;

procedure TFakeConnection.Rollback;
begin
  if FailRollback then
  begin
    Log(FId, 'rollback fails');
    raise EDbConnectionError.Create('the connection was lost');
  end;
  Log(FId, 'rollback');
end;

procedure TFakeConnection.Close;
begin
  Log(FId, 'close');
end;

function TFakeDriver.Connect(const ConnectionString: string): TDbDriverConnection;
begin
  Inc(Connections);
  Log(Connections, 'connect');
  Result := TFakeConnection.Create(Connections);
end;

function TFakeDriver.QuoteIdentifier(const Name: string): string;
begin
  Result := Name;
end;

procedure Show(E: Exception);
begin
  WriteLn('  ', E.ClassName, ': ', E.Message);
end;

procedure ShowStats(const Db: TDatabase);
begin
  var S := Db.Stats;
  WriteLn('  open ', S.Open, ', in use ', S.InUse, ', idle ', S.Idle, ', broken closed ',
    S.BrokenClosed);
end;

// The transaction goes when the procedure returns, neither committed nor rolled back.
procedure Forgotten(const Db: TDatabase);
begin
  var Tx := Db.BeginTransaction;
  Tx.Exec('insert 1');
end;

// The transaction goes on the path of an exception.
procedure Raising(const Db: TDatabase);
begin
  var Tx := Db.BeginTransaction;
  Tx.Exec('insert 2');
  raise EDbError.Create('something went wrong');
end;

var
  Db: TDatabase;
  Tx: TDbTransaction;
  Options: TDbTxOptions;
begin
  Db := TDatabase.Open(TFakeDriver.Create, 'memory');

  WriteLn('commit:');
  Tx := Db.BeginTransaction;
  Tx.Exec('insert a');
  // Read to the end: the rows hold the connection no more
  var Rows := Tx.Query('select a');
  WriteLn('  rows: ', Rows.Next);
  ShowStats(Db);
  Tx.Commit;
  ShowStats(Db);
  try
    Tx.Exec('insert b');
  except
    on E: EDbError do Show(E);
  end;
  try
    Tx.Commit;
  except
    on E: EDbError do Show(E);
  end;
  try
    Tx.Rollback;
  except
    on E: EDbError do Show(E);
  end;

  WriteLn('rollback:');
  Tx := Db.BeginTransaction;
  Tx.Exec('insert c');
  Tx.Rollback;
  try
    Tx.Query('select c');
  except
    on E: EDbError do Show(E);
  end;
  Tx := nil;
  ShowStats(Db);

  WriteLn('forgotten:');
  Forgotten(Db);
  ShowStats(Db);
  try
    Raising(Db);
  except
    on E: EDbError do Show(E);
  end;
  ShowStats(Db);

  WriteLn('the rollback fails when the transaction goes:');
  FailRollback := True;
  Forgotten(Db);
  FailRollback := False;
  ShowStats(Db);

  WriteLn('an explicit rollback fails:');
  Tx := Db.BeginTransaction;
  FailRollback := True;
  try
    Tx.Rollback;
  except
    on E: EDbError do Show(E);
  end;
  FailRollback := False;
  Tx := nil;
  ShowStats(Db);

  WriteLn('the commit fails:');
  Tx := Db.BeginTransaction;
  FailCommit := True;
  try
    Tx.Commit;
  except
    on E: EDbConstraintError do Show(E);
  end;
  FailCommit := False;
  try
    Tx.Exec('insert d');
  except
    on E: EDbError do Show(E);
  end;
  Tx := nil;
  ShowStats(Db);

  WriteLn('InTransaction:');
  Db.InTransaction(
    procedure(const Tx: TDbTransaction)
    begin
      Tx.Exec('insert e');
    end);
  try
    Db.InTransaction(
      procedure(const Tx: TDbTransaction)
      begin
        Tx.Exec('insert f');
        raise EDbConstraintError.Create('duplicate key');
      end);
  except
    on E: EDbConstraintError do Show(E);
  end;
  // Ended inside: not ended again
  Db.InTransaction(
    procedure(const Tx: TDbTransaction)
    begin
      Tx.Exec('insert g');
      Tx.Rollback;
    end);
  ShowStats(Db);

  WriteLn('options:');
  Options := Default(TDbTxOptions);
  Options.ReadOnly := True;
  Options.Isolation := TDbIsolationLevel.ilSerializable;
  Db.BeginTransaction(Options).Commit;
  Options.Isolation := TDbIsolationLevel.ilRepeatableRead;
  try
    Db.BeginTransaction(Options);
  except
    on E: EDbError do Show(E);
  end;
  Options := Default(TDbTxOptions);
  Options.Isolation := TDbIsolationLevel.ilReadCommitted;
  Db.InTransaction(Options,
    procedure(const Tx: TDbTransaction)
    begin
      Tx.Exec('insert h');
    end);
  ShowStats(Db);

  WriteLn('on a fixed connection:');
  var Conn := Db.Connection;
  Conn.Exec('pragma x');
  Tx := Conn.BeginTransaction;
  try
    Conn.BeginTransaction;
  except
    on E: EDbError do Show(E);
  end;
  // Runs inside the transaction: the same connection
  Conn.Exec('insert i');
  Tx.Commit;
  Conn.InTransaction(
    procedure(const Tx: TDbTransaction)
    begin
      Tx.Exec('insert j');
    end);
  Tx := Conn.BeginTransaction;
  Conn.Close;
  try
    Conn.Exec('insert k');
  except
    on E: EDbError do Show(E);
  end;
  // Still lent: the transaction uses it
  ShowStats(Db);
  Tx.Exec('insert l');
  Tx.Commit;
  ShowStats(Db);
end.
