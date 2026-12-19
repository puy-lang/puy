function IsAsciiLetter(C: Char): Boolean;
begin
  Result := (C >= 'A') and (C <= 'Z') or (C >= 'a') and (C <= 'z');
end;

function IsDigit(C: Char): Boolean;
begin
  Result := (C >= '0') and (C <= '9');
end;

// Equal after folding ASCII letters. SameText folds the same way in one instruction; on strings
// of different lengths the comparison of the lengths is cheaper than the instruction.
function SameAscii(const A, B: string): Boolean;
begin
  Result := (Length(A) = Length(B)) and SameText(A, B);
end;

function IsToken(const S: string): Boolean;
begin
  if S = '' then
    Exit(False);
  for var C in S do
    case C of
      '0'..'9', 'A'..'Z', 'a'..'z', '!', '#', '$', '%', '&', '''', '*', '+', '-', '.', '^', '_', '`', '|', '~': ;
    else
      Exit(False);
    end;
  Result := True;
end;

function IsHttpToken(const S: string): Boolean;
begin
  Result := IsToken(S);
end;

function IsTarget(const S: string): Boolean;
begin
  if S = '' then
    Exit(False);
  for var C in S do
    if (Ord(C) < $21) or (Ord(C) > $7E) then
      Exit(False);
  Result := True;
end;

function HasControl(const S: string): Boolean;
begin
  for var C in S do
    if ((Ord(C) < 32) and (C <> #9)) or (C = #127) then
      Exit(True);
  Result := False;
end;

function HexDigit(C: Char): Integer;
begin
  case C of
    '0'..'9': Result := Ord(C) - Ord('0');
    'A'..'F': Result := Ord(C) - Ord('A') + 10;
    'a'..'f': Result := Ord(C) - Ord('a') + 10;
  else
    Result := -1;
  end;
end;

function TrimOWS(const S: string): string;
begin
  var First := 1;
  var Last := Length(S);
  while (First <= Last) and ((S[First] = ' ') or (S[First] = #9)) do
    Inc(First);
  while (Last >= First) and ((S[Last] = ' ') or (S[Last] = #9)) do
    Dec(Last);
  Result := Copy(S, First, Last - First + 1);
end;

// Returns the next comma-delimited element, including an empty element.
function NextListItem(const S: string; var Start: Integer): string;
begin
  var Stop := PosEx(',', S, Start);
  if Stop = 0 then
    Stop := Length(S) + 1;
  Result := TrimOWS(Copy(S, Start, Stop - Start));
  Start := Stop + 1;
end;

function ReadDecimal(const S: string; Maximum: Int64; out Number: Int64): Boolean;
begin
  Number := 0;
  if S = '' then
    Exit(False);
  for var C in S do
  begin
    if not IsDigit(C) then
      Exit(False);
    var Digit := Ord(C) - Ord('0');
    if Number > (Maximum - Digit) div 10 then
      Exit(False);
    Number := Number * 10 + Digit;
  end;
  Result := True;
end;

constructor EHttpProtocolError.Create(const Msg: string; StatusCode: Integer);
begin
  inherited Create(Msg);
  ErrorKind := TIOErrorKind.ekOther;
  FStatusCode := StatusCode;
end;

class function THttpStatus.ReasonPhrase(Code: Integer): string;
begin
  case Code of
    100: Result := 'Continue';
    SwitchingProtocols: Result := 'Switching Protocols';
    OK: Result := 'OK';
    Created: Result := 'Created';
    Accepted: Result := 'Accepted';
    NoContent: Result := 'No Content';
    PartialContent: Result := 'Partial Content';
    MovedPermanently: Result := 'Moved Permanently';
    Found: Result := 'Found';
    SeeOther: Result := 'See Other';
    NotModified: Result := 'Not Modified';
    TemporaryRedirect: Result := 'Temporary Redirect';
    PermanentRedirect: Result := 'Permanent Redirect';
    BadRequest: Result := 'Bad Request';
    Unauthorized: Result := 'Unauthorized';
    Forbidden: Result := 'Forbidden';
    NotFound: Result := 'Not Found';
    MethodNotAllowed: Result := 'Method Not Allowed';
    RequestTimeout: Result := 'Request Timeout';
    Conflict: Result := 'Conflict';
    Gone: Result := 'Gone';
    LengthRequired: Result := 'Length Required';
    ContentTooLarge: Result := 'Content Too Large';
    URITooLong: Result := 'URI Too Long';
    UnsupportedMediaType: Result := 'Unsupported Media Type';
    RangeNotSatisfiable: Result := 'Range Not Satisfiable';
    ExpectationFailed: Result := 'Expectation Failed';
    TooManyRequests: Result := 'Too Many Requests';
    RequestHeaderFieldsTooLarge: Result := 'Request Header Fields Too Large';
    InternalServerError: Result := 'Internal Server Error';
    NotImplemented: Result := 'Not Implemented';
    BadGateway: Result := 'Bad Gateway';
    ServiceUnavailable: Result := 'Service Unavailable';
    GatewayTimeout: Result := 'Gateway Timeout';
    HTTPVersionNotSupported: Result := 'HTTP Version Not Supported';
  else
    Result := '';
  end;
end;

class function THttpLimits.ServerDefault: THttpLimits;
begin
  Result := Default(THttpLimits);
  Result.MaxStartLine := 8192;
  Result.MaxHeaderLine := 8192;
  Result.MaxHeaderBytes := 65536;
  Result.MaxHeaderCount := 100;
  Result.MaxChunkLine := 4096;
  Result.MaxBodySize := 10485760;
end;

class function THttpLimits.ClientDefault: THttpLimits;
begin
  Result := ServerDefault;
  Result.MaxBodySize := -1;
end;

// The length of a part of the text of a parsed head that is 255 or more (THttpParsed of
// Puy.Net.Http.Native): the four bytes after the byte 255 at Span - 1, least significant first.
// Moves Span past them.
function LongPart(const Spans: TBytes; var Span: Integer): Integer;
begin
  Result := Spans[Span] or (Spans[Span + 1] shl 8) or (Spans[Span + 2] shl 16) or
      (Spans[Span + 3] shl 24);
  Inc(Span, 4);
end;

// The next part of the text of a parsed head: the characters of Text from Pos on, as many as
// the length at the byte Span of Spans says. Moves Span and Pos past it. A length below 255 is
// one byte; 255 is followed by the four bytes of the length (LongPart).
function NextPart(const Text: string; const Spans: TBytes; var Span, Pos: Integer): string;
begin
  var Len: Integer := Spans[Span];
  Inc(Span);
  if Len = 255 then
    Len := LongPart(Spans, Span);
  Result := Copy(Text, Pos, Len);
  Inc(Pos, Len);
end;

procedure CheckHeaderName(const Name: string);
begin
  if Name = '' then
    raise EArgumentException.Create('an HTTP header name must not be empty');
  if not IsToken(Name) then
    raise EArgumentException.Create('`' + Name + '` is not a valid HTTP header name');
end;

procedure CheckHeaderValue(const Name, Value: string);
begin
  // Pos looks in one instruction; a loop over the characters takes several for each
  if (Pos(#13, Value) > 0) or (Pos(#10, Value) > 0) or (Pos(#0, Value) > 0) then
    raise EArgumentException.Create(
      'the value of the HTTP header `' + Name + '` contains CR, LF or NUL'
    );
end;

constructor THttpHeaders.Create;
begin
  inherited Create;
end;

function THttpHeaders.FieldAt(Index: Integer): THttpHeader;
begin
  if (Index < 0) or (Index >= FCount) then
  begin
    var Prefix := 'index ' + IntToStr(Index) + ' is out of range';
    if FCount = 0 then
      raise EArgumentOutOfRangeException.Create(Prefix + ': the headers are empty');
    raise EArgumentOutOfRangeException.Create(Prefix + ' 0..' + IntToStr(FCount - 1));
  end;
  Result := FFields[Index];
end;

function THttpHeaders.GetName(Index: Integer): string;
begin
  Result := FieldAt(Index).Name;
end;

function THttpHeaders.GetItem(Index: Integer): string;
begin
  Result := FieldAt(Index).Value;
end;

// The lengths are compared first: most names differ in length, and then no call is made.
function THttpHeaders.FindName(const Name: string): Integer;
begin
  var Len := Length(Name);
  for var I := 0 to FCount - 1 do
    if (Length(FFields[I].Name) = Len) and SameText(FFields[I].Name, Name) then
      Exit(I);
  Result := -1;
end;

procedure THttpHeaders.AddField(const Name, Value: string);
begin
  if FCount = Length(FFields) then
    SetLength(FFields, Max(4, FCount + FCount div 2));
  FFields[FCount].Name := Name;
  FFields[FCount].Value := Value;
  Inc(FCount);
  Inc(FRevision);
end;

// Replaces the fields with the header lines THttpReader parsed, already checked: the names and
// values alternate in Text from the character Pos on, with their lengths in Spans from the byte
// Span on (NextPart). The lengths come from the parse that made Text, so the ranges hold:
// written without range and overflow checks.
{$IFOPT Q+} {$DEFINE PARTS_Q_ON}
  {$Q-}
{$ENDIF}
{$IFOPT R+} {$DEFINE PARTS_R_ON}
  {$R-}
{$ENDIF}
procedure THttpHeaders.AssignParts(const Text: string; const Spans: TBytes; Span, Pos: Integer);
begin
  // Each length takes a byte at least: Count is a bound, and the loop stops at the end
  SetLength(FFields, (Length(Spans) - Span) div 2);
  var Count := 0;
  // NextPart written out: a call for each part is a large share of the cost of a head
  var Len: Integer;
  while Span < Length(Spans) do
  begin
    Len := Spans[Span];
    Inc(Span);
    if Len = 255 then
      Len := LongPart(Spans, Span);
    FFields[Count].Name := Copy(Text, Pos, Len);
    Inc(Pos, Len);
    Len := Spans[Span];
    Inc(Span);
    if Len = 255 then
      Len := LongPart(Spans, Span);
    FFields[Count].Value := Copy(Text, Pos, Len);
    Inc(Pos, Len);
    Inc(Count);
  end;
  SetLength(FFields, Count);
  FCount := Count;
  Inc(FRevision);
end;
{$IFDEF PARTS_Q_ON}
  {$Q+} {$UNDEF PARTS_Q_ON}
{$ENDIF}
{$IFDEF PARTS_R_ON}
  {$R+} {$UNDEF PARTS_R_ON}
{$ENDIF}

procedure THttpHeaders.Add(const Name, Value: string);
begin
  CheckHeaderName(Name);
  CheckHeaderValue(Name, Value);
  AddField(Name, Value);
end;

// Compacts the original order in a single pass, replacing only the first match.
procedure THttpHeaders.ChangeFields(const Name, Value: string; Replace: Boolean);
begin
  var First := FindName(Name);
  if First < 0 then
  begin
    if Replace then
      AddField(Name, Value);
    Exit;
  end;
  var Dest := First;
  if Replace then
  begin
    FFields[Dest].Name := Name;
    FFields[Dest].Value := Value;
    Inc(Dest);
  end;
  for var I := First + 1 to FCount - 1 do
    if not SameAscii(FFields[I].Name, Name) then
    begin
      FFields[Dest] := FFields[I];
      Inc(Dest);
    end;
  for var I := Dest to FCount - 1 do
    FFields[I] := Default(THttpHeader);
  FCount := Dest;
  Inc(FRevision);
end;

procedure THttpHeaders.SetValue(const Name, Value: string);
begin
  CheckHeaderName(Name);
  CheckHeaderValue(Name, Value);
  ChangeFields(Name, Value, True);
end;

procedure THttpHeaders.Remove(const Name: string);
begin
  CheckHeaderName(Name);
  ChangeFields(Name, '', False);
end;

procedure THttpHeaders.Clear;
begin
  if FCount = 0 then
    Exit;
  FFields := nil;
  FCount := 0;
  Inc(FRevision);
end;

// The look-ups check the name only when no field has it: every field name is a token, and
// folding ASCII letters keeps a token a token and anything else not one, so a name that
// matches a field is valid.
function THttpHeaders.Contains(const Name: string): Boolean;
begin
  Result := FindName(Name) >= 0;
  if not Result then
    CheckHeaderName(Name);
end;

function THttpHeaders.Value(const Name: string): string;
begin
  var Index := FindName(Name);
  if Index < 0 then
  begin
    CheckHeaderName(Name);
    Exit('');
  end;
  Result := FFields[Index].Value;
end;

function THttpHeaders.ListItems(const Name: string): TArray<string>;
begin
  Result := nil;
  for var Line in Values(Name) do
  begin
    var Start := 1;
    while Start <= Length(Line) do
    begin
      var Item := NextListItem(Line, Start);
      if Item <> '' then
        Result := Result + [Item];
    end;
  end;
end;

function THttpHeaders.Values(const Name: string): TArray<string>;
begin
  var First := FindName(Name);
  if First < 0 then
  begin
    CheckHeaderName(Name);
    Exit(nil);
  end;
  var Len := Length(Name);
  var N := 1;
  for var I := First + 1 to FCount - 1 do
    if (Length(FFields[I].Name) = Len) and SameText(FFields[I].Name, Name) then
      Inc(N);
  SetLength(Result, N);
  Result[0] := FFields[First].Value;
  N := 1;
  for var I := First + 1 to FCount - 1 do
    if (Length(FFields[I].Name) = Len) and SameText(FFields[I].Name, Name) then
    begin
      Result[N] := FFields[I].Value;
      Inc(N);
    end;
end;

function THttpHeaders.Count: Integer;
begin
  Result := FCount;
end;

function THttpHeaders.GetEnumerator: THttpHeadersEnumerator;
begin
  Result := THttpHeadersEnumerator.Create;
  Result.FHeaders := Self;
  Result.FIndex := -1;
  Result.FRevision := FRevision;
end;

function THttpHeadersEnumerator.MoveNext: Boolean;
begin
  if FHeaders.FRevision <> FRevision then
    raise EInvalidOperation.Create('the headers were changed during enumeration');
  if FIndex < FHeaders.Count then
    Inc(FIndex);
  Result := FIndex < FHeaders.Count;
end;

function THttpHeadersEnumerator.GetCurrent: THttpHeader;
begin
  Result := FHeaders.FieldAt(FIndex);
end;

function ConnectionKeepAlive(Version: THttpVersion; const Headers: THttpHeaders): Boolean;
begin
  Result := Version = THttpVersion.Http11;
  // The fields in place of Values('Connection'): no array, and the name is known to be valid
  for var I := 0 to Headers.FCount - 1 do
    if SameAscii(Headers.FFields[I].Name, 'Connection') then
    begin
      var Line := Headers.FFields[I].Value;
      var Start := 1;
      while Start <= Length(Line) do
      begin
        var Item := NextListItem(Line, Start);
        if SameAscii(Item, 'close') then
          Exit(False);
        if SameAscii(Item, 'keep-alive') then
          Result := True;
      end;
    end;
end;

constructor THttpRequestHead.Create;
begin
  inherited Create;
  FMethod := 'GET';
  FTarget := '/';
  FVersion := THttpVersion.Http11;
  FHeaders := THttpHeaders.Create;
end;

function THttpRequestHead.KeepAlive: Boolean;
begin
  Result := ConnectionKeepAlive(FVersion, FHeaders);
end;

constructor THttpResponseHead.Create;
begin
  inherited Create;
  FVersion := THttpVersion.Http11;
  FStatusCode := THttpStatus.OK;
  FHeaders := THttpHeaders.Create;
end;

function THttpResponseHead.KeepAlive: Boolean;
begin
  Result := ConnectionKeepAlive(FVersion, FHeaders);
end;
