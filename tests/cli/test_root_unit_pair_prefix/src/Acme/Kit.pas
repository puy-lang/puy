// The root unit of `@acme/kit`: `Scale` is only in its implementation section.
unit Acme.Kit;

interface

function Twice(N: Integer): Integer;

implementation

function Scale(N, Factor: Integer): Integer;
begin
  Result := N * Factor;
end;

function Twice(N: Integer): Integer;
begin
  Result := Scale(N, 2);
end;

end.
