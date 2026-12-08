constructor TJSONArray.Create;
begin
  inherited Create;
end;

constructor TJSONArray.Create(const Element: TJSONValue);
begin
  inherited Create;
  AddElement(Element);
end;

constructor TJSONArray.Create(const Element1, Element2: TJSONValue);
begin
  inherited Create;
  AddElement(Element1);
  AddElement(Element2);
end;

procedure TJSONArray.Append(const Element: TJSONValue);
begin
  if FCount = Length(FItems) then
    SetLength(FItems, FCount * 2 + 4);
  FItems[FCount] := Element;
  Inc(FCount);
end;

function TJSONArray.GetCount: Integer;
begin
  Result := FCount;
end;

function TJSONArray.GetItem(Index: Integer): TJSONValue;
begin
  CheckJsonIndex('array', Index, Count);
  Result := FItems[Index];
end;

function TJSONArray.Add(const Element: string): TJSONArray;
begin
  Result := AddElement(TJSONString.Create(Element));
end;

function TJSONArray.Add(Element: Int64): TJSONArray;
begin
  Result := AddElement(TJSONNumber.Create(Element));
end;

function TJSONArray.Add(Element: Double): TJSONArray;
begin
  Result := AddElement(TJSONNumber.Create(Element));
end;

function TJSONArray.Add(Element: Boolean): TJSONArray;
begin
  Result := AddElement(TJSONBool.Create(Element));
end;

function TJSONArray.Add(const Element: TJSONValue): TJSONArray;
begin
  Result := AddElement(Element);
end;

function TJSONArray.AddElement(const Element: TJSONValue): TJSONArray;
begin
  Append(JsonValueOrNull(Element));
  Result := Self;
end;

function TJSONArray.Remove(Index: Integer): TJSONValue;
begin
  Result := GetItem(Index);
  for var I := Index to FCount - 2 do
    FItems[I] := FItems[I + 1];
  Dec(FCount);
  FItems[FCount] := nil;
end;

function TJSONArray.GetEnumerator: TEnumerator;
begin
  Result := Default(TEnumerator);
  Result.FArray := Self;
  Result.FIndex := -1;
end;

function TJSONArray.TEnumerator.GetCurrent: TJSONValue;
begin
  if (FIndex < 0) or (FIndex >= FArray.Count) then
    Exit(nil);
  Result := FArray.Items[FIndex];
end;

function TJSONArray.TEnumerator.MoveNext: Boolean;
begin
  if FIndex < FArray.Count then
    Inc(FIndex);
  Result := FIndex < FArray.Count;
end;
