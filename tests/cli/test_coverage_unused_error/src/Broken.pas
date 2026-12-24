// No test uses it: `puy test` does not see the error, `--coverage` does
unit Broken;

interface

implementation

procedure Work;
var
  Unused: Integer;
begin
  Missing;
end;

end.
