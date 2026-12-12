unit Acme.Util;

interface

function Twice(N: Integer): Integer;

implementation

uses System.SysUtils;

function Twice(N: Integer): Integer;
var
  X: Integer;
begin
  if N < 0 then
    raise Exception.Create('negative');
  Result := N * 2;
end;

end.
