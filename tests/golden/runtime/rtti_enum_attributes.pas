program RttiEnumAttributes;

// The attributes written on an enumeration type are read from its type information, in the
// order written, as the same instances on each query; an enumeration without attributes has
// none, and a value's name still comes from the identification stage (rtti.md 1.3, 5.8).

uses System.Rtti, Puy.Serialization;

type
  TTagAttribute = class(TCustomAttribute)
    Name: string;
    constructor Create(const AName: string);
  end;

  [TTag('first')] [SerialAsOrdinal] [TTag('second')]
  TLevel = (Low, High);

  TPlain = (A, B);

  // A subrange of an enumeration with attributes has none, even with an attribute written on
  // its declaration (rtti.md 1.3)
  [TTag('sub')]
  TLowOnly = TLevel.Low..TLevel.Low;

constructor TTagAttribute.Create(const AName: string);
begin
  Name := AName;
end;

var
  Ctx: TRttiContext;
  T: TRttiType;
begin
  Ctx := TRttiContext.Create;
  T := Ctx.GetType(TypeInfo(TLevel));
  WriteLn(T.Name, ' ', Length(T.GetAttributes));
  for var X in T.GetAttributes do
    WriteLn('  ', X.ClassName);
  WriteLn(T.GetAttribute<TTagAttribute>.Name);
  WriteLn(T.HasAttribute<SerialAsOrdinalAttribute>, ' ', T.HasAttribute<SerialNamingAttribute>);
  WriteLn(T.GetAttributes[0] = T.GetAttributes[0]);
  WriteLn((T as TRttiEnumerationType).GetNames[1]);
  T := Ctx.GetType(TypeInfo(TPlain));
  WriteLn(T.Name, ' ', Length(T.GetAttributes), ' ', T.HasAttribute<TTagAttribute>);
  WriteLn(Length(Ctx.GetType(TypeInfo(Boolean)).GetAttributes));
  WriteLn(Length(Ctx.FindType('RttiEnumAttributes.TLevel').GetAttributes));
  WriteLn(Length(Ctx.GetType(TypeInfo(TLowOnly)).GetAttributes));
end.
