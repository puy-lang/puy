// puy-test: native-only, clock=0, long-host-operation=10000, merge-stderr
program SqliteCancelLongOperation;

// W0029 (docs/spec/tasks.md 5.5) for a SQLite statement that runs long: it names the start of
// the SQL, its blanks made one space and cut after 60 characters
// (docs/spec/stdlib/Puy.Data.Sqlite/README.md 5), and no value of a parameter. The runner moves
// the stopped clock on to the warning, then to the deadline.

uses
  System.SysUtils, Puy.Tasks, Puy.Data, Puy.Data.Sqlite;

begin
  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  try
    TTask.WithTimeout(20000,
      procedure
      begin
        Db.Exec(
          'with recursive c(x) as (select 1 union all select x + 1 from c)'#10 +
          '  select count(*) from c where x <> ?', ['secret']);
      end);
  except
    on E: ETimeoutError do
      WriteLn(E.ClassName);
  end;
  WriteLn('done');
end.
