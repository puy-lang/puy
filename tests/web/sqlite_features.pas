program SqliteFeatures;

// The browser's SQLite has the features of the native one (docs/design/data.md 6.1,
// docs/design/wasm.md 4.9): FTS3/4 and FTS5, soundex, R*Tree and JSON, foreign keys on by default,
// and not the math functions that the native build leaves out.

uses
  System.SysUtils, Puy.Data, Puy.Data.Sqlite;

procedure Show(const Db: TDatabase; const SQL: string);
begin
  try
    var Rows := Db.Query(SQL);
    Rows.Next;
    WriteLn(SQL, ' -> ', Rows.GetValue(0).ToString);
    Rows.Close;
  except
    on E: EDbError do
      WriteLn(SQL, ' -> ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  Db.Exec('create virtual table f4 using fts4(body)');
  Db.Exec('insert into f4(body) values (?), (?)', ['red apple', 'green pear']);
  Show(Db, 'select body from f4 where f4 match ''apple''');
  Db.Exec('create virtual table f5 using fts5(body)');
  Db.Exec('insert into f5(body) values (?)', ['blue plum']);
  Show(Db, 'select body from f5 where f5 match ''plum''');
  Db.Exec('create virtual table r using rtree(id, x0, x1)');
  Show(Db, 'select count(*) from r');
  Show(Db, 'select soundex(''Robert'')');
  Show(Db, 'select json_extract(''{"a": 2}'', ''$.a'')');
  Show(Db, 'pragma foreign_keys');
  Show(Db, 'select sin(0)');
  Db.Close;
end.
