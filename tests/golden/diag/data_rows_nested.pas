program DataRowsNested;

// E0798 (docs/spec/stdlib/Puy.Data/README.md 3.5): a row holds no nested record, so reading
// rows into a record with a record field is refused at compile time, and so is an array.
uses Puy.Data;

type
  TAddress = record
    Zip: string;
  end;

  TUser = record
    Name: string;
    Address: TAddress;
  end;

  TTagged = record
    Name: string;
    Tags: TArray<string>;
  end;

var
  Db: TDatabase;
begin
  Db.QueryAll<TUser>('select name from users');
  Db.QueryOne<TTagged>('select name from users');
end.
