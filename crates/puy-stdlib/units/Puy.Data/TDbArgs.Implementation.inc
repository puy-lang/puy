{ TDbArgs }

function TDbArgs.Add(const Name: string; const Value: TValue): TDbArgs;
begin
  Result := Add(Name, TDbValue.FromValue(Value));
end;

function TDbArgs.Add(const Name: string; const Value: TDbValue): TDbArgs;
begin
  if Name = '' then
    raise EArgumentException.Create('TDbArgs.Add: the name is empty');
  if FCount = Length(FNames) then
  begin
    SetLength(FNames, FCount * 2 + 4);
    SetLength(FValues, FCount * 2 + 4);
  end;
  FNames[FCount] := Name;
  FValues[FCount] := Value;
  Inc(FCount);
  Result := Self;
end;

function TDbArgs.GetName(Index: Integer): string;
begin
  if (Index < 0) or (Index >= FCount) then
    raise EArgumentOutOfRangeException.Create(
      'TDbArgs.Names: index ' + IntToStr(Index) +
          ' is out of range'
    );
  Result := FNames[Index];
end;

function TDbArgs.GetValue(Index: Integer): TDbValue;
begin
  if (Index < 0) or (Index >= FCount) then
    raise EArgumentOutOfRangeException.Create(
      'TDbArgs.Values: index ' + IntToStr(Index) +
          ' is out of range'
    );
  Result := FValues[Index];
end;
