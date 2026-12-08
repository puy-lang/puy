program TomlShapes;

// E0798: a TOML member cannot hold a TJSONValue (TOML holds every other shape).
uses System.JSON, Puy.Toml;

type
  TWithJson = record
    Extra: TJSONValue;
  end;

begin
  TToml.Deserialize<TWithJson>('');
end.
