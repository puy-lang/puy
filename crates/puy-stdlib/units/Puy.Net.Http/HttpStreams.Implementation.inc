const
  HttpBufferSize = 16384;
  MaxDiscardBytes = 262144;
  CRLF = #13#10;
  ContentLengthName = 'Content-Length';
  TransferEncodingName = 'Transfer-Encoding';
  BadRequestLine = 'the HTTP request line is malformed';
  BadStatusLine = 'the HTTP status line is malformed';
  BrokenHead = 'the connection closed in the middle of the HTTP message head';
  BrokenChunk = 'the message body ended before the last chunk';
  BadLineEnding = 'the HTTP message has a line that does not end with CRLF';
  PendingBody = 'the previous HTTP message body has not been read to the end';

type
  TBodyFraming = (NoBody, FixedLength, ChunkedBody, UntilEof);

  THttpBodyStream = class(TStream)
  protected
    FClosed: Boolean;
    procedure CheckOpen;
    function GetCanSeek: Boolean; override;
    procedure SetSize(const NewSize: Int64); override;
  public
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

  THttpReadBody = class(THttpBodyStream)
  private
    FReader: THttpReader;
    FFraming: TBodyFraming;
    FRemaining: Int64;
    FReceived: Int64;
    FDone: Boolean;
    FChunkEnding: Boolean;
    FFailed: Boolean;
    procedure Finish;
    procedure PrepareChunk;
    function ReadPayload(var Buffer: TBytes; Offset, Count: Integer): Integer;
    function ReadDataInternal(var Buffer: TBytes; Offset, Count: Integer): Integer;
  public
    constructor Create(const Reader: THttpReader; Framing: TBodyFraming; BodyLength: Int64);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    procedure Close; override;
    function Discard: Boolean;
  end;

  THttpWriteBody = class(THttpBodyStream)
  private
    FWriter: THttpWriter;
    FFraming: TBodyFraming;
    FLength: Int64;
    FWritten: Int64;
    procedure CheckWritable;
    procedure WriteChunk(const Buffer: TBytes; Offset, Count: Integer);
  public
    constructor Create(const Writer: THttpWriter; Framing: TBodyFraming; BodyLength: Int64);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    procedure Close; override;
  end;

function VersionText(Version: THttpVersion): string;
begin
  if Version = THttpVersion.Http10 then
    Exit('HTTP/1.0');
  Result := 'HTTP/1.1';
end;

function ParseVersion(const Version, BadLine: string): THttpVersion;
begin
  if Version = 'HTTP/1.1' then
    Exit(THttpVersion.Http11);
  if Version = 'HTTP/1.0' then
    Exit(THttpVersion.Http10);
  if (Length(Version) = 8) and (Copy(Version, 1, 5) = 'HTTP/') and
    IsDigit(Version[6]) and (Version[7] = '.') and IsDigit(Version[8]) and
    (Version <> 'HTTP/0.9') then
    raise EHttpProtocolError.Create('HTTP version `' + Version + '` is not supported',
      THttpStatus.HTTPVersionNotSupported);
  raise EHttpProtocolError.Create(BadLine);
end;

function StatusHasNoPayload(Code: Integer): Boolean;
begin
  Result := (Code div 100 = 1) or (Code = THttpStatus.NoContent);
end;

procedure ValidateFraming(const Headers: THttpHeaders; Version: THttpVersion;
  out BodyLength: Int64; out Chunked: Boolean);
