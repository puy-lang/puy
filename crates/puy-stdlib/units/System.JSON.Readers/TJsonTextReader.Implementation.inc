// Let the reader populate locations through the protected exception factory.
type
  TJsonParseErrorAccess = class(EJSONParseException)
  public
    class procedure RaiseError(
      const Reason, Path: string;
      Line, Column: Integer;
      Offset: Int64
    ); static;
  end;

class procedure TJsonParseErrorAccess.RaiseError(
  const Reason, Path: string;
  Line, Column: Integer;
  Offset: Int64
);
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

procedure TJsonTextReader.Init(const Options: TJSONParseOptions);
begin
  FOptions := Options;
  FScanner := TJsonScanner.Create(
    Options.MaxDepth,
    Options.DuplicateKeys = TJSONDuplicateKeys.dkError,
    Options.StrictUnicode,
    Options.MaxBytes
  );
  FStatus := JsonScanNeedInput;
end;

procedure TJsonTextReader.InitTextReader(
  const TextReader: TTextReader;
  const Options: TJSONParseOptions
);
begin
  if TextReader = nil then
    raise EArgumentException.Create('the text reader of a TJsonTextReader is nil');
  Init(Options);
  FTextReader := TextReader;
  SetLength(FChars, 4096);
end;

procedure TJsonTextReader.InitStream(const Stream: TStream; const Options: TJSONParseOptions);
begin
  if Stream = nil then
    raise EArgumentException.Create('the stream of a TJsonTextReader is nil');
  Init(Options);
  FStream := Stream;
  SetLength(FBytes, 4096);
end;

// Gives the scanner the next chunk of a stream or a text reader (none at the end). A stream is
// read at most one byte past MaxBytes, so that an input exactly at the limit is accepted.
procedure TJsonTextReader.Feed;
begin
  if FTextReader <> nil then
  begin
    FScanner.FeedChars(FChars, FTextReader.Read(FChars, 0, Length(FChars)));
    Exit;
  end;
  var Count := Length(FBytes);
  var Limit := FOptions.MaxBytes;
  if (Limit > 0) and (Limit + 1 - FBytesFed < Count) then
    Count := Integer(Limit + 1 - FBytesFed);
  var Got := 0;
  if Count > 0 then
    Got := FStream.Read(FBytes, Count);
  Inc(FBytesFed, Got);
  FScanner.FeedBytes(FBytes, Got);
end;

// Moves to the next batch: False at the end of the input; raises the error that ends it.
function TJsonTextReader.Fill: Boolean;
begin
  Result := False;
  while True do
  begin
    var Batch: TJsonScanBatch;
    if (FTextReader = nil) and (FStream = nil) then
      Batch := FScanner.ScanText(FSource)
    else
    begin
      if FStatus = JsonScanNeedInput then
        Feed;
      Batch := FScanner.Scan;
    end;
    FStatus := Batch.Status;
    FKinds := Batch.Kinds;
    FTexts := Batch.Texts;
    FKindCount := Length(FKinds);
    FIndex := 0;
    FTextIndex := 0;
    if FKindCount > 0 then
      Exit(True);
    case FStatus of
      JsonScanNeedInput: ;
      JsonScanEnd:
      begin
        FDone := True;
        Exit(False);
      end;
    else
      RaiseError;
    end;
  end;
end;

