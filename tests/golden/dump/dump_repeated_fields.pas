program DumpRepeatedFields;

// The code of a field read again in a block (design/vm.md 3.15, rule 17): one `ObjGet` while
// nothing between may write the field or destroy an instance. Its value stays in the register
// of the first read, or in one of its own when that is written before the last use (`Sum`); a
// call's argument gets a `Move`. A write of the field through any instance, a call and an
// assignment through a `var` parameter end it (`Written`, `Called`, `Through`); a write of
// another field does not (`Other`).

type
  TNode = class
    Next: TNode;
    Items: TArray<Integer>;
    Count: Integer;
    Size: Integer;
    function Square(I: Integer): Integer;
    function Sum(I, J, K: Integer): Integer;
    function Chain: Integer;
    function Written(N: TNode): Integer;
    function Other(N: TNode): Integer;
    function Called: Integer;
    function Through(var N: Integer): Integer;
  end;

function Add(A, B: Integer): Integer;
begin
  if A > 0 then
    Result := Add(A - 1, B + 1)
  else
    Result := B;
end;

function TNode.Square(I: Integer): Integer;
begin
  Result := Items[I] * Items[I];
end;

function TNode.Sum(I, J, K: Integer): Integer;
begin
  Result := Items[I] + Items[J] + Items[K];
end;

function TNode.Chain: Integer;
begin
  Result := Next.Count * Next.Count;
end;

function TNode.Written(N: TNode): Integer;
begin
  Result := Count;
  N.Count := 1;
  Result := Result + Count;
end;

function TNode.Other(N: TNode): Integer;
begin
  Result := Count;
  N.Size := 1;
  Result := Result + Count;
end;

function TNode.Called: Integer;
begin
  Result := Add(Count, Count) + Count;
end;

function TNode.Through(var N: Integer): Integer;
begin
  Result := Count;
  N := 1;
  Result := Result + Count;
end;

begin
  var N := TNode.Create;
  N.Next := N;
  N.Items := [2, 3, 4];
  N.Count := 5;
  var V := 0;
  WriteLn(N.Square(1), ' ', N.Sum(0, 1, 2), ' ', N.Chain, ' ', N.Called);
  WriteLn(N.Other(N), ' ', N.Written(N), ' ', N.Through(V), ' ', V);
  N.Free;
end.
