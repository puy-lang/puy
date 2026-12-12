const
  JsonLinearLookupLimit = 8;

procedure CheckJsonIndex(const Kind: string; Index, Count: Integer);
begin
  if (Index < 0) or (Index >= Count) then
    raise ERangeError.Create(
      Kind + ' index ' + IntToStr(Index) +
          ' is out of range 0..' + IntToStr(Count - 1)
    );
end;

constructor TJSONObject.Create;
begin
  inherited Create;
end;

constructor TJSONObject.Create(const Pair: TJSONPair);
begin
  inherited Create;
  AddPair(Pair);
end;

destructor TJSONObject.Destroy;
begin
  FIndex.Free;
  inherited Destroy;
end;

procedure TJSONObject.Append(const Pair: TJSONPair);
begin
  if FCount = Length(FPairs) then
    SetLength(FPairs, FCount * 2 + 4);
  FPairs[FCount] := Pair;
  Inc(FCount);
end;

function TJSONObject.IndexOf(const Name: string): Integer;
begin
  if FIndexValid then
  begin
    if FIndex.TryGetValue(Name, Result) then
      Exit;
  end
  else
    for var I := 0 to Count - 1 do
      if FPairs[I].FName = Name then
        Exit(I);
  Result := -1;
end;

function TJSONObject.GetCount: Integer;
begin
  Result := FCount;
end;

function TJSONObject.GetPair(Index: Integer): TJSONPair;
begin
  CheckJsonIndex('pair', Index, Count);
  Result := FPairs[Index];
end;

function TJSONObject.AddPair(const Pair: TJSONPair): TJSONObject;
begin
  if Pair = nil then
    raise EArgumentException.Create('the JSON pair is nil');
  var Name := Pair.FName;
  var Index := IndexOf(Name);
  if Index >= 0 then
    FPairs[Index] := Pair
  else if (Count < JsonLinearLookupLimit) and not FIndexValid then
    Append(Pair)
  else
  begin
    // Keep the ordered list authoritative. If any allocation fails before both writes finish,
    // lookups still work and a later addition can rebuild the index.
    var Rebuild := not FIndexValid;
    FIndexValid := False;
    if Rebuild then
    begin
      FreeAndNil(FIndex);
      FIndex := TDictionary<string, Integer>.Create;
      for var I := 0 to Count - 1 do
        FIndex.Add(FPairs[I].FName, I);
    end;
    FIndex.Add(Name, Count);
    Append(Pair);
    FIndexValid := True;
  end;
  Result := Self;
end;

procedure TJSONObject.AddParsed(const Name: string; const Value: TJSONValue);
begin
  Append(TJSONPair.CreateParsed(Name, Value));
end;

procedure TJSONObject.IndexParsed;
begin
  if (Count <= JsonLinearLookupLimit) or FIndexValid then
    Exit;
  FreeAndNil(FIndex);
  FIndex := TDictionary<string, Integer>.Create;
  for var I := 0 to Count - 1 do
    FIndex.Add(FPairs[I].FName, I);
  FIndexValid := True;
end;

function TJSONObject.AddPair(const Str: string; const Val: TJSONValue): TJSONObject;
begin
  Result := AddPair(TJSONPair.Create(Str, Val));
end;

function TJSONObject.AddPair(const Str: TJSONString; const Val: TJSONValue): TJSONObject;
begin
  Result := AddPair(TJSONPair.Create(Str, Val));
end;

function TJSONObject.AddPair(const Str: string; const Val: string): TJSONObject;
begin
  Result := AddPair(Str, TJSONString.Create(Val));
end;

function TJSONObject.AddPair(const Str: string; Val: Int64): TJSONObject;
begin
  Result := AddPair(Str, TJSONNumber.Create(Val));
end;

function TJSONObject.AddPair(const Str: string; Val: Double): TJSONObject;
begin
  Result := AddPair(Str, TJSONNumber.Create(Val));
end;

function TJSONObject.AddPair(const Str: string; Val: Boolean): TJSONObject;
begin
  Result := AddPair(Str, TJSONBool.Create(Val));
end;

function TJSONObject.RemovePair(const PairName: string): TJSONPair;
begin
  var Index := IndexOf(PairName);
  if Index < 0 then
    Exit(nil);
  Result := FPairs[Index];
  for var I := Index to FCount - 2 do
    FPairs[I] := FPairs[I + 1];
  Dec(FCount);
  FPairs[FCount] := nil;
  if FIndexValid then
  begin
    FIndexValid := False;
    FIndex.Remove(PairName);
    for var I := Index to Count - 1 do
      FIndex[FPairs[I].FName] := I;
    FIndexValid := True;
  end;
end;

function TJSONObject.Get(const Name: string): TJSONPair;
begin
  var Index := IndexOf(Name);
  if Index < 0 then
    Exit(nil);
  Result := FPairs[Index];
end;

function TJSONObject.Get(Index: Integer): TJSONPair;
begin
  Result := GetPair(Index);
end;

function TJSONObject.GetValue(const Name: string): TJSONValue;
begin
  var Pair := Get(Name);
  if Pair = nil then
    Exit(nil);
  Result := Pair.JsonValue;
end;

function TJSONObject.GetEnumerator: TEnumerator;
begin
  Result := Default(TEnumerator);
  Result.FObject := Self;
  Result.FIndex := -1;
end;

function TJSONObject.TEnumerator.GetCurrent: TJSONPair;
begin
  if (FIndex < 0) or (FIndex >= FObject.Count) then
    Exit(nil);
  Result := FObject.Pairs[FIndex];
end;

function TJSONObject.TEnumerator.MoveNext: Boolean;
begin
  if FIndex < FObject.Count then
    Inc(FIndex);
  Result := FIndex < FObject.Count;
end;

class function TJSONObject.ParseJSONValue(
  const Data: string;
  UseBool: Boolean;
  RaiseExc: Boolean
): TJSONValue;
begin
  try
    Result := TJSONValue.Parse(Data);
  except
    on EJSONParseException do
    begin
      if RaiseExc then
        raise;
      Result := nil;
    end;
  end;
end;

class function TJSONObject.ParseJSONValue(
  const Data: TBytes;
  Offset: Integer;
  UseBool: Boolean;
  RaiseExc: Boolean
): TJSONValue;
begin
  if (Offset < 0) or (Offset > Length(Data)) then
    raise ERangeError.Create(
      'offset ' + IntToStr(Offset) +
          ' is out of range 0..' + IntToStr(Length(Data))
    );
  var Stream := TBytesStream.Create(Data);
  Stream.Position := Offset;
  try
    Result := TJSONValue.Parse(Stream);
  except
    on EJSONParseException do
    begin
      if RaiseExc then
        raise;
      Result := nil;
    end;
  end;
end;
