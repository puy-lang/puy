// No test uses it: its initialization does not run, and its lines count as not run
unit Demo.Unused;

interface

function Twice(X: Integer): Integer;

implementation

uses
  Demo.Calc;

function Twice(X: Integer): Integer;
begin
  Result := Sum(X) * Count<Integer>([1, 2]);
end;

initialization
  WriteLn('not in the tests');

end.
