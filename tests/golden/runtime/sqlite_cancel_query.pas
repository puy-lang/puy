// puy-test: native-only, clock=0
program SqliteCancelQuery;

// A deadline or a cancel stops the SQLite statement that runs at once
// (docs/spec/stdlib/Puy.Data.Sqlite/README.md 5): in Exec, in Query, and in the fetch of the next
// batch of rows. The connection runs the next statement normally, and a query of the same
// connection whose rows are half read goes on. The stopped clock moves on to the deadline once
// the statement has run for a second of real time.

uses
  System.SysUtils, Puy.Tasks, Puy.Data, Puy.Data.Sqlite;

const
  // Never ends
  Endless = 'with recursive c(x) as (select 1 union all select x + 1 from c) select count(*) from c';
  // Gives one row at once, then never another
  OneThenEndless = 'with recursive c(x) as (select 1 union all select x + 1 from c) ' +
    'select x from c where x = 1 or x < 0';

function Answer(const Db: TDbExecutor): Int64;
begin
  Result := Db.QueryValue<Int64>('select 41 + 1');
end;

begin
  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');

  try
    TTask.WithTimeout(50,
      procedure
      begin
        Db.Exec(Endless);
        WriteLn('not reached');
      end);
  except
    on E: ETimeoutError do
      WriteLn('Exec: ', E.ClassName);
  end;
  WriteLn('next: ', Answer(Db));

  try
    TTask.WithTimeout(50,
      procedure
      begin
        var Rows := Db.Query(Endless);
        WriteLn('not reached');
      end);
  except
    on E: ETimeoutError do
      WriteLn('Query: ', E.ClassName);
  end;
  WriteLn('next: ', Answer(Db));

  // The first batch holds one row; the fetch of the next never ends
  var Options := TSqliteOptions.Default;
  Options.FetchRows := 1;
  var Small := TDatabase.Open(TSqliteDriver.Create(Options), ':memory:');
  try
    TTask.WithTimeout(50,
      procedure
      begin
        var Rows := Small.Query(OneThenEndless);
        Rows.Next;
        WriteLn('first row: ', Rows.GetInt64(0));
        Rows.Next;
        WriteLn('not reached');
      end);
  except
    on E: ETimeoutError do
      WriteLn('Next: ', E.ClassName);
  end;
  WriteLn('next: ', Answer(Small));

  // A cancel, from another task
  var Task := TTask.Future(
    procedure
    begin
      Db.Exec(Endless);
    end);
  Sleep(10);
  Task.Cancel;
  try
    Task.Wait;
  except
    on E: ECanceledError do
      WriteLn('canceled: ', E.ClassName);
  end;
  WriteLn('next: ', Answer(Db));

  // Only the statement given up stops: the rows half read on the same connection go on
  var Conn := Db.Connection;
  var Rows := Conn.Query(
    'with recursive c(x) as (select 1 union all select x + 1 from c where x < 1000) select x from c');
  Rows.Next;
  try
    TTask.WithTimeout(50,
      procedure
      begin
        Conn.Exec(Endless);
      end);
  except
    on E: ETimeoutError do
      WriteLn('Exec beside rows: ', E.ClassName);
  end;
  var Sum := Rows.GetInt64(0);
  while Rows.Next do
    Sum := Sum + Rows.GetInt64(0);
  WriteLn('sum of the rows: ', Sum);
  Rows.Close;
  WriteLn('next: ', Answer(Conn));
end.
