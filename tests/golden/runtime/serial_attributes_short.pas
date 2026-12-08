program SerialAttributesShort;

// Attributes of Puy.Serialization written without the `Attribute` suffix read the part that
// declares them (collections.md 1.2): no W0025, and RTTI gives their instances. An enumerated
// type has no member stage (rtti.md 1.3), so the attribute on `TLevel` is only checked by the
// absence of W0025.

uses System.Rtti, Puy.Serialization;

type
  [SerialAsOrdinal]
  TLevel = (Small, Big);

  [DenyUnknownKeys]
  TUser = record
    [SerialName('x')] Name: string;
    [Required] Id: Int64;
    [Puy.Serialization.SerialIgnore] Cache: string;
    [SerialAsOrdinal] Level: TLevel;
  end;

begin
  var T := TRttiContext.Create.GetType(TypeInfo(TUser));
  for var A in T.GetAttributes do
    WriteLn('TUser: ', A.ClassName);
  for var F in T.GetFields do
    for var A in F.GetAttributes do
      WriteLn(F.Name, ': ', A.ClassName);
end.
