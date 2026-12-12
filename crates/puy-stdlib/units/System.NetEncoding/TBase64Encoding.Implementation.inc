const
  Base64Alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  Base64URLAlphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';

function EncodeBase64(
  const Input: TBytes;
  const Alphabet: string;
  Padded: Boolean;
  CharsPerLine: Integer;
  const LineSeparator: TBytes
): TBytes;
begin
  var InputSize := Length(Input);
  var SymbolCount := Int64(InputSize div 3) * 4;
  var Tail := InputSize mod 3;
  if Tail <> 0 then
    if Padded then
      Inc(SymbolCount, 4)
    else
      Inc(SymbolCount, Tail + 1);
  var OutputSize := SymbolCount;
  if (CharsPerLine > 0) and (SymbolCount > 0) then
    Inc(OutputSize, ((SymbolCount - 1) div CharsPerLine) * Length(LineSeparator));

  SetLength(Result, OutputSize);
  var At := 0;
  var Dest := 0;
  var Column := 0;
  while At < InputSize do
  begin
    var ByteCount := InputSize - At;
    if ByteCount > 3 then
      ByteCount := 3;
    // The first input byte occupies the most significant eight bits of the group.
    var Group := Integer(Input[At]) shl 16;
    if ByteCount >= 2 then
      Group := Group or (Integer(Input[At + 1]) shl 8);
    if ByteCount = 3 then
      Group := Group or Input[At + 2];

    var Digits := ByteCount + 1;
    var Width := Digits;
    if Padded then
      Width := 4;
    for var I := 0 to Width - 1 do
    begin
      if (CharsPerLine > 0) and (Column = CharsPerLine) then
      begin
        for var J := 0 to High(LineSeparator) do
        begin
          Result[Dest] := LineSeparator[J];
          Inc(Dest);
        end;
        Column := 0;
      end;
      if I < Digits then
        Result[Dest] := Ord(Alphabet[1 + ((Group shr (18 - 6 * I)) and 63)])
      else
        Result[Dest] := Ord('=');
      Inc(Dest);
      Inc(Column);
    end;
    Inc(At, ByteCount);
  end;
end;

procedure RaiseBase64Error(const Reason: string; Position: Integer);
begin
  raise EEncodingError.Create('base64: ' + Reason + ' at position ' + IntToStr(Position));
end;

function DecodeBase64(
  const Input: TBytes;
  const Alphabet: string;
  PaddingRequired: Boolean
): TBytes;
begin
  SetLength(Result, Length(Input) - Length(Input) div 4);
  var Dest := 0;
  var Bits := 0;
  var GroupSize := 0;
  var LastDigit := 0;
  var FirstPadding := 0;
  var PaddingCount := 0;
  for var I := 0 to High(Input) do
  begin
    var Value := Input[I];
    if (Value = Ord(' ')) or (Value = 13) or (Value = 10) then
      Continue;
    if Value = Ord('=') then
    begin
      if FirstPadding = 0 then
        FirstPadding := I + 1;
      Inc(PaddingCount);
      if (GroupSize < 2) or (PaddingCount > 4 - GroupSize) then
        RaiseBase64Error('invalid padding', I + 1);
      Continue;
    end;
    if FirstPadding <> 0 then
      RaiseBase64Error('character after padding', I + 1);
    var Digit := Pos(Chr(Value), Alphabet) - 1;
    if Digit < 0 then
      RaiseBase64Error('invalid character', I + 1);
    LastDigit := I + 1;

    // Each additional sextet after the first one in a group completes a byte.
    Bits := ((Bits and $3F) shl 6) or Digit;
    if GroupSize > 0 then
    begin
      Result[Dest] := (Bits shr (6 - GroupSize * 2)) and $FF;
      Inc(Dest);
    end;
    GroupSize := (GroupSize + 1) mod 4;
  end;

  if GroupSize = 1 then
    RaiseBase64Error('invalid length', LastDigit);
  if (FirstPadding <> 0) and (PaddingCount <> 4 - GroupSize) then
    RaiseBase64Error('invalid padding', FirstPadding);
  if PaddingRequired and (GroupSize <> 0) and (FirstPadding = 0) then
    RaiseBase64Error('missing padding', LastDigit);

  SetLength(Result, Dest);
end;

constructor TBase64Encoding.Create;
begin
  inherited Create;
end;

constructor TBase64Encoding.Create(CharsPerLine: Integer; const LineSeparator: string);
begin
  inherited Create;
  FCharsPerLine := CharsPerLine;
  if CharsPerLine > 0 then
    FLineSeparator := TEncoding.UTF8.GetBytes(LineSeparator);
end;

function TBase64Encoding.EncodeBytes(const Input: TBytes): TBytes;
begin
  Result := EncodeBase64(Input, Base64Alphabet, True, FCharsPerLine, FLineSeparator);
end;

function TBase64Encoding.DecodeBytes(const Input: TBytes): TBytes;
begin
  Result := DecodeBase64(Input, Base64Alphabet, True);
end;

function TBase64URLEncoding.EncodeBytes(const Input: TBytes): TBytes;
begin
  Result := EncodeBase64(Input, Base64URLAlphabet, False, 0, nil);
end;

function TBase64URLEncoding.DecodeBytes(const Input: TBytes): TBytes;
begin
  Result := DecodeBase64(Input, Base64URLAlphabet, False);
end;
