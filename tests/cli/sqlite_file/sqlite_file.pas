program SqliteFile;

// SQLite on files of the OS (docs/spec/stdlib/Puy.Data.Sqlite/README.md): a database written,
// closed and opened again, the WAL journal, a lock that outlasts the busy timeout, read-only
// and not-created databases, a missing directory, and a file that is not a database.

uses
  System.SysUtils, System.TimeSpan, System.IOUtils, Puy.OS, Puy.Data, Puy.Data.Sqlite;

procedure Fails(const Path: string; const Options: TSqliteOptions; const SQL: string);
begin
  try
    var Db := TDatabase.Open(TSqliteDriver.Create(Options), Path);
    Db.Exec(SQL);
    WriteLn('no error');
  except
    on E: ESqliteConnectionError do
      WriteLn(E.ClassName, ' (', E.Code, '): ',
        E.Message.Replace(Path, '<path>'));
    on E: ESqliteError do
      WriteLn(E.ClassName, ' (', E.Code, '): ', E.Message);
  end;
end;

begin
  Randomize;
  var Dir := '';
  var Created := False;
  for var Attempt := 1 to 10 do
  begin
    Dir := TPath.Combine(TPath.GetTempPath, 'puy-sqlite-' + IntToStr(GetProcessId) + '-' +
      IntToStr(Random(1000000000)));
    Created := CreateDir(Dir);
    if Created then
      Break;
  end;
  Assert(Created);
  var Path := TPath.Combine(Dir, 'app.db');
  var Db: TDatabase := nil;
  var Other: TDatabase := nil;
  try
    Db := TDatabase.Open(TSqliteDriver.Create, Path);
    Db.Exec('create table t(x integer)');
    Db.Exec('insert into t values (?)', [1]);
    Db.Close;
    WriteLn('exists after close: ', TFile.Exists(Path));

    // Opened again, with the WAL journal
    var Options := TSqliteOptions.Default;
    Options.JournalMode := TSqliteJournalMode.jmWal;
    Db := TDatabase.Open(TSqliteDriver.Create(Options), Path);
    var Rows := Db.Query('pragma journal_mode');
    Rows.Next;
    WriteLn('journal: ', Rows.GetString(0));
    Rows.Close;
    Db.Exec('insert into t values (?)', [2]);
    Rows := Db.Query('select sum(x) from t');
    Rows.Next;
    WriteLn('sum: ', Rows.GetInt64(0));
    Rows.Close;

    // Another database holds the write lock longer than the busy timeout
    var Tx := Db.BeginTransaction;
    Tx.Exec('insert into t values (3)');
    Options := TSqliteOptions.Default;
    Options.BusyTimeout := TTimeSpan.FromMilliseconds(50);
    Other := TDatabase.Open(TSqliteDriver.Create(Options), Path);
    try
      Other.Exec('insert into t values (4)');
    except
      on E: EDbBusyError do
        WriteLn(E.ClassName, ' (', (E as ESqliteBusyError).Code, '): ', E.Message);
    end;
    Tx.Commit;
    Other.Exec('insert into t values (4)');
    Other.Close;
    Db.Close;

    // Read-only: reads, and refuses to write
    Options := TSqliteOptions.Default;
    Options.ReadOnly := True;
    Db := TDatabase.Open(TSqliteDriver.Create(Options), Path);
    Rows := Db.Query('select count(*) from t');
    Rows.Next;
    WriteLn('read-only count: ', Rows.GetInt64(0));
    Rows.Close;
    Fails(Path, Options, 'insert into t values (5)');
    Db.Close;

    // Not created when missing, a missing directory, a file that is not a database
    Options := TSqliteOptions.Default;
    Options.CreateIfMissing := False;
    Fails(TPath.Combine(Dir, 'missing.db'), Options, 'select 1');
    WriteLn('created: ', TFile.Exists(TPath.Combine(Dir, 'missing.db')));
    Fails(TPath.Combine(Dir, 'no/such/dir.db'), TSqliteOptions.Default, 'select 1');
    var Text := TPath.Combine(Dir, 'text.db');
    TFile.WriteAllText(Text, 'this is not a database, but a text of more than 100 bytes long, ' +
      'so that SQLite reads a header and finds it is not one of its own files.');
    Fails(Text, TSqliteOptions.Default, 'select 1');
  finally
    if Other <> nil then Other.Close;
    if Db <> nil then Db.Close;
    try
      for var F in TDirectory.GetFiles(Dir) do
        TFile.Delete(F);
      RemoveDir(Dir);
    except
      on EInOutError do
      begin
        // A later run uses a different directory name.
      end;
    end;
  end;
end.
