program SingleCalleeSelf;

// A virtual method no class overrides checks `Self` as a call through the table does, inlined
// (`Value`) or not (`Walk`): `nil` and a freed instance (docs/design/inlining.md 3.13).

type
  TCounter = class
  private
    FValue: Integer;
  public
    function Value: Integer; virtual;
    // Does not read `Self`
    function Answer: Integer; virtual;
    function Walk(N: Integer): Integer; virtual;
  end;

function TCounter.Value: Integer;
begin
  Result := FValue;
end;

function TCounter.Answer: Integer;
begin
  Result := 42;
end;

function TCounter.Walk(N: Integer): Integer;
begin
  if N = 0 then
    Exit(0);
  Result := Walk(N - 1) + 1;
end;

procedure Try3(C: TCounter);
begin
  for var K := 1 to 3 do
    try
      case K of
        1: WriteLn(C.Value);
        2: WriteLn(C.Answer);
        3: WriteLn(C.Walk(3));
      end;
    except
      on E: Exception do
        WriteLn(K, ' ', E.ClassName, ': ', E.Message);
    end;
end;

begin
  Try3(nil);
  var C := TCounter.Create;
  Try3(C);
  C.Free;
  Try3(C);
end.
