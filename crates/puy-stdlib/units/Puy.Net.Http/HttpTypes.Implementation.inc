function IsAsciiLetter(C: Char): Boolean;
begin
  Result := (C >= 'A') and (C <= 'Z') or (C >= 'a') and (C <= 'z');
end;

function IsDigit(C: Char): Boolean;
begin
  Result := (C >= '0') and (C <= '9');
end;

function AsciiLower(C: Char): Char;
begin
  if (C >= 'A') and (C <= 'Z') then
    Exit(Chr(Ord(C) + 32));
  Result := C;
end;

function SameAscii(const A, B: string): Boolean;
begin
  if Length(A) <> Length(B) then
    Exit(False);
  for var I := 1 to Length(A) do
    if AsciiLower(A[I]) <> AsciiLower(B[I]) then
      Exit(False);
  Result := True;
end;

function IsToken(const S: string): Boolean;
begin
  if S = '' then
    Exit(False);
  for var C in S do
    case C of
      '0'..'9', 'A'..'Z', 'a'..'z', '!', '#', '$', '%', '&', '''', '*', '+',
        '-', '.', '^', '_', '`', '|', '~': ;
    else
      Exit(False);
    end;
  Result := True;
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

procedure CheckHeaderName(const Name: string);
begin
  if Name = '' then
    raise EArgumentException.Create('an HTTP header name must not be empty');
  if not IsToken(Name) then
    raise EArgumentException.Create('`' + Name + '` is not a valid HTTP header name');
end;

procedure CheckHeaderValue(const Name, Value: string);
begin
  for var C in Value do
    if (C = #0) or (C = #10) or (C = #13) then
      raise EArgumentException.Create('the value of the HTTP header `' + Name + '` contains CR, LF or NUL');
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

function THttpHeaders.FindName(const Name: string): Integer;
begin
  for var I := 0 to FCount - 1 do
    if SameAscii(FFields[I].Name, Name) then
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

function THttpHeaders.Contains(const Name: string): Boolean;
begin
  CheckHeaderName(Name);
  Result := FindName(Name) >= 0;
end;

function THttpHeaders.Value(const Name: string): string;
begin
  CheckHeaderName(Name);
  var Index := FindName(Name);
  if Index < 0 then
    Exit('');
  Result := FFields[Index].Value;
end;

function THttpHeaders.Values(const Name: string): TArray<string>;
begin
  CheckHeaderName(Name);
  var N := 0;
  for var I := 0 to FCount - 1 do
    if SameAscii(FFields[I].Name, Name) then
      Inc(N);
  SetLength(Result, N);
  N := 0;
  for var I := 0 to FCount - 1 do
    if SameAscii(FFields[I].Name, Name) then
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
  for var Line in Headers.Values('Connection') do
  begin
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