function JsonCharacterName(C: Integer): string;
begin
  if (C >= 32) and (C <= 126) then
    Exit('''' + string(Char(C)) + '''');
  Result := 'U+' + IntToHex(C, 4);
end;

procedure TJsonTextReader.RaiseError;
begin
  var E := FScanner.Error;
  var Reason: string;
  case E.Code of
    JsonErrorUnexpectedEnd: Reason := 'unexpected end of input';
    JsonErrorUnterminatedString: Reason := 'unterminated string';
    JsonErrorDataAfterTop: Reason := 'unexpected data after the top-level value';
    JsonErrorUnexpectedCharacter: Reason := 'unexpected character ' + JsonCharacterName(E.CodeUnit);
    JsonErrorInvalidLiteral: Reason := 'invalid literal ''' + E.Text + '''';
    JsonErrorSingleQuotes: Reason := 'strings must be enclosed in double quotes';
    JsonErrorComment: Reason := 'comments are not allowed';
    JsonErrorTrailingComma: Reason := 'trailing comma is not allowed';
    JsonErrorPropertyNotString: Reason := 'property name must be a string in double quotes';
    JsonErrorExpectedColon: Reason := 'expected '':'' after the property name';
    JsonErrorExpectedArrayDelimiter: Reason := 'expected '','' or '']''';
    JsonErrorExpectedObjectDelimiter: Reason := 'expected '','' or ''}''';
    JsonErrorInvalidNumber: Reason := 'invalid number';
    JsonErrorControlCharacter: Reason := 'control character U+' + IntToHex(E.CodeUnit, 4) +
        ' must be escaped';
    JsonErrorInvalidEscape:
    begin
      Reason := 'invalid escape sequence';
      if E.CodeUnit >= 0 then
        Reason := Reason + ' ''\' + string(Char(E.CodeUnit)) + '''';
    end;
    JsonErrorInvalidUnicodeEscape: Reason := 'invalid unicode escape';
    JsonErrorUnpairedSurrogate: Reason := 'unpaired surrogate U+' + IntToHex(E.CodeUnit, 4);
    JsonErrorTooDeep: Reason := JsonDepthError(JsonDepthLimit(FOptions.MaxDepth));
    JsonErrorDuplicateKey: Reason := 'duplicate key ' + JsonQuote(E.Text, False, False, False);
    JsonErrorInvalidUtf8: Reason := 'invalid UTF-8 byte sequence';
    JsonErrorTooManyBytes: Reason := 'input exceeds the maximum of ' + IntToStr(FOptions.MaxBytes) +
        ' bytes';
  else
    Reason := 'invalid JSON text';
  end;
  FKind := 0;
  FTokenType := TJsonToken.None;
  TJsonParseErrorAccess.RaiseError(Reason, E.Path, E.Line, E.Column, E.Offset);
end;

// Makes the token Index of the batch the current one. It only updates integer fields (the text
// is looked up when Text is read), so that Read can be inlined into its callers.
{$IFOPT Q+} {$DEFINE READ_Q_ON}
  {$Q-}
{$ENDIF}
{$IFOPT R+} {$DEFINE READ_R_ON}
  {$R-}
{$ENDIF}
procedure TJsonTextReader.Take(Index: Integer);
begin
  FIndex := Index;
  var Kind := FKinds[Index];
  FKind := Kind;
  if Kind = JsonKindTrue then
    FTokenType := TJsonToken.Boolean
  else
    FTokenType := TJsonToken(Kind);
  // The nesting is limited and the texts are fewer than the tokens, so none of these overflows
  if Kind <= JsonKindStartArray then
  begin
    FTokenDepth := FOpen;
    Inc(FOpen);
  end
  else if Kind >= JsonKindEndObject then
  begin
    if Kind <> JsonKindTrue then
      Dec(FOpen);
    FTokenDepth := FOpen;
  end
  else
  begin
    FTokenDepth := FOpen;
    if Kind <= JsonKindString then
    begin
      FTextOf := FTextIndex;
      Inc(FTextIndex);
    end;
  end;
end;

function TJsonTextReader.Read: Boolean;
begin
  // FIndex < FKindCount <= MaxInt
  var Index := FIndex + 1;
  if Index >= FKindCount then
    Exit(NextBatch);
  Take(Index);
  Result := True;
end;
{$IFDEF READ_Q_ON}
  {$Q+} {$UNDEF READ_Q_ON}
{$ENDIF}
{$IFDEF READ_R_ON}
  {$R+} {$UNDEF READ_R_ON}
{$ENDIF}

// Read at the end of a batch: the first token of the next one, or False at the end.
function TJsonTextReader.NextBatch: Boolean;
begin
  if FDone or not Fill then
  begin
    FKind := 0;
    FTokenType := TJsonToken.None;
    FTokenDepth := 0;
    Exit(False);
  end;
  Take(0);
  Result := True;
end;

function TJsonTextReader.GetText: string;
begin
  case FKind of
    JsonKindPropertyName..JsonKindString: Result := FTexts[FTextOf];
    JsonKindBoolean: Result := 'false';
    JsonKindNull: Result := 'null';
    JsonKindTrue: Result := 'true';
  else
    Result := '';
  end;
end;

procedure TJsonTextReader.Skip;
begin
  if TokenType = TJsonToken.PropertyName then
    Read;
  var EndToken: TJsonToken;
  case TokenType of
    TJsonToken.StartObject: EndToken := TJsonToken.EndObject;
    TJsonToken.StartArray: EndToken := TJsonToken.EndArray;
  else
    Exit;
  end;
  var StartDepth := FTokenDepth;
  repeat
    Read;
  until (TokenType = EndToken) and (FTokenDepth = StartDepth);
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
  case TokenType of
    TJsonToken.PropertyName, TJsonToken.&String: Result := TValue.From<string>(Text);
    TJsonToken.Boolean: Result := TValue.From<Boolean>(Text = 'true');
    TJsonToken.Integer: Result := JsonIntegerValue(Text);
    TJsonToken.Float:
    begin
      var Number := StrToFloat(Text);
      // Infinity is the only nonfinite result permitted by the number grammar.
      if IsInfinite(Number) then
        raise EJSONException.Create('JSON number ' + Text + ' is out of range for `Double`');
      Result := TValue.From<Double>(Number);
    end;
  else
    Result := TValue.Empty;
  end;
end;

function TJsonTextReader.GetPath: string;
begin
  if FKind = 0 then
    Exit('');
  Result := FScanner.TokenPath(FIndex);
end;

function TJsonTextReader.GetLine: Integer;
begin
  if FKind = 0 then
    Exit(FScanner.Line);
  Result := FScanner.TokenLine(FIndex);
end;

function TJsonTextReader.GetColumn: Integer;
begin
  if FKind = 0 then
    Exit(FScanner.Column);
  Result := FScanner.TokenColumn(FIndex);
end;

function TJsonTextReader.GetOffset: Int64;
begin
  if FKind = 0 then
    Exit(FScanner.Offset);
  Result := FScanner.TokenOffset(FIndex);
end;
