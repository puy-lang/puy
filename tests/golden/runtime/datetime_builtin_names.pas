program DateTimeBuiltinNames;

// TDateTime, TDate and TTime are built into the compiler as types of System
// (docs/spec/types.md 8.4): a name the program declares comes first, and the qualified names
// still name the built-in types, which keep the rules of distinct types (types.md 1.3).

type
  TDateTime = Integer;

procedure Show(const D: System.TDateTime); overload;
begin
  WriteLn('date ', D:0:2);
end;

procedure Show(const X: Double); overload;
begin
  WriteLn('double ', X:0:2);
end;

var
  A: TDateTime;
  B: System.TDateTime;
  C: System.TDate;
  T: System.TTime;
begin
  A := 7;
  WriteLn(A div 2);
  B := 1.5;
  C := B;
  T := 0.25;
  Show(B);
  WriteLn(C:0:2);
  Show(B + T);
  WriteLn(SizeOf(System.TDateTime));
end.
