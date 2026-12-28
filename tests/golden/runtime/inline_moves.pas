program InlineMoves;

{$Q+}{$R+}
// The variables of an inlined routine are written where they are computed (rule 4; design/vm.md
// 3.15), so a write may come before an instruction that raises. No handler of the caller sees
// it: the caller's own variables keep the values they had, and the next call starts anew. A
// variable reached another way (a `var` argument, an anonymous method) holds its old value until
// the assignment.

uses System.SysUtils;

var
  Calls: Integer;

// Calls itself, so it is not inlined
function Bump(var V: Integer; Depth: Integer): Integer;
begin
  Inc(Calls);
  if Depth > 0 then
    Exit(Bump(V, Depth - 1));
  Result := V;
  V := V + 1;
end;

function Fact(N: Integer): Integer;
begin
  if N <= 1 then
    Result := 1
  else
    Result := N * Fact(N - 1);
end;

// Overflows for a large N after some additions
function Grow(N, Step: Integer): Integer;
var
  I: Integer;
begin
  Result := 1;
  for I := 1 to N do
    Result := (Result + Step) * 3 - I;
end;

// A division that raises in the middle of the computation
function Share(N, By: Integer): Integer;
begin
  Result := 7;
  Result := (N + 100) div By + Result;
end;

// The value is made before the call and used after it
function PastCall(N: Integer): Integer;
var
  Acc: Integer;
begin
  Acc := (N * 2 + Fact(N)) * 10 + Fact(3);
  Result := Acc;
end;

// `Bump` reads and writes `Acc` through its reference in the middle of the computation
function ByRef(N: Integer): Integer;
var
  Acc: Integer;
begin
  Acc := N;
  Acc := N * 100 + Bump(Acc, 1);
  Result := Acc;
end;

// The routine writes its own parameter; the caller's variable stays
function Halve(N: Integer): Integer;
begin
  Result := 0;
  while N > 1 do
  begin
    N := (N + 1) div 2;
    Inc(Result);
  end;
end;

procedure InTry;
var
  Got, I: Integer;
begin
  Got := -1;
  for I := 0 to 3 do
    try
      Got := Grow(I * 10, 5);
      WriteLn('grow ', I, ': ', Got);
    except
      on E: EIntOverflow do
        WriteLn('overflow ', I, ', still ', Got);
    end;
  for I := 2 downto -1 do
    try
      try
        Got := Share(I, I);
      finally
        WriteLn('finally ', I, ': ', Got);
      end;
    except
      on E: EDivByZero do
        WriteLn('division by zero, still ', Got);
    end;
end;

procedure Captured;
var
  Sum: Integer;
  Show: TProc;
begin
  Sum := 5;
  Show :=
    procedure
    begin
      WriteLn('captured: ', Sum);
    end;
  try
    Sum := Share(Sum, 5) + Share(Sum, Sum - 5);
  except
    on E: EDivByZero do
      Show();
  end;
  Sum := Share(Sum, 5);
  Show();
end;

var
  K: Integer;
begin
  InTry;
  Captured;
  K := 5;
  WriteLn(PastCall(K), ' ', ByRef(K), ' ', Calls, ' ', Halve(K), ' ', K);
  WriteLn(Share(1, 0));
end.
