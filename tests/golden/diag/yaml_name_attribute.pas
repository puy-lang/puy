program YamlNameAttribute;

// E0797 for [YamlName]: an empty name, a place it cannot be written on, and two members with
// the same key in YAML only.
uses Puy.Serialization, Puy.Yaml;

type
  TEmpty = record
    [YamlName('')] A: Integer;
  end;

  [YamlName('x')]
  TOnType = record
    A: Integer;
  end;

  TDup = record
    A: Integer;
    [YamlName('A')] B: Integer;
  end;

begin
  WriteLn(TYaml.Serialize<TDup>(Default(TDup)));
end.
