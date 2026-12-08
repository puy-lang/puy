constructor TJSONNull.Create;
begin
  inherited Create;
end;

function TJSONNull.GetText: string;
begin
  Result := 'null';
end;
