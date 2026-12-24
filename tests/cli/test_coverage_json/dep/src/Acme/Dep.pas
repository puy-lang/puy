// A dependency is not measured
unit Acme.Dep;

interface

function Double(X: Integer): Integer;

implementation

function Double(X: Integer): Integer;
begin
  Result := X * 2;
end;

end.
