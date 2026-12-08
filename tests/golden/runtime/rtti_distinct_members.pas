program RttiDistinctMembers;

// A field, property or array element of a distinct type held as its root (TDateTime, a distinct
// Double or string) keeps the distinct type in the type information (docs/spec/rtti.md 2.2):
// FieldType names it and GetValue gives a TValue of it; SetValue takes a value of that type.
uses System.SysUtils, System.Rtti;

type
  TTemperature = type Double;
  TCode = type string;

  TReading = class
  public
    When: TDateTime;
    Day: TDate;
    Temp: TTemperature;
    Code: TCode;
    Times: TArray<TDateTime>;
    Plain: Double;
    function GetCode: TCode;
    property CodeProp: TCode read GetCode;
  end;

function TReading.GetCode: TCode;
begin
  Result := Code;
end;

begin
  var Context := TRttiContext.Create;
  var T := Context.GetType(TReading);
  for var F in T.GetFields do
    WriteLn(F.Name, ': ', F.FieldType.QualifiedName);
  for var P in T.GetProperties do
    WriteLn(P.Name, ': ', P.PropertyType.QualifiedName);
  var R := TReading.Create;
  R.When := 1.5;
  R.Times := [2.5];
  var V := T.GetField('When').GetValue(R);
  WriteLn(V.TypeInfo = TypeInfo(TDateTime), ' ', V.AsExtended);
  var A := T.GetField('Times').GetValue(R);
  WriteLn(A.GetArrayElement(0).TypeInfo = TypeInfo(TDateTime));
  T.GetField('When').SetValue(R, TValue.From<TDateTime>(3));
  WriteLn(R.When);
  try
    T.GetField('When').SetValue(R, TValue.From<Double>(4));
  except
    on E: EInvalidCast do WriteLn(E.Message);
  end;
  R.Free;
end.
