// What an isolate ran is counted also when its test is cut short at the time limit
unit Spin;

interface

function Forever: Integer;

implementation

function Forever: Integer;
begin
  Result := 0;
  while Result >= 0 do
    Result := 1 - Result;
end;

end.
