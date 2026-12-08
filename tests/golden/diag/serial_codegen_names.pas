program SerialCodegenNames;

// E0797 for two members written with the same key (docs/spec/stdlib/Puy.Serialization/
// README.md 4.2): checked when the type is converted, in each format and naming; the key of
// [SerialSubtypes] counts.
uses Puy.Json, Puy.Serialization;

type
  TDup = record
    [SerialName('id')] A: Integer;
    id: Integer;
  end;

  TCased = record
    UserId: Integer;
    User_Id: Integer;
  end;

  [SerialSubtypes(TKind)]
  TTyped = class
  public
    [SerialName('$type')] Tag: string;
  end;

  TKind = class(TTyped)
  end;

var
  D: TDup;
  C: TCased;
begin
  WriteLn(TJson.Serialize<TDup>(D));
  WriteLn(TJson.Serialize<TCased>(C));
  WriteLn(TJson.Serialize<TTyped>(nil));
end.
