program RepeatedFieldReadsNil;

// A field read again in a block is read once (design/vm.md 3.15, rule 17): the exception of a
// `nil` instance still comes from the first read, with its line, inside and outside a handler

type
  TNode = class
    Next: TNode;
    Count: Integer;
  end;

function Total(N: TNode): Integer;
begin
  Result :=
      N.Count +
      N.Next.Count +
      N.Next.Count +
      N.Count;
end;

begin
  var N := TNode.Create;
  N.Count := 2;
  N.Next := N;
  WriteLn(Total(N));
  N.Next := nil;
  try
    WriteLn(N.Count + N.Next.Count * N.Next.Count);
  except
    on E: EAccessViolation do
      WriteLn('nil');
  end;
  try
    WriteLn(Total(N));
  finally
    N.Free;
  end;
end.
