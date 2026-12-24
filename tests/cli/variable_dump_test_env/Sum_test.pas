unit Sum_test;

// The report of a failed test shows the variables too (docs/spec/exceptions.md 7.3).

interface

implementation

function Sum(A, B: Integer): Integer;
begin
  Result := A - B;
end;

[Test]
procedure AddsTwo;
begin
  var Got := Sum(2, 3);
  Assert(Got = 5);
end;

end.
