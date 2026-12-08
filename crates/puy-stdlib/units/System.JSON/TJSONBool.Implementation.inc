constructor TJSONBool.Create(Value: Boolean);
begin
  inherited Create;
  FBoolean := Value;
end;

function TJSONBool.GetText: string;
begin
  if FBoolean then
    Exit('true');
  Result := 'false';
end;

constructor TJSONTrue.Create;
begin
  inherited Create(True);
end;

constructor TJSONFalse.Create;
begin
  inherited Create(False);
end;
