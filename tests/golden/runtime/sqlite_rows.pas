// puy-test: native-only
program SqliteRows;

// The rows of a query come from the connection's thread a batch at a time
// (docs/spec/stdlib/Puy.Data.Sqlite/README.md 5): many rows, rows larger than a batch, a query
// left before its end and run again, another statement of the same connection between the rows,
// a query with no rows, and batches of other sizes set by TSqliteOptions.

uses
  System.SysUtils, Puy.Data, Puy.Data.Sqlite;

begin
  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  Db.Exec('create table n(x integer, pad text)');
  Db.Exec('with recursive c(x) as (select 1 union all select x + 1 from c where x < 1000) ' +
    'insert into n select x, null from c');

  // 1000 rows: 4 batches of 256 rows and the end
  var Rows := Db.Query('select x from n order by x');
  var Count := 0;
  var Sum: Int64 := 0;
  while Rows.Next do
  begin
    Inc(Count);
    Inc(Sum, Rows.GetInt64(0));
  end;
  WriteLn('rows: ', Count, ' sum: ', Sum, ' next after the end: ', Rows.Next);

  // Rows of 40000 bytes: a batch ends at 64KiB, a row is never split
  Db.Exec('update n set pad = printf(''%.*c'', 40000, ''a'') where x <= 5');
  Rows := Db.Query('select x, length(pad), pad from n where x <= 5 order by x');
  while Rows.Next do
    WriteLn(Rows.GetInt64(0), ' ', Rows.GetInt64(1), ' ', Length(Rows.GetString(2)));

  // A query left before its end, then the same SQL again (the cached statement is reset)
  for var Round := 1 to 2 do
  begin
    Rows := Db.Query('select x from n order by x');
    Rows.Next;
    Rows.Next;
    WriteLn('round ', Round, ': ', Rows.GetInt64(0));
    Rows.Close;
  end;

  // On a fixed connection, other statements run between the rows of a query
  var Conn := Db.Connection;
  Conn.Exec('create table copy(x integer)');
  Rows := Conn.Query('select x from n where x <= 600 order by x');
  while Rows.Next do
    Conn.Exec('insert into copy values (?)', [Rows.GetInt64(0) * 2]);
  Rows := Conn.Query('select count(*), max(x) from copy');
  Rows.Next;
  WriteLn('copied: ', Rows.GetInt64(0), ' max: ', Rows.GetInt64(1));
  Rows.Close;
  Conn.Close;

  // No rows, and the columns of a query with no rows
  Rows := Db.Query('select x as only from n where x < 0');
  WriteLn('columns: ', Rows.ColumnCount, ' ', Rows.ColumnName(0), ' next: ', Rows.Next);

  // Smaller batches by the options (and 0, the default, in a record of zeros) give the same rows
  var Options := TSqliteOptions.Default;
  Options.FetchRows := 3;
  Options.FetchBytes := 1024;
  var Zero := Default(TSqliteOptions);
  Zero.CreateIfMissing := True;
  var Sizes: TArray<TSqliteOptions> := [Options, Zero];
  for var Sized in Sizes do
  begin
    var Small := TDatabase.Open(TSqliteDriver.Create(Sized), ':memory:');
    Small.Exec('create table n(x integer, pad text)');
    Small.Exec('with recursive c(x) as (select 1 union all select x + 1 from c where x < 1000) ' +
      'insert into n select x, printf(''%.*c'', 300, ''b'') from c');
    Rows := Small.Query('select x, pad from n order by x');
    Count := 0;
    Sum := 0;
    while Rows.Next do
    begin
      Inc(Count);
      Inc(Sum, Rows.GetInt64(0) + Length(Rows.GetString(1)));
    end;
    WriteLn('batches of ', Sized.FetchRows, ' rows: ', Count, ' sum: ', Sum);
  end;

  // Rows not read to their end and not closed: dropped, they give the connection back
  Rows := Db.Query('select x from n');
  Rows.Next;
  Rows := nil;
  WriteLn('in use after dropping: ', Db.Stats.InUse);
end.
