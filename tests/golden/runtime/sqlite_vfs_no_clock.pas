// puy-test: native-only, no-clock
program SqliteVfsNoClock;

// Without the host's clock, SQLite has no 'now' either: the date functions that need it are
// NULL (docs/spec/stdlib/Puy.Data.Sqlite/README.md 1.1); the others work.

uses
  System.SysUtils, Puy.Data, Puy.Data.Sqlite;

begin
  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  var Rows := Db.Query('select datetime(''now''), datetime(0, ''unixepoch'')');
  Rows.Next;
  WriteLn('now is null: ', Rows.IsNull(0));
  WriteLn('epoch: ', Rows.GetString(1));
  Rows.Close;
end.
