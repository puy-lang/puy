program DumpSetIn;

// The `bytecode` dump of `in` with a constant set (bytecode.md 2.12): comparisons and jumps for a
// set of few ranges, small or big, as a condition (no `Boolean` is made) and as a value; one
// `EqInt` for one element, also for an `in` after another. A set of more ranges and a set variable stay `SetIn` / `SetInBig`.

type
  TOp = (Add, Sub, Mul, Quo, Rem, Neg);
  TOps = set of TOp;

function IsBlank(C: Char): Boolean;
begin
  Result := C in [#9, #10, #13, ' '];
end;

function IsPlus(C: Char): Boolean;
begin
  Result := C in ['+'];
end;

function IsBinary(X: TOp): Boolean;
begin
  if X in [TOp.Add..TOp.Rem] then
    Exit(True);
  Result := False;
end;

function IsNothing(X: TOp): Boolean;
begin
  Result := X in [];
end;

function SkipName(const S: string; I: Integer): Integer;
begin
  while (I <= Length(S)) and (S[I] in ['A'..'Z', 'a'..'z', '0'..'9', '_']) do
    I := I + 1;
  Result := I;
end;

function IsIn(X: TOp; Ops: TOps): Boolean;
begin
  Result := X in Ops;
end;

function IsOdd(X: Integer): Boolean;
begin
  Result := X in [1, 3, 5, 7, 9, 11, 13, 15, 17];
end;

function IsTwice(X: Integer): Boolean;
begin
  Result := X in [1, 3] in [True];
end;

begin
  WriteLn(IsBlank(' '), ' ', IsPlus('-'), ' ', IsBinary(TOp.Quo), ' ', IsNothing(TOp.Add), ' ',
    SkipName('ab_1 c', 1), ' ', IsIn(TOp.Neg, [TOp.Neg]), ' ', IsOdd(9), ' ',
    IsTwice(3));
end.
