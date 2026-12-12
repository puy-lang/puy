unit Shapes.Native;

// A unit of the package named like an internal unit of the standard library: only the units of
// the standard library are internal, so a program may use it.

interface

function Area(W, H: Integer): Integer;

implementation

function Area(W, H: Integer): Integer;
begin
  Result := W * H;
end;

end.
