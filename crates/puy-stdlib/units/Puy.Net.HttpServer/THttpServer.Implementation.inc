const
  ServerBufferSize = 16384;
  InternalErrorText = 'Internal Server Error';
  HttpLoggerName = 'puy.http';

type
  TConnectionPhase = (Idle, Head, Body);

  // A connection an acceptor passes to Run, with the TLS settings of its listener.
  TAcceptedClient = record
    Client: TTcpClient;
    IsTls: Boolean;
    Tls: TTlsServerOptions;
  end;

  // The connection as the server reads and writes it: every read and write runs under the
  // timeout of the phase (THttpServerOptions), and the stream remembers which failures were
  // the server's own timeouts and which were failures of the connection.
  TServerStream = class(TStream)
  private
    FInner: TStream;
    FOptions: THttpServerOptions;
    FPhase: TConnectionPhase;
    FFirst: Boolean;
    FManaged: Boolean;
    FHeadStarted: Boolean;
    FLineBlank: Boolean;
    FClock: TStopwatch;
    FScratch: TBytes;
    FStart: Integer;
    FStop: Integer;
    FBodyBytes: Int64;
    FReadFailure: Exception;
    FTimedOut: Boolean;
    FWriteFailed: Boolean;
    FHolding: Boolean;
    FHeld: TBytes;
    FHeldCount: Integer;
    function ReadLimit: Integer;
    procedure WriteThrough(const Buffer: TBytes; Offset, Count: Integer);
    function InnerRead(Count, Limit: Integer): Integer;
    function RequestBytes(Count: Integer): Integer;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const Inner: TStream; const Options: THttpServerOptions; Managed: Boolean);
    procedure ExpectHead;
    procedure ExpectBody(const Head: THttpRequestHead);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Hold;
    procedure Release;
    property TimedOut: Boolean read FTimedOut;
    property WriteFailed: Boolean read FWriteFailed;
  end;

  // The request body as the handler sees it: sends 100 Continue before the first read when the
  // client asked for it, and keeps the exception of a failed read.
  TServerRequestBody = class(TStream)
  private
    FInner: TStream;
    FConnection: TServerStream;
    FContinuePending: Boolean;
    FFailure: Exception;
    FFailureStatus: Integer;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(
      const Inner: TStream;
      const Connection: TServerStream;
      ExpectContinue: Boolean
    );
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
  end;

  // The body of a response as the server writes it: counts the bytes for OnResponse.
  TServerResponseBody = class(TStream)
  private
    FInner: TStream;
    FCount: Int64;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const Inner: TStream);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
    property Count: Int64 read FCount;
  end;

  // One connection served from its first request to its close.
  TServerConnection = class(TRefObject)
  private
    FServer: THttpServer;
    FStream: TServerStream;
    FReader: THttpReader;
    FWriter: THttpWriter;
    FRemote: TIPEndPoint;
    FLocal: TIPEndPoint;
    FTask: ITask;
    FIsTls: Boolean;
    FIndex: Integer;
    FClosing: Boolean;
    FDiscarding: Boolean;
    FBody: TServerResponseBody;
    function OpenBody(
      const Head: THttpResponseHead;
      BodyLength: Int64;
      const Method: string
    ): TStream;
    procedure Notify(const Request: THttpServerRequest; Status: Integer; const Clock: TStopwatch);
    procedure Reject(Version: THttpVersion; Status: Integer; const Text: string);
    procedure ReadLocalEndPoint(const Client: TTcpClient);
    function Handshake: Boolean;
    function ServeRequest: Boolean;
    function HandleRequest(
      const Request: THttpServerRequest;
      const Body: TServerRequestBody
    ): Boolean;
    function Answer(
      const Request: THttpServerRequest;
      const Response: THttpServerResponse;
      KeepOpen: Boolean;
      out HeadWritten: Boolean
    ): Boolean;
  public
    constructor Create(
      const Server: THttpServer;
      const Connection: TStream;
      const Remote: TIPEndPoint;
      Managed: Boolean
    );
    procedure Serve;
  end;

  // The tasks and shutdown state of one call to Run.
  TServerRun = class(TRefObject)
  private
    FSlots: TSemaphore;
    FAcceptors: TArray<ITask>;
    FIncoming: TChannel<TAcceptedClient>;
    FConnections: TList<TServerConnection>;
    FWake: TChannel<Boolean>;
    FStopping: Boolean;
    FForced: Boolean;
    FTimeout: Integer;
    FClock: TStopwatch;
    procedure ConnectionEnded(const Connection: TServerConnection);
    procedure ReleaseClient(const Client: TTcpClient);
    function StartConnection(
      const Server: THttpServer;
      const Group: TTaskGroup;
      const Accepted: TAcceptedClient
    ): Boolean;
    procedure StartAcceptor(
      const Group: TTaskGroup;
      const Listener: TTcpListener;
      IsTls: Boolean;
      const Tls: TTlsServerOptions
    );
    procedure AcceptConnections(const Server: THttpServer; const Group: TTaskGroup);
    procedure CancelConnections;
    procedure WatchSignals(const Server: THttpServer; const Watcher: TSignalWatcher);
    procedure WaitForShutdown;
  public
    constructor Create(const Options: THttpServerOptions);
    destructor Destroy; override;
    procedure StartShutdown(const Server: THttpServer);
    procedure Run(
      const Server: THttpServer;
      const Group: TTaskGroup;
      const Watcher: TSignalWatcher
    );
  end;

// Whether one of the Connection lines lists Option.
function ConnectionHas(const Lines: TArray<string>; const Option: string): Boolean;
begin
  for var Line in Lines do
    for var Item in SplitString(Line, ',') do
      if SameText(Trim(Item), Option) then
        Exit(True);
  Result := False;
end;

function TwoDigits(N: Integer): string;
begin
  Result := IntToStr(N);
  if N < 10 then
    Result := '0' + Result;
