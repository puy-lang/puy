const
  ServerBufferSize = 16384;
  InternalErrorText = 'Internal Server Error';
  HttpLoggerName = 'puy.http';

type
  TConnectionPhase = (Idle, Head, Body);

  // A connection an acceptor passes to Run, with the TLS settings of its listener; or a request
  // of the receiver of a listener (README.md 3.3), with the listener's address.
  TAcceptedClient = record
    Client: TIOStream;
    IsTls: Boolean;
    Tls: TTlsServerOptions;
    Received: TReceivedRequest;
    Local: TIPEndPoint;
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

  // The body of a request of a receiver as the server reads it: each read within ReadTimeout,
  // and no more than MaxBodySize, as on a connection.
  TReceivedBody = class(TStream)
  private
    FReceived: TReceivedRequest;
    FOptions: THttpServerOptions;
    FCount: Int64;
    FReadFailure: Exception;
    FTimedOut: Boolean;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const Received: TReceivedRequest; const Options: THttpServerOptions);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
  end;

  // Where the writer of a response to a request of a receiver writes: it drops the text of the
  // head (the receiver takes the head as parts), and each write of the body is a piece, within
  // WriteTimeout.
  TReceivedPieces = class(TStream)
  private
    FReceived: TReceivedRequest;
    FOptions: THttpServerOptions;
    // Whether the text of the head is still being dropped, and how many bytes of its blank last
    // line (CR LF CR LF) were seen
    FHeadPending: Boolean;
    FHeadEnd: Integer;
    FWriteFailed: Boolean;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const Received: TReceivedRequest; const Options: THttpServerOptions);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

  // The body of a response to a request of a receiver: the body of the writer, which checks it
  // against its Content-Length as on a connection; closing it ends the response.
  TReceivedResponseBody = class(TStream)
  private
    FReceived: TReceivedRequest;
    FFramed: TStream;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const Received: TReceivedRequest; const Framed: TStream);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
  end;

  // The request body as the handler sees it: sends 100 Continue before the first read when the
  // client asked for it, and keeps the exception of a failed read. Reads the connection, or the
  // body of a request of a receiver (Connection nil).
  TServerRequestBody = class(TStream)
  private
    FInner: TStream;
    FConnection: TServerStream;
    FContinuePending: Boolean;
    FFailure: Exception;
    FFailureStatus: Integer;
    // An event stream reads the connection from its start (THttpServerResponse.EventStream)
    FDetached: Boolean;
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

  // The stream of an upgraded connection: the bytes read ahead of the head first, then the
  // connection itself, with no timeouts of the server (the protocol above has its own).
  TUpgradedStream = class(TStream)
  private
    FInner: TStream;
    FAhead: TBytes;
    FAheadStart: Integer;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const Inner: TStream; const Ahead: TBytes);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
  end;

  // The body of an event stream (THttpServerResponse.EventStream): one write at a time, so that
  // a keep-alive comment does not cut into an event; knows when it was last written to, and
  // refuses writes after the stream ended or a write failed halfway.
  TEventStreamBody = class(TStream)
  private
    FInner: TStream;
    FLock: TMutex;
    FClock: TStopwatch;
    FLastWrite: Int64;
    FEnded: Boolean;
    FBroken: Boolean;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const Inner: TStream; Timed: Boolean);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    function QuietMilliseconds: Int64;
    procedure Finish;
  end;

  // What the server answers requests on: a connection (TServerConnection), or a request of a
  // receiver (TServerExchange). Both answer a request alike; they differ in where the bytes go.
  TServerPeer = class(TRefObject)
  private
    FServer: THttpServer;
    FTask: ITask;
    FIndex: Integer;
    FClosing: Boolean;
    FBody: TServerResponseBody;
    // The connection after a 101 answer, and the task that tells it of a shutdown
    FUpgraded: THttpUpgradedConnection;
    FShutdownTask: ITask;
    // The tasks of an event stream being sent, and whether the server ended it (the client
    // left or the server shuts down)
    FEvents: TTaskGroup;
    FEventsEnded: Boolean;
    function OpenBody(
      const Head: THttpResponseHead;
      BodyLength: Int64;
      const Method: string
    ): TStream;
    procedure Notify(const Request: THttpServerRequest; Status: Integer; const Clock: TStopwatch);
    procedure Reject(Version: THttpVersion; Status: Integer; const Text: string);
    function CheckRequest(const Head: THttpRequestHead; out Path, Query: string): Boolean;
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
    function SendEvents(
      const Request: THttpServerRequest;
      const Response: THttpServerResponse;
      const Body: TStream
    ): Boolean;
    procedure EndEvents;
    procedure NotifyShutdown;
  protected
    // Writes the head of a response and returns the stream of its body.
    function OpenHead(
      const Head: THttpResponseHead;
      BodyLength: Int64;
      const Method: string
    ): TStream; virtual; abstract;
    // Keeps the writes from here to ReleaseHead, which sends them at once (the head of a
    // response whose body is in memory goes out with the body).
    procedure HoldHead; virtual;
    procedure ReleaseHead; virtual;
    // Whether a write to the client failed (such a failure is not reported).
    function WriteFailed: Boolean; virtual; abstract;
    // Returns when the client went away, while an event stream is sent.
    procedure WaitForPeerGone; virtual; abstract;
    // Whether a shutdown closes it at once: it has not begun a request.
    function Idle: Boolean; virtual; abstract;
    // The method a refusal answers: HEAD sends no body. A connection closes after a refusal and
    // sends the text either way ('').
    function RejectMethod: string; virtual;
    procedure Upgrade(
      const Request: THttpServerRequest;
      const Response: THttpServerResponse;
      const Clock: TStopwatch
    ); virtual; abstract;
  public
    constructor Create(const Server: THttpServer);
  end;

  // One connection served from its first request to its close.
  TServerConnection = class(TServerPeer)
  private
    FStream: TServerStream;
    FReader: THttpReader;
    FWriter: THttpWriter;
    FRemote: TIPEndPoint;
    FLocal: TIPEndPoint;
    FIsTls: Boolean;
    FDiscarding: Boolean;
    procedure ReadLocalEndPoint(const Client: TStream);
    function Handshake: Boolean;
    function ServeRequest: Boolean;
    function UpgradeRefusal(const Request: THttpServerRequest): string;
  protected
    function OpenHead(
      const Head: THttpResponseHead;
      BodyLength: Int64;
      const Method: string
    ): TStream; override;
    procedure HoldHead; override;
    procedure ReleaseHead; override;
    function WriteFailed: Boolean; override;
    procedure WaitForPeerGone; override;
    function Idle: Boolean; override;
    procedure Upgrade(
      const Request: THttpServerRequest;
      const Response: THttpServerResponse;
      const Clock: TStopwatch
    ); override;
  public
    constructor Create(
      const Server: THttpServer;
      const Connection: TStream;
      const Remote: TIPEndPoint;
      Managed: Boolean
    );
    procedure Serve;
  end;

  // One request of the receiver of a listener (README.md 3.3), served to its answer.
  TServerExchange = class(TServerPeer)
  private
    FReceived: TReceivedRequest;
    FPieces: TReceivedPieces;
    FLocal: TIPEndPoint;
    // The method of the request, once its head was read
    FMethod: string;
  protected
    function OpenHead(
      const Head: THttpResponseHead;
      BodyLength: Int64;
      const Method: string
    ): TStream; override;
    function WriteFailed: Boolean; override;
    procedure WaitForPeerGone; override;
    function Idle: Boolean; override;
    function RejectMethod: string; override;
    procedure Upgrade(
      const Request: THttpServerRequest;
      const Response: THttpServerResponse;
      const Clock: TStopwatch
    ); override;
  public
    constructor Create(
      const Server: THttpServer;
      const Received: TReceivedRequest;
      const Local: TIPEndPoint
    );
    procedure Serve;
  end;

  // The tasks and shutdown state of one call to Run.
  TServerRun = class(TRefObject)
  private
    FSlots: TSemaphore;
    FAcceptors: TArray<ITask>;
    FIncoming: TChannel<TAcceptedClient>;
    FConnections: TList<TServerPeer>;
    FWake: TChannel<Boolean>;
    FGroup: TTaskGroup;
    FStopping: Boolean;
    FForced: Boolean;
    FTimeout: Integer;
    FClock: TStopwatch;
    procedure ConnectionEnded(const Connection: TServerPeer);
    procedure ReleaseClient(const Client: TIOStream);
    function StartConnection(
      const Server: THttpServer;
      const Group: TTaskGroup;
      const Accepted: TAcceptedClient
    ): Boolean;
    procedure StartAcceptor(
      const Group: TTaskGroup;
      const Listener: IStreamListener;
      IsTls: Boolean;
      const Tls: TTlsServerOptions
    );
    function StartExchange(
      const Server: THttpServer;
      const Group: TTaskGroup;
      const Accepted: TAcceptedClient
    ): Boolean;
    procedure StartReceiver(
      const Group: TTaskGroup;
      const Queue: TReceiverQueue;
      const Local: TIPEndPoint
    );
    procedure AcceptConnections(const Server: THttpServer; const Group: TTaskGroup);
    procedure CancelConnections;
    procedure StartNotify(const Connection: TServerPeer);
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

