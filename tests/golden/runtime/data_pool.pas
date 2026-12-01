// puy-test: clock=0
program DataPool;

// The pool of Puy.Data over a fake driver (docs/spec/stdlib/Puy.Data/README.md 4): the tasks
// waiting at MaxOpen get the connections in the order they came, a wait meets the deadline of
// its scope, MaxIdle, IdleTimeout and MaxLifetime, a broken connection, the limit of the
// driver, closing the database while tasks wait, the statement cache (reused, evicted after
// 32, a second statement while rows use the first), rows given up before the end, and Stats.

uses
  System.SysUtils, System.TimeSpan, Puy.Tasks, Puy.Data;

type
  // Two rows of one column
  TFakeRows = class(TDbDriverRows)
  private
    FId: Integer;
    FIndex: Integer;
  public
    constructor Create(Id: Integer);
    function ColumnCount: Integer; override;
    function ColumnName(Index: Integer): string; override;
    function Next: Boolean; override;
    function Value(Index: Integer): TDbValue; override;
    procedure Close; override;
  end;

  TFakeConnection = class;

  TFakeStatement = class(TDbDriverStatement)
  private
    FConn: TFakeConnection;
    FSQL: string;
  public
    constructor Create(const Conn: TFakeConnection; const SQL: string);
    procedure Bind(Index: Integer; const Value: TDbValue); override;
    procedure BindName(const Name: string; const Value: TDbValue); override;
    function Execute: TDbExecResult; override;
    function Query: TDbDriverRows; override;
    procedure Reset; override;
    procedure Close; override;
  end;

  TFakeConnection = class(TDbDriverConnection)
  public
    Id: Integer;
    // Set by the statement 'break'
    Lost: Boolean;
    function Prepare(const SQL: string): TDbDriverStatement; override;
    procedure BeginTx(const Options: TDbTxOptions); override;
    procedure Commit; override;
    procedure Rollback; override;
    function IsBroken: Boolean; override;
    procedure ResetSession; override;
    procedure Close; override;
  end;

  TFakeDriver = class(TDbDriver)
  private
    FMax: Integer;
  public
    constructor Create(Max: Integer);
    function Connect(const ConnectionString: string): TDbDriverConnection; override;
    function QuoteIdentifier(const Name: string): string; override;
    function MaxConnections(const ConnectionString: string): Integer; override;
  end;

var
  Connections: Integer;
  // Whether to log the statements prepared and run
  Verbose: Boolean;

procedure Log(Id: Integer; const S: string);
begin
  WriteLn('  [conn ', Id, '] ', S);
end;

constructor TFakeRows.Create(Id: Integer);
begin
  inherited Create;
  FId := Id;
end;

function TFakeRows.ColumnCount: Integer;
begin
  Result := 1;
end;

function TFakeRows.ColumnName(Index: Integer): string;
begin
  Result := 'n';
end;

function TFakeRows.Next: Boolean;
begin
  Inc(FIndex);
  Result := FIndex <= 2;
end;

function TFakeRows.Value(Index: Integer): TDbValue;
begin
  Result := TDbValue.FromInt64(FIndex);
end;

procedure TFakeRows.Close;
begin
  Log(FId, 'close rows');
end;

constructor TFakeStatement.Create(const Conn: TFakeConnection; const SQL: string);
begin
  inherited Create;
  FConn := Conn;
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
  if Verbose then
    Log(FConn.Id, 'run ' + FSQL);
  if FSQL = 'break' then
    FConn.Lost := True;
  if FSQL = 'sleep' then
    Sleep(100);
  Result := Default(TDbExecResult);
end;

function TFakeStatement.Query: TDbDriverRows;
begin
  if Verbose then
    Log(FConn.Id, 'query ' + FSQL);
  Result := TFakeRows.Create(FConn.Id);
end;

procedure TFakeStatement.Reset;
begin
end;

procedure TFakeStatement.Close;
begin
  if Verbose then
    Log(FConn.Id, 'close statement ' + FSQL);
  if FSQL = 'unclosable' then
    raise EDbError.Create('the driver cannot close the statement');
