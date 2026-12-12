// Not a test unit: `Acme.Kit_extra` is not under the prefix `Acme.Kit`.
unit Acme.Kit_extra;

interface

function Extra: Integer;

implementation

function Extra: Integer;
begin
  Result := 1;
end;

end.
