program JsonTypedUnits;

// The Delphi units of the typed conversion and of the database access are E3023 instead of
// E2500 (docs/spec/stdlib/Puy.Json/README.md 6): the note says where they are, and the fix
// rewrites `uses` without naming a unit twice.

uses
  REST.Json, REST.Json.Types, System.JSON.Serializers, Data.DB;

type
  TUser = record
    Name: string;
  end;

var
  U: TUser;

begin
  WriteLn(TJson.Serialize<TUser>(U));
end.
