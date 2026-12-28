program LendArrayAppend;

// While an element of A is lent to a `var` parameter, A := A + X and Insert at the end touch it
// only when they move the elements (types.md chapter 3): not when A has one reference and grows in
// place, as SetLength does. The value goes back to the element of the array A holds then.

type
  TItem = record
    X, Y: Integer;
  end;

var
  A, B: array of Integer;
  Items: array of TItem;

function One: Integer;
begin
  Result := 1;
end;

procedure InPlace(var X: Integer);
begin
  A := A + [4];
  A := A + [One, 5];
  Insert(6, A, Length(A));
  X := 7;
end;

procedure Shared(var X: Integer);
begin
  B := A;
  try
    A := A + [8];
    WriteLn('not reached');
  except
    on E: EAliasError do
      WriteLn('append: ', E.Message);
  end;
  try
    Insert(8, A, Length(A));
    WriteLn('not reached');
  except
    on E: EAliasError do
      WriteLn('insert: ', E.Message);
  end;
  B := nil;
  X := X + 1;
end;

procedure Itself(var X: Integer);
begin
  try
    A := A + A;
    WriteLn('not reached');
  except
    on E: EAliasError do
      WriteLn('itself: ', E.Message);
  end;
  X := X + 1;
end;

procedure Field(var X: Integer);
begin
  Items := Items + [Default(TItem)];
  X := 3;
end;

procedure Print;
begin
  for var V in A do
    Write(V, ' ');
  WriteLn;
end;

begin
  A := [1, 2, 3];
  InPlace(A[1]);
  Print;
  Shared(A[1]);
  Print;
  Itself(A[1]);
  Print;
  SetLength(Items, 1);
  Field(Items[0].Y);
  WriteLn(Length(Items), ' ', Items[0].Y);
end.
