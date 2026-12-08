program MethodChainLong;

// A chain of 30 method calls, as a statement and as a value, is analyzed in time linear in its
// length: each call used to analyze its receiver several times (exponential)

type
  TCounter = class
    N: Integer;
    function Add(X: Integer): TCounter;
  end;

function TCounter.Add(X: Integer): TCounter;
begin
  N := N + X;
  Result := Self;
end;

var
  C: TCounter;
begin
  C := TCounter.Create;
  C.Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1);
  WriteLn(C.N);
  WriteLn(C.Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).Add(1).N);
  C.Free;
end.
