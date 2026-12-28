program YamlShapes;

// E0798: a YAML member cannot hold a TJSONValue (YAML holds every other shape).
uses System.JSON, Puy.Yaml;

type
  TWithJson = record
    Extra: TJSONValue;
  end;

begin
  TYaml.Deserialize<TWithJson>('');
end.
