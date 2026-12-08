program SerialGuid;

// A TGUID member written and read by both paths of the typed conversion
// (docs/spec/stdlib/Puy.Serialization/README.md 5.2, 8.1, 9): lowercase without braces when
// written, with or without braces and in either case when read, and the texts refused
// (sekInvalidValue, the member left at its default).
uses System.SysUtils, Puy.Json, Puy.Serialization;

type
  TItem = record
    Id: TGUID;
    Name: string;
  end;

  TEntity = class(TRefObject)
  public
    Id: TGUID;
    Parent: TGUID;
  end;

procedure Read(const S: string);
begin
  try
    var V := TJson.Deserialize<TItem>(S);
    WriteLn('  generated ', S, ' -> ', V.Id.ToString);
  except
    on E: ESerializationError do
      WriteLn('  generated ', S, ' -> ', E.Message);
  end;
  try
    var E := TJson.DeserializeObject(S, TEntity) as TEntity;
    WriteLn('  rtti ', S, ' -> ', E.Id.ToString);
  except
    on E: ESerializationError do
      WriteLn('  rtti ', S, ' -> ', E.Message);
  end;
end;

begin
  var Item := Default(TItem);
  Item.Id := TGUID.Create('{0F8FAD5B-D9CB-469F-A165-70867728950E}');
  Item.Name := 'a';
  WriteLn(TJson.Serialize<TItem>(Item));
  var E := TEntity.Create;
  E.Id := Item.Id;
  WriteLn(TJson.Serialize<TEntity>(E), ' ', TJson.SerializeObject(E));
  Read('{"Id": "0f8fad5b-d9cb-469f-a165-70867728950e"}');
  Read('{"Id": "{0F8FAD5B-D9CB-469F-A165-70867728950E}"}');
  Read('{"Id": "0F8FAD5B-d9cb-469f-A165-70867728950e"}');
  Read('{"Id": "0f8fad5bd9cb469fa16570867728950e"}');
  Read('{"Id": "{0f8fad5b-d9cb-469f-a165-70867728950e"}');
  Read('{"Id": ""}');
  Read('{"Id": 5}');
end.
