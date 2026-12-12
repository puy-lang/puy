program Routines;

procedure Later(X: Integer); forward;
function Twice(const X: Integer): Integer; inline;
begin
  Result := X * 2
end;

procedure Outer(var N: Integer);
var
  K: Integer;
  procedure Inner;
  const
    Step = 1;
  begin
    Inc(N, Step)
  end;
  function Deeper: Integer;
    function Deepest: Integer;
    begin
      Result := 1
    end;
  begin
    Result := Deepest
  end;
begin
  Inner;
  K := Deeper
end;

procedure TFoo.Bar;
begin
end;

class procedure TFoo.Baz;
begin
end;

procedure Later(X: Integer);
begin
end;

begin
end.