end;

function TFakeConnection.Prepare(const SQL: string): TDbDriverStatement;
begin
  if Verbose then
    Log(Id, 'prepare ' + SQL);
  Result := TFakeStatement.Create(Self, SQL);
end;

procedure TFakeConnection.BeginTx(const Options: TDbTxOptions);
begin
end;

procedure TFakeConnection.Commit;
begin
end;

procedure TFakeConnection.Rollback;
begin
end;

function TFakeConnection.IsBroken: Boolean;
begin
  Result := Lost;
end;

procedure TFakeConnection.ResetSession;
begin
  if Verbose then
    Log(Id, 'reset session');
end;

procedure TFakeConnection.Close;
begin
  Log(Id, 'close');
end;

constructor TFakeDriver.Create(Max: Integer);
begin
  inherited Create;
  FMax := Max;
end;

function TFakeDriver.Connect(const ConnectionString: string): TDbDriverConnection;
begin
  Inc(Connections);
  Log(Connections, 'connect');
  var C := TFakeConnection.Create;
  C.Id := Connections;
  Result := C;
end;

function TFakeDriver.QuoteIdentifier(const Name: string): string;
begin
  Result := Name;
end;

function TFakeDriver.MaxConnections(const ConnectionString: string): Integer;
begin
  Result := FMax;
end;

procedure Show(E: Exception);
begin
  WriteLn('  ', E.ClassName, ': ', E.Message);
end;

procedure ShowStats(const Db: TDatabase);
begin
  var S := Db.Stats;
  WriteLn('  max ', S.MaxOpen, ', open ', S.Open, ', in use ', S.InUse, ', idle ', S.Idle,
    ', waiting ', S.Waiting, ', waits ', S.WaitCount, ' (', S.WaitDuration.TotalMilliseconds:0:0,
    ' ms), closed: max idle ', S.MaxIdleClosed, ', idle timeout ', S.IdleTimeoutClosed,
    ', lifetime ', S.LifetimeClosed, ', broken ', S.BrokenClosed);
end;

function Pool(MaxOpen, MaxIdle: Integer): TDbPoolOptions;
begin
  Result := TDbPoolOptions.Default;
  Result.MaxOpen := MaxOpen;
  Result.MaxIdle := MaxIdle;
end;

procedure Waiting;
var
  Db: TDatabase;
begin
  WriteLn('waiting at MaxOpen:');
  Db := TDatabase.Open(TFakeDriver.Create(0), 'memory');
  Db.SetPoolOptions(Pool(1, 2));
  var Held := Db.Connection;
  var Tasks: TArray<ITask> := [];
  var Names: TArray<string> := ['a', 'b', 'c'];
  for var Name in Names do
    Tasks := Tasks + [TTask.Future(
      procedure
      begin
        WriteLn('  ', Name, ' waits');
        Db.Exec('insert ' + Name);
        WriteLn('  ', Name, ' ran');
      end)];
  TTask.Yield;
  ShowStats(Db);
  // A wait meets the deadline of its scope, and leaves the queue
  try
    TTask.WithTimeout(50, procedure begin Db.Exec('late') end);
  except
    on E: ETimeoutError do Show(E);
  end;
  ShowStats(Db);
  Held := nil;
  TTask.WaitForAll(Tasks);
  ShowStats(Db);

  WriteLn('raising MaxOpen wakes the waiters:');
  Held := Db.Connection;
  var Late := TTask.Future(procedure begin Db.Exec('d'); WriteLn('  d ran') end);
  TTask.Yield;
  Db.SetPoolOptions(Pool(2, 2));
  Late.Wait;
  Held := nil;
  ShowStats(Db);

  WriteLn('closing the database while tasks wait:');
  Db.SetPoolOptions(Pool(1, 2));
  Held := Db.Connection;
  var Closed := TTask.Future(
    procedure
    begin
      try
        Db.Exec('e');
      except
        on E: EDbError do Show(E);
      end;
    end);
  TTask.Yield;
  Db.Close;
  Closed.Wait;
  Held := nil;
  ShowStats(Db);
