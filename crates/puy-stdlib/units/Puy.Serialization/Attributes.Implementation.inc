constructor SerialNameAttribute.Create(const AName: string);
begin
  inherited Create;
  FName := AName;
end;

constructor JsonNameAttribute.Create(const AName: string);
begin
  inherited Create;
  FName := AName;
end;

constructor TomlNameAttribute.Create(const AName: string);
begin
  inherited Create;
  FName := AName;
end;

constructor CsvNameAttribute.Create(const AName: string);
begin
  inherited Create;
  FName := AName;
end;

constructor EnvNameAttribute.Create(const AName: string);
begin
  inherited Create;
  FName := AName;
end;

constructor XmlNameAttribute.Create(const AName: string);
begin
  inherited Create;
  FName := AName;
end;

constructor YamlNameAttribute.Create(const AName: string);
begin
  inherited Create;
  FName := AName;
end;

constructor SerialNamingAttribute.Create(ANaming: TSerialNaming);
begin
  inherited Create;
  FNaming := ANaming;
end;

constructor SerialSubtypesAttribute.Create(C1, C2, C3, C4, C5, C6, C7, C8: TClass);
begin
  inherited Create;
  var All: TArray<TClass> := [C1, C2, C3, C4, C5, C6, C7, C8];
  var Count := 0;
  SetLength(FTypes, Length(All));
  for var C in All do
    if C <> nil then
    begin
      FTypes[Count] := C;
      Inc(Count);
    end;
  SetLength(FTypes, Count);
end;

constructor SerialTypeKeyAttribute.Create(const AKey: string);
begin
  inherited Create;
  FKey := AKey;
end;

constructor SerialTypeNameAttribute.Create(const AName: string);
begin
  inherited Create;
  FName := AName;
end;
