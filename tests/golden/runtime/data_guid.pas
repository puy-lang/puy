// puy-test: native-only
program DataGuid;

// TGUID in Puy.Data over SQLite (docs/spec/stdlib/Puy.Data/README.md 3.3, 3.4, 3.5): an argument
// is the text of TSerialRules.GuidToString, read back by Rows.GetGUID, TDbValue.AsGUID and the
// rows read into a record (with or without braces, in either case); other values are EDbError.

uses
  System.SysUtils, Puy.Data, Puy.Data.Sqlite;

type
  TItem = record
    Id: TGUID;
    Name: string;
  end;

const
  Id: TGUID = '{0F8FAD5B-D9CB-469F-A165-70867728950E}';

begin
  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  Db.Exec('create table items (id text, name text)');
  Db.Exec('insert into items values (?, ?)', [Id, 'arg']);
  Db.Exec('insert into items values (?, ?)', [TDbValue.FromGUID(Id), 'FromGUID']);
  Db.Exec('insert into items values (''{0F8FAD5B-D9CB-469F-A165-70867728950E}'', ''braces'')');
  Db.Exec('insert into items values (''not a guid'', ''bad'')');
  Db.Exec('insert into items values (x''00'', ''blob'')');
  var Rows := Db.Query('select id, name from items');
  while Rows.Next do
  begin
    Write(Rows.GetString('name'), ': ', Rows.GetValue(0).ToString, ' -> ');
    try
      WriteLn(Rows.GetGUID(0).ToString, ' ', Rows.GetGUID('id') = Rows.GetValue(0).AsGUID);
    except
      on E: EDbError do
        WriteLn(E.Message);
    end;
  end;
  var Item := Db.QueryOne<TItem>('select id, name from items where name = ''braces''');
  WriteLn('QueryOne: ', Item.Id.ToString, ' ', Item.Name);
  try
    Db.QueryOne<TItem>('select id, name from items where name = ''bad''');
  except
    on E: EDbError do
      WriteLn('QueryOne: ', E.Message);
  end;
  WriteLn('count: ', Db.QueryValue<Int64>('select count(*) from items where id = ?', [Id]));
end.
