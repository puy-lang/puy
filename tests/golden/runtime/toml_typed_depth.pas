program TomlTypedDepth;

// The root table counts towards the parser limit. Typed reading must report
// the 512th nested array as a depth error even before reading any members.
uses
  System.SysUtils, Puy.Serialization, Puy.Toml;

begin
  try
    TToml.Deserialize<Integer>('a = ' + StringOfChar('[', 512) + StringOfChar(']', 512));
  except
    on E: ESerializationError do
      for var Error in E.Errors do
        WriteLn(Error.Kind = TSerialErrorKind.sekDepth, ' ', Error.ToString);
  end;
end.
