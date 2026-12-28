unit Acme.Shapes;

interface

/// ```pascal
/// WriteLn(Area(2)); // => 4
/// Area(-1);         // raises: ERangeError
/// ```
///
/// ```pascal
/// WriteLn(Area(3)); // => 6
/// ```
///
/// ```pascal
/// Area('x');
/// ```
///
/// ```pascal
/// WriteLn('not chosen');
/// ```
function Area(Side: Integer): Integer;

implementation

uses
  System.SysUtils;

function Area(Side: Integer): Integer;
begin
  if Side < 0 then
    raise ERangeError.Create('negative');
  Result := Side * Side;
end;

end.
