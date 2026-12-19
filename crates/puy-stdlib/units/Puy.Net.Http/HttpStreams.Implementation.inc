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
  BadChunkEnding = 'an HTTP chunk does not end with CRLF';
  PendingBody = 'the previous HTTP message body has not been read to the end';

  // THttpParsed.State and THttpParsed.Error (Puy.Net.Http.Native)
  ParseDone = 0;
  ParseMore = 1;
  // Set by ParseBuffered: the stream ended before the first byte of a head
  ParseEnded = 3;
  StartLineTooLong = 1;
  HeaderLineTooLong = 2;
  HeadTooLarge = 3;
  TooManyHeaders = 4;
  LineEndingError = 5;
  ObsoleteFolding = 6;
  MalformedHeader = 7;
  HeaderControl = 8;
  RequestLineError = 9;
  StatusLineError = 10;
  UnsupportedVersion = 11;
  HeadEnded = 12;
  ChunkLineTooLong = 13;
  ChunkSizeError = 14;
  ChunkSizeTooLarge = 15;
  ChunkEnded = 16;
  ChunkEndingError = 17;

type
  TBodyFraming = (NoBody, FixedLength, ChunkedBody, UntilEof);
  TParseKind = (RequestHead, ResponseHead, ChunkLine, ChunkLineAfterData);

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

function StatusHasNoPayload(Code: Integer): Boolean;
begin
  Result := (Code div 100 = 1) or (Code = THttpStatus.NoContent);
end;

procedure ValidateFraming(
  const Headers: THttpHeaders;
  Version: THttpVersion;
  out BodyLength: Int64;
  out Chunked: Boolean
);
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
      raise EHttpProtocolError.Create(
        'the Content-Length `' + Lengths[0] + '` is not a valid length'
      );
    if Chunked then
      raise EHttpProtocolError.Create(
        'the HTTP message has both Content-Length and Transfer-Encoding'
      );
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
          raise EHttpProtocolError.Create(
            'the transfer coding `' + Item + '` is not supported',
            THttpStatus.NotImplemented
          );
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
  raise EHttpProtocolError.Create(
    'the HTTP message body is larger than ' + IntToStr(Limit) + ' bytes',
    THttpStatus.ContentTooLarge
  );
end;

procedure CheckLimit(const Field: string; Value, Minimum: Int64);
begin
  if Value < Minimum then
    raise EArgumentOutOfRangeException.Create(
      'THttpLimits.' + Field + ' must be ' +
          IntToStr(Minimum) + ' or more'
    );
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

// Reads more bytes after the buffered ones and keeps those: moves them to the front of the
// buffer, and doubles the buffer when they fill it. False at the end of the stream.
function THttpReader.ReadMore: Boolean;
begin
  if FStart > 0 then
  begin
    BytesCopy(FBuffer, 0, FBuffer, FStart, FStop - FStart);
    Dec(FStop, FStart);
    FStart := 0;
  end;
  if FStop = Length(FBuffer) then
    SetLength(FBuffer, Length(FBuffer) * 2);
  var Count := FInner.Read(FBuffer, FStop, Length(FBuffer) - FStop);
  Inc(FStop, Count);
  Result := Count > 0;
end;