// Whether a request head announces body bytes: chunked, or a Content-Length other than 0 (the
// reader validated the value, so 00 is 0).
function HasRequestBody(const Headers: THttpHeaders): Boolean;
begin
  Result := Headers.Contains('Transfer-Encoding') or
      (Headers.Contains('Content-Length') and (StrToInt64(Headers.Value('Content-Length')) <> 0));
end;

procedure CheckTimeout(const Field: string; Value: Integer);
begin
  if Value < -1 then
    raise EArgumentOutOfRangeException.Create(
      'THttpServerOptions.' + Field + ' must be -1 or more'
    );
end;

// Runs Read within Limit milliseconds (-1: no limit). TimedOut tells the server's own timeout
// from the caller's deadline, which raises its own exception.
function ReadWithin(Limit: Integer; const Read: TFunc<Integer>; var TimedOut: Boolean): Integer;
begin
  if Limit < 0 then
    Exit(Read());
  try
    Result := TTask.WithTimeout<Integer>(Limit, Read);
  except
    on ETimeoutError do
    begin
      TTask.CheckCanceled;
      TimedOut := True;
      raise;
    end;
  end;
end;

// Runs Write within Limit milliseconds (-1: no limit).
procedure WriteWithin(Limit: Integer; const Write: TProc);
begin
  if Limit < 0 then
    Write()
  else
    TTask.WithTimeout(Limit, Write);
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
  Result.EventStreamHeartbeat := 15000;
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
  Result := ReadWithin(
    Limit,
    function: Integer
    begin
      Result := FInner.Read(FScratch, 0, Count);
    end,
    FTimedOut
  );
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
    WriteWithin(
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

{ TReceivedBody }

constructor TReceivedBody.Create(
  const Received: TReceivedRequest;
  const Options: THttpServerOptions
);
begin
  inherited Create;
  FReceived := Received;
  FOptions := Options;
end;

function TReceivedBody.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TReceivedBody.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function TReceivedBody.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the HTTP body is read-only');
end;

// The handler's Close leaves the rest unread: the request has no connection to keep.
procedure TReceivedBody.Close;
begin
end;

function TReceivedBody.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  if Count = 0 then
    Exit(0);
  if FReadFailure <> nil then
    raise EStreamError.Create('the HTTP request body is broken: an earlier read failed');
  FTimedOut := False;
  var Piece: TBytes := nil;
  try
    ReadWithin(
      FOptions.ReadTimeout,
      function: Integer
      begin
        Piece := FReceived.Read(Count);
        Result := Length(Piece);
      end,
      FTimedOut
    );
  except
    on E: Exception do
    begin
      FReadFailure := E;
      raise;
    end;
  end;
  var Limit := FOptions.Limits.MaxBodySize;
  if (Limit >= 0) and (Length(Piece) > Limit - FCount) then
  begin
    // The text of the reader of a connection (Puy.Net.Http README.md, the limits); later reads
    // fail as after a failed read of a connection's body
    FReadFailure := EHttpProtocolError.Create(
      'the HTTP message body is larger than ' + IntToStr(Limit) + ' bytes',
      THttpStatus.ContentTooLarge
    );
    raise FReadFailure;
  end;
  Inc(FCount, Length(Piece));
  Result := Length(Piece);
  BytesCopy(Buffer, Offset, Piece, 0, Result);
end;

{ TReceivedPieces }

constructor TReceivedPieces.Create(
  const Received: TReceivedRequest;
  const Options: THttpServerOptions
);
begin
  inherited Create;
  FReceived := Received;
  FOptions := Options;
  FHeadPending := True;
end;

function TReceivedPieces.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TReceivedPieces.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the stream is write-only');
end;

function TReceivedPieces.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function TReceivedPieces.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  Result := Count;
  // The writer writes the text of the head first, in as many writes as it likes: it ends at the
  // first CR LF CR LF (no line of a head holds a line break)
  while FHeadPending and (Count > 0) do
  begin
    var B := Buffer[Offset];
    if ((FHeadEnd mod 2 = 0) and (B = 13)) or ((FHeadEnd mod 2 = 1) and (B = 10)) then
      Inc(FHeadEnd)
    else if B = 13 then
      FHeadEnd := 1
    else
      FHeadEnd := 0;
    FHeadPending := FHeadEnd < 4;
    Inc(Offset);
    Dec(Count);
  end;
  if Count = 0 then
    Exit;
  if FWriteFailed then
    raise EStreamError.Create('the response is broken: an earlier write failed');
  var Piece := Copy(Buffer, Offset, Count);
  try
    WriteWithin(
      FOptions.WriteTimeout,
      procedure
      begin
        FReceived.Write(Piece);
      end
    );
  except
    FWriteFailed := True;
    raise;
  end;
end;

{ TReceivedResponseBody }

constructor TReceivedResponseBody.Create(const Received: TReceivedRequest; const Framed: TStream);
begin
  inherited Create;
  FReceived := Received;
  FFramed := Framed;
end;

function TReceivedResponseBody.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TReceivedResponseBody.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the stream is write-only');
end;

function TReceivedResponseBody.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function TReceivedResponseBody.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FFramed.Write(Buffer, Offset, Count);
end;

// A body shorter than its Content-Length fails here, as on a connection, and the response is
// left cut short.
procedure TReceivedResponseBody.Close;
begin
  FFramed.Close;
  FReceived.Finish;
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
  if FDetached then
    raise EStreamError.Create(
      'the HTTP request body cannot be read once the event stream has started; ' +
          'read it in the handler'
    );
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
      var TimedOut := False;
      var Broken := False;
      if FConnection <> nil then
      begin
        TimedOut := FConnection.TimedOut;
        Broken := FConnection.FReadFailure = E;
      end
      else if FInner is TReceivedBody then
      begin
        TimedOut := TReceivedBody(FInner).FTimedOut;
        Broken := TReceivedBody(FInner).FReadFailure = E;
      end;
      if TimedOut then
      begin
        FFailure := E;
        FFailureStatus := THttpStatus.RequestTimeout;
      end
      else if Broken then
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

{ TUpgradedStream }

constructor TUpgradedStream.Create(const Inner: TStream; const Ahead: TBytes);
begin
  inherited Create;
  FInner := Inner;
  FAhead := Ahead;
end;

function TUpgradedStream.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TUpgradedStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function TUpgradedStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  if FAheadStart < Length(FAhead) then
  begin
    Result := Min(Count, Length(FAhead) - FAheadStart);
    BytesCopy(Buffer, Offset, FAhead, FAheadStart, Result);
    Inc(FAheadStart, Result);
    if FAheadStart = Length(FAhead) then
    begin
      FAhead := nil;
      FAheadStart := 0;
    end;
    Exit;
  end;
  Result := FInner.Read(Buffer, Offset, Count);
end;

function TUpgradedStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  FInner.WriteBuffer(Buffer, Offset, Count);
  Result := Count;
end;

// Closes the connection (a TLS stream sends close_notify): the protocol above may end it before
// its procedure returns, as a WebSocket server does.
procedure TUpgradedStream.Close;
begin
  FInner.Close;
end;

{ TEventStreamBody }

constructor TEventStreamBody.Create(const Inner: TStream; Timed: Boolean);
begin
  inherited Create;
  FInner := Inner;
  FLock := TMutex.Create;
  if Timed then
    FClock := TStopwatch.StartNew;
end;

function TEventStreamBody.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TEventStreamBody.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the stream is write-only');
end;

function TEventStreamBody.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function TEventStreamBody.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  if FEnded then
    raise EInvalidOperation.Create('the event stream has ended');
  FLock.Acquire;
  try
    // The stream may have ended while this write waited for its turn
    if FEnded then
      raise EInvalidOperation.Create('the event stream has ended');
    if FBroken then
      raise EStreamError.Create('the connection is broken: an earlier write failed');
    try
      FInner.WriteBuffer(Buffer, Offset, Count);
    except
      FBroken := True;
      raise;
    end;
    if FClock.IsRunning then
      FLastWrite := FClock.ElapsedMilliseconds;
  finally
    FLock.Release;
  end;
  Result := Count;
end;

// Milliseconds since the last write (or since the stream began).
function TEventStreamBody.QuietMilliseconds: Int64;
begin
  Result := FClock.ElapsedMilliseconds - FLastWrite;
end;

// Refuses later writes, after waiting for the one going on.
procedure TEventStreamBody.Finish;
begin
  FLock.Acquire;
  FEnded := True;
  FLock.Release;
end;

{ TServerPeer }

constructor TServerPeer.Create(const Server: THttpServer);
begin
  inherited Create;
  FServer := Server;
end;

procedure TServerPeer.HoldHead;
begin
end;

procedure TServerPeer.ReleaseHead;
begin
end;

function TServerPeer.RejectMethod: string;
begin
  Result := '';
end;

{ TServerConnection }

constructor TServerConnection.Create(
  const Server: THttpServer;
  const Connection: TStream;
  const Remote: TIPEndPoint;
  Managed: Boolean
);
begin
  inherited Create(Server);
  FStream := TServerStream.Create(Connection, Server.FOptions, Managed);
  FReader := THttpReader.Create(FStream, Server.FOptions.Limits);
  FWriter := THttpWriter.Create(FStream);
  FRemote := Remote;
  FIsTls := Connection is TTlsStream;
  ReadLocalEndPoint(Connection);
end;

procedure TServerConnection.ReadLocalEndPoint(const Client: TStream);
begin
  FLocal := SocketEndPoint(Client, False);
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

function TServerConnection.OpenHead(
  const Head: THttpResponseHead;
  BodyLength: Int64;
  const Method: string
): TStream;
begin
  Result := FWriter.WriteResponseHead(Head, BodyLength, Method);
end;

procedure TServerConnection.HoldHead;
begin
  FStream.Hold;
end;

procedure TServerConnection.ReleaseHead;
begin
  FStream.Release;
end;

function TServerConnection.WriteFailed: Boolean;
begin
  Result := FStream.WriteFailed;
end;

// Nothing of the next request was read, or the body of the last one is being dropped.
function TServerConnection.Idle: Boolean;
begin
  Result := not FStream.FHeadStarted or FDiscarding;
end;

{ TServerPeer }

// Writes the head of a response and returns its body, which counts the bytes for OnResponse.
function TServerPeer.OpenBody(
  const Head: THttpResponseHead;
  BodyLength: Int64;
  const Method: string
): TStream;
begin
  FBody := TServerResponseBody.Create(OpenHead(Head, BodyLength, Method));
  Result := FBody;
end;

// Tells OnResponse about the answer to Request, if its head was written. A failure of
// OnResponse is reported like a failure of the handler (a cancellation is not); the
// connection carries on.
procedure TServerPeer.Notify(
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
procedure TServerPeer.Reject(Version: THttpVersion; Status: Integer; const Text: string);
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
    var Method := RejectMethod;
    var Body := OpenBody(Head, Length(Bytes), Method);
    if Method <> 'HEAD' then
      Body.WriteBuffer(Bytes, Length(Bytes));
    Body.Close;
  except
    on Exception do
      TTask.CheckCanceled;
  end;
end;

// Writes the response; returns whether the connection may carry another request.
function TServerPeer.Answer(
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
    THttpServerResponse.TBodyKind.EventStream:
    begin
      BodyLength := -1;
      // The stream ends with the connection: the client's reconnection is a new request
      KeepOpen := False;
    end;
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
    HoldHead;
  try
    var Body := OpenBody(Head, BodyLength, Method);
    HeadWritten := True;
    var Complete := True;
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
        THttpServerResponse.TBodyKind.EventStream:
          Complete := SendEvents(Request, Response, Body);
      end;
    Response.FStream := nil;
    if Complete then
      Body.Close;
  finally
    if Held then
      try
        ReleaseHead;
      except
        // The head went out with the body: a failure is a failed write of the head, which
        // OnResponse is not told about
        FBody := nil;
        raise;
      end;
  end;
  Result := KeepOpen;
end;

// The checks of a request head before the handler (README.md 4.3): answers a request the server
// refuses and returns False. Path and Query are the parts of the target.
function TServerPeer.CheckRequest(
  const Head: THttpRequestHead;
  out Path, Query: string
): Boolean;
begin
  Result := False;
  Path := '';
  Query := '';
  var Version := Head.Version;
  if Head.Method = 'CONNECT' then
  begin
    Reject(Version, THttpStatus.NotImplemented, 'the method CONNECT is not supported');
    Exit;
  end;
  if not TargetParts(Head, Path, Query) then
  begin
    Reject(Version, THttpStatus.BadRequest, TargetErrorText(Head.Target));
    Exit;
  end;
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
  var Path: string;
  var Query: string;
  if not CheckRequest(Head, Path, Query) then
    Exit;
  // Only a body that has bytes to send waits for 100 Continue (CheckRequest refused any other
  // expectation).
  var ExpectContinue := (Version = THttpVersion.Http11) and Head.Headers.Contains('Expect') and
      HasRequestBody(Head.Headers);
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
function TServerPeer.HandleRequest(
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
  if Response.FKind = THttpServerResponse.TBodyKind.Upgrade then
  begin
    Upgrade(Request, Response, Clock);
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
      if WriteFailed or (E is ECanceledError) or (E is EInterrupted) then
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

// Watches the connection while an event stream is sent: returns when the client closed it or
// it failed. What arrives meanwhile (a request body, pipelined requests) is dropped.
procedure WatchPeer(const Connection: TStream);
begin
  var Scratch: TBytes;
  SetLength(Scratch, 4096);
  try
    while Connection.Read(Scratch, 0, Length(Scratch)) > 0 do
    begin
    end;
  except
    on E: Exception do
      // A cancellation of the watch goes on (TTask.CheckCanceled does not raise again while
      // that cancellation unwinds); any other failure ends the connection.
      if (E is ECanceledError) or (E is EInterrupted) or (E is ETimeoutError) then
        raise;
  end;
end;

procedure TServerConnection.WaitForPeerGone;
begin
  WatchPeer(FStream.FInner);
end;

// Sends a comment when the stream was quiet for Interval milliseconds, until canceled.
procedure KeepEventsAlive(
  const Body: TEventStreamBody;
  const Writer: TEventStreamWriter;
  Interval: Integer
);
begin
  while True do
  begin
    var Quiet := Body.QuietMilliseconds;
    if Quiet >= Interval then
    begin
      try
        Writer.Comment('');
      except
        // The stream ended while the comment waited for its turn
        on EInvalidOperation do
          if Body.FEnded then
            Exit
          else
            raise;
      end;
    end
    else
      Sleep(Cardinal(Interval - Quiet));
  end;
end;

// Runs the procedure of an event stream in a group with a task that watches the connection
// and one that sends keep-alive comments; the client's disconnection and the server's shutdown
// cancel the group. Returns whether the body may be ended normally (False when the client
// left or a write stopped halfway).
function TServerPeer.SendEvents(
  const Request: THttpServerRequest;
  const Response: THttpServerResponse;
  const Body: TStream
): Boolean;
begin
  (Request.Body as TServerRequestBody).FDetached := True;
  var Interval := FServer.FOptions.EventStreamHeartbeat;
  if not TCapabilities.Clock then
    Interval := 0;
  var Events := TEventStreamBody.Create(Body, Interval > 0);
  var Writer := TEventStreamWriter.Create(Events);
  var PeerGone := False;
  FEventsEnded := False;
  try
    try
      TTask.Group(
        procedure(Group: TTaskGroup)
        begin
          FEvents := Group;
          var Watch := Group.Future(
            procedure
            begin
              WaitForPeerGone;
              PeerGone := True;
              EndEvents;
            end
          );
          var Beat: ITask := nil;
          if Interval > 0 then
            Beat := Group.Future(
              procedure
              begin
                KeepEventsAlive(Events, Writer, Interval);
              end
            );
          // The server began to shut down while the handler ran
          if FClosing then
            EndEvents;
          try
            Response.FEvents(Writer);
          finally
            // A keep-alive comment being written goes out whole before the watch stops
            Events.Finish;
            Watch.Cancel;
            if Beat <> nil then
              Beat.Cancel;
          end;
        end
      );
    except
      on ECanceledError do
        // The server's own cancellation ends the stream. A cancellation of the connection's
        // task as well raises again at its next wait (spec/tasks.md 5.3).
        if not FEventsEnded then
          raise;
    end;
  finally
    // Also after a failure of Write: a shutdown then has no group left to cancel
    FEvents := nil;
  end;
  Result := not PeerGone and not Events.FBroken;
end;

// Cancels the event stream being sent, once.
procedure TServerPeer.EndEvents;
begin
  if (FEvents = nil) or FEventsEnded then
    Exit;
  FEventsEnded := True;
  FEvents.Cancel;
end;

// Why the server cannot answer Request with a 101 (RFC 9110 7.8), or '' if it can.
function TServerConnection.UpgradeRefusal(const Request: THttpServerRequest): string;
begin
  Result := '';
  if Request.Version <> THttpVersion.Http11 then
    Result := 'an HTTP/1.0 request cannot be upgraded'
  else if Request.Method = 'HEAD' then
    Result := 'a HEAD request cannot be upgraded'
  else if HasRequestBody(Request.Headers) then
    Result := 'a request with a body cannot be upgraded';
end;

// Answers with 101 and hands the connection to the procedure of the response; the connection
// closes when it returns.
procedure TServerConnection.Upgrade(
  const Request: THttpServerRequest;
  const Response: THttpServerResponse;
  const Clock: TStopwatch
);
begin
  var Version := Request.Version;
  var Refusal := UpgradeRefusal(Request);
  if Refusal <> '' then
  begin
    FServer.Report(
      Request,
      EInvalidOperation.Create('THttpServerResponse.Upgrade: ' + Refusal),
      'handler failed'
    );
    Reject(Version, THttpStatus.InternalServerError, InternalErrorText);
    Notify(Request, THttpStatus.InternalServerError, Clock);
    Exit;
  end;
  if FClosing then
    TTask.CheckCanceled;
  var Head := THttpResponseHead.Create;
  Head.Version := THttpVersion.Http11;
  Head.StatusCode := THttpStatus.SwitchingProtocols;
  // The server writes Connection and Upgrade itself, last
  for var Header in Response.Headers do
    if not SameText(Header.Name, 'Connection') and not SameText(Header.Name, 'Upgrade') then
      Head.Headers.Add(Header.Name, Header.Value);
  if not Head.Headers.Contains('Date') and TCapabilities.Clock then
    Head.Headers.Add('Date', FServer.Date);
  Head.Headers.Add('Connection', 'Upgrade');
  Head.Headers.Add('Upgrade', Response.FProtocol);
  try
    OpenBody(Head, 0, Request.Method).Close;
  except
    on E: Exception do
    begin
      TTask.CheckCanceled;
      if FStream.WriteFailed or (E is ECanceledError) or (E is EInterrupted) then
        Exit;
      // A header the writer refuses: nothing went out
      FServer.Report(Request, E, 'handler failed');
      Reject(Version, THttpStatus.InternalServerError, InternalErrorText);
      Notify(Request, THttpStatus.InternalServerError, Clock);
      Exit;
    end;
  end;
  Notify(Request, THttpStatus.SwitchingProtocols, Clock);
  // The bytes after the head: those the reader holds, then those the connection read ahead
  var Ahead := FReader.TakeBuffered;
  if FStream.FStop > FStream.FStart then
  begin
    Ahead := Ahead + Copy(FStream.FScratch, FStream.FStart, FStream.FStop - FStream.FStart);
    FStream.FStart := FStream.FStop;
  end;
  FUpgraded := THttpUpgradedConnection.Create(
    Request,
    TUpgradedStream.Create(FStream.FInner, Ahead)
  );
  FUpgraded.FShutdownRequested := FClosing;
  try
    try
      Response.FRun(FUpgraded);
    finally
      // OnShutdown often captures the connection: drop it so the two do not keep each other
      FUpgraded.FOnShutdown := nil;
    end;
  except
    on E: Exception do
    begin
      TTask.CheckCanceled;
      if not ((E is ECanceledError) or (E is EInterrupted)) then
        FServer.Report(Request, E, 'upgraded connection failed');
    end;
  end;
end;

// The second stage of a shutdown for an upgraded connection: calls its OnShutdown in the task
// the server started for it. A failure is reported like one of the handler.
procedure TServerPeer.NotifyShutdown;
begin
  FUpgraded.FShutdownRequested := True;
  var Call := FUpgraded.TakeShutdown;
  if not Assigned(Call) then
    Exit;
  var Request := FUpgraded.Request;
  TLog.WithFields(
    ['request_id', Request.Id],
    procedure
    begin
      try
        Call();
      except
        on E: Exception do
        begin
          TTask.CheckCanceled;
          if not ((E is ECanceledError) or (E is EInterrupted)) then
            FServer.Report(Request, E, 'OnShutdown failed');
        end;
      end;
    end
  );
end;

procedure TServerConnection.Serve;
begin
  if not Handshake then
    Exit;
  repeat
  until not ServeRequest or FClosing;
end;

{ TServerExchange }

constructor TServerExchange.Create(
  const Server: THttpServer;
  const Received: TReceivedRequest;
  const Local: TIPEndPoint
);
begin
  inherited Create(Server);
  FReceived := Received;
  FLocal := Local;
end;

// The response headers the receiver does not take: the lines of a connection, which
// wasi:http forbids, and the length, which the server gives itself.
function IsConnectionHeader(const Name: string): Boolean;
begin
  Result := SameText(Name, 'Connection') or SameText(Name, 'Keep-Alive') or
      SameText(Name, 'Proxy-Connection') or SameText(Name, 'Transfer-Encoding') or
      SameText(Name, 'TE') or SameText(Name, 'Upgrade') or SameText(Name, 'Content-Length');
end;

// The head goes to the receiver as parts, without the lines of a connection and with the length
// of the body as Content-Length when it is known (README.md 3.3). The body goes through the
// writer of a connection as HTTP/1.0, which checks a known length and leaves an unknown one as
// it is.
function TServerExchange.OpenHead(
  const Head: THttpResponseHead;
  BodyLength: Int64;
  const Method: string
): TStream;
begin
  var Names: TArray<string> := nil;
  var Values: TArray<string> := nil;
  for var Header in Head.Headers do
    if not IsConnectionHeader(Header.Name) then
    begin
      Names := Names + [Header.Name];
      Values := Values + [Header.Value];
    end;
  // 1xx and 204 have no Content-Length (RFC 9110 8.6), as the writer has it
  if (BodyLength >= 0) and (Head.StatusCode >= 200) and
      (Head.StatusCode <> THttpStatus.NoContent) then
  begin
    Names := Names + ['Content-Length'];
    Values := Values + [IntToStr(BodyLength)];
  end;
  var Framing := THttpResponseHead.Create;
  Framing.Version := THttpVersion.Http10;
  Framing.StatusCode := Head.StatusCode;
  FPieces := TReceivedPieces.Create(FReceived, FServer.FOptions);
  var Framed := THttpWriter.Create(FPieces).WriteResponseHead(Framing, BodyLength, Method);
  FReceived.Respond(Head.StatusCode, Names, Values);
  Result := TReceivedResponseBody.Create(FReceived, Framed);
end;

function TServerExchange.RejectMethod: string;
begin
  Result := FMethod;
end;

function TServerExchange.WriteFailed: Boolean;
begin
  Result := (FPieces <> nil) and FPieces.FWriteFailed;
end;

procedure TServerExchange.WaitForPeerGone;
begin
  FReceived.WaitClosed;
end;

// A received request is served from the start: a shutdown lets it be answered.
function TServerExchange.Idle: Boolean;
begin
  Result := False;
end;

// The receiver carries requests, not connections: there is nothing to hand over after a 101.
procedure TServerExchange.Upgrade(
  const Request: THttpServerRequest;
  const Response: THttpServerResponse;
  const Clock: TStopwatch
);
begin
  FServer.Report(
    Request,
    ENotSupportedException.Create(
      'THttpServerResponse.Upgrade: a request of the receiver of the host cannot be upgraded'
    ),
    'handler failed'
  );
  Reject(
    Request.Version,
    THttpStatus.NotImplemented,
    THttpStatus.ReasonPhrase(THttpStatus.NotImplemented)
  );
  Notify(Request, THttpStatus.NotImplemented, Clock);
end;

// A part of a received head as a line of its text: a line break in it becomes NUL, which the
// reader refuses as the control character it is (a header value), and cannot end the line.
function HeadPart(const Part: string): string;
begin
  Result := Part.Replace(#13, #0).Replace(#10, #0);
end;

// The head of a received request, read from its text by the reader of a connection, so that the
// limits and the refusals of a head are the same (README.md 3.3). A Host line comes from the
// authority when the headers have none.
function ReceivedHead(
  const Received: TReceivedRequest;
  const Limits: THttpLimits;
  out Reader: THttpReader
): THttpRequestHead;
begin
  var Names := Received.HeaderNames;
  var Values := Received.HeaderValues;
  var Text := HeadPart(Received.Method) + ' ' + HeadPart(Received.PathWithQuery) +
      ' HTTP/1.1'#13#10;
  var HasHost := False;
  for var I := 0 to High(Names) do
  begin
    if SameText(Names[I], 'Host') then
      HasHost := True;
    // A colon in a name cannot move the rest of it into the value
    Text := Text + HeadPart(Names[I]).Replace(':', #0) + ': ' + HeadPart(Values[I]) + #13#10;
  end;
  if not HasHost and (Received.Authority <> '') then
    Text := Text + 'Host: ' + HeadPart(Received.Authority) + #13#10;
  Reader := THttpReader.Create(
    TBytesStream.Create(TEncoding.UTF8.GetBytes(Text + #13#10)),
    Limits
  );
  Result := Reader.ReadRequestHead;
end;

procedure TServerExchange.Serve;
begin
  var Reader: THttpReader;
  var Head: THttpRequestHead;
  try
    Head := ReceivedHead(FReceived, FServer.FOptions.Limits, Reader);
    FMethod := Head.Method;
  except
    on E: EHttpProtocolError do
    begin
      Reject(THttpVersion.Http11, E.StatusCode, E.Message);
      Exit;
    end;
  end;
  var Path: string;
  var Query: string;
  // The receiver hands over the body as it comes: an Expect: 100-continue has nothing to wait
  // for
  if not CheckRequest(Head, Path, Query) then
    Exit;
  // The framing of the body after the checks of 4.3, as on a connection: a Content-Length above
  // MaxBodySize is refused here
  try
    Reader.OpenRequestBody(Head);
  except
    on E: EHttpProtocolError do
    begin
      Reject(Head.Version, E.StatusCode, E.Message);
      Exit;
    end;
  end;
  var Body := TServerRequestBody.Create(
    TReceivedBody.Create(FReceived, FServer.FOptions),
    nil,
    False
  );
  var Request := THttpServerRequest.Create(
    Head,
    Path,
    Query,
    Body,
    TIPEndPoint.Create(TIPAddress.Loopback, 0),
    FLocal,
    False,
    FServer.RequestId(Head.Headers)
  );
  TLog.WithFields(
    ['request_id', Request.Id],
    procedure
    begin
      HandleRequest(Request, Body);
    end
  );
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
  if Options.EventStreamHeartbeat < 0 then
    raise EArgumentOutOfRangeException.Create(
      'THttpServerOptions.EventStreamHeartbeat must be 0 or more'
    );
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
  const Listener: IStreamListener;
  IsTls: Boolean;
  const Tls: TTlsServerOptions
);
begin
  // First, as both fail on a closed listener: the server then keeps none of it.
  var EndPoint := Default(TIPEndPoint);
  if Listener is TTcpListener then
    EndPoint := (Listener as TTcpListener).LocalEndPoint
  else
    Listener.Address;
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

procedure THttpServer.Listen(const Listener: IStreamListener);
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

// A listener made elsewhere may fail to close: the others close all the same. Its Close may also
// wait: a listener stays in the list until it is closed, so that Run closes the rest at its end
// when the task closing them is canceled.
procedure THttpServer.CloseListeners;
begin
  while Length(FListeners) > 0 do
  begin
    var Failure: Exception := nil;
    try
      FListeners[0].Close;
    except
      on E: Exception do
        Failure := E;
    end;
    if Failure <> nil then
    begin
      TTask.CheckCanceled;
      TLog.Logger(HttpLoggerName).Warn('closing a listener failed', ['error', Failure]);
    end;
    FListeners := Copy(FListeners, 1, MaxInt);
  end;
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
  FConnections := TList<TServerPeer>.Create;
  FWake := TChannel<Boolean>.Create(1);
  FTimeout := Options.ShutdownTimeout;
end;

destructor TServerRun.Destroy;
begin
  FConnections.Free;
  inherited;
end;

procedure TServerRun.ConnectionEnded(const Connection: TServerPeer);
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
  if Connection.FShutdownTask <> nil then
  begin
    Connection.FShutdownTask.Cancel;
    Connection.FShutdownTask := nil;
  end;
  FSlots.Release;
  if FStopping and (FConnections.Count = 0) then
    FWake.TrySend(True);
end;

// Closes an accepted connection. A stream of a listener made elsewhere may fail to close, which
// is a failure of that connection only.
procedure CloseClient(const Client: TIOStream);
begin
  try
    Client.Close;
  except
    on Exception do
    begin
      // The connection is over either way
    end;
  end;
end;

procedure TServerRun.ReleaseClient(const Client: TIOStream);
begin
  if Client <> nil then
    CloseClient(Client);
  FSlots.Release;
end;

// Starts the task of an accepted connection; returns False, leaving the client to the caller,
// when the TLS settings no longer hold or the stream is already closed (one of a listener made
// elsewhere): such a connection closes like a failed handshake, and Run goes on.
function TServerRun.StartConnection(
  const Server: THttpServer;
  const Group: TTaskGroup;
  const Accepted: TAcceptedClient
): Boolean;
begin
  Result := False;
  var Client := Accepted.Client;
  var Stream := Client;
  var Remote: TIPEndPoint;
  // No I/O
  try
    Remote := SocketEndPoint(Client, True);
    // ListenTls checked the settings, but ClientTrust is a shared reference that may have
    // changed since
    if Accepted.IsTls then
      Stream := TTlsStream.CreateServer(Client, Accepted.Tls);
    // The close_notify at the end must not wait forever on a client that stops reading. The
    // stream of a TTlsListener has no timeout either, unless its maker set one.
    if (Stream is TTlsStream) and (Stream.WriteTimeout = -1) then
      Stream.WriteTimeout := Server.FOptions.WriteTimeout;
  except
    on Exception do
      Exit;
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
          CloseClient(Stream);
          CloseClient(Client);
        end;
      finally
        ConnectionEnded(Connection);
      end;
    end
  );
  Connection.FIndex := FConnections.Add(Connection);
  Result := True;
end;

// Starts the task of a request of a receiver.
function TServerRun.StartExchange(
  const Server: THttpServer;
  const Group: TTaskGroup;
  const Accepted: TAcceptedClient
): Boolean;
begin
  var Exchange := TServerExchange.Create(Server, Accepted.Received, Accepted.Local);
  Exchange.FTask := Group.Future(
    procedure
    begin
      try
        try
          // A task canceled before its first turn still enters the cleanup blocks.
          TTask.CheckCanceled;
          Exchange.Serve;
        finally
          // An unanswered request is failed by the host; a body cut short stays cut
          Exchange.FReceived.Abort;
        end;
      finally
        ConnectionEnded(Exchange);
      end;
    end
  );
  Exchange.FIndex := FConnections.Add(Exchange);
  Result := True;
end;

// Takes the requests of the receiver of a listener as an acceptor takes its connections; the
// queue closes when the task ends (a shutdown cancels it, a failure of the receiver ends it), and
// the host answers later requests. A request takes a slot of MaxConnections once it arrived: a
// task that waits for one holds none.
procedure TServerRun.StartReceiver(
  const Group: TTaskGroup;
  const Queue: TReceiverQueue;
  const Local: TIPEndPoint
);
begin
  var Task := Group.Future(
    procedure
    begin
      try
        while not FStopping do
        begin
          var Received: TReceivedRequest := nil;
          var Held := False;
          var Passed := False;
          try
            try
              Received := Queue.NextRequest;
            except
              on E: EHttpReceiverError do
              begin
                TLog.Logger(HttpLoggerName).Warn(
                  'receiver failed; it takes no more requests',
                  ['error', E, 'port', Local.Port]
                );
                Exit;
              end;
            end;
            if (Received = nil) or FStopping then
              Exit;
            FSlots.Acquire;
            Held := True;
            if FStopping then
              Exit;
            var Accepted := Default(TAcceptedClient);
            Accepted.Received := Received;
            Accepted.Local := Local;
            FIncoming.Send(Accepted);
            // The group body now owns the request and the slot.
            Passed := True;
          finally
            if not Passed then
            begin
              if Received <> nil then
                Received.Abort;
              if Held then
                FSlots.Release;
            end;
          end;
        end;
      finally
        Queue.Close;
      end;
    end
  );
  FAcceptors := FAcceptors + [Task];
end;

// Whether Listener was closed: Address then fails (Puy.Net.Transport/README.md 4).
function IsListenerClosed(const Listener: IStreamListener): Boolean;
begin
  Result := False;
  try
    Listener.Address;
  except
    on Exception do
      Result := True;
  end;
end;

procedure TServerRun.StartAcceptor(
  const Group: TTaskGroup;
  const Listener: IStreamListener;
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
        var Client: TIOStream := nil;
        var AssignedSlot := False;
        try
          if FStopping then
            Exit;
          var Failure: Exception := nil;
          try
            Client := Listener.AcceptStream;
          except
            on E: Exception do
              Failure := E;
          end;
          if Failure <> nil then
            TTask.CheckCanceled;
          // Closing the listener may have ended the wait
          if FStopping then
            Exit;
          if Failure <> nil then
          begin
            // Not a cancellation of this task: the group would take it for one, and the listener
            // would stop accepting without a word
            if (Failure is ECanceledError) or (Failure is EInterrupted) then
              raise EInvalidOperation.Create(
                'THttpServer.Run: AcceptStream of the listener raised ' + Failure.ClassName +
                    ': ' + Failure.Message
              );
            if not (Failure is EInOutError) or IsListenerClosed(Listener) then
              raise Failure;
            if RetryDelay = 0 then
              RetryDelay := 5
            else
              RetryDelay := Min(RetryDelay * 2, 1000);
            TLog.Logger(HttpLoggerName).Warn(
              'accept failed; retrying',
              ['error', Failure, 'retry_ms', RetryDelay]
            );
            Continue;
          end;
          // Trying again could fail at once forever
          if Client = nil then
            raise EInvalidOperation.Create(
              'THttpServer.Run: AcceptStream of the listener returned nil'
            );
          RetryDelay := 0;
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
          if Accepted.Received <> nil then
            Started := StartExchange(Server, Group, Accepted)
          else
            Started := StartConnection(Server, Group, Accepted);
        end;
      finally
        if not Started then
        begin
          if Accepted.Received <> nil then
            Accepted.Received.Abort;
          ReleaseClient(Accepted.Client);
        end;
      end;
    end;
end;

procedure TServerRun.CancelConnections;
begin
  if FForced then
    Exit;
  FForced := True;
  for var Connection in FConnections do
  begin
    Connection.FTask.Cancel;
    if Connection.FShutdownTask <> nil then
      Connection.FShutdownTask.Cancel;
  end;
  FWake.TrySend(True);
end;

// Tells an upgraded connection of the shutdown in a task of its own: OnShutdown may wait (to
// write a close frame), and Shutdown returns at once.
procedure TServerRun.StartNotify(const Connection: TServerPeer);
begin
  // Run is ending: the group cancels the connection's task
  if FGroup = nil then
    Exit;
  Connection.FShutdownTask := FGroup.Future(
    procedure
    begin
      Connection.NotifyShutdown;
    end
  );
end;

procedure TServerRun.StartShutdown(const Server: THttpServer);
begin
  if FStopping then
    Exit;
  FStopping := True;
  if FTimeout > 0 then
    FClock := TStopwatch.StartNew;
  // At once for TCP, whose Close does not wait. Run closes the others, as their Close may wait:
  // Shutdown returns at once, and the task that called it may be canceled.
  for var Listener in Server.FListeners do
    if Listener is TTcpListener then
      Listener.Close;
  for var Acceptor in FAcceptors do
    Acceptor.Cancel;
  for var Connection in FConnections do
  begin
    Connection.FClosing := True;
    if Connection.FUpgraded <> nil then
      StartNotify(Connection)
    else if Connection.FEvents <> nil then
      Connection.EndEvents
    else if Connection.Idle then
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
  FGroup := Group;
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
    // The receivers of the plain TCP listeners, one for each port (127.0.0.1 and ::1 may both
    // listen on it): a request of a receiver has no TLS, and another listener has no port
    var Ports: TArray<Word> := nil;
    for var I := 0 to High(Server.FListeners) do
      if not Server.FListenerTls[I] and (Server.FListeners[I] is TTcpListener) then
      begin
        var Local := (Server.FListeners[I] as TTcpListener).LocalEndPoint;
        var Opened := False;
        for var Port in Ports do
          if Port = Local.Port then
            Opened := True;
        if Opened then
          Continue;
        Ports := Ports + [Local.Port];
        var Queue := Puy.Net.HttpServer.Native.OpenReceiver(Local.Port);
        if Queue <> nil then
          StartReceiver(Group, Queue, Local);
      end;
    AcceptConnections(Server, Group);
    // In a task of its own, so that a Close that waits does not hold up ShutdownTimeout; the
    // group waits for it
    Group.Future(
      procedure
      begin
        Server.CloseListeners;
      end
    );
    WaitForShutdown;
  finally
    if Signals <> nil then
      Signals.Cancel;
    FAcceptors := nil;
    FGroup := nil;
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
