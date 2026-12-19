// puy-test: native-only
program SqliteOptions;

// TSqliteOptions and the exceptions of the SQLite driver
// (docs/spec/stdlib/Puy.Data.Sqlite/README.md 2, 4): the defaults, foreign keys on and off,
// the journal mode, one connection for an in-memory database and for ssInMemory, the options out
// of range, the classes and codes of the constraints, and opening by a registered name.

uses
  System.SysUtils, System.TimeSpan, Puy.Data, Puy.Data.Sqlite;

procedure Fails(const Db: TDatabase; const SQL: string);
begin
  try
    Db.Exec(SQL);
    WriteLn('no error: ', SQL);
  except
    on E: ESqliteConstraintError do
      WriteLn(E.ClassName, ' (', E.Code, ', ', E.ExtendedCode, '): ', E.Message);
    on E: ESqliteError do
      WriteLn(E.ClassName, ' (', E.Code, ', ', E.ExtendedCode, '): ', E.Message);
  end;
end;

function Text(const Db: TDatabase; const SQL: string): string;
begin
  var Rows := Db.Query(SQL);
  Rows.Next;
  Result := Rows.GetValue(0).ToString;
  Rows.Close;
end;

begin
  var Options := TSqliteOptions.Default;
  WriteLn('BusyTimeout: ', Options.BusyTimeout.TotalMilliseconds:0:0);
  WriteLn('JournalMode: ', Ord(Options.JournalMode));
  WriteLn('ForeignKeys: ', Options.ForeignKeys);
  WriteLn('ReadOnly: ', Options.ReadOnly);
  WriteLn('CreateIfMissing: ', Options.CreateIfMissing);
  WriteLn('TransactionMode: ', Ord(Options.TransactionMode));
  WriteLn('FetchRows: ', Options.FetchRows);
  WriteLn('FetchBytes: ', Options.FetchBytes);
  WriteLn('Storage: ', Ord(Options.Storage));
  WriteLn('InMemoryLimit: ', Options.InMemoryLimit);
  WriteLn('TSqliteDriver.Create: ', Ord(TSqliteDriver.Create.Options.TransactionMode));

  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  WriteLn('foreign_keys: ', Text(Db, 'pragma foreign_keys'));
  WriteLn('journal_mode: ', Text(Db, 'pragma journal_mode'));
  // The driver waits for locks with a busy handler of its own, which SQLite's busy_timeout
  // does not see (README 2; the wait itself is in tests/cli/sqlite_file and sqlite_cancel_busy)
  WriteLn('busy_timeout: ', Text(Db, 'pragma busy_timeout'));
  WriteLn('MaxOpen: ', Db.Stats.MaxOpen);

  // The constraints, each with its extended code
  Db.Exec('create table p(id integer primary key, name text not null unique, n integer check (n > 0))');
  Db.Exec('create table c(p integer references p(id))');
  Db.Exec('insert into p values (1, ''a'', 1)');
  Fails(Db, 'insert into p values (1, ''b'', 1)');
  Fails(Db, 'insert into p values (2, ''a'', 1)');
  Fails(Db, 'insert into p values (2, null, 1)');
  Fails(Db, 'insert into p values (2, ''b'', 0)');
  Fails(Db, 'insert into c values (9)');
  try
    Db.Exec('insert into c values (9)');
  except
    on E: EDbConstraintError do
      WriteLn('caught as EDbConstraintError');
  end;

  // Foreign keys off, another journal mode
  Options := TSqliteOptions.Default;
  Options.ForeignKeys := False;
  Options.JournalMode := TSqliteJournalMode.jmOff;
  Db := TDatabase.Open(TSqliteDriver.Create(Options), ':memory:');
  WriteLn('foreign_keys: ', Text(Db, 'pragma foreign_keys'));
  WriteLn('journal_mode: ', Text(Db, 'pragma journal_mode'));
  Db.Exec('create table p(id integer primary key)');
  Db.Exec('create table c(p integer references p(id))');
  Fails(Db, 'insert into c values (9)');

  // In-memory databases by URI take one connection; a file takes the pool's limit
  var Driver := TSqliteDriver.Create;
  WriteLn('file::memory: ', Driver.MaxConnections('file::memory:'));
  WriteLn('file:x?mode=memory&cache=private: ',
    Driver.MaxConnections('file:x?mode=memory&cache=private'));
  WriteLn('app.db: ', Driver.MaxConnections('app.db'));
  Options := TSqliteOptions.Default;
  Options.Storage := TSqliteStorage.ssInMemory;
  WriteLn('app.db in memory: ', TSqliteDriver.Create(Options).MaxConnections('app.db'));
  Db := TDatabase.Open(Driver, 'file:mem1?mode=memory');
  WriteLn('uri: ', Text(Db, 'select 40 + 2'));

  Options := TSqliteOptions.Default;
  Options.BusyTimeout := TTimeSpan.FromMilliseconds(-1);
  try
    TSqliteDriver.Create(Options);
  except
    on E: EArgumentOutOfRangeException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  var BadRows: TArray<Integer> := [-1, 65537];
  for var Rows in BadRows do
  begin
    Options := TSqliteOptions.Default;
    Options.FetchRows := Rows;
    try
      TSqliteDriver.Create(Options);
    except
      on E: EArgumentOutOfRangeException do
        WriteLn(E.ClassName, ': ', E.Message);
    end;
  end;
  var BadBytes: TArray<Integer> := [-1, 1023, 64 * 1024 * 1024 + 1];
  for var Bytes in BadBytes do
  begin
    Options := TSqliteOptions.Default;
    Options.FetchBytes := Bytes;
    try
      TSqliteDriver.Create(Options);
    except
      on E: EArgumentOutOfRangeException do
        WriteLn(E.ClassName, ': ', E.Message);
    end;
  end;

  var BadLimits: TArray<Integer> := [-1, 65535, 1024 * 1024 * 1024 + 1];
  for var Limit in BadLimits do
  begin
    Options := TSqliteOptions.Default;
    Options.InMemoryLimit := Limit;
    try
      TSqliteDriver.Create(Options);
    except
      on E: EArgumentOutOfRangeException do
        WriteLn(E.ClassName, ': ', E.Message);
    end;
  end;
  // The bounds and 0 (the default) are taken
  var GoodLimits: TArray<Integer> := [0, 65536, 1024 * 1024 * 1024];
  for var Limit in GoodLimits do
  begin
    Options := TSqliteOptions.Default;
    Options.InMemoryLimit := Limit;
    WriteLn('InMemoryLimit ', Limit, ': ', TSqliteDriver.Create(Options).Options.InMemoryLimit);
  end;

  TDbDrivers.Register('sqlite', TSqliteDriver.Create);
  Db := TDatabase.Open('sqlite', ':memory:');
  WriteLn('by name: ', Text(Db, 'select sqlite_version() is not null'));
end.