function THttpReader.ReadBuffered(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Min(Count, FStop - FStart);
  BytesCopy(Buffer, Offset, FBuffer, FStart, Result);
  Inc(FStart, Result);
end;

procedure RaiseParseError(
  Error: Integer;
  const Detail: string;
  const Limits: THttpLimits;
  Kind: TParseKind
);
begin
  case Error of
    StartLineTooLong:
      if Kind = TParseKind.RequestHead then
        raise EHttpProtocolError.Create(
          'the HTTP request line is longer than ' +
              IntToStr(Limits.MaxStartLine) + ' bytes',
          THttpStatus.URITooLong
        )
      else
        raise EHttpProtocolError.Create(
          'the HTTP status line is longer than ' +
              IntToStr(Limits.MaxStartLine) + ' bytes',
          THttpStatus.URITooLong
        );
    HeaderLineTooLong:
      raise EHttpProtocolError.Create(
        'an HTTP header line is longer than ' +
            IntToStr(Limits.MaxHeaderLine) + ' bytes',
        THttpStatus.RequestHeaderFieldsTooLarge
      );
    HeadTooLarge:
      raise EHttpProtocolError.Create(
        'the HTTP message head is larger than ' +
            IntToStr(Limits.MaxHeaderBytes) + ' bytes',
        THttpStatus.RequestHeaderFieldsTooLarge
      );
    TooManyHeaders:
      raise EHttpProtocolError.Create(
        'the HTTP message has more than ' +
            IntToStr(Limits.MaxHeaderCount) + ' headers',
        THttpStatus.RequestHeaderFieldsTooLarge
      );
    LineEndingError: raise EHttpProtocolError.Create(BadLineEnding);
    ObsoleteFolding: raise EHttpProtocolError.Create(
      'the HTTP message has an obsolete line folding'
    );
    MalformedHeader: raise EHttpProtocolError.Create('the HTTP header line is malformed');
    HeaderControl:
      raise EHttpProtocolError.Create('the HTTP header `' + Detail + '` has a control character');
    RequestLineError: raise EHttpProtocolError.Create(BadRequestLine);
    StatusLineError: raise EHttpProtocolError.Create(BadStatusLine);
    UnsupportedVersion:
      raise EHttpProtocolError.Create(
        'HTTP version `' + Detail + '` is not supported',
        THttpStatus.HTTPVersionNotSupported
      );
    HeadEnded: raise EHttpProtocolError.Create(BrokenHead);
    ChunkLineTooLong:
      raise EHttpProtocolError.Create(
        'an HTTP chunk size line is longer than ' +
            IntToStr(Limits.MaxChunkLine) + ' bytes',
        THttpStatus.BadRequest
      );
    ChunkSizeError: raise EHttpProtocolError.Create(
      'the HTTP chunk size `' + Detail + '` is not valid'
    );
    ChunkSizeTooLarge:
      raise EHttpProtocolError.Create('the HTTP chunk size `' + Detail + '` is too large');
    ChunkEnded: raise EHttpProtocolError.Create(BrokenChunk);
    ChunkEndingError: raise EHttpProtocolError.Create(BadChunkEnding);
  end;
  raise EInvalidOperation.Create('unknown HTTP parse error ' + IntToStr(Error));
end;

// Parses the buffered bytes as Kind says, reading more until the parse is done, and consumes
// the bytes it parsed (Puy.Net.Http.Native; design/http.md 2.3). Each call after more bytes
// goes on from where the one before stopped (Resume). The state is ParseEnded when the stream
// ends before the first byte of a head.
function ParseBuffered(const Reader: THttpReader; Kind: TParseKind): THttpParsed;
begin
  var Limits := Reader.FLimits;
  // The error if the stream ends here; none before the first byte of a head
  var Error := 0;
  var Resume := Default(THttpResume);
  case Kind of
    TParseKind.ChunkLine: Error := ChunkEnded;
    TParseKind.ChunkLineAfterData: Error := ChunkEndingError;
  end;
  repeat
    if Reader.FStart < Reader.FStop then
    begin
      if Kind in [TParseKind.RequestHead, TParseKind.ResponseHead] then
        Result := Puy.Net.Http.Native.ParseHead(
          Reader.FBuffer,
          Reader.FStart,
          Reader.FStop,
          Kind = TParseKind.RequestHead,
          Limits.MaxStartLine,
          Limits.MaxHeaderLine,
          Limits.MaxHeaderBytes,
          Limits.MaxHeaderCount,
          Resume
        )
      else
        Result := Puy.Net.Http.Native.ParseChunk(
          Reader.FBuffer,
          Reader.FStart,
          Reader.FStop,
          Kind = TParseKind.ChunkLineAfterData,
          Limits.MaxChunkLine,
          Limits.MaxHeaderLine,
          Limits.MaxHeaderBytes,
          Limits.MaxHeaderCount,
          Resume
        );
      if Result.State = ParseDone then
      begin
        Inc(Reader.FStart, Result.Consumed);
        Exit;
      end;
      if Result.State <> ParseMore then
        RaiseParseError(Result.Error, Result.Detail, Limits, Kind);
      Error := Result.Error;
      Resume := Result.Resume;
    end;
  until not Reader.ReadMore;
  if Error <> 0 then
    RaiseParseError(Error, '', Limits, Kind);
  Result := Default(THttpParsed);
  Result.State := ParseEnded;
end;

// Framed says the head has a Content-Length or a Transfer-Encoding line: without one, the
// headers need no look-up.
procedure THttpReader.TakeFraming(
  const Headers: THttpHeaders;
  Version: THttpVersion;
  Framed: Boolean
);
begin
  if Framed then
    ValidateFraming(Headers, Version, FLength, FChunked)
  else
  begin
    FLength := -1;
    FChunked := False;
  end;
end;

function ParsedVersion(const Parsed: THttpParsed): THttpVersion;
begin
  Result := THttpVersion.Http10;
  if Parsed.Version = 1 then
    Result := THttpVersion.Http11;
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
  var Parsed := ParseBuffered(Self, TParseKind.RequestHead);
  if Parsed.State = ParseEnded then
    Exit(nil);
  var Version := ParsedVersion(Parsed);
  Result := THttpRequestHead.Create;
  // The method and the target come first in the text, then the headers
  var Span := 0;
  var Pos := 1;
  Result.Method := NextPart(Parsed.Text, Parsed.Spans, Span, Pos);
  Result.Target := NextPart(Parsed.Text, Parsed.Spans, Span, Pos);
  Result.Version := Version;
  Result.Headers.AssignParts(Parsed.Text, Parsed.Spans, Span, Pos);
  TakeFraming(
    Result.Headers,
    Version,
    (Parsed.ContentLengths > 0) or (Parsed.TransferEncodings > 0)
  );
  if Parsed.Hosts > 1 then
    raise EHttpProtocolError.Create('the HTTP request has more than one Host header');
  if (Version = THttpVersion.Http11) and (Parsed.Hosts = 0) then
    raise EHttpProtocolError.Create('the HTTP/1.1 request has no Host header');
  FHead := Result;
  FBodyPending := FChunked or (FLength >= 0);
  FBodyOpened := False;
end;

function THttpReader.ReadResponseHead: THttpResponseHead;
begin
  CheckBodyFinished;
  var Parsed := ParseBuffered(Self, TParseKind.ResponseHead);
  if Parsed.State = ParseEnded then
    Exit(nil);
  var Version := ParsedVersion(Parsed);
  Result := THttpResponseHead.Create;
  Result.Version := Version;
  Result.StatusCode := Parsed.StatusCode;
  // The reason phrase comes first in the text, then the headers
  var Span := 0;
  var Pos := 1;
  Result.ReasonPhrase := NextPart(Parsed.Text, Parsed.Spans, Span, Pos);
  Result.Headers.AssignParts(Parsed.Text, Parsed.Spans, Span, Pos);
  TakeFraming(
    Result.Headers,
    Version,
    (Parsed.ContentLengths > 0) or (Parsed.TransferEncodings > 0)
  );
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

function THttpReader.OpenResponseBody(
  const Head: THttpResponseHead;
  const RequestMethod: string
): TStream;
begin
  Result := OpenBody(
    Head,
    (RequestMethod = 'HEAD') or StatusHasNoPayload(FStatusCode) or
        (FStatusCode = THttpStatus.NotModified) or
        ((RequestMethod = 'CONNECT') and (FStatusCode div 100 = 2))
  );
end;

// Hands over the bytes read ahead of the last head, for a connection that leaves HTTP (a 101
// response, a CONNECT tunnel): returns them and empties the buffer.
function THttpReader.TakeBuffered: TBytes;
begin
  if FBodyPending then
    raise EInvalidOperation.Create(PendingBody);
  Result := Copy(FBuffer, FStart, FStop - FStart);
  FStart := 0;
  FStop := 0;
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

constructor THttpReadBody.Create(
  const Reader: THttpReader;
  Framing: TBodyFraming;
  BodyLength: Int64
);
begin
  inherited Create;
  FReader := Reader;
  FFraming := Framing;
  FDone := (Framing = TBodyFraming.NoBody) or
      ((Framing = TBodyFraming.FixedLength) and (BodyLength = 0));
  if Framing = TBodyFraming.FixedLength then
    FRemaining := BodyLength;
end;

procedure THttpReadBody.Finish;
begin
  FDone := True;
  FReader.FBodyPending := False;
end;

procedure THttpReadBody.PrepareChunk;
begin
  if FDone or (FRemaining > 0) then
    Exit;
  var Kind := TParseKind.ChunkLine;
  if FChunkEnding then
    Kind := TParseKind.ChunkLineAfterData;
  FRemaining := ParseBuffered(FReader, Kind).ChunkSize;
  if FRemaining = 0 then
    Finish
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
      TBodyFraming.FixedLength: raise EHttpProtocolError.Create(
        'the message body ended before Content-Length'
      );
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

function THttpWriter.WriteHead(
  const StartLine: string;
  const Headers: THttpHeaders;
  Version: THttpVersion;
  BodyLength: Int64;
  NoBody, WriteLength: Boolean
): TStream;
begin
  var Text := StartLine + CRLF;
  // The fields in place of the enumerator: no enumerator object and no copy of each field
  for var I := 0 to Headers.FCount - 1 do
  begin
    var Name := Headers.FFields[I].Name;
    if not SameAscii(Name, ContentLengthName) and not SameAscii(Name, TransferEncodingName) then
      Text := Text + Name + ': ' + Headers.FFields[I].Value + CRLF;
  end;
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
  var NoBody := (BodyLength = 0) and (Method <> 'POST') and (Method <> 'PUT') and
      (Method <> 'PATCH');
  Result := WriteHead(
    Method + ' ' + Target + ' ' + VersionText(Head.Version),
    Head.Headers,
    Head.Version,
    BodyLength,
    NoBody,
    (BodyLength >= 0) and not NoBody
  );
end;

function THttpWriter.WriteResponseHead(
  const Head: THttpResponseHead;
  BodyLength: Int64;
  const RequestMethod: string
): TStream;
begin
  CheckCanWrite(BodyLength);
  var Code := Head.StatusCode;
  if (Code < 100) or (Code > 599) then
    raise EArgumentOutOfRangeException.Create(
      'the HTTP status code ' + IntToStr(Code) + ' is not in 100..599'
    );
  var Reason := Head.ReasonPhrase;
  if HasControl(Reason) then
    raise EArgumentException.Create('the HTTP reason phrase contains a control character');
  if Reason = '' then
    Reason := THttpStatus.ReasonPhrase(Code);
  var Forbidden := StatusHasNoPayload(Code);
  var NoBody := Forbidden or (Code = THttpStatus.NotModified) or (RequestMethod = 'HEAD');
  Result := WriteHead(
    VersionText(Head.Version) + ' ' + IntToStr(Code) + ' ' + Reason,
    Head.Headers,
    Head.Version,
    BodyLength,
    NoBody,
    (BodyLength >= 0) and not Forbidden
  );
end;

constructor THttpWriteBody.Create(
  const Writer: THttpWriter;
  Framing: TBodyFraming;
  BodyLength: Int64
);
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
        raise EStreamError.Create(
          'the HTTP body is longer than its Content-Length of ' +
              IntToStr(FLength) + ' bytes'
        );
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
    raise EStreamError.Create(
      'the HTTP body ended after ' + IntToStr(FWritten) + ' of its ' +
          IntToStr(FLength) + ' bytes'
    );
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
