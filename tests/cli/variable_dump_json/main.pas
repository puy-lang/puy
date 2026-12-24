program Main;

// The JSON form of the report has the values in `variables` (docs/spec/exceptions.md 7.3).

procedure Fail(Code: Integer);
begin
  WriteLn(1 div (Code - Code));
end;

begin
  Fail(3);
end.