end;

// The names of HTTP-dates (RFC 9110 5.6.7): Day 1 is Sunday, Month 1 is January.
function HttpDayName(Day: Integer): string;
const
  Names: array[1..7] of string = ('Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat');
begin
  Result := Names[Day];
end;

function HttpMonthName(Month: Integer): string;
const
  Names: array[1..12] of string = (
    'Jan',
    'Feb',
    'Mar',
    'Apr',
    'May',
    'Jun',
    'Jul',
    'Aug',
    'Sep',
    'Oct',
    'Nov',
    'Dec'
  );
begin
  Result := Names[Month];
end;

// An instant as an IMF-fixdate (RFC 9110 5.6.7): Sun, 06 Nov 1994 08:49:37 GMT. The fraction
// of the second is dropped.
function HttpDateOf(const Instant: TInstant): string;
begin
  var Whole := TInstant.FromUnixSeconds(Instant.ToUnixSeconds);
  var Moment := Whole.ToDateTime;
  var Year: Word;
  var Month: Word;
  var Day: Word;
  DecodeDate(Moment, Year, Month, Day);
  var Seconds := Integer(((Whole.ToUnixSeconds mod 86400) + 86400) mod 86400);
  Result := HttpDayName(DayOfWeek(Moment)) + ', ' + TwoDigits(Day) + ' ' +
      HttpMonthName(Month) + ' ' + IntToStr(Year) + ' ' + TwoDigits(Seconds div 3600) + ':' +
      TwoDigits(Seconds div 60 mod 60) + ':' + TwoDigits(Seconds mod 60) + ' GMT';
end;

procedure CheckTimeout(const Field: string; Value: Integer);
begin
  if Value < -1 then
    raise EArgumentOutOfRangeException.Create(
      'THttpServerOptions.' + Field + ' must be -1 or more'
    );
end;

{ THttpServerOptions }

// Default inside the record names THttpServerOptions.Default.
function ZeroServerOptions: THttpServerOptions;
begin
  Result := Default(THttpServerOptions);
end;

class function THttpServerOptions.Default: THttpServerOptions;
begin
  Result := ZeroServerOptions;
  Result.Limits := THttpLimits.ServerDefault;
  Result.ReadHeaderTimeout := 10000;
  Result.ReadTimeout := 60000;
  Result.WriteTimeout := 60000;
  Result.IdleTimeout := 60000;
  Result.MaxConnections := 10000;
  Result.HandleSignals := True;
  Result.ShutdownTimeout := 10000;
end;

{ TServerStream }

constructor TServerStream.Create(
  const Inner: TStream;
  const Options: THttpServerOptions;
  Managed: Boolean
);
begin
  inherited Create;
  FInner := Inner;
  FOptions := Options;
  FFirst := True;
  FManaged := Managed;
  SetLength(FScratch, ServerBufferSize);
end;

function TServerStream.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TServerStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

// Before reading the head of the next request. The first request of a connection has
// ReadHeaderTimeout from now; a later one waits up to IdleTimeout for its first bytes and has
// ReadHeaderTimeout from their arrival.
procedure TServerStream.ExpectHead;
begin
  FHeadStarted := FStart < FStop;
  FBodyBytes := -1;
  FLineBlank := True;
  if FFirst then
  begin
    FPhase := TConnectionPhase.Head;
    FClock := TStopwatch.StartNew;
    FFirst := False;
  end
  else
    FPhase := TConnectionPhase.Idle;
end;

procedure TServerStream.ExpectBody(const Head: THttpRequestHead);
begin
  FPhase := TConnectionPhase.Body;
  if FManaged and Head.Headers.Contains('Content-Length') then
    FBodyBytes := StrToInt64(Head.Headers.Value('Content-Length'));
end;

function TServerStream.ReadLimit: Integer;
begin
  case FPhase of
    TConnectionPhase.Idle:
      Result := FOptions.IdleTimeout;
    TConnectionPhase.Head:
      if FOptions.ReadHeaderTimeout < 0 then
        Result := -1
      else
        Result := Integer(Max(Int64(0), FOptions.ReadHeaderTimeout - FClock.ElapsedMilliseconds));
  else
    Result := FOptions.ReadTimeout;
  end;
end;

function TServerStream.InnerRead(Count, Limit: Integer): Integer;
begin
  if Limit < 0 then
    Exit(FInner.Read(FScratch, 0, Count));
  try
    Result := TTask.WithTimeout<Integer>(
      Limit,
      function: Integer
      begin
        Result := FInner.Read(FScratch, 0, Count);
      end
    );
  except
    on ETimeoutError do
    begin
      // A deadline of the caller raises its own exception here; what is left is ours.
      TTask.CheckCanceled;
      FTimedOut := True;
      raise;
    end;
  end;
end;

// Keep read-ahead at request boundaries in this stream, where shutdown can see it. A
// request head and a chunked body both end with an empty line; a fixed body ends at its
// validated Content-Length. A read passes bytes up to the first empty line (the end of a head,
// or of a chunked body after its last chunk), so a head arrives in one read and the next
// request's bytes stay here (Puy.Net.Http.Native finds the empty line; FLineBlank carries the
// state of the line it stopped in to the next read). The HTTP reader validates the message.
function TServerStream.RequestBytes(Count: Integer): Integer;
begin
  Result := Count;
  if FBodyBytes >= 0 then
  begin
    Result := Integer(Min(Int64(Result), FBodyBytes));
    FBodyBytes := FBodyBytes - Result;
  end
  else
  begin
    var Passed := Puy.Net.Http.Native.MessageBytes(FScratch, FStart, FStart + Result, FLineBlank);
    Result := Passed.Count;
    FLineBlank := Passed.Blank;
  end;
end;

function TServerStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  if Count = 0 then
    Exit(0);
  if FReadFailure <> nil then
    raise EStreamError.Create('the connection is broken: an earlier read failed');
  FTimedOut := False;
  if FStart = FStop then
  begin
    FStart := 0;
    try
      FStop := InnerRead(Min(Count, Length(FScratch)), ReadLimit);
    except
      on E: Exception do
      begin
        FReadFailure := E;
        raise;
      end;
    end;
    if (FStop > 0) and (FPhase = TConnectionPhase.Idle) then
    begin
      FPhase := TConnectionPhase.Head;
      FClock := TStopwatch.StartNew;
    end;
  end;
  Result := Min(Count, FStop - FStart);
  if FManaged then
    Result := RequestBytes(Result);
  BytesCopy(Buffer, Offset, FScratch, FStart, Result);
  Inc(FStart, Result);
  if (Result > 0) and (FPhase <> TConnectionPhase.Body) then
    FHeadStarted := True;
end;

// Keeps the writes from here to Release, which writes them to the connection at once: the head
// of a response whose body is in memory goes out with the body in one write.
procedure TServerStream.Hold;
begin
  FHolding := True;
end;

procedure TServerStream.Release;
begin
  FHolding := False;
  if FHeldCount = 0 then
    Exit;
  var Count := FHeldCount;
  FHeldCount := 0;
  try
    WriteThrough(FHeld, 0, Count);
  finally
    // An idle keep-alive connection keeps at most the size of one small response
    if Length(FHeld) > 2 * ServerBufferSize then
      FHeld := nil;
  end;
end;

function TServerStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  if not FHolding then
    WriteThrough(Buffer, Offset, Count)
  else
  begin
    if FHeldCount + Count > Length(FHeld) then
      SetLength(FHeld, Max(FHeldCount + Count, 2 * Length(FHeld)));
    BytesCopy(FHeld, FHeldCount, Buffer, Offset, Count);
    Inc(FHeldCount, Count);
  end;
  Result := Count;
end;

procedure TServerStream.WriteThrough(const Buffer: TBytes; Offset, Count: Integer);
begin
  if FWriteFailed then
    raise EStreamError.Create('the connection is broken: an earlier write failed');
  try
    if FOptions.WriteTimeout < 0 then
      FInner.WriteBuffer(Buffer, Offset, Count)
    else
      TTask.WithTimeout(
        FOptions.WriteTimeout,
        procedure
        begin
          FInner.WriteBuffer(Buffer, Offset, Count);
        end
      );
  except
    FWriteFailed := True;
    raise;
  end;
end;

{ TServerRequestBody }

constructor TServerRequestBody.Create(
  const Inner: TStream;
  const Connection: TServerStream;
  ExpectContinue: Boolean
);
begin
  inherited Create;
  FInner := Inner;
  FConnection := Connection;
  FContinuePending := ExpectContinue;
end;

function TServerRequestBody.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TServerRequestBody.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function TServerRequestBody.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the HTTP body is read-only');
end;

procedure TServerRequestBody.Close;
begin
  FInner.Close;
end;

