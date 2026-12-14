const
  StringBuilderDefaultCapacity = 16;

constructor TStringBuilder.Create;
begin
  inherited Create;
  SetCapacity(StringBuilderDefaultCapacity);
end;

constructor TStringBuilder.Create(Capacity: Integer);
begin
  inherited Create;
  SetCapacity(Capacity);
end;

constructor TStringBuilder.Create(const Value: string);
begin
  inherited Create;
  SetCapacity(StringBuilderDefaultCapacity);
  Append(Value);
end;

function TStringBuilder.GetCapacity: Integer;
begin
  Result := FCapacity;
end;

procedure TStringBuilder.SetCapacity(Value: Integer);
begin
  if Value < FLength then
    raise ERangeError.Create('capacity is less than the string length');
  // The kept code units past the new capacity are dropped.
  if FKept > Value - FLength then
  begin
    SetLength(FBuffer, Value);
    FKept := Value - FLength;
  end;
  FCapacity := Value;
end;

function TStringBuilder.CapacityFor(Required: Int64): Integer;
var
  NewCapacity: Int64;
begin
  if Required > High(Integer) then
    raise EOutOfMemory.Create('string length is too large');
  if Required <= FCapacity then
    Exit(FCapacity);
  NewCapacity := Int64(FCapacity) * 2;
  if NewCapacity < Required then
    NewCapacity := Required * 2;
  if NewCapacity > High(Integer) then
    NewCapacity := High(Integer);
  Result := Integer(NewCapacity);
end;

procedure TStringBuilder.SetLengthValue(Value: Integer);
var
  NewCapacity: Integer;
