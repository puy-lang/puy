unit One;

interface

/// ```pascal
/// WriteLn(First); // => 1
/// ```
function First: Integer;

/// Never called.
function Other: Integer;

implementation

function First: Integer;
begin
  Result := 1;
end;

function Other: Integer;
begin
  Result := 2;
end;

end.
