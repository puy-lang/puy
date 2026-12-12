const
  HtmlEscapedChars: array[0..4] of Char = ('<', '>', '&', '"', '''');
  HtmlEntities: array[0..4] of string = ('&lt;', '&gt;', '&amp;', '&quot;', '&#39;');

function HtmlEntity(Value: Byte): string;
begin
  for var I := Low(HtmlEscapedChars) to High(HtmlEscapedChars) do
    if Value = Ord(HtmlEscapedChars[I]) then
      Exit(HtmlEntities[I]);
  Result := '';
end;

function THTMLEncoding.EncodeBytes(const Input: TBytes): TBytes;
begin
  var OutputSize := Int64(Length(Input));
  for var I := 0 to High(Input) do
  begin
    var Entity := HtmlEntity(Input[I]);
    if Entity <> '' then
      Inc(OutputSize, Length(Entity) - 1);
  end;

  SetLength(Result, OutputSize);
  var Dest := 0;
  for var I := 0 to High(Input) do
  begin
    var Entity := HtmlEntity(Input[I]);
    if Entity = '' then
    begin
      Result[Dest] := Input[I];
      Inc(Dest);
    end
    else
      for var J := 1 to Length(Entity) do
      begin
        Result[Dest] := Ord(Entity[J]);
        Inc(Dest);
      end;
  end;
end;

function MatchEntity(const Input: TBytes; At: Integer; const Entity: string): Boolean;
begin
  if Length(Input) - At < Length(Entity) then
    Exit(False);
  for var I := 1 to Length(Entity) do
    if Input[At + I - 1] <> Ord(Entity[I]) then
      Exit(False);
  Result := True;
end;

function ReadNumericEntity(
  const Input: TBytes;
  At: Integer;
  out Next: Integer;
  out CodePoint: Integer
): Boolean;
begin
  Next := At;
  var P := At + 2; // Skip '&#'.
  var Base := 10;
  if (P < Length(Input)) and ((Input[P] = Ord('x')) or (Input[P] = Ord('X'))) then
  begin
    Base := 16;
    Inc(P);
  end;
  var First := P;
  CodePoint := 0;
  while (P < Length(Input)) and (Input[P] <> Ord(';')) do
  begin
    var Digit := HexDigit(Input[P]);
    if (Digit < 0) or (Digit >= Base) then
      Exit(False);
    // Check before multiplying, including when the input has arbitrarily many digits.
    if CodePoint > ($10FFFF - Digit) div Base then
      Exit(False);
    CodePoint := CodePoint * Base + Digit;
    Inc(P);
  end;
  if (P = First) or (P = Length(Input)) or ((CodePoint >= $D800) and (CodePoint <= $DFFF)) then
    Exit(False);
  Next := P + 1;
  Result := True;
end;

function ReadHtmlEntity(
  const Input: TBytes;
  At: Integer;
  out Next: Integer;
  out CodePoint: Integer
): Boolean;
begin
  if (At < High(Input)) and (Input[At + 1] = Ord('#')) then
    Exit(ReadNumericEntity(Input, At, Next, CodePoint));

  for var I := Low(HtmlEntities) to High(HtmlEntities) do
    if MatchEntity(Input, At, HtmlEntities[I]) then
    begin
      Next := At + Length(HtmlEntities[I]);
      CodePoint := Ord(HtmlEscapedChars[I]);
      Exit(True);
    end;
  if MatchEntity(Input, At, '&apos;') then
  begin
    Next := At + Length('&apos;');
    CodePoint := Ord('''');
    Exit(True);
  end;
  Next := At;
  CodePoint := 0;
  Result := False;
end;

function THTMLEncoding.DecodeBytes(const Input: TBytes): TBytes;
begin
  SetLength(Result, Length(Input));
  var At := 0;
  var Dest := 0;
  while At < Length(Input) do
  begin
    var Next: Integer;
    var CodePoint: Integer;
    if (Input[At] = Ord('&')) and ReadHtmlEntity(Input, At, Next, CodePoint) then
    begin
      if CodePoint < $80 then
      begin
        Result[Dest] := CodePoint;
        Inc(Dest);
      end
      else
      begin
        var Bytes := TEncoding.UTF8.GetBytes(TCharacter.ConvertFromUtf32(CodePoint));
        for var I := 0 to High(Bytes) do
        begin
          Result[Dest] := Bytes[I];
          Inc(Dest);
        end;
      end;
      At := Next;
    end
    else
    begin
      Result[Dest] := Input[At];
      Inc(Dest);
      Inc(At);
    end;
  end;
  SetLength(Result, Dest);
end;
