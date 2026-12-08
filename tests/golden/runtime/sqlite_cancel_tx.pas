// puy-test: native-only, clock=0
program SqliteCancelTx;

// A transaction an interrupt stopped an operation of (docs/spec/stdlib/Puy.Data.Sqlite/README.md
// 5): it is rolled back, Exec, Query and Commit raise EDbError after, and Rollback and the
// rollback when the last reference goes do nothing. A BEGIN or a COMMIT given up leaves no
// transaction open, and a read-only transaction given up leaves the connection writable.

uses
  System.SysUtils, Puy.Tasks, Puy.Data, Puy.Data.Sqlite;

const
  Endless = 'with recursive c(x) as (select 1 union all select x + 1 from c) select count(*) from c';

function Count(const Db: TDatabase): Int64;
begin
  Result := Db.QueryValue<Int64>('select count(*) from t');
end;

// Runs SQL in Tx past a deadline.
procedure GiveUp(const Tx: TDbTransaction; const SQL: string);
begin
  try
    TTask.WithTimeout(50,
      procedure
      begin
        Tx.Exec(SQL);
      end);
  except
    on E: ETimeoutError do
      WriteLn('given up: ', E.ClassName);
  end;
end;

procedure Fails(const Name: string; const Proc: TProc);
begin
  try
    Proc;
    WriteLn(Name, ': no error');
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure Broken(const Db: TDatabase);
begin
  var Tx := Db.BeginTransaction;
  Tx.Exec('insert into t values (1)');
  GiveUp(Tx, Endless);
  Fails('Exec', procedure begin Tx.Exec('insert into t values (2)'); end);
  Fails('Query', procedure begin Tx.Query('select x from t'); end);
  Fails('Commit', procedure begin Tx.Commit; end);
  Fails('Commit again', procedure begin Tx.Commit; end);
end;

procedure RolledBack(const Db: TDatabase);
begin
  var Tx := Db.BeginTransaction;
  Tx.Exec('insert into t values (3)');
  GiveUp(Tx, Endless);
  Fails('Rollback', procedure begin Tx.Rollback; end);
end;

procedure Dropped(const Db: TDatabase);
begin
  var Tx := Db.BeginTransaction;
  Tx.Exec('insert into t values (4)');
  GiveUp(Tx, Endless);
end;

procedure ReadOnlyDropped(const Db: TDatabase);
begin
  var ReadOnly := Default(TDbTxOptions);
  ReadOnly.ReadOnly := True;
  var Tx := Db.BeginTransaction(ReadOnly);
  GiveUp(Tx, Endless);
end;

procedure CommitPastDeadline(const Db: TDatabase);
begin
  var Tx := Db.BeginTransaction;
  Tx.Exec('insert into t values (8)');
  Fails('Commit past the deadline',
    procedure
    begin
      TTask.WithTimeout(0,
        procedure
        begin
          Tx.Commit;
        end);
    end);
  Fails('Commit after', procedure begin Tx.Commit; end);
end;

begin
  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  Db.Exec('create table t(x integer)');

  Broken(Db);
  WriteLn('rows: ', Count(Db));
  RolledBack(Db);
  WriteLn('rows: ', Count(Db));
  Dropped(Db);
  WriteLn('dropped, rows: ', Count(Db));

  Fails('InTransaction',
    procedure
    begin
      Db.InTransaction(
        procedure(const Inner: TDbTransaction)
        begin
          Inner.Exec('insert into t values (5)');
          TTask.WithTimeout(50,
            procedure
            begin
              Inner.Exec(Endless);
            end);
        end);
    end);
  WriteLn('rows: ', Count(Db));

  // A read-only transaction: query_only ends with it
  ReadOnlyDropped(Db);
  Db.Exec('insert into t values (6)');
  WriteLn('written after a read-only transaction: ', Count(Db));

  // A BEGIN past the deadline
  Fails('BeginTransaction',
    procedure
    begin
      TTask.WithTimeout(0,
        procedure
        begin
          Db.BeginTransaction;
        end);
    end);
  Db.InTransaction(
    procedure(const Tx: TDbTransaction)
    begin
      Tx.Exec('insert into t values (7)');
    end);
  WriteLn('begun again, rows: ', Count(Db));

  // A COMMIT past the deadline is not made: the transaction is rolled back
  CommitPastDeadline(Db);
  WriteLn('rows: ', Count(Db));
end.