begin
  if Value < 0 then
    raise ERangeError.Create('length is negative');
  if Value <= FLength + FKept then
  begin
    // Shrinking keeps the code units cut off; growing brings the kept ones back.
    FKept := FLength + FKept - Value;
    FLength := Value;
  end
  else
  begin
    // The positions past the kept code units come back as #0.
    NewCapacity := CapacityFor(Value);
    FBuffer := FBuffer + StringOfChar(#0, Value - FLength - FKept);
    FCapacity := NewCapacity;
    FLength := Value;
    FKept := 0;
  end;
end;

procedure TStringBuilder.CheckCharIndex(Index: Integer);
begin
  if (Index < 0) or (Index >= FLength) then
    raise ERangeError.Create('character index is out of range');
end;

function TStringBuilder.GetChar(Index: Integer): Char;
begin
  CheckCharIndex(Index);
  Result := FBuffer[Index + 1];
end;

procedure TStringBuilder.SetChar(Index: Integer; Value: Char);
begin
  CheckCharIndex(Index);
  FBuffer[Index + 1] := Value;
end;

function TStringBuilder.Append(const Value: string): TStringBuilder;
var
  Count, Over, I: Integer;
begin
  Count := System.Length(Value);
  if Count > 0 then
  begin
    // The checks are inline (a call costs more than the append itself).
    if Int64(FLength) + Count > FCapacity then
      FCapacity := CapacityFor(Int64(FLength) + Count);
    if FKept = 0 then
      FBuffer := FBuffer + Value
    else
    begin
      // Over the kept code units first, then past them. The content changes only when
      // FLength moves, so a failed write leaves it as it was.
      Over := Count;
      if Over > FKept then
        Over := FKept;
      for I := 1 to Over do
        FBuffer[FLength + I] := Value[I];
      if Count > Over then
        FBuffer := FBuffer + Copy(Value, Over + 1, Count - Over);
      FKept := FKept - Over;
    end;
    FLength := FLength + Count;
  end;
  Result := Self;
end;

function TStringBuilder.Append(Value: Char): TStringBuilder;
begin
  if FLength >= FCapacity then
    FCapacity := CapacityFor(Int64(FLength) + 1);
  if FKept = 0 then
    FBuffer := FBuffer + Value
  else
  begin
    FBuffer[FLength + 1] := Value;
    Dec(FKept);
  end;
  Inc(FLength);
  Result := Self;
end;

function TStringBuilder.Append(Value: Integer): TStringBuilder;
begin
  Result := Append(IntToStr(Value));
end;

function TStringBuilder.Append(Value: Int64): TStringBuilder;
begin
  Result := Append(IntToStr(Value));
end;

function TStringBuilder.Append(Value: Double): TStringBuilder;
begin
  Result := Append(FloatToStr(Value));
end;

function TStringBuilder.Append(Value: Boolean): TStringBuilder;
begin
  Result := Append(BoolToStr(Value, True));
end;

function TStringBuilder.AppendLine: TStringBuilder;
begin
  Result := Append(sLineBreak);
end;

function TStringBuilder.AppendLine(const Value: string): TStringBuilder;
begin
  Result := Append(Value + sLineBreak);
end;

function TStringBuilder.AppendFormat(const Fmt: string; const Args: array of const): TStringBuilder;
begin
  Result := Append(Format(Fmt, Args));
end;

procedure TStringBuilder.SetText(Value: string);
var
  NewCapacity, Count: Integer;
begin
  // The positions past the new content keep the code units that were there. The new buffer is
  // made before the builder changes, so a failed allocation leaves it as it was.
  Count := System.Length(Value);
  NewCapacity := CapacityFor(Count);
  FBuffer := Value + Copy(FBuffer, Count + 1, MaxInt);
  FKept := System.Length(FBuffer) - Count;
  FLength := Count;
  FCapacity := NewCapacity;
end;

function TStringBuilder.Insert(Index: Integer; const Value: string): TStringBuilder;
var
  Text: string;
begin
  if (Index < 0) or (Index > FLength) then
    raise ERangeError.Create('insertion index is out of range');
  if Value <> '' then
  begin
    if FLength = High(Integer) then
      raise EOutOfMemory.Create('string length is too large');
    Text := Content;
    System.Insert(Value, Text, Index + 1);
    SetText(Text);
  end;
  Result := Self;
end;

function TStringBuilder.Remove(StartIndex, RemoveLength: Integer): TStringBuilder;
var
  NewLength: Integer;
begin
  Result := Self;
  if RemoveLength = 0 then
    Exit;
  if (StartIndex < 0) or (StartIndex > FLength) then
    raise ERangeError.Create('removal index is out of range');
  if (RemoveLength < 0) or (RemoveLength > FLength - StartIndex) then
    raise ERangeError.Create('removal length is out of range');
  // The code units after the removed ones move down; the positions freed at the end keep what
  // was there (nothing moves when the removal is at the end).
  NewLength := FLength - RemoveLength;
  if NewLength > StartIndex then
    FBuffer :=
        Copy(FBuffer, 1, StartIndex) +
        Copy(FBuffer, StartIndex + RemoveLength + 1, NewLength - StartIndex) +
        Copy(FBuffer, NewLength + 1, MaxInt);
  FKept := FKept + RemoveLength;
  FLength := NewLength;
end;

function TStringBuilder.Replace(const OldValue, NewValue: string): TStringBuilder;
begin
  if OldValue = '' then
    // Match the exception observed in Delphi XE4 without performing an invalid read.
    raise EAccessViolation.Create('the search string is empty');
  SetText(
    StringReplace(
      Content,
      OldValue,
      NewValue,
      [TReplaceFlag.rfReplaceAll]
    )
  );
  Result := Self;
end;

function TStringBuilder.Clear: TStringBuilder;
begin
  // The default capacity keeps the code units at its positions.
  if FLength + FKept > StringBuilderDefaultCapacity then
    FBuffer := Copy(FBuffer, 1, StringBuilderDefaultCapacity);
  FKept := System.Length(FBuffer);
  FLength := 0;
  FCapacity := StringBuilderDefaultCapacity;
  Result := Self;
end;

function TStringBuilder.Content: string;
begin
  if FKept = 0 then
    Result := FBuffer
  else
    Result := Copy(FBuffer, 1, FLength);
end;

function TStringBuilder.ToString: string;
begin
  Result := Content;
end;
