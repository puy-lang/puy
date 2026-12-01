function IsUnreserved(Value: Byte): Boolean;
begin
  case Chr(Value) of
    'A'..'Z', 'a'..'z', '0'..'9', '-', '.', '_', '~': Result := True;
  else
    Result := False;
  end;
end;

function EncodeURL(const Input: TBytes; Form: Boolean): TBytes;
const
  Digits = '0123456789ABCDEF';
begin
  var OutputSize := Int64(Length(Input));
  for var I := 0 to High(Input) do
    if not (IsUnreserved(Input[I]) or (Form and (Input[I] = Ord(' ')))) then
      Inc(OutputSize, 2);

  SetLength(Result, OutputSize);
  var Dest := 0;
  for var I := 0 to High(Input) do
  begin
    var Value := Input[I];
    if IsUnreserved(Value) then
      Result[Dest] := Value
    else if Form and (Value = Ord(' ')) then
      Result[Dest] := Ord('+')
    else
    begin
      Result[Dest] := Ord('%');
      Result[Dest + 1] := Ord(Digits[1 + (Value shr 4)]);
      Result[Dest + 2] := Ord(Digits[1 + (Value and $F)]);
      Inc(Dest, 2);
    end;
    Inc(Dest);
  end;
end;

function DecodeURL(const Input: TBytes; Form: Boolean): TBytes;
begin
  SetLength(Result, Length(Input));
  var At := 0;
  var Dest := 0;
  while At < Length(Input) do
  begin
    var Value := Input[At];
    if Value = Ord('%') then
    begin
      var Hi := -1;
      var Lo := -1;
      if Length(Input) - At >= 3 then
      begin
        Hi := HexDigit(Input[At + 1]);
        Lo := HexDigit(Input[At + 2]);
      end;
      if (Hi < 0) or (Lo < 0) then
        raise EEncodingError.Create('url: invalid percent escape at position ' + IntToStr(At + 1));
      Value := (Hi shl 4) or Lo;
      Inc(At, 2);
    end
    else if Form and (Value = Ord('+')) then
      Value := Ord(' ');
    Result[Dest] := Value;
    Inc(Dest);
    Inc(At);
  end;
  SetLength(Result, Dest);
end;

function TURLEncoding.EncodeBytes(const Input: TBytes): TBytes;
begin
  Result := EncodeURL(Input, False);
end;

function TURLEncoding.DecodeBytes(const Input: TBytes): TBytes;
begin
  Result := DecodeURL(Input, False);
end;

function TURLEncoding.EncodeForm(const Input: string): string;
begin
  var UTF8 := TEncoding.UTF8;
  Result := UTF8.GetString(EncodeURL(UTF8.GetBytes(Input), True));
end;

function TURLEncoding.DecodeForm(const Input: string): string;
begin
  var UTF8 := TEncoding.UTF8;
  Result := UTF8.GetString(DecodeURL(UTF8.GetBytes(Input), True));
end;