end;

procedure Idle;
var
  Db: TDatabase;
  Options: TDbPoolOptions;
begin
  WriteLn('MaxIdle:');
  Db := TDatabase.Open(TFakeDriver.Create(0), 'memory');
  Db.SetPoolOptions(Pool(3, 1));
  var A := Db.Connection;
  var B := Db.Connection;
  var C := Db.Connection;
  ShowStats(Db);
  A := nil;
  B := nil;
  C := nil;
  ShowStats(Db);
  // MaxIdle 0: none kept
  Db.SetPoolOptions(Pool(3, 0));
  ShowStats(Db);

  WriteLn('IdleTimeout:');
  Options := Pool(3, 2);
  Options.IdleTimeout := TTimeSpan.FromSeconds(1);
  Db.SetPoolOptions(Options);
  Db.Exec('x');
  Sleep(500);
  Db.Exec('y');
  ShowStats(Db);
  Sleep(1500);
  Db.Exec('z');
  ShowStats(Db);

  WriteLn('MaxLifetime:');
  Options := Pool(3, 2);
  Options.MaxLifetime := TTimeSpan.FromSeconds(2);
  Db.SetPoolOptions(Options);
  Db.Exec('x');
  Sleep(1500);
  Db.Exec('y');
  Sleep(1000);
  Db.Exec('z');
  ShowStats(Db);

  WriteLn('options out of range:');
  try
    Db.SetPoolOptions(Pool(-1, 2));
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
end;

procedure Broken;
var
  Db: TDatabase;
begin
  WriteLn('a broken connection:');
  Db := TDatabase.Open(TFakeDriver.Create(0), 'memory');
  Db.Exec('break');
  ShowStats(Db);
  Db.Exec('next');
  ShowStats(Db);

  WriteLn('the limit of the driver:');
  Db := TDatabase.Open(TFakeDriver.Create(1), 'memory');
  ShowStats(Db);
  Db.SetPoolOptions(Pool(0, 2));
  ShowStats(Db);
  Db.Ping;
  ShowStats(Db);
end;

procedure Cache;
var
  Db: TDatabase;
begin
  WriteLn('statement cache:');
  Verbose := True;
  Db := TDatabase.Open(TFakeDriver.Create(0), 'memory');
  Db.Exec('a');
  Db.Exec('a');
  Verbose := False;
  for var I := 1 to 32 do
    Db.Exec('s' + IntToStr(I));
  Verbose := True;
  // 'a' was used longest ago: evicted by the 33rd statement, prepared again
  Db.Exec('a');

  WriteLn('rows using a statement:');
  var Conn := Db.Connection;
  var R1 := Conn.Query('q');
  R1.Next;
  // The cached 'q' is in use: another statement, closed after its use
  var R2 := Conn.Query('q');
  while R2.Next do
    WriteLn('  r2 ', R2.GetInt64('N'));
  R2 := nil;
  R1 := nil;
  Conn := nil;
  ShowStats(Db);

  WriteLn('rows given up before the end:');
  var R3 := Db.Query('q');
  R3.Next;
  ShowStats(Db);
  R3 := nil;
  ShowStats(Db);
  var R4 := Db.Query('q');
  R4.Close;
  WriteLn('  next after close: ', R4.Next);
  ShowStats(Db);

  WriteLn('a statement that cannot be closed when evicted:');
  Verbose := False;
  Db := TDatabase.Open(TFakeDriver.Create(0), 'memory');
  Db.Exec('unclosable');
  for var I := 1 to 31 do
    Db.Exec('s' + IntToStr(I));
  // Evicts 'unclosable': its Close raises, the connection is broken; the new statement runs
  Verbose := True;
  Db.Exec('t');
  Verbose := False;
  ShowStats(Db);
end;

begin
  Waiting;
  Idle;
  Broken;
  Cache;
end.
