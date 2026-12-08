// puy-test: native-only
program SqliteTx;

// The transactions of the SQLite driver (docs/spec/stdlib/Puy.Data.Sqlite/README.md 3): Commit,
// Rollback, the rollback when the last reference goes, InTransaction ending both ways, a
// COMMIT that a deferred constraint refuses, a read-only transaction, and the isolation levels.

uses
  System.SysUtils, Puy.Data, Puy.Data.Sqlite;

function Count(const Db: TDatabase): Int64;
begin
  var Rows := Db.Query('select count(*) from t');
  Rows.Next;
  Result := Rows.GetInt64(0);
  Rows.Close;
end;

begin
  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  Db.Exec('create table t(x integer)');

  var Tx := Db.BeginTransaction;
  Tx.Exec('insert into t values (1)');
  Tx.Exec('insert into t values (2)');
  Tx.Commit;
  WriteLn('commit: ', Count(Db));

  Tx := Db.BeginTransaction;
  Tx.Exec('insert into t values (3)');
  Tx.Rollback;
  WriteLn('rollback: ', Count(Db));

  Tx := Db.BeginTransaction;
  Tx.Exec('insert into t values (4)');
  Tx := nil;
  WriteLn('dropped: ', Count(Db));

  try
    Db.InTransaction(
      procedure(const T: TDbTransaction)
      begin
        T.Exec('insert into t values (5)');
        raise Exception.Create('stop');
      end);
  except
    on E: Exception do
      WriteLn('InTransaction: ', E.Message, ' ', Count(Db));
  end;
  Db.InTransaction(
    procedure(const T: TDbTransaction)
    begin
      T.Exec('insert into t values (6)');
    end);
  WriteLn('InTransaction: ', Count(Db));

  // A deferred foreign key fails at COMMIT; the transaction is rolled back
  Db.Exec('create table parent(id integer primary key)');
  Db.Exec('create table child(p integer references parent(id) deferrable initially deferred)');
  Tx := Db.BeginTransaction;
  Tx.Exec('insert into child values (42)');
  try
    Tx.Commit;
  except
    on E: EDbConstraintError do
      WriteLn('commit: ', E.ClassName, ' ', (E as ESqliteConstraintError).ExtendedCode, ' ',
        E.Message);
  end;
  try
    Tx.Exec('insert into t values (7)');
  except
    on E: EDbError do
      WriteLn('after: ', E.Message);
  end;
  var Rows := Db.Query('select count(*) from child');
  Rows.Next;
  WriteLn('children: ', Rows.GetInt64(0));
  Rows.Close;

  // A read-only transaction reads, and refuses to write
  var Options := Default(TDbTxOptions);
  Options.ReadOnly := True;
  Tx := Db.BeginTransaction(Options);
  Rows := Tx.Query('select count(*) from t');
  Rows.Next;
  WriteLn('read-only reads: ', Rows.GetInt64(0));
  Rows.Close;
  try
    Tx.Exec('insert into t values (8)');
  except
    on E: ESqliteError do
      WriteLn('read-only writes: ', E.Code, ' ', E.Message);
  end;
  Tx.Rollback;
  Db.Exec('insert into t values (9)');
  WriteLn('after read-only: ', Count(Db));

  // SQLite has only serializable transactions
  for var Level := Low(TDbIsolationLevel) to High(TDbIsolationLevel) do
  begin
    Options := Default(TDbTxOptions);
    Options.Isolation := Level;
    try
      Tx := Db.BeginTransaction(Options);
      Tx.Commit;
      WriteLn(Ord(Level), ': ok');
    except
      on E: EDbError do
        WriteLn(Ord(Level), ': ', E.Message);
    end;
  end;

  // Each transaction mode
  for var Mode := Low(TSqliteTransactionMode) to High(TSqliteTransactionMode) do
  begin
    var SqliteOptions := TSqliteOptions.Default;
    SqliteOptions.TransactionMode := Mode;
    var Db2 := TDatabase.Open(TSqliteDriver.Create(SqliteOptions), ':memory:');
    Db2.InTransaction(
      procedure(const T: TDbTransaction)
      begin
        T.Exec('create table u(x)');
      end);
    WriteLn('mode ', Ord(Mode), ': ok');
  end;
end.
