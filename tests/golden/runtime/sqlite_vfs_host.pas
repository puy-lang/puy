// puy-test: native-only, test-fs, clock=100
program SqliteVfsHost;

// A host's file system that is not the OS's (an embedder's, here the runner's in memory) holds
// the database file through TFileSystem.Host (the VFS puy-fs;
// docs/spec/stdlib/Puy.Data.Sqlite/README.md 1.1): written, closed and opened again, one
// connection in the pool, and the file the program sees.

uses
  System.SysUtils, System.IOUtils, Puy.Data, Puy.Data.Sqlite;

begin
  var Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');
  WriteLn('max open: ', Db.Stats.MaxOpen);
  Db.Exec('create table t(x text)');
  Db.Exec('insert into t values (?)', ['on the host']);
  Db.Close;
  WriteLn('exists: ', TFile.Exists('app.db'), ', size: ', TFile.GetSize('app.db'));

  Db := TDatabase.Open(TSqliteDriver.Create, 'app.db');
  var Rows := Db.Query('select x from t');
  Rows.Next;
  WriteLn('again: ', Rows.GetString(0));
  Rows.Close;
  Db.Close;

  Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  Db.Ping;
  WriteLn('memory: ok');
end.
