unit Shapes.Area;
interface
uses
  System.SysUtils;
type
  TArea = Double;
function Square(X: TArea): TArea; overload;
procedure Reset;

implementation
uses
  System.Math;
var
  Count: Integer;
function Square(X: TArea): TArea;
begin
  Result := X * X
end;
procedure Reset;
begin
  Count := 0
end;
initialization
  Reset;
finalization
  // nothing to release
end.
