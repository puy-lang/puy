program ArrayEditMovedOperands;

// The position, count and value given to `Insert` / `Delete` of a dynamic array (types.md 8.6)
// reach the operation from wherever they are held: value parameters, local variables, the
// counter of a loop and constants inside a loop. `SetLength`, `Copy` and `+` with variables are
// here for the same reason. Each line shows the whole array after the operation.

type
  THolder = record
    F: TArray<Integer>;
  end;

procedure Show(const Name: string; const A: array of Integer);
begin
  Write(Name, ':');
  for var I := 0 to High(A) do
    Write(' ', A[I]);
  WriteLn;
end;

procedure DeleteAt(At, N: Integer);
var
  L: TArray<Integer>;
begin
  L := [10, 11, 12, 13];
  Delete(L, At, N);
  Show('delete', L);
end;

procedure InsertAt(At: Integer);
var
  L: TArray<Integer>;
begin
  L := [10, 11, 12, 13];
  Insert(99, L, At);
  Show('insert position', L);
end;

procedure InsertValue(V: Integer);
var
  L: TArray<Integer>;
begin
  L := [10, 11, 12, 13];
  Insert(V, L, 1);
  Show('insert value', L);
end;

procedure InsertArray(At: Integer);
var
  L, M: TArray<Integer>;
begin
  L := [10, 11, 12, 13];
  M := [98, 99];
  Insert(M, L, At);
  Show('insert array', L);
end;

procedure DeleteField(At, N: Integer);
var
  R: THolder;
begin
  R := Default(THolder);
  R.F := [10, 11, 12, 13];
  Delete(R.F, At, N);
  Show('delete field', R.F);
end;

procedure DeleteCounter;
var
  L: TArray<Integer>;
begin
  L := [10, 11, 12, 13];
  for var I := 1 to 1 do
    Delete(L, I, 1);
  Show('delete counter', L);
end;

procedure InsertString(At: Integer);
begin
  var S: TArray<string> := ['a', 'b', 'c'];
  var W := 'z';
  Insert(W, S, At);
  Write('insert string:');
  for var X in S do
    Write(' ', X);
  WriteLn;
end;

procedure ConstantsInLoop;
var
  L: TArray<Integer>;
begin
  for var I := 1 to 2 do
  begin
    L := [10, 11, 12, 13];
    Delete(L, 1, 1);
    Insert(99, L, 2);
    Show('constants in a loop', L);
  end;
end;

procedure OtherOperations(N, At: Integer);
var
  L, M: TArray<Integer>;
begin
  L := [10, 11, 12, 13];
  M := [20, 21];
  Show('copy', Copy(L, At, N));
  Show('concat', L + M);
  SetLength(L, N);
  Show('set length', L);
end;

begin
  DeleteAt(1, 1);
  InsertAt(1);
  InsertValue(77);
  InsertArray(1);
  DeleteField(1, 1);
  DeleteCounter;
  InsertString(1);
  ConstantsInLoop;
  OtherOperations(2, 1);
end.
