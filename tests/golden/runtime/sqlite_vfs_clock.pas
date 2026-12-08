// puy-test: native-only, test-fs, clock=1764633600000000000
program SqliteVfsClock;

// SQLite's 'now' is the time the program reads (docs/spec/stdlib/Puy.Data.Sqlite/README.md
// 1.1): the host's clock, then the virtual clock of a test once frozen, moved by Advance and
// SetNow, on a database in memory and on a file of an installed file system.

uses
  System.SysUtils, Puy.Data, Puy.Data.Sqlite, Puy.Testing;

procedure ShowNow(const Db: TDatabase; const Title: string);
begin
  var Rows := Db.Query('select strftime(''%Y-%m-%d %H:%M:%f'', ''now'')');
  Rows.Next;
  WriteLn(Title, ': ', Rows.GetString(0));
  Rows.Close;
end;

begin
  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  ShowNow(Db, 'host');
  TTestClock.Freeze(TInstant.FromUnixSeconds(946684800));
  ShowNow(Db, 'frozen');
  TTestClock.Advance(1500);
  ShowNow(Db, 'advanced');
  TTestClock.SetNow(TInstant.FromUnixSeconds(0));
  ShowNow(Db, 'set');

  TFileSystem.Install(TMemoryFileSystem.Create);
  var Files := TDatabase.Open(TSqliteDriver.Create, 'app.db');
  Files.Exec('create table log(at text default (datetime(''now'')), what text)');
  Files.Exec('insert into log(what) values (?)', ['first']);
  TTestClock.Advance(60 * 1000);
  Files.Exec('insert into log(what) values (?)', ['second']);
  var Rows := Files.Query('select at, what from log order by rowid');
  while Rows.Next do
    WriteLn(Rows.GetString(0), ' ', Rows.GetString(1));
  Rows.Close;
  Files.Close;
end.