function TServerRequestBody.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if FContinuePending and (Count > 0) then
  begin
    FContinuePending := False;
    var Interim := TEncoding.UTF8.GetBytes('HTTP/1.1 100 Continue'#13#10#13#10);
    FConnection.WriteBuffer(Interim, Length(Interim));
  end;
  try
    Result := FInner.Read(Buffer, Offset, Count);
  except
    on E: EHttpProtocolError do
    begin
      FFailure := E;
      FFailureStatus := E.StatusCode;
      raise;
    end;
    on E: Exception do
    begin
      if FConnection.TimedOut then
      begin
        FFailure := E;
        FFailureStatus := THttpStatus.RequestTimeout;
      end
      else if FConnection.FReadFailure = E then
      begin
        FFailure := E;
        FFailureStatus := 0;
      end;
      raise;
    end;
  end;
end;

{ TServerResponseBody }

constructor TServerResponseBody.Create(const Inner: TStream);
begin
  inherited Create;
  FInner := Inner;
end;

function TServerResponseBody.GetCanSeek: Boolean;
begin
  Result := FInner.CanSeek;
end;

function TServerResponseBody.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FInner.Read(Buffer, Offset, Count);
end;

function TServerResponseBody.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FInner.Write(Buffer, Offset, Count);
  Inc(FCount, Result);
end;

function TServerResponseBody.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  Result := FInner.Seek(Offset, Origin);
end;

procedure TServerResponseBody.Close;
begin
  FInner.Close;
end;

{ TServerConnection }

constructor TServerConnection.Create(
  const Server: THttpServer;
  const Connection: TStream;
  const Remote: TIPEndPoint;
  Managed: Boolean
);
begin
  inherited Create;
  FServer := Server;
  FStream := TServerStream.Create(Connection, Server.FOptions, Managed);
  FReader := THttpReader.Create(FStream, Server.FOptions.Limits);
  FWriter := THttpWriter.Create(FStream);
  FRemote := Remote;
  FIsTls := Connection is TTlsStream;
  if Connection is TTcpClient then
    ReadLocalEndPoint(TTcpClient(Connection));
end;

procedure TServerConnection.ReadLocalEndPoint(const Client: TTcpClient);
begin
  try
    FLocal := Client.LocalEndPoint;
  except
    // A connection reset at once may have no address left; it fails at its first read.
    on ESocketError do
      FLocal := Default(TIPEndPoint);
  end;
end;

// Completes the TLS handshake of a TLS connection within ReadHeaderTimeout; the head of the
// first request then has a ReadHeaderTimeout of its own. A failed handshake closes the
// connection without a report (the network carries much noise).
function TServerConnection.Handshake: Boolean;
begin
  Result := True;
  if not FIsTls then
    Exit;
  var Tls := TTlsStream(FStream.FInner);
  var Limit := FServer.FOptions.ReadHeaderTimeout;
  try
    if Limit < 0 then
      Tls.Handshake
    else
      TTask.WithTimeout(
        Limit,
        procedure
        begin
          Tls.Handshake;
        end
      );
  except
    on Exception do
    begin
      TTask.CheckCanceled;
      Result := False;
    end;
  end;
end;

// Writes the head of a response and returns its body, which counts the bytes for OnResponse.
function TServerConnection.OpenBody(
  const Head: THttpResponseHead;
  BodyLength: Int64;
  const Method: string
): TStream;
begin
  FBody := TServerResponseBody.Create(FWriter.WriteResponseHead(Head, BodyLength, Method));
  Result := FBody;
end;

// Tells OnResponse about the answer to Request, if its head was written. A failure of
// OnResponse is reported like a failure of the handler (a cancellation is not); the
// connection carries on.
procedure TServerConnection.Notify(
  const Request: THttpServerRequest;
  Status: Integer;
  const Clock: TStopwatch
);
begin
  var Body := FBody;
  FBody := nil;
  if (Body = nil) or not Assigned(FServer.FOnResponse) then
    Exit;
  var Info := Default(THttpServerResponseInfo);
  Info.Status := Status;
  Info.BodyBytes := Body.Count;
  Info.Elapsed := Clock.Elapsed;
  try
    FServer.FOnResponse(Request, Info);
  except
    on E: Exception do
    begin
      TTask.CheckCanceled;
      if not ((E is ECanceledError) or (E is EInterrupted)) then
        FServer.Report(Request, E, 'OnResponse failed');
    end;
  end;
end;

// Answers a request the server refuses and leaves the connection to be closed. A failure to
// write is not reported: the connection closes either way.
procedure TServerConnection.Reject(Version: THttpVersion; Status: Integer; const Text: string);
begin
  var Head := THttpResponseHead.Create;
  Head.Version := Version;
  Head.StatusCode := Status;
  Head.Headers.SetValue('Content-Type', 'text/plain; charset=utf-8');
  Head.Headers.SetValue('Connection', 'close');
  if TCapabilities.Clock then
    Head.Headers.SetValue('Date', FServer.Date);
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  try
    var Body := OpenBody(Head, Length(Bytes), '');
    Body.WriteBuffer(Bytes, Length(Bytes));
    Body.Close;
  except
    on Exception do
      TTask.CheckCanceled;
  end;
end;

// Writes the response; returns whether the connection may carry another request.
function TServerConnection.Answer(
  const Request: THttpServerRequest;
  const Response: THttpServerResponse;
  KeepOpen: Boolean;
  out HeadWritten: Boolean
): Boolean;
begin
  HeadWritten := False;
  var Method := Request.Method;
  var Version := Request.Version;
  var Head := THttpResponseHead.Create;
  Head.Version := Version;
  Head.StatusCode := Response.Status;
  for var Header in Response.Headers do
    Head.Headers.Add(Header.Name, Header.Value);
  // Add in place of SetValue: there is no Date to replace
  if not Head.Headers.Contains('Date') and TCapabilities.Clock then
    Head.Headers.Add('Date', FServer.Date);
  var BodyLength: Int64 := 0;
  case Response.FKind of
    THttpServerResponse.TBodyKind.Bytes:
      BodyLength := Length(Response.FBytes);
    THttpServerResponse.TBodyKind.Stream:
      if Response.FStream.CanSeek then
        BodyLength := Max(Int64(0), Response.FStream.Size - Response.FStream.Position)
      else
        BodyLength := -1;
    THttpServerResponse.TBodyKind.Writer:
      BodyLength := -1;
  end;
  // An HTTP/1.0 body of unknown length ends with the connection.
  if (BodyLength < 0) and (Version = THttpVersion.Http10) and (Method <> 'HEAD') then
    KeepOpen := False;
  var Connection := Head.Headers.Values('Connection');
  if FClosing or ConnectionHas(Connection, 'close') then
    KeepOpen := False;
  if FClosing then
    TTask.CheckCanceled;
  // The handler's Connection lines are replaced by the server's, which go last
  if Length(Connection) > 0 then
    Head.Headers.Remove('Connection');
  if not KeepOpen then
    Head.Headers.Add('Connection', 'close')
  else if Version = THttpVersion.Http10 then
    Head.Headers.Add('Connection', 'keep-alive');
  // Empty(304) does not know the length that a 200 response would send (RFC 9110 8.6).
  // Pass the unknown length after deciding keep-alive: a 304 has no body to delimit.
  if (Response.FKind = THttpServerResponse.TBodyKind.Empty) and
      (Head.StatusCode = THttpStatus.NotModified) then
    BodyLength := -1;
  // The head and a small body in memory go out in one write (a large one is not copied); a
  // held head that is not followed by its body (a failure) still goes out, as it did when it
  // was written at once.
  var Held := (Response.FKind = THttpServerResponse.TBodyKind.Bytes) and
      (Length(Response.FBytes) <= ServerBufferSize);
  if Held then
    FStream.Hold;
  try
    var Body := OpenBody(Head, BodyLength, Method);
    HeadWritten := True;
    // HEAD, 204 and 304 carry no body (RFC 9110 9.3.2, 15.3.5, 15.4.5).
    if (Method <> 'HEAD') and (Response.Status <> THttpStatus.NoContent) and
        (Response.Status <> THttpStatus.NotModified) then
      case Response.FKind of
        THttpServerResponse.TBodyKind.Bytes:
          Body.WriteBuffer(Response.FBytes, Length(Response.FBytes));
        THttpServerResponse.TBodyKind.Stream:
        begin
          var Chunk: TBytes;
          SetLength(Chunk, ServerBufferSize);
          var N := Response.FStream.Read(Chunk, 0, Length(Chunk));
          while N > 0 do
          begin
            Body.WriteBuffer(Chunk, N);
            N := Response.FStream.Read(Chunk, 0, Length(Chunk));
          end;
        end;
        THttpServerResponse.TBodyKind.Writer:
          Response.FWriter(Body);
      end;
    Response.FStream := nil;
    Body.Close;
  finally
    if Held then
      try
        FStream.Release;
      except
        // The head went out with the body: a failure is a failed write of the head, which
        // OnResponse is not told about
        FBody := nil;
        raise;
      end;
  end;
  Result := KeepOpen;
end;

function TargetParts(const Head: THttpRequestHead; out Path, Query: string): Boolean;
begin
  Path := '';
  Query := '';
  var Target := Head.Target;
  var Raw: string;
  if Target = '*' then
  begin
    Path := '*';
    Query := '';
    Exit(Head.Method = 'OPTIONS');
  end;
  if (Target <> '') and (Target[1] = '/') then
  begin
    var Mark := Pos('?', Target);
    if Mark = 0 then
    begin
      Raw := Target;
      Query := '';
    end
    else
    begin
      Raw := Copy(Target, 1, Mark - 1);
      Query := Copy(Target, Mark + 1, Length(Target));
    end;
  end
  else if StartsText('http://', Target) or StartsText('https://', Target) then
  begin
    try
      var URI := TURI.Create(Target);
      Raw := URI.Path;
      Query := URI.Query;
    except
      on EArgumentException do
        Exit(False);
    end;
    if Raw = '' then
      Raw := '/';
  end
  else
    Exit(False);
  try
    Path := TURI.URLDecode(Raw);
  except
    on EArgumentException do
      Exit(False);
  end;
  Result := True;
end;

// Serves one request; returns whether the connection carries on.
function TServerConnection.ServeRequest: Boolean;
begin
  Result := False;
  FBody := nil;
  FStream.ExpectHead;
  var Head: THttpRequestHead;
  try
    Head := FReader.ReadRequestHead;
  except
    on E: EHttpProtocolError do
    begin
      Reject(THttpVersion.Http11, E.StatusCode, E.Message);
      Exit;
    end;
    on ETimeoutError do
    begin
      TTask.CheckCanceled;
      // A connection that stays quiet between requests closes without an answer.
      if FStream.FPhase = TConnectionPhase.Head then
        Reject(
          THttpVersion.Http11,
          THttpStatus.RequestTimeout,
          'the HTTP request head did not arrive within ' +
              IntToStr(FServer.FOptions.ReadHeaderTimeout) + ' ms'
        );
      Exit;
    end;
    on Exception do
    begin
      // The connection failed: there is no one to answer.
      TTask.CheckCanceled;
      Exit;
    end;
  end;
  if Head = nil then
    Exit;
  FStream.ExpectBody(Head);
  var Version := Head.Version;
  if Head.Method = 'CONNECT' then
  begin
    Reject(Version, THttpStatus.NotImplemented, 'the method CONNECT is not supported');
    Exit;
  end;
  var Path: string;
  var Query: string;
  if not TargetParts(Head, Path, Query) then
  begin
    Reject(
      Version,
      THttpStatus.BadRequest,
      'the HTTP request target `' + Head.Target +
          '` is not supported'
    );
    Exit;
  end;
  var ExpectContinue := False;
  var Expect := Head.Headers.Values('Expect');
  if Length(Expect) > 0 then
  begin
    if (Length(Expect) > 1) or not SameText(Trim(Expect[0]), '100-continue') then
    begin
      Reject(
        Version,
        THttpStatus.ExpectationFailed,
        'the expectation `' +
            string.Join(', ', Expect) + '` is not supported'
      );
      Exit;
    end;
    // Only a body that has bytes to send waits for 100 Continue.
    ExpectContinue := (Version = THttpVersion.Http11) and
        (Head.Headers.Contains('Transfer-Encoding') or
        (Head.Headers.Contains('Content-Length') and
        (Head.Headers.Value('Content-Length') <> '0')));
  end;
  var RawBody: TStream;
  try
    RawBody := FReader.OpenRequestBody(Head);
  except
    on E: EHttpProtocolError do
    begin
      Reject(Version, E.StatusCode, E.Message);
      Exit;
    end;
  end;
  var Body := TServerRequestBody.Create(RawBody, FStream, ExpectContinue);
  var Request := THttpServerRequest.Create(
    Head,
    Path,
    Query,
    Body,
    FRemote,
    FLocal,
    FIsTls,
    FServer.RequestId(Head.Headers)
  );
  var KeepOpen := False;
  TLog.WithFields(
    ['request_id', Request.Id],
    procedure
    begin
      KeepOpen := HandleRequest(Request, Body);
    end
  );
  if not KeepOpen or FClosing then
    Exit;
  FDiscarding := True;
  try
    Result := FReader.DiscardBody(RawBody);
  except
    on Exception do
    begin
      TTask.CheckCanceled;
      Result := False;
    end;
  end;
  FDiscarding := False;
end;

// Runs the handler, writes the response, and reports failures in the request's log scope.
function TServerConnection.HandleRequest(
  const Request: THttpServerRequest;
  const Body: TServerRequestBody
): Boolean;
begin
  Result := False;
  var Version := Request.Version;
  var Response: THttpServerResponse := nil;
  var Failure: Exception := nil;
  var Clock := TStopwatch.StartNew;
  try
    Response := FServer.FHandler(Request);
    if Response = nil then
      raise EInvalidOperation.Create('the HTTP handler returned nil');
  except
    on E: Exception do
      Failure := E;
  end;
  if Failure <> nil then
  begin
    TTask.CheckCanceled;
    if (Failure is ECanceledError) or (Failure is EInterrupted) then
      Exit;
    if Failure = Body.FFailure then
    begin
      // The client sent a body the server refuses, or stopped sending it.
      if Body.FFailureStatus = THttpStatus.RequestTimeout then
        Reject(
          Version,
          THttpStatus.RequestTimeout,
          'a read of the HTTP request body took longer than ' +
              IntToStr(FServer.FOptions.ReadTimeout) + ' ms'
        )
      else if Body.FFailureStatus <> 0 then
        Reject(Version, Body.FFailureStatus, Failure.Message);
      Notify(Request, Body.FFailureStatus, Clock);
      Exit;
    end;
    FServer.Report(Request, Failure, 'handler failed');
    Reject(Version, THttpStatus.InternalServerError, InternalErrorText);
    Notify(Request, THttpStatus.InternalServerError, Clock);
    Exit;
  end;
  // The body must be readable to the end for another request to follow; a client that waits
  // for 100 Continue sends nothing more.
  var KeepOpen := Request.FHead.KeepAlive and (Body.FFailure = nil) and not Body.FContinuePending;
  var HeadWritten := False;
  try
    KeepOpen := Answer(Request, Response, KeepOpen, HeadWritten);
  except
    on E: Exception do
    begin
      TTask.CheckCanceled;
      if FStream.WriteFailed or (E is ECanceledError) or (E is EInterrupted) then
      begin
        Notify(Request, Response.Status, Clock);
        Exit;
      end;
      FServer.Report(Request, E, 'handler failed');
      if HeadWritten then
        Notify(Request, Response.Status, Clock)
      else
      begin
        Reject(Version, THttpStatus.InternalServerError, InternalErrorText);
        Notify(Request, THttpStatus.InternalServerError, Clock);
      end;
      Exit;
    end;
  end;
  Notify(Request, Response.Status, Clock);
  Result := KeepOpen;
end;

procedure TServerConnection.Serve;
begin
  if not Handshake then
    Exit;
  repeat
  until not ServeRequest or FClosing;
end;

{ THttpServer }

constructor THttpServer.Create(const Handler: THttpHandler);
begin
  inherited Create;
  Setup(Handler, THttpServerOptions.Default);
end;

constructor THttpServer.Create(const Handler: THttpHandler; const Options: THttpServerOptions);
begin
  inherited Create;
  Setup(Handler, Options);
end;

procedure THttpServer.Setup(const Handler: THttpHandler; const Options: THttpServerOptions);
begin
  if not Assigned(Handler) then
    raise EArgumentNilException.Create('THttpServer.Create: the handler is nil');
  // The reader checks the limits with the messages of THttpLimits.
  THttpReader.Create(nil, Options.Limits);
  CheckTimeout('ReadHeaderTimeout', Options.ReadHeaderTimeout);
  CheckTimeout('ReadTimeout', Options.ReadTimeout);
  CheckTimeout('WriteTimeout', Options.WriteTimeout);
  CheckTimeout('IdleTimeout', Options.IdleTimeout);
  if Options.MaxConnections < 1 then
    raise EArgumentOutOfRangeException.Create(
      'THttpServerOptions.MaxConnections must be 1 or more'
    );
  CheckTimeout('ShutdownTimeout', Options.ShutdownTimeout);
  FHandler := Handler;
  FOptions := Options;
  FRequestIds := TRandom.Create;
end;

// The current time as an IMF-fixdate. The text is made again only when the second changes,
// so it is the same as making it for each response. The connections' tasks share the fields
// without a lock: they run in one isolate and switch only where they wait (spec/tasks.md 2.1),
// and nothing here waits.
function THttpServer.Date: string;
begin
  var Second := TInstant.Now.ToUnixSeconds;
  if (FDateText = '') or (Second <> FDateSecond) then
  begin
    FDateText := HttpDateOf(TInstant.FromUnixSeconds(Second));
    FDateSecond := Second;
  end;
  Result := FDateText;
end;

function IsRequestId(const Value: string): Boolean;
begin
  // Every allowed character is ASCII, so each one takes exactly one byte.
  if (Length(Value) = 0) or (Length(Value) > 128) then
    Exit(False);
  for var I := 1 to Length(Value) do
    if not (Value[I] in ['A'..'Z', 'a'..'z', '0'..'9', '-', '_', '.', ':']) then
      Exit(False);
  Result := True;
end;

function THttpServer.RequestId(const Headers: THttpHeaders): string;
begin
  if FOptions.TrustRequestIdHeader then
  begin
    var Id := Headers.Value('X-Request-Id');
    if IsRequestId(Id) then
      Exit(Id);
  end;
  Result := LowerCase(IntToHex(FRequestIds.NextUInt64, 16));
end;

class procedure THttpServer.Serve(Port: Word; const Handler: THttpHandler);
begin
  var Server := THttpServer.Create(Handler);
  Server.Listen(Port);
  Server.Run;
end;

procedure THttpServer.AddListener(
  const Listener: TTcpListener;
  IsTls: Boolean;
  const Tls: TTlsServerOptions
);
begin
  // First, as it fails on a closed listener: the server then keeps none of it.
  var EndPoint := Listener.LocalEndPoint;
  FListeners := FListeners + [Listener];
  FListenerTls := FListenerTls + [IsTls];
  FListenerTlsOptions := FListenerTlsOptions + [Tls];
  FEndPoints := FEndPoints + [EndPoint];
end;

procedure THttpServer.Listen(Port: Word);
begin
  if FRun <> nil then
    raise EInvalidOperation.Create('THttpServer.Listen: the server is running');
  AddListener(TTcpListener.Listen(Port), False, Default(TTlsServerOptions));
end;

procedure THttpServer.Listen(const EndPoint: TIPEndPoint);
begin
  if FRun <> nil then
    raise EInvalidOperation.Create('THttpServer.Listen: the server is running');
  AddListener(TTcpListener.Listen(EndPoint), False, Default(TTlsServerOptions));
end;

// A listener made elsewhere, such as one the parent process passed: the server owns it from now
// on and closes it as it closes its own.
procedure THttpServer.Listen(const Listener: TTcpListener);
begin
  if Listener = nil then
    raise EArgumentNilException.Create('THttpServer.Listen: the listener is nil');
  if FRun <> nil then
    raise EInvalidOperation.Create('THttpServer.Listen: the server is running');
  AddListener(Listener, False, Default(TTlsServerOptions));
end;

// The TLS settings of a listener: the server speaks only HTTP/1.1, so ALPN offers only that.
// Creating a stream checks the certificate, the key and the client trust without I/O, before
// the listener opens.
function ListenerTlsOptions(const Tls: TTlsServerOptions): TTlsServerOptions;
begin
  for var Name in Tls.Alpn do
    if Name <> 'http/1.1' then
      raise EArgumentException.Create(
        'THttpServer.ListenTls: TTlsServerOptions.Alpn may hold only http/1.1'
      );
  Result := Tls;
  Result.Alpn := ['http/1.1'];
  TTlsStream.CreateServer(TBytesStream.Create, Result).Close;
end;

procedure THttpServer.ListenTls(Port: Word; const Tls: TTlsServerOptions);
begin
  if FRun <> nil then
    raise EInvalidOperation.Create('THttpServer.ListenTls: the server is running');
  var Options := ListenerTlsOptions(Tls);
  AddListener(TTcpListener.Listen(Port), True, Options);
end;

procedure THttpServer.ListenTls(const EndPoint: TIPEndPoint; const Tls: TTlsServerOptions);
begin
  if FRun <> nil then
    raise EInvalidOperation.Create('THttpServer.ListenTls: the server is running');
  var Options := ListenerTlsOptions(Tls);
  AddListener(TTcpListener.Listen(EndPoint), True, Options);
end;

procedure THttpServer.CloseListeners;
begin
  for var Listener in FListeners do
    Listener.Close;
  FListeners := nil;
  FListenerTls := nil;
  FListenerTlsOptions := nil;
end;

procedure WriteDefaultReport(
  const Request: THttpServerRequest;
  const E: Exception;
  const Msg: string
);
begin
  TLog.Logger(HttpLoggerName).Error(
    Msg,
    [
      'method',
      Request.Method,
      'target',
      Request.Target,
      'error',
      E
    ]
  );
end;

procedure THttpServer.Report(
  const Request: THttpServerRequest;
  const E: Exception;
  const Msg: string
);
begin
  if not Assigned(FOnError) then
  begin
    WriteDefaultReport(Request, E, Msg);
    Exit;
  end;
  try
    FOnError(Request, E);
  except
    on Failure: Exception do
    begin
      TTask.CheckCanceled;
      WriteDefaultReport(Request, Failure, 'OnError failed');
    end;
  end;
end;

procedure THttpServer.ServeConnection(const Connection: TStream; const Remote: TIPEndPoint);
begin
  if Connection = nil then
    raise EArgumentNilException.Create('THttpServer.ServeConnection: the connection is nil');
  try
    TServerConnection.Create(Self, Connection, Remote, False).Serve;
  finally
    Connection.Close;
  end;
end;

{ TServerRun }

constructor TServerRun.Create(const Options: THttpServerOptions);
begin
  inherited Create;
  FSlots := TSemaphore.Create(Options.MaxConnections);
  FIncoming := TChannel<TAcceptedClient>.Create(0);
  FConnections := TList<TServerConnection>.Create;
  FWake := TChannel<Boolean>.Create(1);
  FTimeout := Options.ShutdownTimeout;
end;

destructor TServerRun.Destroy;
begin
  FConnections.Free;
  inherited;
end;

procedure TServerRun.ConnectionEnded(const Connection: TServerConnection);
begin
  // The order is immaterial; moving the last item keeps removal independent of the count.
  var Last := FConnections.Count - 1;
  if Connection.FIndex < Last then
  begin
    var Moved := FConnections[Last];
    Moved.FIndex := Connection.FIndex;
    FConnections[Moved.FIndex] := Moved;
  end;
  FConnections.Delete(Last);
  Connection.FTask := nil;
  FSlots.Release;
  if FStopping and (FConnections.Count = 0) then
    FWake.TrySend(True);
end;

procedure TServerRun.ReleaseClient(const Client: TTcpClient);
begin
  try
    if Client <> nil then
      Client.Close;
  finally
    FSlots.Release;
  end;
end;

// Starts the task of an accepted connection; returns False, leaving the client to the caller,
// when the TLS settings no longer hold.
function TServerRun.StartConnection(
  const Server: THttpServer;
  const Group: TTaskGroup;
  const Accepted: TAcceptedClient
): Boolean;
begin
  Result := False;
  var Client := Accepted.Client;
  var Remote := Default(TIPEndPoint);
  try
    Remote := Client.RemoteEndPoint;
  except
    // The peer may be gone already; the first read then closes the connection.
    on ESocketError do
      Remote := Default(TIPEndPoint);
  end;
  var Stream: TStream := Client;
  if Accepted.IsTls then
  begin
    // No I/O. ListenTls checked the settings, but ClientTrust is a shared reference that may
    // have changed since; such a connection closes like a failed handshake, and Run goes on.
    var Tls: TTlsStream;
    try
      Tls := TTlsStream.CreateServer(Client, Accepted.Tls);
    except
      on Exception do
        Exit;
    end;
    // The close_notify at the end must not wait forever on a client that stops reading.
    Tls.WriteTimeout := Server.FOptions.WriteTimeout;
    Stream := Tls;
  end;
  var Connection := TServerConnection.Create(Server, Stream, Remote, True);
  if Accepted.IsTls then
    Connection.ReadLocalEndPoint(Client);
  Connection.FTask := Group.Future(
    procedure
    begin
      try
        try
          // A task canceled before its first turn still enters the cleanup blocks.
          TTask.CheckCanceled;
          Connection.Serve;
        finally
          // Closing a TLS stream sends close_notify and closes the client.
          Stream.Close;
          Client.Close;
        end;
      finally
        ConnectionEnded(Connection);
      end;
    end
  );
  Connection.FIndex := FConnections.Add(Connection);
  Result := True;
end;

procedure TServerRun.StartAcceptor(
  const Group: TTaskGroup;
  const Listener: TTcpListener;
  IsTls: Boolean;
  const Tls: TTlsServerOptions
);
begin
  var Task := Group.Future(
    procedure
    begin
      var RetryDelay := 0;
      while not FStopping do
      begin
        // Return the slot before backing off so the other listeners can use it.
        if RetryDelay > 0 then
          Sleep(Cardinal(RetryDelay));
        FSlots.Acquire;
        var Client: TTcpClient := nil;
        var AssignedSlot := False;
        try
          if FStopping then
            Exit;
          try
            Client := Listener.Accept;
          except
            on E: EInOutError do
            begin
              if FStopping then
                Exit;
              if not (E is ESocketError) then
                raise;
              if RetryDelay = 0 then
                RetryDelay := 5
              else
                RetryDelay := Min(RetryDelay * 2, 1000);
              TLog.Logger(HttpLoggerName).Warn(
                'accept failed; retrying',
                ['error', E, 'retry_ms', RetryDelay]
              );
              Continue;
            end;
          end;
          RetryDelay := 0;
          if FStopping then
            Exit;
          var Accepted := Default(TAcceptedClient);
          Accepted.Client := Client;
          Accepted.IsTls := IsTls;
          Accepted.Tls := Tls;
          FIncoming.Send(Accepted);
          // The group body now owns the client and the slot.
          AssignedSlot := True;
        finally
          if not AssignedSlot then
            ReleaseClient(Client);
        end;
      end;
    end
  );
  FAcceptors := FAcceptors + [Task];
end;

procedure TServerRun.AcceptConnections(const Server: THttpServer; const Group: TTaskGroup);
begin
  var Incoming := FIncoming.Receiving;
  var Woken := FWake.Receiving;
  while not FStopping do
    if TTask.Select([Incoming, Woken]) = 0 then
    begin
      var Accepted := Incoming.Value;
      var Started := False;
      try
        TTask.CheckCanceled;
        if not FStopping then
        begin
          // Start from the group body so canceling an acceptor does not cancel its connections.
          Started := StartConnection(Server, Group, Accepted);
        end;
      finally
        if not Started then
          ReleaseClient(Accepted.Client);
      end;
    end;
end;

procedure TServerRun.CancelConnections;
begin
  if FForced then
    Exit;
  FForced := True;
  for var Connection in FConnections do
    Connection.FTask.Cancel;
  FWake.TrySend(True);
end;

procedure TServerRun.StartShutdown(const Server: THttpServer);
begin
  if FStopping then
    Exit;
  FStopping := True;
  if FTimeout > 0 then
    FClock := TStopwatch.StartNew;
  Server.CloseListeners;
  for var Acceptor in FAcceptors do
    Acceptor.Cancel;
  for var Connection in FConnections do
  begin
    Connection.FClosing := True;
    if not Connection.FStream.FHeadStarted or Connection.FDiscarding then
      Connection.FTask.Cancel;
  end;
  if FTimeout = 0 then
    CancelConnections;
  FWake.TrySend(True);
end;

procedure TServerRun.WatchSignals(const Server: THttpServer; const Watcher: TSignalWatcher);
begin
  Watcher.Receive;
  if not FStopping then
  begin
    StartShutdown(Server);
    Watcher.Receive;
  end;
  CancelConnections;
end;

procedure TServerRun.WaitForShutdown;
begin
  var Woken := FWake.Receiving;
  while FConnections.Count > 0 do
    if FForced or (FTimeout < 0) then
      FWake.Receive
    else
    begin
      var Remaining := Max(Int64(0), FTimeout - FClock.ElapsedMilliseconds);
      if (Remaining = 0) or (TTask.Select([Woken, TTask.After(Cardinal(Remaining))]) = 1) then
        CancelConnections;
    end;
end;

procedure TServerRun.Run(
  const Server: THttpServer;
  const Group: TTaskGroup;
  const Watcher: TSignalWatcher
);
begin
  var Signals: ITask := nil;
  try
    if Watcher <> nil then
      Signals := Group.Future(
        procedure
        begin
          WatchSignals(Server, Watcher);
        end
      );
    for var I := 0 to High(Server.FListeners) do
      StartAcceptor(
        Group,
        Server.FListeners[I],
        Server.FListenerTls[I],
        Server.FListenerTlsOptions[I]
      );
    AcceptConnections(Server, Group);
    WaitForShutdown;
  finally
    if Signals <> nil then
      Signals.Cancel;
    FAcceptors := nil;
  end;
end;

procedure THttpServer.Shutdown;
begin
  if FRun <> nil then
    TServerRun(FRun).StartShutdown(Self);
end;

procedure THttpServer.Run;
begin
  if FRun <> nil then
    raise EInvalidOperation.Create('THttpServer.Run: the server is already running');
  if Length(FListeners) = 0 then
    raise EInvalidOperation.Create(
      'THttpServer.Run: the server has no listener; call Listen first'
    );
  var State := TServerRun.Create(FOptions);
  var Watcher: TSignalWatcher := nil;
  FRun := State;
  try
    if FOptions.HandleSignals then
      Watcher := TSignals.Watch([TSignal.sigInt, TSignal.sigTerm]);
    try
      TTask.Group(
        procedure(Group: TTaskGroup)
        begin
          State.Run(Self, Group, Watcher);
        end
      );
    except
      // The caller's cancellation or deadline also reaches the children, which may fail first.
      TTask.CheckCanceled;
      raise;
    end;
    TTask.CheckCanceled;
  finally
    if Watcher <> nil then
      Watcher.Close;
    CloseListeners;
    FRun := nil;
  end;
end;
