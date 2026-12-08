constructor TJSONString.Create(const Value: string);
begin
  inherited Create;
  FText := Value;
end;

function TJSONString.GetText: string;
begin
  Result := FText;
end;
