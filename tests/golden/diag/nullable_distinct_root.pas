program NullableDistinctRoot;

// A value of the root type does not reach an `Implicit` taking a distinct type (objects.md 11.4:
// a distinct type is not one of the built-in conversions allowed before `Implicit`): E0702, as a
// `Double` variable, a real literal and an integer literal written for `Nullable` of a distinct type.
// Arithmetic on a distinct type yields the root type (types.md 1.3), so `D + 1` is one too: E0702
// for an assignment and an argument, E0724 for a conversion. Each has a note and a suggestion
// converting the value to the distinct type (`TDateTime(…)`, M5-261).

uses System.SysUtils;

type
  TUserId = type Int64;

var
  X: Double;
  D: TDateTime;
  N: Nullable<TDateTime>;
  U: Nullable<TUserId>;

procedure Take(const A: Nullable<TDateTime>);
begin
end;

begin
  X := 2.0;
  D := 0;
  N := X;
  N := 1.5;
  U := 42;
  N := D + 1;
  N := Nullable<TDateTime>(D + 1);
  Take(D - 7);
end.
