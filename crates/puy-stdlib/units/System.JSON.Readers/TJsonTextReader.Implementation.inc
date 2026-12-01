// Let the reader populate locations through the protected exception factory.
type
  TJsonParseErrorAccess = class(EJSONParseException)
  public
    class procedure RaiseError(const Reason, Path: string; Line, Column: Integer;
      Offset: Int64); static;
  end;

class procedure TJsonParseErrorAccess.RaiseError(const Reason, Path: string;
  Line, Column: Integer; Offset: Int64);
begin
  RaiseAt(Reason, Path, Line, Column, Offset);
end;

constructor TJsonTextReader.Create(const TextReader: TTextReader);
begin
  inherited Create;
  InitTextReader(TextReader, TJSONParseOptions.Default);
end;

constructor TJsonTextReader.Create(const TextReader: TTextReader; const Options: TJSONParseOptions);
begin
  inherited Create;
  InitTextReader(TextReader, Options);
end;

constructor TJsonTextReader.Create(const S: string);
begin
  inherited Create;
  Init(TJSONParseOptions.Default);
  FSource := S;
end;

constructor TJsonTextReader.Create(const S: string; const Options: TJSONParseOptions);
begin
  inherited Create;
  Init(Options);
  FSource := S;
end;

constructor TJsonTextReader.Create(const Stream: TStream);
begin
  inherited Create;
  InitStream(Stream, TJSONParseOptions.Default);
end;

constructor TJsonTextReader.Create(const Stream: TStream; const Options: TJSONParseOptions);
begin
  inherited Create;
  InitStream(Stream, Options);
end;

destructor TJsonTextReader.Destroy;
begin
  // Objects still open after a partial read or an exception own manual-lifetime key sets.
  for var I := 0 to FCount - 1 do
    FFrames[I].Keys.Free;
  inherited Destroy;
end;

procedure TJsonTextReader.Init(const Options: TJSONParseOptions);
begin
  FOptions := Options;
  FPosition.Line := 1;
  FPosition.Column := 1;
  FSourceIndex := 1;
end;

procedure TJsonTextReader.InitTextReader(const TextReader: TTextReader;
  const Options: TJSONParseOptions);
begin
  if TextReader = nil then
    raise EArgumentException.Create('the text reader of a TJsonTextReader is nil');
  Init(Options);
  FTextReader := TextReader;
end;

procedure TJsonTextReader.InitStream(const Stream: TStream; const Options: TJSONParseOptions);
begin
  if Stream = nil then
    raise EArgumentException.Create('the stream of a TJsonTextReader is nil');
  Init(Options);
  FStream := Stream;
  SetLength(FBytes, 4096);
end;

function TJsonTextReader.ReadByte: Integer;
begin
  var Limit := FOptions.MaxBytes;
  if FByteIndex = FByteCount then
  begin
    var Count := Length(FBytes);
    // Read at most one byte past the limit so an input exactly at the limit is accepted.
    if (Limit > 0) and (Limit - FBytesRead < Count) then
      Count := Integer(Limit - FBytesRead) + 1;
    FByteCount := FStream.Read(FBytes, Count);
    FByteIndex := 0;
    if FByteCount = 0 then
      Exit(-1);
  end;
  if Limit > 0 then
  begin
    if FBytesRead = Limit then
      Fail('input exceeds the maximum of ' + IntToStr(Limit) + ' bytes');
    Inc(FBytesRead);
  end;
  Result := FBytes[FByteIndex];
  Inc(FByteIndex);
end;

