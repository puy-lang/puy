function JsonValueOrNull(const Value: TJSONValue): TJSONValue;
begin
  if Value = nil then
    Exit(TJSONNull.Create);
  Result := Value;
end;

constructor TJSONPair.Create(const Str: string; const Value: TJSONValue);
begin
  inherited Create;
  FName := Str;
  FJsonValue := JsonValueOrNull(Value);
end;

constructor TJSONPair.Create(const Str: TJSONString; const Value: TJSONValue);
begin
  inherited Create;
  Init(Str, Value);
end;

constructor TJSONPair.CreateParsed(const Name: string; const Value: TJSONValue);
begin
  inherited Create;
  FName := Name;
  FJsonValue := Value;
end;

function TJSONPair.GetJsonString: TJSONString;
begin
  if FJsonString = nil then
    FJsonString := TJSONString.Create(FName);
  Result := FJsonString;
end;

procedure TJSONPair.Init(const Str: TJSONString; const Value: TJSONValue);
begin
  if Str = nil then
    raise EArgumentException.Create('the name of a TJSONPair is nil');
  FJsonString := Str;
  FName := Str.Value;
  FJsonValue := JsonValueOrNull(Value);
end;
