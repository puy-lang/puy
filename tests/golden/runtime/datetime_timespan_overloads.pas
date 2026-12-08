program DateTimeTimeSpanOverloads;

// The operators of TTimeSpan with TDateTime (docs/spec/stdlib/System/TTimeSpan.md 3.2) next to
// TTimeSpan + TTimeSpan and those of TInstant: Double, integers, Currency, Single, constants,
// TDate and TTime take the TDateTime one through the rules of distinct types (docs/spec/types.md
// 1.3) and none is ambiguous. The result is a TDateTime (an overload tells it from Double), while
// D2 - D1 stays a Double. No `uses`: the operators are System's.

procedure Show(const D: TDateTime); overload;
begin
  WriteLn('TDateTime ', D);
end;

procedure Show(const X: Double); overload;
begin
  WriteLn('Double ', X);
end;

var
  D: TDateTime;
  Dt: TDate;
  Tm: TTime;
  S: TTimeSpan;
  I: TInstant;
  N: Integer;
  X: Double;
  C: Currency;
  Sg: Single;
begin
  S := TTimeSpan.FromHours(6);
  D := 1;
  Dt := 2;
  Tm := 0.5;
  N := 3;
  X := 4.5;
  C := 5;
  Sg := 6;
  Show(D + S);
  Show(S + D);
  Show(D - S);
  Show(Dt + S);
  Show(Tm - S);
  Show(X + S);
  Show(N + S);
  Show(C + S);
  Show(Sg - S);
  Show(7 + S);
  Show(S + 7.5);
  var Z := D + S;
  Show(Z);
  Show(D - D);
  Show(D + 1);
  WriteLn((S + S).ToString, ' ', (S - S).ToString);
  I := TInstant.FromUnixSeconds(0);
  WriteLn((I + S).ToString, ' ', (S + I).ToString, ' ', (I - S).ToString);
  WriteLn(TTimeSpan.Between(D, D + S).ToString);
end.