function TJsonTextReader.ReadUtf8: Integer;
begin
  const Invalid = 'invalid UTF-8 byte sequence';
  if FPendingLow <> 0 then
  begin
    Result := FPendingLow;
    FPendingLow := 0;
    Exit;
  end;
  var Lead := ReadByte;
  if Lead < $80 then
    Exit(Lead);
  var Needed: Integer;
  var CodePoint: Integer;
  var Minimum: Integer;
  case Lead of
    $C2..$DF:
      begin
        Needed := 1;
        CodePoint := Lead and $1F;
        Minimum := $80;
      end;
    $E0..$EF:
      begin
        Needed := 2;
        CodePoint := Lead and $0F;
        Minimum := $800;
      end;
    $F0..$F4:
      begin
        Needed := 3;
        CodePoint := Lead and $07;
        Minimum := $10000;
      end;
    else
      begin
        Fail(Invalid);
        Exit(-1);
      end;
  end;
  for var I := 1 to Needed do
  begin
    var Next := ReadByte;
    if (Next < $80) or (Next > $BF) then
      Fail(Invalid);
    CodePoint := (CodePoint shl 6) or (Next and $3F);
  end;
  if (CodePoint < Minimum) or (CodePoint > $10FFFF) or
    ((CodePoint >= $D800) and (CodePoint <= $DFFF)) then
    Fail(Invalid);
  if CodePoint < $10000 then
    Exit(CodePoint);
  Dec(CodePoint, $10000);
  FPendingLow := $DC00 + (CodePoint and $3FF);
  Result := $D800 + (CodePoint shr 10);
end;

function TJsonTextReader.ReadUnit: Integer;
begin
  if FStream <> nil then
    Exit(ReadUtf8);
  if FTextReader <> nil then
    Exit(FTextReader.Read);
  if FSourceIndex > Length(FSource) then
    Exit(-1);
  Result := Ord(FSource[FSourceIndex]);
  Inc(FSourceIndex);
end;

function TJsonTextReader.Peek: Integer;
begin
  if not FPeeked then
  begin
    FNext := ReadUnit;
    if not FStarted then
    begin
      FStarted := True;
      if FNext = $FEFF then
        FNext := ReadUnit;
    end;
    FPeeked := True;
  end;
  Result := FNext;
end;

procedure TJsonTextReader.Consume;
begin
  Inc(FPosition.Offset);
  case FNext of
    13:
      begin
        Inc(FPosition.Line);
        FPosition.Column := 1;
      end;
    10:
      begin
        if not FAfterCR then
          Inc(FPosition.Line);
        FPosition.Column := 1;
      end;
    else Inc(FPosition.Column);
  end;
  FAfterCR := FNext = 13;
  FPeeked := False;
end;

function TJsonTextReader.SkipSpace: Integer;
begin
  Result := Peek;
  while Result in [9, 10, 13, 32] do
  begin
    Consume;
    Result := Peek;
  end;
end;

function TJsonTextReader.BuildPath(Depth: Integer; const Segment: string): string;
begin
  Result := '';
  for var I := 0 to Depth - 1 do
    Result := Result + FFrames[I].Segment;
  Result := Result + Segment;
end;

procedure TJsonTextReader.Fail(const Reason: string);
begin
  FailAt(Reason, FPosition);
end;

procedure TJsonTextReader.FailAt(const Reason: string; const Position: TPosition);
begin
  TJsonParseErrorAccess.RaiseError(Reason, BuildPath(FCount, FErrorSegment), Position.Line,
    Position.Column, Position.Offset);
end;

procedure TJsonTextReader.SetToken(Kind: TJsonToken; const Position: TPosition);
begin
  FTokenType := Kind;
  FTokenPosition := Position;
  FTokenDepth := FCount;
  FTokenSegment := FErrorSegment;
end;

procedure TJsonTextReader.Push(IsObject: Boolean);
begin
  var Limit := JsonDepthLimit(FOptions.MaxDepth);
  if FCount >= Limit then
    Fail(JsonDepthError(Limit));
  if FCount = Length(FFrames) then
    SetLength(FFrames, FCount + 1);
  FFrames[FCount].IsObject := IsObject;
  FFrames[FCount].Segment := FErrorSegment;
  if IsObject and (FOptions.DuplicateKeys = TJSONDuplicateKeys.dkError) then
    FFrames[FCount].Keys := THashSet<string>.Create;
  Inc(FCount);
end;

procedure TJsonTextReader.Pop;
begin
  var Pos := FPosition;
  Dec(FCount);
  FErrorSegment := FFrames[FCount].Segment;
  if FFrames[FCount].IsObject then
    SetToken(TJsonToken.EndObject, Pos)
  else
    SetToken(TJsonToken.EndArray, Pos);
  FFrames[FCount].Keys.Free;
  FFrames[FCount] := Default(TFrame);
  Consume;