begin
  var Lengths := Headers.Values(ContentLengthName);
  var Encodings := Headers.Values(TransferEncodingName);
  BodyLength := -1;
  Chunked := Length(Encodings) <> 0;
  if Length(Lengths) > 1 then
    raise EHttpProtocolError.Create('the HTTP message has more than one Content-Length');
  if Length(Lengths) = 1 then
  begin
    if not ReadDecimal(Lengths[0], High(Int64), BodyLength) then
      raise EHttpProtocolError.Create('the Content-Length `' + Lengths[0] + '` is not a valid length');
    if Chunked then
      raise EHttpProtocolError.Create('the HTTP message has both Content-Length and Transfer-Encoding');
  end;
  if not Chunked then
    Exit;
  if Version = THttpVersion.Http10 then
    raise EHttpProtocolError.Create('an HTTP/1.0 message must not use Transfer-Encoding');
  var Count := 0;
  for var Line in Encodings do
  begin
    var Start := 1;
    while Start <= Length(Line) do
    begin
      var Item := NextListItem(Line, Start);
      if Item <> '' then
      begin
        if not SameAscii(Item, 'chunked') then
          raise EHttpProtocolError.Create('the transfer coding `' + Item + '` is not supported',
            THttpStatus.NotImplemented);
        Inc(Count);
      end;
    end;
  end;
  if Count = 0 then
    raise EHttpProtocolError.Create('the Transfer-Encoding is empty');
  if Count > 1 then
    raise EHttpProtocolError.Create('the HTTP message applies chunked more than once');
end;

procedure BodyTooLarge(Limit: Int64);
begin
  raise EHttpProtocolError.Create('the HTTP message body is larger than ' + IntToStr(Limit) + ' bytes',
    THttpStatus.ContentTooLarge);
end;

procedure CheckLimit(const Field: string; Value, Minimum: Int64);
begin
  if Value < Minimum then
    raise EArgumentOutOfRangeException.Create('THttpLimits.' + Field + ' must be ' +
      IntToStr(Minimum) + ' or more');
end;

constructor THttpReader.Create(const Inner: TStream; const Limits: THttpLimits);
begin
  inherited Create;
  CheckLimit('MaxStartLine', Limits.MaxStartLine, 1);
  CheckLimit('MaxHeaderLine', Limits.MaxHeaderLine, 1);
  CheckLimit('MaxHeaderBytes', Limits.MaxHeaderBytes, 1);
  CheckLimit('MaxHeaderCount', Limits.MaxHeaderCount, 1);
  CheckLimit('MaxChunkLine', Limits.MaxChunkLine, 1);
  CheckLimit('MaxBodySize', Limits.MaxBodySize, -1);
  FInner := Inner;
  FLimits := Limits;
  SetLength(FBuffer, HttpBufferSize);
end;

function THttpReader.FillBuffer: Boolean;
begin
  if FStart = FStop then
  begin
    FStop := FInner.Read(FBuffer, Length(FBuffer));
    FStart := 0;
  end;
  Result := FStart < FStop;
end;

function THttpReader.ReadByte: Integer;
begin
  if not FillBuffer then
    Exit(-1);
  Result := FBuffer[FStart];
  Inc(FStart);
end;

