// The attributes of an enumeration type belong to the unit declaring it (rtti.md 1.3): `TColor`
// in `Colors` is declared at the same place as `TLevel` in `Levels`, which alone has
// `[SerialAsOrdinal]`, so only `TLevel` is written as its ordinal, and only its type information
// has the attribute.
program Main;

uses System.Rtti, Puy.Json, Puy.Serialization, Colors, Levels;

type
  TPair = record
    Color: TColor;
    Level: TLevel;
  end;

var
  P: TPair;
  Ctx: TRttiContext;
begin
  P.Color := TColor.Green;
  P.Level := TLevel.High;
  WriteLn(TJson.Serialize<TPair>(P));
  Ctx := TRttiContext.Create;
  WriteLn(Length(Ctx.GetType(TypeInfo(TColor)).GetAttributes), ' ',
    Length(Ctx.GetType(TypeInfo(TLevel)).GetAttributes));
end.
