program DateTimeHelperType;

// TDateTime is a distinct type of Double (docs/spec/types.md 1.3), declared in System with TDate
// and TTime: an overload tells it from Double, arithmetic gives Double, Write writes it as a
// Double, and its type information is its own.

uses
  System.SysUtils, System.Rtti;

procedure Show(const D: TDateTime); overload;
begin
  WriteLn('TDateTime ', D.ToString);
end;

procedure Show(const X: Double); overload;
begin
  WriteLn('Double ', X);
end;

var
  D: TDateTime;
begin
  D := EncodeDate(2026, 12, 2);
  Show(D);
  Show(46358.0);
  // The arithmetic gives the root type: to stay a TDateTime, use the helper's additions
  var X := D + 1;
  Show(X);
  Show(D.AddDays(1));
  var Y := D;
  Show(Y);
  // A Double is assignable to a TDateTime and back
  D := X;
  var F: Double := D;
  WriteLn(F, ' ', D);
  WriteLn(Trunc(D), ' ', D > X - 1, ' ', Format('%.1f', [D]));
  var Ctx := TRttiContext.Create;
  WriteLn(Ctx.GetType(TypeInfo(TDateTime)).Name, ' ', Ctx.GetType(TypeInfo(TDate)).Name, ' ',
    Ctx.GetType(TypeInfo(TTime)).Name, ' ', TypeInfo(TDateTime) = TypeInfo(Double), ' ',
    Ctx.GetType(TypeInfo(TDateTime)).TypeKind = TTypeKind.tkFloat);
end.
