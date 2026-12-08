// puy-test: native-only
program SqliteBasic;

// Puy.Data over SQLite (docs/spec/stdlib/Puy.Data.Sqlite/README.md): Exec and Query on an
// in-memory database, the values of each kind both ways (3), the placeholders by position, by
// number and by every prefix of a name, the counts of Exec, SQL with no statement or with two,
// and the quoting of identifiers.

uses
  System.SysUtils, Puy.Data, Puy.Data.Sqlite;

procedure Show(const Db: TDatabase; const SQL: string);
begin
  var Rows := Db.Query(SQL);
  var Line := '';
  for var I := 0 to Rows.ColumnCount - 1 do
  begin
    if I > 0 then
      Line := Line + ' | ';
    Line := Line + Rows.ColumnName(I);
  end;
  WriteLn(Line);
  while Rows.Next do
  begin
    Line := '';
    for var I := 0 to Rows.ColumnCount - 1 do
    begin
      if I > 0 then
        Line := Line + ' | ';
      Line := Line + Rows.GetValue(I).ToString;
    end;
    WriteLn(Line);
  end;
end;

procedure Fails(const Db: TDatabase; const SQL: string);
begin
  try
    Db.Exec(SQL);
    WriteLn('no error: ', SQL);
  except
    on E: ESqliteError do
      WriteLn(E.ClassName, ' (', E.Code, ', ', E.ExtendedCode, '): ', E.Message);
    on E: EDbError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  var R := Db.Exec('create table t(id integer primary key, i integer, f real, s text, b blob)');
  WriteLn('create: ', R.RowsAffected);

  // Each kind given by position
  R := Db.Exec('insert into t(i, f, s, b) values (?, ?, ?, ?)',
    [High(Int64), 2.5, 'héllo 日本 🙂', TDbValue.FromBlob([0, 10, 255])]);
  WriteLn('insert: ', R.RowsAffected, ' ', R.LastInsertId);
  R := Db.Exec('insert into t(i, f, s, b) values (?, ?, ?, ?)',
    [Low(Int64), -0.125, '', TDbValue.FromBlob([])]);
  WriteLn('insert: ', R.RowsAffected, ' ', R.LastInsertId);
  R := Db.Exec('insert into t(i, f, s, b) values (?, ?, ?, ?)',
    [TDbValue.Null, TDbValue.Null, TDbValue.Null, TDbValue.Null]);
  WriteLn('insert: ', R.RowsAffected, ' ', R.LastInsertId);
  // Booleans, currencies, dates and enumerations as Puy.Data maps them (Puy.Data 3.3)
  R := Db.Exec('insert into t(i, f, s, b) values (?, ?, ?, ?)',
    [True, Currency(12.5), TDbValue.FromDateTime(EncodeDate(2026, 11, 1)), 'x'#0'y']);
  WriteLn('insert: ', R.RowsAffected, ' ', R.LastInsertId);
  Show(Db, 'select id, i, f, s, case when id = 4 then hex(b) else b end as b, typeof(b) as kind ' +
    'from t order by id');

  var Rows: TDbRows;
  // TDateTime, TDate and TTime given directly are text that SQLite's date functions read
  // (Puy.Data 3.3), and they read back as TDateTime
  var When: TDateTime := EncodeDate(2026, 11, 1) + EncodeTime(12, 4, 5, 123);
  var Day: TDate := EncodeDate(2026, 11, 1);
  var Time: TTime := EncodeTime(6, 30, 0, 0);
  Rows := Db.Query('select ?, typeof(?), datetime(?, ''+1 day''), ?, ?',
    [When, When, When, Day, Time]);
  Rows.Next;
  WriteLn(Rows.GetValue(0).ToString, ' ', Rows.GetString(1), ' ', Rows.GetString(2), ' ',
    Rows.GetValue(3).ToString, ' ', Rows.GetValue(4).ToString);
  WriteLn(DateTimeToStr(Rows.GetDateTime(0)), ' ', Rows.GetDateTime(0) = When);
  Rows.Close;
  // A Double stays a real
  Rows := Db.Query('select typeof(?)', [Double(When)]);
  Rows.Next;
  WriteLn('Double: ', Rows.GetString(0));
  Rows.Close;

  // Reading them back as Pascal types
  Rows := Db.Query('select i, f, s, b from t where id = 1');
  Rows.Next;
  WriteLn(Rows.GetInt64('i'), ' ', Rows.GetDouble('f'):0:1, ' ', Rows.GetString('s'), ' ',
    Length(Rows.GetBytes('b')));
  Rows.Close;

  // Placeholders by number and by the three prefixes of a name
  Show(Db, 'select 1');
  Rows := Db.Query('select ?2, ?1', ['first', 'second']);
  Rows.Next;
  WriteLn(Rows.GetString(0), ' ', Rows.GetString(1));
  Rows.Close;
  Rows := Db.Query('select :a, @b, $c, :a',
    TDbArgs.Create.Add('a', 1).Add('b', 'two').Add('c', 3.5));
  Rows.Next;
  WriteLn(Rows.GetValue(0).ToString, ' ', Rows.GetValue(1).ToString, ' ',
    Rows.GetValue(2).ToString, ' ', Rows.GetValue(3).ToString);
  Rows.Close;

  // The counts: an update, a statement that changes nothing, a delete of nothing
  WriteLn('update: ', Db.Exec('update t set i = i where id <= 2').RowsAffected);
  WriteLn('select: ', Db.Exec('select * from t').RowsAffected);
  WriteLn('delete: ', Db.Exec('delete from t where id > 100').RowsAffected);
  WriteLn('index: ', Db.Exec('create index t_i on t(i)').RowsAffected);

  // SQL with no statement, two statements, a missing name, a wrong count, a syntax error
  WriteLn('comment: ', Db.Exec('-- nothing').RowsAffected);
  Fails(Db, 'insert into t(i) values (1); insert into t(i) values (2)');
  WriteLn('one statement and a comment: ',
    Db.Exec('insert into t(i) values (5); -- and a comment').RowsAffected);
  try
    Db.Exec('select :a', TDbArgs.Create.Add('b', 1));
  except
    on E: ESqliteError do
      WriteLn(E.ClassName, ' (', E.Code, '): ', E.Message);
  end;
  Fails(Db, 'select ?, ?');
  Fails(Db, 'selec 1');
  Fails(Db, 'select * from nowhere');

  WriteLn(Db.Driver.QuoteIdentifier('my "table"'));
  Show(Db, 'select 1 as ' + Db.Driver.QuoteIdentifier('a "b"'));
end.
