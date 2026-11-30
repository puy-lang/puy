unit Numbers;

interface

function IntToStr(Value: Integer): string;

implementation

function IntToStr(Value: Integer): string;
begin
  Result := 'number';
  if Value = 0 then
    Result := 'zero';
end;

end.