function THttpReader.ReadBuffered(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Min(Count, FStop - FStart);
  BytesCopy(Buffer, Offset, FBuffer, FStart, Result);
  Inc(FStart, Result);
end;

// The return value counts bytes on the wire, including the CRLF. Zero is clean EOF.
function THttpReader.ReadLine(out Line: string; Limit: Integer; const TooLong, UnexpectedEnd: string;
  Status: Integer; AllowEof: Boolean): Int64;
begin
  var Bytes: TBytes := nil;
  var Count := 0;
  var B := ReadByte;
  while B <> 13 do
  begin
    if B = -1 then
    begin
      if AllowEof and (Count = 0) then
      begin
        Line := '';
        Exit(0);
      end;
      raise EHttpProtocolError.Create(UnexpectedEnd);
    end;
    if B = 10 then
      raise EHttpProtocolError.Create(BadLineEnding);
    if Count = Limit then
      raise EHttpProtocolError.Create(TooLong, Status);
    if Count = Length(Bytes) then
      SetLength(Bytes, Integer(Min(Int64(Limit), Max(Int64(64), Int64(Count) * 2))));
    Bytes[Count] := Byte(B);
    Inc(Count);
    B := ReadByte;
  end;
  var Next := ReadByte;
  if Next = -1 then
    raise EHttpProtocolError.Create(UnexpectedEnd);
  if Next <> 10 then
    raise EHttpProtocolError.Create(BadLineEnding);
  Line := TEncoding.UTF8.GetString(Bytes, 0, Count);
  Result := Int64(Count) + 2;
end;

function THttpReader.ReadStartLine(out Line: string; IsRequest: Boolean): Int64;
begin
  var TooLong := 'the HTTP status line is longer than ';
  if IsRequest then
    TooLong := 'the HTTP request line is longer than ';
  TooLong := TooLong + IntToStr(FLimits.MaxStartLine) + ' bytes';
  Result := ReadLine(Line, FLimits.MaxStartLine, TooLong, BrokenHead, THttpStatus.URITooLong, True);
  if IsRequest and (Result = 2) then
    Result := ReadLine(Line, FLimits.MaxStartLine, TooLong, BrokenHead, THttpStatus.URITooLong, False);
end;

procedure CheckHeaderBytes(Total: Int64; Limit: Integer);
begin
  if Total > Limit then
    raise EHttpProtocolError.Create('the HTTP message head is larger than ' + IntToStr(Limit) +
      ' bytes', THttpStatus.RequestHeaderFieldsTooLarge);
end;

// Passing nil validates trailers without storing them.
procedure THttpReader.ReadHeaders(const Headers: THttpHeaders; Total: Int64; const UnexpectedEnd: string);
begin
  CheckHeaderBytes(Total, FLimits.MaxHeaderBytes);
  var TooLong := 'an HTTP header line is longer than ' + IntToStr(FLimits.MaxHeaderLine) + ' bytes';
  var Count := 0;
  while True do
  begin
    var Line: string;
    Total := Total + ReadLine(Line, FLimits.MaxHeaderLine, TooLong, UnexpectedEnd,
      THttpStatus.RequestHeaderFieldsTooLarge, False);
    CheckHeaderBytes(Total, FLimits.MaxHeaderBytes);
    if Line = '' then
      Exit;
    if Count = FLimits.MaxHeaderCount then
      raise EHttpProtocolError.Create('the HTTP message has more than ' +
        IntToStr(FLimits.MaxHeaderCount) + ' headers', THttpStatus.RequestHeaderFieldsTooLarge);
    Inc(Count);
    if (Line[1] = ' ') or (Line[1] = #9) then
      raise EHttpProtocolError.Create('the HTTP message has an obsolete line folding');
    var Colon := Pos(':', Line);
    var Name := Copy(Line, 1, Colon - 1);
    if (Colon <= 1) or not IsToken(Name) then
      raise EHttpProtocolError.Create('the HTTP header line is malformed');
    var Value := TrimOWS(Copy(Line, Colon + 1, Length(Line)));
    if HasControl(Value) then
      raise EHttpProtocolError.Create('the HTTP header `' + Name + '` has a control character');
    if Headers <> nil then
      Headers.AddField(Name, Value);
  end;
end;

procedure THttpReader.CheckBodyFinished;
begin
  if FBodyPending then
    raise EInvalidOperation.Create(PendingBody);
  FHead := nil;
end;

function THttpReader.ReadRequestHead: THttpRequestHead;
begin
  CheckBodyFinished;
  var Line: string;
  var Total := ReadStartLine(Line, True);
  if Total = 0 then
    Exit(nil);
  var First := Pos(' ', Line);
  var Second := PosEx(' ', Line, First + 1);
  if (First <= 1) or (Second <= First + 1) then
    raise EHttpProtocolError.Create(BadRequestLine);
  var Method := Copy(Line, 1, First - 1);
  var Target := Copy(Line, First + 1, Second - First - 1);
  if not IsToken(Method) or not IsTarget(Target) then
    raise EHttpProtocolError.Create(BadRequestLine);
  var Version := ParseVersion(Copy(Line, Second + 1, Length(Line)), BadRequestLine);
  Result := THttpRequestHead.Create;
  Result.Method := Method;
  Result.Target := Target;
  Result.Version := Version;
  ReadHeaders(Result.Headers, Total, BrokenHead);
  ValidateFraming(Result.Headers, Version, FLength, FChunked);
  var Hosts := Result.Headers.Values('Host');
  if Length(Hosts) > 1 then
    raise EHttpProtocolError.Create('the HTTP request has more than one Host header');
  if (Version = THttpVersion.Http11) and (Length(Hosts) = 0) then
    raise EHttpProtocolError.Create('the HTTP/1.1 request has no Host header');
  FHead := Result;
  FBodyPending := FChunked or (FLength >= 0);
  FBodyOpened := False;
end;

function THttpReader.ReadResponseHead: THttpResponseHead;
begin
  CheckBodyFinished;
  var Line: string;
  var Total := ReadStartLine(Line, False);
  if Total = 0 then
    Exit(nil);
  var Space := Pos(' ', Line);
  var LastDigit := Space + 3;
  var Code: Int64;
  if (Space = 0) or (Length(Line) < LastDigit) or
    not ReadDecimal(Copy(Line, Space + 1, 3), 599, Code) or (Code < 100) then
    raise EHttpProtocolError.Create(BadStatusLine);
  var Reason := '';
  if Length(Line) > LastDigit then
  begin
    if Line[LastDigit + 1] <> ' ' then
      raise EHttpProtocolError.Create(BadStatusLine);
    Reason := Copy(Line, LastDigit + 2, Length(Line));
    if HasControl(Reason) then
      raise EHttpProtocolError.Create(BadStatusLine);
  end;
  var Version := ParseVersion(Copy(Line, 1, Space - 1), BadStatusLine);
  Result := THttpResponseHead.Create;
  Result.Version := Version;
  Result.StatusCode := Integer(Code);
  Result.ReasonPhrase := Reason;
  ReadHeaders(Result.Headers, Total, BrokenHead);
  ValidateFraming(Result.Headers, Version, FLength, FChunked);
  FHead := Result;
  FStatusCode := Result.StatusCode;
  FBodyPending := not StatusHasNoPayload(FStatusCode) and (FStatusCode <> THttpStatus.NotModified);
  FBodyOpened := False;
end;

function THttpReader.OpenBody(const Head: TRefObject; NoBody: Boolean): TStream;
begin
  if FBodyPending and ((Head <> FHead) or FBodyOpened) then
    raise EInvalidOperation.Create(PendingBody);
  if (Head = nil) or (Head <> FHead) or FBodyOpened then
    raise EInvalidOperation.Create('the head is not available for opening a body');
  var Framing := TBodyFraming.NoBody;
  if not NoBody then
  begin
    if FChunked then
      Framing := TBodyFraming.ChunkedBody
    else if FLength >= 0 then
    begin
      if (FLimits.MaxBodySize >= 0) and (FLength > FLimits.MaxBodySize) then
        BodyTooLarge(FLimits.MaxBodySize);
      Framing := TBodyFraming.FixedLength;
    end
    else
      Framing := TBodyFraming.UntilEof;
  end;
  var Body := THttpReadBody.Create(Self, Framing, FLength);
  FBodyPending := not Body.FDone;
  FBodyOpened := True;
  Result := Body;
end;

function THttpReader.OpenRequestBody(const Head: THttpRequestHead): TStream;
begin
  Result := OpenBody(Head, not FChunked and (FLength < 0));
end;

function THttpReader.OpenResponseBody(const Head: THttpResponseHead; const RequestMethod: string): TStream;
begin
  Result := OpenBody(Head, (RequestMethod = 'HEAD') or StatusHasNoPayload(FStatusCode) or
    (FStatusCode = THttpStatus.NotModified) or ((RequestMethod = 'CONNECT') and (FStatusCode div 100 = 2)));
end;

function THttpReader.DiscardBody(const Body: TStream): Boolean;
begin
  if Body is THttpReadBody then
  begin
    var ReadBody := THttpReadBody(Body);
    if ReadBody.FReader = Self then
      Exit(ReadBody.Discard);
  end;
  raise EArgumentException.Create('the body was not opened by this reader');
end;

procedure THttpBodyStream.CheckOpen;
begin
  if FClosed then
    raise EStreamError.Create('the stream is closed');
end;

function THttpBodyStream.GetCanSeek: Boolean;
begin
  Result := False;
end;

procedure THttpBodyStream.SetSize(const NewSize: Int64);
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function THttpBodyStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

constructor THttpReadBody.Create(const Reader: THttpReader; Framing: TBodyFraming; BodyLength: Int64);
begin
  inherited Create;
  FReader := Reader;
  FFraming := Framing;
  FDone := (Framing = TBodyFraming.NoBody) or ((Framing = TBodyFraming.FixedLength) and (BodyLength = 0));
  if Framing = TBodyFraming.FixedLength then
    FRemaining := BodyLength;
end;

procedure THttpReadBody.Finish;
begin
  FDone := True;
  FReader.FBodyPending := False;
end;

function ParseChunkSize(const Line: string): Int64;
begin
  var Stop := Pos(';', Line);
  if Stop = 0 then
    Stop := Length(Line) + 1;
  var SizeText := Copy(Line, 1, Stop - 1);
  if SizeText = '' then
    raise EHttpProtocolError.Create('the HTTP chunk size `` is not valid');
  for var C in SizeText do
    if HexDigit(C) < 0 then
      raise EHttpProtocolError.Create('the HTTP chunk size `' + SizeText + '` is not valid');
  Result := 0;
  for var C in SizeText do
  begin
    var Digit := HexDigit(C);
    if Result > (High(Int64) - Digit) div 16 then
      raise EHttpProtocolError.Create('the HTTP chunk size `' + SizeText + '` is too large');
    Result := Result * 16 + Digit;
  end;
end;

procedure THttpReadBody.PrepareChunk;
begin
  if FDone or (FRemaining > 0) then
    Exit;
  if FChunkEnding then
  begin
    if (FReader.ReadByte <> 13) or (FReader.ReadByte <> 10) then
      raise EHttpProtocolError.Create('an HTTP chunk does not end with CRLF');
  end;
  var Limit := FReader.FLimits.MaxChunkLine;
  var Line: string;
  FReader.ReadLine(Line, Limit, 'an HTTP chunk size line is longer than ' + IntToStr(Limit) + ' bytes',
    BrokenChunk, THttpStatus.BadRequest, False);
  FRemaining := ParseChunkSize(Line);
  if FRemaining = 0 then
  begin
    FReader.ReadHeaders(nil, 0, BrokenChunk);
    Finish;
  end
  else
    FChunkEnding := True;
end;

function THttpReadBody.ReadPayload(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if FDone or (Count = 0) then
    Exit(0);
  if FFraming = TBodyFraming.ChunkedBody then
    PrepareChunk;
  if FDone then
    Exit(0);
  if not FReader.FillBuffer then
  begin
    case FFraming of
      TBodyFraming.FixedLength: raise EHttpProtocolError.Create('the message body ended before Content-Length');
      TBodyFraming.ChunkedBody: raise EHttpProtocolError.Create(BrokenChunk);
    end;
    Finish;
    Exit(0);
  end;
  if FFraming <> TBodyFraming.UntilEof then
    Count := Integer(Min(Int64(Count), FRemaining));
  Count := Min(Count, FReader.FStop - FReader.FStart);
  var Limit := FReader.FLimits.MaxBodySize;
  if (Limit >= 0) and (Int64(Count) > Limit - FReceived) then
    BodyTooLarge(Limit);
  Result := FReader.ReadBuffered(Buffer, Offset, Count);
  if Limit >= 0 then
    FReceived := FReceived + Result;
  if FFraming <> TBodyFraming.UntilEof then
    FRemaining := FRemaining - Result;
  if (FFraming = TBodyFraming.FixedLength) and (FRemaining = 0) then
    Finish;
end;

function THttpReadBody.ReadDataInternal(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if FFailed then
    raise EStreamError.Create('the HTTP body is broken: an earlier read failed');
  try
    Result := ReadPayload(Buffer, Offset, Count);
  except
    FFailed := True;
    raise;
  end;
end;

function THttpReadBody.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckOpen;
  CheckBufferRange(Buffer, Offset, Count);
  Result := ReadDataInternal(Buffer, Offset, Count);
end;

function THttpReadBody.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckOpen;
  raise EStreamError.Create('the HTTP body is read-only');
end;

procedure THttpReadBody.Close;
begin
  FClosed := True;
end;

function THttpReadBody.Discard: Boolean;
begin
  if FFraming = TBodyFraming.UntilEof then
    Exit(False);
  if FDone then
    Exit(True);
  var Bytes: TBytes;
  SetLength(Bytes, HttpBufferSize);
  var Budget := MaxDiscardBytes;
  while (Budget > 0) and not FDone do
    Budget := Budget - ReadDataInternal(Bytes, 0, Min(Budget, Length(Bytes)));
  if (FFraming = TBodyFraming.ChunkedBody) and not FDone then
  begin
    // At the exact limit, inspect the chunk boundary without taking another payload byte.
    try
      PrepareChunk;
    except
      FFailed := True;
      raise;
    end;
  end;
  Result := FDone;
end;

constructor THttpWriter.Create(const Inner: TStream);
begin
  inherited Create;
  FInner := Inner;
end;

procedure THttpWriter.CheckCanWrite(BodyLength: Int64);
begin
  case FState of
    TState.WritingHead:
      raise EInvalidOperation.Create('the HTTP message head is being written');
    TState.BodyOpen:
      raise EInvalidOperation.Create('the previous HTTP message body has not been closed');
    TState.Broken:
      raise EStreamError.Create('the HTTP writer is broken: an earlier write failed');
  end;
  if BodyLength < -1 then
    raise EArgumentOutOfRangeException.Create('the HTTP body length must be -1 or more');
end;

function THttpWriter.WriteHead(const StartLine: string; const Headers: THttpHeaders;
  Version: THttpVersion; BodyLength: Int64; NoBody, WriteLength: Boolean): TStream;
begin
  var Text := StartLine + CRLF;
  for var Header in Headers do
    if not SameAscii(Header.Name, ContentLengthName) and not SameAscii(Header.Name, TransferEncodingName) then
      Text := Text + Header.Name + ': ' + Header.Value + CRLF;
  var Framing := TBodyFraming.NoBody;
  if WriteLength then
    Text := Text + ContentLengthName + ': ' + IntToStr(BodyLength) + CRLF;
  if not NoBody then
  begin
    if WriteLength then
      Framing := TBodyFraming.FixedLength
    else if Version = THttpVersion.Http11 then
    begin
      Framing := TBodyFraming.ChunkedBody;
      Text := Text + TransferEncodingName + ': chunked' + CRLF;
    end
    else
      Framing := TBodyFraming.UntilEof;
  end;
  var Bytes := TEncoding.UTF8.GetBytes(Text + CRLF);
  Result := THttpWriteBody.Create(Self, Framing, BodyLength);
  FState := TState.WritingHead;
  try
    FInner.WriteBuffer(Bytes, Length(Bytes));
  except
    // The transport may already have accepted part of the head.
    FState := TState.Broken;
    raise;
  end;
  FState := TState.BodyOpen;
end;

function THttpWriter.WriteRequestHead(const Head: THttpRequestHead; BodyLength: Int64): TStream;
begin
  CheckCanWrite(BodyLength);
  var Method := Head.Method;
  var Target := Head.Target;
  if not IsToken(Method) then
    raise EArgumentException.Create('`' + Method + '` is not a valid HTTP method');
  if not IsTarget(Target) then
    raise EArgumentException.Create('`' + Target + '` is not a valid HTTP request target');
  if (BodyLength < 0) and (Head.Version = THttpVersion.Http10) then
    raise EArgumentException.Create('an HTTP/1.0 request needs a known body length');
  var NoBody := (BodyLength = 0) and (Method <> 'POST') and (Method <> 'PUT') and (Method <> 'PATCH');
  Result := WriteHead(Method + ' ' + Target + ' ' + VersionText(Head.Version), Head.Headers,
    Head.Version, BodyLength, NoBody, (BodyLength >= 0) and not NoBody);
end;

function THttpWriter.WriteResponseHead(const Head: THttpResponseHead; BodyLength: Int64;
  const RequestMethod: string): TStream;
begin
  CheckCanWrite(BodyLength);
  var Code := Head.StatusCode;
  if (Code < 100) or (Code > 599) then
    raise EArgumentOutOfRangeException.Create('the HTTP status code ' + IntToStr(Code) + ' is not in 100..599');
  var Reason := Head.ReasonPhrase;
  if HasControl(Reason) then
    raise EArgumentException.Create('the HTTP reason phrase contains a control character');
  if Reason = '' then
    Reason := THttpStatus.ReasonPhrase(Code);
  var Forbidden := StatusHasNoPayload(Code);
  var NoBody := Forbidden or (Code = THttpStatus.NotModified) or (RequestMethod = 'HEAD');
  Result := WriteHead(VersionText(Head.Version) + ' ' + IntToStr(Code) + ' ' + Reason,
    Head.Headers, Head.Version, BodyLength, NoBody, (BodyLength >= 0) and not Forbidden);
end;

constructor THttpWriteBody.Create(const Writer: THttpWriter; Framing: TBodyFraming; BodyLength: Int64);
begin
  inherited Create;
  FWriter := Writer;
  FFraming := Framing;
  FLength := BodyLength;
end;

procedure THttpWriteBody.CheckWritable;
begin
  CheckOpen;
  if FWriter.FState = THttpWriter.TState.Broken then
    raise EStreamError.Create('the HTTP body is broken: an earlier write failed');
end;

procedure THttpWriteBody.WriteChunk(const Buffer: TBytes; Offset, Count: Integer);
begin
  var Prefix := TEncoding.UTF8.GetBytes(LowerCase(IntToHex(Count, 1)) + CRLF);
  var Bytes: TBytes;
  SetLength(Bytes, Length(Prefix) + Count + 2);
  BytesCopy(Bytes, 0, Prefix, 0, Length(Prefix));
  BytesCopy(Bytes, Length(Prefix), Buffer, Offset, Count);
  Bytes[Length(Bytes) - 2] := 13;
  Bytes[Length(Bytes) - 1] := 10;
  FWriter.FInner.WriteBuffer(Bytes, Length(Bytes));
end;

function THttpWriteBody.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckOpen;
  raise EStreamError.Create('the HTTP body is write-only');
end;

function THttpWriteBody.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckWritable;
  CheckBufferRange(Buffer, Offset, Count);
  if Count = 0 then
    Exit(0);
  case FFraming of
    TBodyFraming.NoBody: raise EStreamError.Create('the HTTP message has no body');
    TBodyFraming.FixedLength:
      if Count > FLength - FWritten then
        raise EStreamError.Create('the HTTP body is longer than its Content-Length of ' +
          IntToStr(FLength) + ' bytes');
  end;
  try
    case FFraming of
      TBodyFraming.ChunkedBody: WriteChunk(Buffer, Offset, Count);
      TBodyFraming.UntilEof: Exit(FWriter.FInner.Write(Buffer, Offset, Count));
      TBodyFraming.FixedLength:
        begin
          Result := FWriter.FInner.Write(Buffer, Offset, Count);
          FWritten := FWritten + Result;
          Exit;
        end;
    end;
  except
    FWriter.FState := THttpWriter.TState.Broken;
    raise;
  end;
  Result := Count;
end;

procedure THttpWriteBody.Close;
begin
  if FClosed then
    Exit;
  CheckWritable;
  if (FFraming = TBodyFraming.FixedLength) and (FWritten <> FLength) then
    raise EStreamError.Create('the HTTP body ended after ' + IntToStr(FWritten) + ' of its ' +
      IntToStr(FLength) + ' bytes');
  if FFraming = TBodyFraming.ChunkedBody then
  begin
    var Bytes := TEncoding.UTF8.GetBytes('0' + CRLF + CRLF);
    try
      FWriter.FInner.WriteBuffer(Bytes, Length(Bytes));
    except
      FWriter.FState := THttpWriter.TState.Broken;
      raise;
    end;
  end;
  FClosed := True;
  FWriter.FState := THttpWriter.TState.Idle;
end;
