// A type nested in a container is not the container (docs/spec/stdlib/Puy.Serialization/README.md
// 8.2): `Keys` cannot be written, while the dictionary can.
program SerialCodegenNestedCollection;

uses
  System.Generics.Collections,
  Puy.Json;

type
  TCounts = TDictionary<string, Integer>;

  THolder = class
  public
    Counts: TCounts;
    Keys: TCounts.TKeyCollection;
  end;

begin
  WriteLn(TJson.Serialize<THolder>(nil));
end.
