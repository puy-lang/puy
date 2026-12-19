program SqliteStorage;

// SQLite in the browser (docs/design/wasm.md 4.9, docs/spec/stdlib/Puy.Data.Sqlite/README.md
// 1.2): a database in memory always opens; a database file of a file system the program
// installed is read whole at Connect and written back at each commit, with the default ssDirect
// too (the browser has no threads for puy-fs); it is opened again from the bytes written back.
// Without an installed file system the host's has none. SQLite reads the time zone of `Intl`
// (the runner runs with TZ=Asia/Tokyo) and the random bytes of `crypto.getRandomValues`.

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

procedure TryOpen(const Options: TSqliteOptions; const Path: string);
begin
  try
    var Db := TDatabase.Open(TSqliteDriver.Create(Options), Path);
    Db.Ping;
    WriteLn(Path, ': ok');
    Db.Close;
  except
    on E: Exception do
      WriteLn(Path, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure Dump(const Db: TDatabase);
begin
  var Rows := Db.Query('select id, name from t order by id');
  while Rows.Next do
    WriteLn('  ', Rows.GetValue(0).ToString, ' ', Rows.GetValue(1).ToString);
  Rows.Close;
end;

begin
  // A database in memory needs no file system
  var Mem := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  Mem.Exec('create table t(id integer primary key, name text)');
  Mem.Exec('insert into t(name) values (?), (?)', ['alpha', 'beta']);
  WriteLn('memory: ', Scalar(Mem, 'select group_concat(name, '','') from t'));
  WriteLn('localtime: ', Scalar(Mem, 'select datetime(0, ''unixepoch'', ''localtime'')'));
  WriteLn('randomblob: ', Scalar(Mem, 'select length(randomblob(16))'));
  WriteLn('random differs: ',
      Scalar(Mem, 'select randomblob(8) <> randomblob(8)'));
  WriteLn('now is set: ', Scalar(Mem, 'select datetime(''now'') is not null'));
  Mem.Close;

  // A database file without a file system to read it from
  TryOpen(TSqliteOptions.Default, 'none.db');

  TFileSystem.Install(TMemoryFileSystem.Create('/data'));

  // The default ssDirect reads the file whole and writes it back, as ssInMemory does
  var Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');
  WriteLn('max open: ', Db.Stats.MaxOpen);
  WriteLn('journal mode: ', Scalar(Db, 'pragma journal_mode'));
  WriteLn('after open: ', Size('app.db'));
  Db.Exec('create table t(id integer primary key, name text not null)');
  Db.Exec('insert into t(name) values (?), (?)', ['alpha', 'beta']);
  WriteLn('after insert: ', Size('app.db') <> 'none');
  var Written := TFile.ReadAllBytes('app.db');
  var Tx := Db.BeginTransaction;
  Tx.Exec('insert into t(name) values (?)', ['gamma']);
  Tx.Rollback;
  var After := TFile.ReadAllBytes('app.db');
  var Same := Length(After) = Length(Written);
  for var I := 0 to High(After) do
    if Same and (After[I] <> Written[I]) then
      Same := False;
  WriteLn('after rollback: ', Same);
  Tx := Db.BeginTransaction;
  Tx.Exec('update t set name = ? where id = ?', ['ALPHA', 1]);
  Tx.Exec('insert into t(name) values (?)', ['delta']);
  Tx.Commit;
  Db.Close;
  var Header := TFile.ReadAllBytes('app.db');
  WriteLn('header: ', TEncoding.ASCII.GetString(Header, 0, 15));

  // Opened again, explicitly with ssInMemory and with the default
  var Options := TSqliteOptions.Default;
  Options.Storage := TSqliteStorage.ssInMemory;
  Db := TDatabase.Open(TSqliteDriver.Create(Options), 'app.db');
  WriteLn('ssInMemory:');
  Dump(Db);
  Db.Exec('delete from t where id = ?', [2]);
  Db.Close;
  Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');
  WriteLn('ssDirect:');
  Dump(Db);
  Db.Close;

  // What a database read whole cannot do
  Options := TSqliteOptions.Default;
  Options.JournalMode := TSqliteJournalMode.jmWal;
  TryOpen(Options, 'app.db');
  TryOpen(TSqliteOptions.Default, 'file:app.db');
end.
