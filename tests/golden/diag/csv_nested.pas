program CsvNested;

// E0798 (docs/spec/stdlib/Puy.Csv/README.md 4.1): a CSV row holds no nested record and no
// array, so reading rows into a record with a record field, and writing rows of a record
// with an array field, are refused at compile time.
uses Puy.Csv;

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

begin
  TCsv.ReadAll<TUser>('Name'#10'a');
  TCsv.WriteAll<TTagged>([]);
end.
