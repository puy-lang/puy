program RttiSizedAliasNames;

// The type information of Int8 .. UInt32 carries the name of the type they alias
// (semantics.md 2.1, rtti.md 2.4), as for LongInt

uses System.TypInfo, System.Rtti;

var
  Ctx: TRttiContext;
begin
  Ctx := TRttiContext.Create;
  WriteLn(Ctx.GetType(TypeInfo(Int8)).Name, ' ', Ctx.GetType(TypeInfo(Int16)).Name, ' ',
    Ctx.GetType(TypeInfo(Int32)).Name);
  WriteLn(Ctx.GetType(TypeInfo(UInt8)).Name, ' ', Ctx.GetType(TypeInfo(UInt16)).Name, ' ',
    Ctx.GetType(TypeInfo(UInt32)).Name);
  WriteLn(Ctx.GetType(TypeInfo(LongInt)).Name, ' ', Ctx.GetType(TypeInfo(LongWord)).Name);
end.
