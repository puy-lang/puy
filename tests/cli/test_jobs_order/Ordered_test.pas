// A slow first test and two later failures still report in table order.
unit Ordered_test;

interface

implementation

[Test]
procedure First;
var
  I, Total: Integer;
begin
  Total := 0;
  for I := 1 to 1000000 do
    Total := Total + 1;
  Assert(Total = 1000000);
  WriteLn('first');
end;

[Test]
procedure Second;
begin
  Assert(False, 'second');
end;

[Test]
procedure Third;
begin
  Assert(False, 'third');
end;

[Skip('not run')]
[Test]
procedure Skipped;
begin
end;

end.
