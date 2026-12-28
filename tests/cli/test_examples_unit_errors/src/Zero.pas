unit Zero;

interface

/// ```pascal
/// WriteLn(Nothing); // => 2
/// ```
function Nothing: Integer;

implementation

function Nothing: Integer;
begin
  Result := MissingZero;
end;

end.