end;

function TJsonTextReader.Read: Boolean;
begin
  if FDone then
    Exit(False);
  FText := '';
  FErrorSegment := '';
  if FCount > 0 then
    ReadInContainer
  else if not FRootStarted then
  begin
    FRootStarted := True;
    ReadValue;
  end
  else
  begin
    if SkipSpace >= 0 then
      Fail('unexpected data after the top-level value');
    FDone := True;
    SetToken(TJsonToken.None, FPosition);
  end;
  Result := not FDone;
end;

procedure TJsonTextReader.ReadInContainer;
begin
  const UnexpectedEnd = 'unexpected end of input';
  var Top := FCount - 1;
  if FFrames[Top].Phase = TPhase.PropertyValue then
  begin
    FFrames[Top].Phase := TPhase.AfterValue;
    FErrorSegment := FFrames[Top].PropertySegment;
    FFrames[Top].PropertySegment := '';
    ReadValue;
    Exit;
  end;

  var IsObject := FFrames[Top].IsObject;
  var CloseUnit := Ord(']');
  if IsObject then
    CloseUnit := Ord('}')
  else if FFrames[Top].Phase = TPhase.FirstItem then
    FErrorSegment := '/' + IntToStr(FFrames[Top].NextIndex);
  var C := SkipSpace;
  if C = CloseUnit then
  begin
    Pop;
    Exit;
  end;

  if FFrames[Top].Phase = TPhase.AfterValue then
  begin
    if C < 0 then
      Fail(UnexpectedEnd);
    if C = Ord('/') then
      Fail('comments are not allowed');
    if C <> Ord(',') then
    begin
      if IsObject then
        Fail('expected '','' or ''}''');
      Fail('expected '','' or '']''');
    end;
    var Comma := FPosition;
    Consume;
    if not IsObject then
      FErrorSegment := '/' + IntToStr(FFrames[Top].NextIndex);
    C := SkipSpace;
    if C = CloseUnit then
    begin
      FErrorSegment := '';
      FailAt('trailing comma is not allowed', Comma);
    end;
  end;

  if IsObject then
    ReadProperty
  else
  begin
    Inc(FFrames[Top].NextIndex);
    FFrames[Top].Phase := TPhase.AfterValue;
    ReadValue;
  end;
end;

function JsonPointerSegment(const Name: string): string;
begin
  Result := '/' + StringReplace(StringReplace(Name, '~', '~0', [TReplaceFlag.rfReplaceAll]),
    '/', '~1', [TReplaceFlag.rfReplaceAll]);
end;

function JsonQuoteForError(const Name: string): string;
begin
  Result := '"';
  var Index := 1;
  while Index <= Length(Name) do
  begin
    var At := Index;
    var Escaped := JsonEscapeAt(Name, Index, False);
    if Escaped = '' then
      Result := Result + Copy(Name, At, Index - At)
    else
      Result := Result + Escaped;
  end;
  Result := Result + '"';
end;

procedure TJsonTextReader.ReadProperty;
begin
  var C := Peek;
  if C < 0 then
    Fail('unexpected end of input');
  if C = Ord('/') then
    Fail('comments are not allowed');
  if C <> Ord('"') then
    Fail('property name must be a string in double quotes');
  var Pos := FPosition;
  FText := ReadString;
  C := SkipSpace;
  if C < 0 then
    Fail('unexpected end of input');
  if C = Ord('/') then
    Fail('comments are not allowed');
  if C <> Ord(':') then
    Fail('expected '':'' after the property name');

  var Top := FCount - 1;
  var Keys := FFrames[Top].Keys as THashSet<string>;
  if (Keys <> nil) and (not Keys.Add(FText)) then
    FailAt('duplicate key ' + JsonQuoteForError(FText), Pos);
  FErrorSegment := JsonPointerSegment(FText);
  FFrames[Top].PropertySegment := FErrorSegment;
  FFrames[Top].Phase := TPhase.PropertyValue;
  SetToken(TJsonToken.PropertyName, Pos);
  Consume;
