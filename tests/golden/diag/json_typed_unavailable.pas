program JsonTypedUnavailable;

// The members of Delphi's TJson (REST.Json) that Puy.Json does not provide are E3022 with the
// entry to use instead (docs/spec/stdlib/Puy.Json/README.md 7).
uses Puy.Json;

begin
  WriteLn(TJson.ObjectToJsonString(nil));
  TJson.JsonToObject('{}');
end.
