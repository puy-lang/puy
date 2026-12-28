program DumpPackedArrays;

// The `bytecode` dump of dynamic arrays held four bytes per element (bytecode.md 2.9, 3.2, 5.2):
// their type entries carry `int32` or `uint32`, and their elements are read and written with
// `BytesGet` / `BytesSet`, also through an open array parameter and in a `for..in`; an array of
// `Word` is not one.

type
  TOffset = -5..100;

function Total(const A: array of Integer): Integer;
var
  X: Integer;
begin
  Result := 0;
  for X in A do
    Result := Result + X;
end;

var
  A: array of Integer;
  B: array of Cardinal;
  C: array of Single;
  D: array of TOffset;
  E: array of Word;
begin
  SetLength(A, 3);
  A[0] := 200;
  B := [4000000000];
  B[0] := B[0] - 1;
  C := [1.5];
  C[0] := C[0] * 2;
  D := [-5];
  E := [1];
  E[0] := E[0] + 1;
  WriteLn(Total(A), ' ', B[0], ' ', C[0], ' ', D[0], ' ', E[0]);
end.
