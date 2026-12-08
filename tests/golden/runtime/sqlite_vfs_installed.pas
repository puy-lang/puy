// puy-test: native-only, no-fs, clock=1764633600000000000
program SqliteVfsInstalled;

// A database file on a file system the program installed goes through it (the VFS puy-fs;
// docs/spec/stdlib/Puy.Data.Sqlite/README.md 1.1), even on a host without a file system:
// written, closed and opened again, a rollback, a transaction, a database bigger than the cache,
// one connection in the pool, the journal mode WAL refused, the URI parameter vfs refused, and
// the file system uninstalled.

uses
  System.SysUtils, System.IOUtils, Puy.Data, Puy.Data.Sqlite, Puy.Testing;

function Scalar(const Db: TDatabase; const SQL: string): string;
begin
  var Rows := Db.Query(SQL);
  Rows.Next;
  Result := Rows.GetString(0);
  Rows.Close;
end;

procedure TryOpen(const Options: TSqliteOptions; const Path: string);
begin
  try
    var Db := TDatabase.Open(TSqliteDriver.Create(Options), Path);
    Db.Ping;
    WriteLn(Path, ': ok');
  except
    on E: Exception do
      WriteLn(Path, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  TFileSystem.Install(TMemoryFileSystem.Create('/data'));
  var Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');
  WriteLn('max open: ', Db.Stats.MaxOpen);
  Db.Exec('create table t(id integer primary key, name text not null)');
  Db.Exec('insert into t(name) values (?), (?)', ['alpha', 'beta']);

  var Tx := Db.BeginTransaction;
  Tx.Exec('insert into t(name) values (?)', ['gamma']);
  Tx.Rollback;
  Db.InTransaction(
    procedure(const T: TDbTransaction)
    begin
      T.Exec('insert into t(name) values (?)', ['delta']);
    end);
  WriteLn('names: ', Scalar(Db, 'select group_concat(name, '','') from t'));
  Db.Close;
  WriteLn('exists: ', TFile.Exists('/data/app.db'), ', journal: ',
    TFile.Exists('/data/app.db-journal'), ', size: ', TFile.GetSize('app.db'));

  // Opened again: the rows are in the file; then many pages, past a small cache
  Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');
  WriteLn('again: ', Scalar(Db, 'select group_concat(name, '','') from t'));
  Db.Exec('pragma cache_size = 2');
  Db.Exec('create table big(x blob)');
  Db.InTransaction(
    procedure(const T: TDbTransaction)
    begin
      for var I := 1 to 50 do
        T.Exec('insert into big values (zeroblob(3000))');
    end);
  WriteLn('big: ', Scalar(Db, 'select count(*) || '' '' || sum(length(x)) from big'));
  WriteLn('integrity: ', Scalar(Db, 'pragma integrity_check'));
  WriteLn('journal mode: ', Scalar(Db, 'pragma journal_mode'), ', locking: ',
    Scalar(Db, 'pragma locking_mode'));
  Db.Close;
  WriteLn('pages: ', TFile.GetSize('app.db') div 4096 > 40);

  var Options := TSqliteOptions.Default;
  Options.JournalMode := TSqliteJournalMode.jmWal;
  TryOpen(Options, 'app.db');
  TryOpen(Options, ':memory:');
  TryOpen(TSqliteOptions.Default, 'file:app.db?vfs=unix');
  TryOpen(TSqliteOptions.Default, 'file:app.db?v%66s=unix');
  TryOpen(TSqliteOptions.Default, 'file:other.db?mode=rwc');
  WriteLn('other: ', TFile.Exists('other.db'));

  // Read-only and not created: the file system answers
  Options := TSqliteOptions.Default;
  Options.CreateIfMissing := False;
  TryOpen(Options, 'missing.db');
  Options := TSqliteOptions.Default;
  Options.ReadOnly := True;
  Db := TDatabase.Open(TSqliteDriver.Create(Options), 'app.db');
  WriteLn('read-only: ', Scalar(Db, 'select cast(count(*) as text) from t'));
  try
    Db.Exec('delete from t');
  except
    on E: ESqliteError do
      WriteLn(E.ClassName, ' (', E.Code, '): ', E.Message);
  end;
  Db.Close;

  TFileSystem.Uninstall;
  TryOpen(TSqliteOptions.Default, 'app.db');
end.
