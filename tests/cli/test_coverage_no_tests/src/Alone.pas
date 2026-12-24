// A package without a test: every line counts as not run
unit Alone;

interface

function One: Integer;

implementation

function One: Integer;
begin
  Result := 1;
end;

end.
