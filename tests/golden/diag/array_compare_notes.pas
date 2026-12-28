program ArrayCompareNotes;

// Suggest KeyEquals only for same-type equality errors, and explain Exchange at wrong arities.
type
  TFixed = array[0..1] of Integer;
  TItem = record
    N: Integer;
  end;
  TCustom = record
    N: Integer;
    class operator Equal(const A, B: TCustom): Boolean;
    function GetHashCode: Int64;
  end;

class operator TCustom.Equal(const A, B: TCustom): Boolean;
begin
  Result := A.N = B.N;
end;

function TCustom.GetHashCode: Int64;
begin
  Result := N;
end;

procedure Compare<T>(const A, B: T);
begin
  if A = B then begin end;
end;

procedure Check(const A, B: array of Integer);
begin
  if A = B then begin end;
  if A <> B then begin end;
end;

type
  TBox = record
    Value: TValue;
  end;

var
  Boxes, Others: TArray<TBox>;
  X, Y: TBox;
  A, B: TArray<Integer>;
  C, D: TFixed;
  E, F: TItem;
  G, H: TCustom;
begin
  if A = B then begin end;
  if A <> B then begin end;
  if C = D then begin end;
  if C <> D then begin end;
  if E = F then begin end;
  if E <> F then begin end;
  if A = C then begin end;
  if A < B then begin end;
  if G <> H then begin end;
  if A = [1, 2] then begin end;
  Exchange(A, B);
  Exchange(A, 0, 1, 2);
  // KeyEquals would reject both types with E0778.
  if X = Y then begin end;
  if Boxes <> Others then begin end;
end.
