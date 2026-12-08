// puy-test: native-only, no-fs
program SqliteNoFs;

// Without the host's file system, a database file cannot be opened; an in-memory database can
// (docs/spec/stdlib/Puy.Data.Sqlite/README.md 1). URIs that SQLite opens as a file are files,
// whatever they say about memory in a way SQLite does not read.

uses
  System.SysUtils, Puy.Data, Puy.Data.Sqlite;

procedure TryOpen(const Path: string);
begin
  var Db := TDatabase.Open(TSqliteDriver.Create, Path);
  try
    Db.Ping;
    WriteLn(Path, ': in memory');
  except
    on E: ENotSupportedException do
      WriteLn(Path, ': ', E.ClassName, ': ', E.Message, ' (', E.ErrorKind, ')');
  end;
end;

begin
  TryOpen('app.db');
  TryOpen(':memory:');
  TryOpen('file::memory:');
  TryOpen('file:x.db?mode=rwc&mode=memory');
  TryOpen('file:x.db?MODE=MEMORY');
  TryOpen('file:x.db?mode=memory&mode=rwc');
  TryOpen('file:x.db#?mode=memory');
end.
