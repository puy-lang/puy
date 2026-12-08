program RttiEnumBaseNames;

// GetNames filters the enum names to the subrange and finds the names for a distinct
// Boolean type. Both RTTI entries point directly to the type holding the values.

uses System.Rtti;

type
  TShade = (Light, Mid, Dark);
  TGrey = TShade.Mid..TShade.Dark;
  TFlag = type Boolean;
  TFlag2 = type TFlag;
  TFlag3 = type TFlag2;

procedure ShowNames(Info: PTypeInfo);
begin
  var Ctx := TRttiContext.Create;
  var EnumType := Ctx.GetType(Info) as TRttiEnumerationType;
  WriteLn(EnumType.Name, ':');
  for var EnumName in EnumType.GetNames do
    WriteLn(EnumName);
end;

begin
  ShowNames(TypeInfo(TGrey));
  ShowNames(TypeInfo(TFlag3));
end.
