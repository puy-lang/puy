program SqliteCancelBusy;

// A deadline ends the wait for another connection's lock at once
// (docs/spec/stdlib/Puy.Data.Sqlite/README.md 5), long before the busy timeout: in a statement,
// and in a COMMIT that waits for a reader to let go, which is then not made and is rolled back.
// Runs with the real clock: only that the waits end well before the busy timeout is shown.

uses
  System.SysUtils, System.TimeSpan, System.Diagnostics, System.IOUtils, Puy.OS, Puy.Tasks,
  Puy.Data, Puy.Data.Sqlite;

function Count(const Db: TDatabase): Int64;
begin
  Result := Db.QueryValue<Int64>('select count(*) from t');
end;

procedure GiveUp(const Name: string; const Proc: TProc);
begin
  var Watch := TStopwatch.StartNew;
  try
    TTask.WithTimeout(200, Proc);
    WriteLn(Name, ': no error');
  except
    on E: ETimeoutError do
      WriteLn(Name, ': ', E.ClassName);
  end;
  WriteLn('  within 10 s: ', Watch.ElapsedMilliseconds < 10000);
end;

begin
  Randomize;
  var Dir := '';
  var Created := False;
  for var Attempt := 1 to 10 do
  begin
    Dir := TPath.Combine(TPath.GetTempPath, 'puy-sqlite-cancel-' + IntToStr(GetProcessId) + '-' +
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
    var Options := TSqliteOptions.Default;
    Options.BusyTimeout := TTimeSpan.FromSeconds(60);
    Db := TDatabase.Open(TSqliteDriver.Create(Options), Path);
    // Reads a row at a time, so that a query whose rows are not all read keeps its lock
    Options.FetchRows := 1;
    Other := TDatabase.Open(TSqliteDriver.Create(Options), Path);
    Db.Exec('create table t(x integer)');

    // A statement waits for the write lock another database holds
    var Tx := Db.BeginTransaction;
    Tx.Exec('insert into t values (1)');
    GiveUp('insert while locked',
      procedure
      begin
        Other.Exec('insert into t values (2)');
      end);
    Tx.Commit;
    Other.Exec('insert into t values (3)');
    WriteLn('rows: ', Count(Db));

    // A COMMIT waits for a reader of another database to let go of the file
    var Reader := Other.Connection;
    var Rows := Reader.Query('select x from t');
    Rows.Next;
    Tx := Db.BeginTransaction;
    Tx.Exec('insert into t values (4)');
    GiveUp('commit while read',
      procedure
      begin
        Tx.Commit;
      end);
    Rows.Close;
    Reader.Close;
    try
      Tx.Commit;
    except
      on E: EDbError do
        WriteLn(E.ClassName, ': ', E.Message);
    end;
    WriteLn('rows: ', Count(Db));
    Other.Close;
    Db.Close;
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