end;

function JsonCharacterName(C: Integer): string;
begin
  if (C >= 32) and (C <= 126) then
    Exit('''' + string(Char(C)) + '''');
  Result := 'U+' + IntToHex(C, 4);
end;

procedure TJsonTextReader.ReadValue;
begin
  var C := SkipSpace;
  SetToken(TJsonToken.None, FPosition);
  case C of
    -1: Fail('unexpected end of input');
    34:
      begin
        FTokenType := TJsonToken.&String;
        FText := ReadString;
      end;
    39: Fail('strings must be enclosed in double quotes');
    47: Fail('comments are not allowed');
    45, 48..57: ReadNumber;
    65..90, 97..122: ReadLiteral;
    91, 123:
      begin
        var IsObject := C = 123;
        Push(IsObject);
        if IsObject then
          FTokenType := TJsonToken.StartObject
        else
          FTokenType := TJsonToken.StartArray;
        Consume;
      end;
    else Fail('unexpected character ' + JsonCharacterName(C));
  end;
end;

function TJsonTextReader.ReadEscape(const EscapePosition: TPosition): Integer;
begin
  var C := Peek;
  Consume;
  case C of
    34, 47, 92: Exit(C);
    98: Exit(8);
    102: Exit(12);
    110: Exit(10);
    114: Exit(13);
    116: Exit(9);
    117:
      begin
        Result := 0;
        for var I := 1 to 4 do
        begin
          C := Peek;
          case C of
            48..57: C := C - 48;
            65..70: C := C - 65 + 10;
            97..102: C := C - 97 + 10;
            else FailAt('invalid unicode escape', EscapePosition);
          end;
          Result := (Result shl 4) or C;
          Consume;
        end;
      end;
    else
      begin
        var Reason := 'invalid escape sequence';
        if (C >= 32) and (C <= 126) then
          Reason := Reason + ' ''\' + string(Char(C)) + '''';
        FailAt(Reason, EscapePosition);
        Result := 0;
      end;
  end;
end;

function TJsonTextReader.ReadString: string;
begin
  var Opening := FPosition;
  Consume;
  Result := '';
  var HighUnit := 0;
  var HighEscaped := False;
  var HighPosition := Default(TPosition);
  while True do
  begin
    var Pos := FPosition;
    var C := Peek;
    var Escaped := C = 92;
    if Escaped then
    begin
      Consume;
      if Peek < 0 then
        FailAt('unterminated string', Opening);
      C := ReadEscape(Pos);
    end;
    if HighUnit <> 0 then
    begin
      if (C >= $DC00) and (C <= $DFFF) and (Escaped = HighEscaped) then
      begin
        Result := Result + string(Char(HighUnit));
        Result := Result + string(Char(C));
        HighUnit := 0;
        if not Escaped then
          Consume;
        Continue;
      end;
      if FOptions.StrictUnicode then
        FailAt('unpaired surrogate U+' + IntToHex(HighUnit, 4), HighPosition);
      Result := Result + #$FFFD;
      HighUnit := 0;
    end;
    if not Escaped then
    begin
      if C < 0 then
        FailAt('unterminated string', Opening);
      if C = Ord('"') then
      begin
        Consume;
        Exit;
      end;
      if C < 32 then
        Fail('control character U+' + IntToHex(C, 4) + ' must be escaped');
      Consume;
    end;
    if (C >= $D800) and (C <= $DBFF) then
    begin
      HighUnit := C;
      HighEscaped := Escaped;
      HighPosition := Pos;
    end
    else if (C >= $DC00) and (C <= $DFFF) then
    begin
      if FOptions.StrictUnicode then
        FailAt('unpaired surrogate U+' + IntToHex(C, 4), Pos);
      Result := Result + #$FFFD;
    end
    else
      Result := Result + string(Char(C));
  end;
end;

procedure TJsonTextReader.ReadNumber;
begin
  var Number := Default(TJsonNumberSyntax);
  var Lexeme := '';
  var C := Peek;
  while Number.Scan(C) do
  begin
    Lexeme := Lexeme + string(Char(C));
    Consume;
    C := Peek;
  end;
  FTokenType := Number.Token;
  if FTokenType = TJsonToken.None then
    FailAt('invalid number', FTokenPosition);
  FText := Lexeme;
end;

procedure TJsonTextReader.ReadLiteral;
begin
  var WordText := '';
  var C := Peek;
  while ((C >= 65) and (C <= 90)) or ((C >= 97) and (C <= 122)) or
    ((C >= 48) and (C <= 57)) or (C = 95) or (C = 36) do
  begin
    WordText := WordText + string(Char(C));
    Consume;
    C := Peek;
  end;
  case WordText of
    'true', 'false': FTokenType := TJsonToken.Boolean;
    'null': FTokenType := TJsonToken.Null;
    else
      begin
        if (C < 0) and ((WordText = Copy('true', 1, Length(WordText))) or
          (WordText = Copy('false', 1, Length(WordText))) or
          (WordText = Copy('null', 1, Length(WordText)))) then
          Fail('unexpected end of input');
        FailAt('invalid literal ''' + WordText + '''', FTokenPosition);
      end;
  end;
  FText := WordText;
end;

procedure TJsonTextReader.Skip;
begin
  if FTokenType = TJsonToken.PropertyName then
    Read;
  var EndToken: TJsonToken;
  case FTokenType of
    TJsonToken.StartObject: EndToken := TJsonToken.EndObject;
    TJsonToken.StartArray: EndToken := TJsonToken.EndArray;
    else Exit;
  end;
  var StartDepth := FTokenDepth;
  repeat
    Read;
  until (FTokenType = EndToken) and (FTokenDepth = StartDepth);
end;

function JsonIntegerValue(const Text: string): TValue;
begin
  var Negative := Text[1] = '-';
  var First := 1;
  var Limit := High(UInt64);
  if Negative then
  begin
    First := 2;
    Limit := UInt64(High(Int64)) + 1;
  end;

  // Read the already validated digits without overflowing either integer type.
  var Magnitude: UInt64 := 0;
  for var I := First to Length(Text) do
  begin
    var Digit := UInt64(Ord(Text[I]) - Ord('0'));
    if Magnitude > (Limit - Digit) div 10 then
      raise EJSONException.Create('JSON number ' + Text + ' is out of range for `UInt64`');
    Magnitude := Magnitude * 10 + Digit;
  end;
  if not Negative then
  begin
    if Magnitude > UInt64(High(Int64)) then
      Exit(TValue.From<UInt64>(Magnitude));
    Exit(TValue.From<Int64>(Int64(Magnitude)));
  end;
  if Magnitude = Limit then
    Exit(TValue.From<Int64>(Low(Int64)));
  Result := TValue.From<Int64>(-Int64(Magnitude));
end;

function TJsonTextReader.GetValue: TValue;
begin
  case FTokenType of
    TJsonToken.PropertyName, TJsonToken.&String: Result := TValue.From<string>(FText);
    TJsonToken.Boolean: Result := TValue.From<Boolean>(FText = 'true');
    TJsonToken.Integer: Result := JsonIntegerValue(FText);
    TJsonToken.Float:
      begin
        var Number := StrToFloat(FText);
        // Infinity is the only nonfinite result permitted by the number grammar.
        if IsInfinite(Number) then
          raise EJSONException.Create('JSON number ' + FText + ' is out of range for `Double`');
        Result := TValue.From<Double>(Number);
      end;
    else Result := TValue.Empty;
  end;
end;

function TJsonTextReader.GetPath: string;
begin
  Result := BuildPath(FTokenDepth, FTokenSegment);
end;

function TJsonTextReader.GetLine: Integer;
begin
  if FTokenType = TJsonToken.None then
    Exit(FPosition.Line);
  Result := FTokenPosition.Line;
end;

function TJsonTextReader.GetColumn: Integer;
begin
  if FTokenType = TJsonToken.None then
    Exit(FPosition.Column);
  Result := FTokenPosition.Column;
end;

function TJsonTextReader.GetOffset: Int64;
begin
  if FTokenType = TJsonToken.None then
    Exit(FPosition.Offset);
  Result := FTokenPosition.Offset;
end;
