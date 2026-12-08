constructor HelpAttribute.Create(const AText: string);
begin
  inherited Create;
  FText := AText;
end;

constructor VersionAttribute.Create(const AVersion: string);
begin
  inherited Create;
  FVersion := AVersion;
end;

constructor ShortAttribute.Create(AName: Char);
begin
  inherited Create;
  FName := AName;
end;

constructor ArgNameAttribute.Create(const AName: string);
begin
  inherited Create;
  FName := AName;
end;

constructor ValueNameAttribute.Create(const AName: string);
begin
  inherited Create;
  FName := AName;
end;
