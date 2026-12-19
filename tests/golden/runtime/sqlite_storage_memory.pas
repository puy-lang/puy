// puy-test: native-only, no-fs, clock=1764633600000000000
program SqliteStorageMemory;

// A database of ssInMemory (docs/spec/stdlib/Puy.Data.Sqlite/README.md 1.2) on a file system
// the program installed: read whole at Connect, written back at each commit (automatic ones and
// Commit, not a rollback nor a read), opened again with ssDirect and with ssInMemory, one
// connection in the pool, the limit of the size, and what Connect refuses.

uses
  System.SysUtils, System.IOUtils, Puy.Data, Puy.Data.Sqlite, Puy.Testing;

function Scalar(const Db: TDatabase; const SQL: string): string;
begin
  var Rows := Db.Query(SQL);
  Rows.Next;
  Result := Rows.GetValue(0).ToString;
  Rows.Close;
end;

function Size(const Path: string): string;
begin
  if TFile.Exists(Path) then
    Result := IntToStr(TFile.GetSize(Path))
  else
    Result := 'none';
end;

function InMemory: TSqliteOptions;
begin
  Result := TSqliteOptions.Default;
  Result.Storage := TSqliteStorage.ssInMemory;
end;

procedure TryOpen(const Options: TSqliteOptions; const Path: string);
begin
  try
    var Db := TDatabase.Open(TSqliteDriver.Create(Options), Path);
    Db.Ping;
    WriteLn(Path, ': ok, journal ', Scalar(Db, 'pragma journal_mode'));
  except
    on E: ESqliteError do
      WriteLn(Path, ': ', E.ClassName, ' (', E.Code, '): ', E.Message);
    on E: ESqliteConnectionError do
      WriteLn(Path, ': ', E.ClassName, ' (', E.Code, '): ', E.Message);
    on E: Exception do
      WriteLn(Path, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure Fails(const Db: TDatabase; const SQL: string);
begin
  try
    Db.Exec(SQL);
    WriteLn('no error: ', SQL);
  except
    on E: ESqliteError do
      WriteLn(E.ClassName, ' (', E.Code, '): ', E.Message);
  end;
end;

begin
  TFileSystem.Install(TMemoryFileSystem.Create('/data'));

  // Missing: a new database, whose file is made at the first commit
  var Db := TDatabase.Open(TSqliteDriver.Create(InMemory), 'app.db');
  WriteLn('max open: ', Db.Stats.MaxOpen);
  WriteLn('journal mode: ', Scalar(Db, 'pragma journal_mode'));
  WriteLn('after open: ', Size('app.db'));
  Db.Exec('create table t(id integer primary key, name text not null)');
  WriteLn('after create: ', Size('app.db'));
  Db.Exec('insert into t(name) values (?), (?)', ['alpha', 'beta']);
  var Written := Size('app.db');
  WriteLn('after insert: ', Written <> 'none');

  // A read and a rollback write nothing; the file is not touched until Commit
  WriteLn('read: ', Scalar(Db, 'select count(*) from t'));
  var Tx := Db.BeginTransaction;
  Tx.Exec('insert into t(name) values (?)', ['gamma']);
  Tx.Rollback;
  Tx := Db.BeginTransaction;
  Tx.Exec('insert into t(name) values (?)', ['delta']);
  WriteLn('before commit: ', Size('app.db') = Written);
  Tx.Commit;
  WriteLn('names: ', Scalar(Db, 'select group_concat(name, '','') from t'));
  // A query of an automatic transaction that writes commits when its rows end
  var Rows := Db.Query('insert into t(name) values (?) returning id', ['epsilon']);
  while Rows.Next do
    WriteLn('returning: ', Rows.GetInt64(0));
  Rows.Close;
  WriteLn('temporary file: ', TFile.Exists('app.db.puy-tmp'));
  Db.Close;

  // The file is a database that ssDirect reads (through the VFS puy-fs)
  Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');
  WriteLn('direct: ', Scalar(Db, 'select group_concat(name, '','') from t'));
  WriteLn('integrity: ', Scalar(Db, 'pragma integrity_check'));
  Db.Exec('insert into t(name) values (?)', ['zeta']);
  Db.Close;

  // And ssInMemory reads it again
  Db := TDatabase.Open(TSqliteDriver.Create(InMemory), 'app.db');
  WriteLn('again: ', Scalar(Db, 'select group_concat(name, '','') from t'));
  WriteLn('now: ', Scalar(Db, 'select datetime(''now'')'));
  Db.Close;

  // The limit of the size: a file bigger than it, and a database that grows past it
  var Options := InMemory;
  Options.InMemoryLimit := 64 * 1024;
  Db := TDatabase.Open(TSqliteDriver.Create(Options), 'small.db');
  Db.Exec('create table b(x blob)');
  Db.Exec('insert into b values (zeroblob(30000))');
  Fails(Db, 'insert into b values (zeroblob(40000))');
  WriteLn('rows: ', Scalar(Db, 'select count(*) from b'));
  Db.Close;
  Db := TDatabase.Open(TSqliteDriver.Create, 'small.db');
  Db.Exec('insert into b values (zeroblob(40000))');
  Db.Close;
  TryOpen(Options, 'small.db');
  TryOpen(InMemory, 'small.db');

  // Read-only, not created, not a database, a database in WAL mode
  Options := InMemory;
  Options.ReadOnly := True;
  Db := TDatabase.Open(TSqliteDriver.Create(Options), 'app.db');
  WriteLn('read-only: ', Scalar(Db, 'select count(*) from t'));
  Fails(Db, 'delete from t');
  Db.Close;
  TryOpen(Options, 'missing.db');
  Options := InMemory;
  Options.CreateIfMissing := False;
  TryOpen(Options, 'missing.db');
  WriteLn('missing: ', Size('missing.db'));
  TFile.WriteAllText('text.db', 'this is not a database, but text that is long enough');
  TryOpen(InMemory, 'text.db');
  TFile.WriteAllText('empty.db', '');
  TryOpen(InMemory, 'empty.db');
  Db := TDatabase.Open(TSqliteDriver.Create, 'wal.db');
  Db.Exec('create table w(x)');
  Db.Close;
  var Bytes := TFile.ReadAllBytes('wal.db');
  Bytes[18] := 2;
  Bytes[19] := 2;
  TFile.WriteAllBytes('wal.db', Bytes);
  TryOpen(InMemory, 'wal.db');

  // What Connect refuses, and an in-memory database, which ssInMemory leaves as it is
  Options := InMemory;
  Options.JournalMode := TSqliteJournalMode.jmWal;
  TryOpen(Options, 'app.db');
  TryOpen(Options, ':memory:');
  TryOpen(InMemory, 'file:app.db?mode=ro');
  TryOpen(InMemory, ':memory:');
  WriteLn('memory max open: ', TDatabase.Open(TSqliteDriver.Create(InMemory), ':memory:').Stats.MaxOpen);
end.
