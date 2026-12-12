unit MyApp.Calc;

interface

function Twice(X: Integer): Integer;

implementation

function Twice(X: Integer): Integer;
begin
  Result := 2 * X;
end;

end.
