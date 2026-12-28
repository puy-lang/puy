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

constructor RangeAttribute.Create(AMin: Int64);
begin
  inherited Create;
  FIntMin := AMin;
  FIntMax := High(Int64);
end;

constructor RangeAttribute.Create(AMin, AMax: Int64);
begin
  inherited Create;
  FIntMin := AMin;
  FIntMax := AMax;
end;

constructor RangeAttribute.Create(AMin: Double);
begin
  inherited Create;
  FIsReal := True;
  FRealMin := AMin;
  FRealMax := Infinity;
end;

constructor RangeAttribute.Create(AMin, AMax: Double);
begin
  inherited Create;
  FIsReal := True;
  FRealMin := AMin;
  FRealMax := AMax;
end;
