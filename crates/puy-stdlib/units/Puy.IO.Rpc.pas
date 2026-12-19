unit Puy.IO.Rpc;

// TRpcEndpoint: requests and responses over a message connection (Puy.IO.Messages). Functions
// registered by name are called from the peer with Call<TReq, TRes>; the values travel as CBOR
// (Puy.Cbor) in an envelope of one message. Both sides register and call; the task running Serve
// reads every message, runs a task per request and hands each response to the Call waiting for
// it. The caller's deadline and cancellation reach the peer's handler. Not distributed objects:
// only values that CBOR copies cross. See docs/spec/stdlib/Puy.IO.Rpc/README.md.

interface

uses
  Puy.Cbor,
  Puy.Crypto,
  Puy.IO.Messages,
  Puy.Isolates,
  Puy.Serialization,
  Puy.Tasks,
  System.Classes,
  System.Diagnostics,
  System.Generics.Collections,
  System.SysUtils,
  System.TimeSpan;

type
  TRpcAuthenticator = reference to function(
    const Credential: string;
    var Identity: string
  ): Boolean;
  TRemoteErrorKind = (Exception, MethodNotFound, BadRequest, Canceled, Disconnected, Unauthorized);

  ERemoteError = class(Exception)
  private
    FKind: TRemoteErrorKind;
    FRemoteClassName: string;
    FRemoteStackTrace: string;
  public
    constructor Create(
      Kind: TRemoteErrorKind;
      const Msg: string;
      const RemoteClassName: string = '';
      const RemoteStackTrace: string = ''
    ); overload;
    property Kind: TRemoteErrorKind read FKind;
    property RemoteClassName: string read FRemoteClassName;
    property RemoteStackTrace: string read FRemoteStackTrace;
  end;

  // One message of the endpoint (docs/spec/stdlib/Puy.IO.Rpc/README.md 6); not for user code
  [SerialOmitDefault]
  TRpcEnvelope = record
    [SerialName('kind')]
    Kind: Integer;
    [SerialName('id')]
    Id: UInt64;
    [SerialName('method')]
    Method: string;
    [SerialName('timeout')]
    Timeout: Nullable<Int64>;
    [SerialName('body')]
    Body: TBytes;
    // The name of a TRemoteErrorKind value ('': Exception)
    [SerialName('error')]
    Error: string;
    [SerialName('class')]
    RemoteClass: string;
    [SerialName('message')]
    Message: string;
    [SerialName('trace')]
    Trace: string;
  end;

  // A side that notifications go to: an endpoint, or a client of an HTTP entry. The code of a
  // server writes Peer.Notify<T> the same way for both (docs/spec/stdlib/Puy.IO.Rpc/Http.md 3.2).
  TRpcPeer = class(TRefObject)
  private
    // The routine named at the start of Notify's exceptions
    function NotifyRoutine: string; virtual;
  protected
    function GetIdentity: string; virtual;
    function GetClientId: string; virtual;
    procedure PostNotification(const Name: string; const Body: TBytes); virtual; abstract;
  public
    procedure Notify<TReq>(const Name: string; const Request: TReq);
    property Identity: string read GetIdentity;
    property ClientId: string read GetClientId;
  end;

  // What a handler that takes it learns of the call (docs/spec/stdlib/Puy.IO.Rpc/Http.md 3.1)
  TRpcContext = class(TRefObject)
  private
    FMethod: string;
    FIdentity: string;
    FPeer: TRpcPeer;
  public
    property Method: string read FMethod;
    property Identity: string read FIdentity;
    property Peer: TRpcPeer read FPeer;
  end;

  // A table of handlers apart from any endpoint, shared by endpoints and HTTP entries
  // (docs/spec/stdlib/Puy.IO.Rpc/Http.md 2)
  TRpcHandlers = class(TRefObject)
  private
    // The answer to a request's body without its number: a response, or a BadRequest error
    // when the body does not make the handler's TReq; the handler's exception goes out of it
    FTable: TDictionary<string, TFunc<TRpcContext, TBytes, TRpcEnvelope>>;
    procedure CheckNew(const Routine, Name: string; HasHandler: Boolean);
    procedure Add<TReq, TRes>(const Name: string; const Handler: TFunc<TRpcContext, TReq, TRes>);
    function TryGet(const Name: string; out Fn: TFunc<TRpcContext, TBytes, TRpcEnvelope>): Boolean;
  public
    constructor Create;
    destructor Destroy; override;
    procedure Register<TReq, TRes>(const Name: string; const Handler: TFunc<TReq, TRes>); overload;
    procedure Register<TReq, TRes>(
      const Name: string;
      const Handler: TFunc<TRpcContext, TReq, TRes>
    ); overload;
    function Contains(const Name: string): Boolean;
  end;

  TRpcEndpoint = class(TRpcPeer)
  private
    FConnection: IMessageConnection;
    // This endpoint's own table, looked up before the shared one
    FHandlers: TRpcHandlers;
    FSharedHandlers: TRpcHandlers;
    // The calls of this side waiting for their response, by number
    FPending: TDictionary<UInt64, TChannel<TRpcEnvelope>>;
    // The handlers running for the peer's requests, by the peer's number
    FRunning: TDictionary<UInt64, ITask>;
    // The peer's requests it canceled (their handlers send nothing back)
    FCanceledByPeer: TDictionary<UInt64, Boolean>;
    FNextId: UInt64;
    FMaxConcurrentCalls: Integer;
    FSendStackTraces: Boolean;
    FServing: Boolean;
    FServed: Boolean;
    FClosing: Boolean;
    FSendClosed: Boolean;
    FConnectionClosed: Boolean;
    // Nothing more comes from the peer: why (the message of ERemoteError for the calls)
    FEnded: Boolean;
    FEndReason: string;
    // The handlers running (requests and notifications)
    FActive: Integer;
    FGroup: TTaskGroup;
    FSlots: TSemaphore;
    FAuthenticator: TRpcAuthenticator;
    FIdentity: string;
    FAuthenticated: Boolean;
    FAuthenticationAborted: Boolean;
    FAuthenticationTimeout: Integer;
    FAuthenticationLimit: Integer;
    FAuthenticationClock: TStopwatch;
    FAuthenticationTimer: ITask;
    FAuthenticationLock: TMutex;
    procedure Setup(const Connection: IMessageConnection);
    procedure SetMaxConcurrentCalls(Value: Integer);
    procedure SetAuthenticationTimeout(Value: Integer);
    procedure StopAuthenticationTimer;
    procedure AbortAuthentication;
    function CheckCredential(const Body: TBytes; var PeerIdentity: string): Boolean;
    procedure RunAuthentication(const Env: TRpcEnvelope);
    function NotifyRoutine: string; override;
    procedure SetSharedHandlers(const Value: TRpcHandlers);
    procedure SetIdentity(const Value: string);
    function FindHandler(
      const Name: string;
      out Fn: TFunc<TRpcContext, TBytes, TRpcEnvelope>
    ): Boolean;
    procedure CheckCalling(const Method: string);
    function Exchange(const Name: string; const Body: TBytes): TBytes;
    procedure SendEnvelope(const Env: TRpcEnvelope);
    procedure SendQuietly(const Env: TRpcEnvelope);
    procedure SendError(Id: UInt64; const Error, Msg: string);
    procedure ReceiveLoop;
    function Dispatch(const Data: TBytes): Boolean;
    procedure StartHandler(
      const Env: TRpcEnvelope;
      const Fn: TFunc<TRpcContext, TBytes, TRpcEnvelope>
    );
    procedure RunHandler(
      const Env: TRpcEnvelope;
      const Fn: TFunc<TRpcContext, TBytes, TRpcEnvelope>
    );
    procedure HandlerEnded(const Env: TRpcEnvelope);
    procedure EndPeer(const Reason: string);
    procedure SendEndIfDone;
    procedure CloseConnection;
  protected
    function GetIdentity: string; override;
    procedure PostNotification(const Name: string; const Body: TBytes); override;
  public
    constructor Create(const Connection: IMessageConnection); overload;
    constructor Create(const Stream: TStream); overload;
    constructor Create(const ReadStream, WriteStream: TStream); overload;
    destructor Destroy; override;
    procedure Register<TReq, TRes>(const Name: string; const Handler: TFunc<TReq, TRes>); overload;
    procedure Register<TReq, TRes>(
      const Name: string;
      const Handler: TFunc<TRpcContext, TReq, TRes>
    ); overload;
    function Call<TReq, TRes>(const Name: string; const Request: TReq): TRes;
    procedure RequireAuthentication(const Authenticate: TRpcAuthenticator);
    procedure Authenticate(const Credential: string);
    procedure Serve;
    procedure Close;
    property Connection: IMessageConnection read FConnection;
    property MaxConcurrentCalls: Integer read FMaxConcurrentCalls write SetMaxConcurrentCalls;
    property SendStackTraces: Boolean read FSendStackTraces write FSendStackTraces;
    property SharedHandlers: TRpcHandlers read FSharedHandlers write SetSharedHandlers;
    // The peer's identity: the one of the connection below (written before Serve), then the one
    // rpc.authenticate let in (docs/spec/stdlib/Puy.IO.Rpc/README.md 11)
    property Identity: string read GetIdentity write SetIdentity;
    property AuthenticationTimeout: Integer read FAuthenticationTimeout write SetAuthenticationTimeout;
  end;

{$I Puy.IO.Rpc/RpcEventQueue.Interface.inc}

const
  // Not API: the kinds of envelopes (docs/spec/stdlib/Puy.IO.Rpc/README.md 6)
  RpcKindRequest = 1;
  RpcKindNotification = 2;
  RpcKindResponse = 3;
  RpcKindError = 4;
  RpcKindCancel = 5;

// Not API (docs/spec/stdlib/Puy.IO.Rpc/Http.md 1): the answer of Handlers to a request or a
// notification that came without a connection (the HTTP entry of Puy.Net.HttpRpc). Identity and
// Peer go to the handler's context. The answer is a response or an error envelope without a
// number; an exception of the handler becomes the error envelope.
function RpcAnswer(
  const Handlers: TRpcHandlers;
  const Env: TRpcEnvelope;
  const Identity: string;
  const Peer: TRpcPeer;
  SendStackTraces: Boolean
): TRpcEnvelope;

// Not API: the BadRequest error envelope for a request of Name whose body cannot be read.
function RpcUnreadable(const Name, Reason: string): TRpcEnvelope;

// Not API: raises EArgumentException when Name is not a method name; Routine starts the message.
procedure RpcCheckName(const Routine, Name: string);

// Not API: the checks of registering a handler for Name, in their order (the name, a reserved
// name, a nil handler, a name already registered); Routine starts the messages.
procedure RpcCheckRegistration(const Routine, Name: string; HasHandler, Registered: Boolean);

// Not API: a request's envelope of Name with Body, with the time left to the calling task as its
// timeout when it has a deadline.
function RpcRequest(const Name: string; const Body: TBytes): TRpcEnvelope;

// Not API: the ERemoteError of an error envelope.
function RpcRemoteError(const Answer: TRpcEnvelope): ERemoteError;

implementation

const
  DefaultMaxConcurrentCalls = 64;
  DefaultAuthenticationTimeout = 10000;
  MaxNameLength = 128;
  ReservedMethodPrefix = 'rpc.';
  AuthenticationMethod = ReservedMethodPrefix + 'authenticate';

  PeerEnded = 'the peer closed the connection';
  ConnectionClosed = 'the connection to the peer is closed';

{ ERemoteError }

constructor ERemoteError.Create(
  Kind: TRemoteErrorKind;
  const Msg: string;
  const RemoteClassName: string;
  const RemoteStackTrace: string
);
begin
  inherited Create(Msg);
  FKind := Kind;
  FRemoteClassName := RemoteClassName;
  FRemoteStackTrace := RemoteStackTrace;
end;

// A name of a method: 1 to 128 of the letters A-Z a-z, the digits, '.', '_' and '-'.
function IsMethodName(const Name: string): Boolean;
begin
  if (Name = '') or (Length(Name) > MaxNameLength) then
    Exit(False);
  for var C in Name do
    if not (((C >= 'A') and (C <= 'Z')) or ((C >= 'a') and (C <= 'z')) or
        ((C >= '0') and (C <= '9')) or (C = '.') or (C = '_') or (C = '-')) then
      Exit(False);
  Result := True;
end;

procedure RpcCheckName(const Routine, Name: string);
begin
  if not IsMethodName(Name) then
    raise EArgumentException.CreateFmt('%s: ''%s'' is not a method name', [Routine, Name]);
end;

procedure RpcCheckRegistration(const Routine, Name: string; HasHandler, Registered: Boolean);
begin
  RpcCheckName(Routine, Name);
  if Copy(Name, 1, Length(ReservedMethodPrefix)) = ReservedMethodPrefix then
    raise EArgumentException.CreateFmt('%s: the method name ''%s'' is reserved', [Routine, Name]);
  if not HasHandler then
    raise EArgumentNilException.CreateFmt('%s: the handler is nil', [Routine]);
  if Registered then
    raise EArgumentException.CreateFmt(
      '%s: the method ''%s'' is already registered',
      [Routine, Name]
    );
end;

// The time limit of a request: a negative one is 0, a longer one than a TTimeSpan holds is
// the longest.
function TimeoutSpan(Milliseconds: Int64): TTimeSpan;
begin
  if Milliseconds <= 0 then
    Result := TTimeSpan.Zero
  else if Milliseconds > High(Int64) div TTimeSpan.TicksPerMillisecond then
    Result := TTimeSpan.Create(High(Int64))
  else
    Result := TTimeSpan.Create(Milliseconds * TTimeSpan.TicksPerMillisecond);
end;

// The kind of an error envelope: a name a later version added is Exception, so that the call
// still ends (docs/spec/stdlib/Puy.IO.Rpc/README.md 6).
function ErrorKindOf(const Name: string): TRemoteErrorKind;
begin
  if Name = 'MethodNotFound' then
    Result := TRemoteErrorKind.MethodNotFound
  else if Name = 'BadRequest' then
    Result := TRemoteErrorKind.BadRequest
  else if Name = 'Canceled' then
    Result := TRemoteErrorKind.Canceled
  else if Name = 'Disconnected' then
    Result := TRemoteErrorKind.Disconnected
  else if Name = 'Unauthorized' then
    Result := TRemoteErrorKind.Unauthorized
  else
    Result := TRemoteErrorKind.Exception;
end;

function IsCancellation(const E: Exception): Boolean;
begin
  Result := (E is ECanceledError) or (E is ETimeoutError) or (E is EInterrupted);
end;

function NoMethodText(const Name: string): string;
begin
  Result := Format('no method ''%s'' is registered', [Name]);
end;

function RpcRequest(const Name: string; const Body: TBytes): TRpcEnvelope;
begin
  Result := Default(TRpcEnvelope);
  Result.Kind := RpcKindRequest;
  Result.Method := Name;
  Result.Body := Body;
  var Remaining: TTimeSpan;
  if TTask.TryGetTimeRemaining(Remaining) then
    Result.Timeout := Remaining.Ticks div TTimeSpan.TicksPerMillisecond;
end;

function RpcRemoteError(const Answer: TRpcEnvelope): ERemoteError;
begin
  Result := ERemoteError.Create(
    ErrorKindOf(Answer.Error),
    Answer.Message,
    Answer.RemoteClass,
    Answer.Trace
  );
end;

function RpcUnreadable(const Name, Reason: string): TRpcEnvelope;
begin
  Result := Default(TRpcEnvelope);
  Result.Kind := RpcKindError;
  Result.Error := 'BadRequest';
  Result.Message := Format('the request of ''%s'' cannot be read: %s', [Name, Reason]);
end;

function NewContext(const Method, Identity: string; const Peer: TRpcPeer): TRpcContext;
begin
  Result := TRpcContext.Create;
  Result.FMethod := Method;
  Result.FIdentity := Identity;
  Result.FPeer := Peer;
end;

// Runs a handler on the request's body, within the request's time limit when it has one.
function InvokeHandler(
  const Fn: TFunc<TRpcContext, TBytes, TRpcEnvelope>;
  const Context: TRpcContext;
  const Env: TRpcEnvelope
): TRpcEnvelope;
begin
  if Env.Timeout.HasValue then
    Result := TTask.WithTimeout<TRpcEnvelope>(
      TimeoutSpan(Env.Timeout.Value),
      function: TRpcEnvelope
      begin
        Result := Fn(Context, Env.Body);
      end
    )
  else
    Result := Fn(Context, Env.Body);
end;

// The error envelope of a handler's exception (docs/spec/stdlib/Puy.IO.Rpc/README.md 5).
function ErrorAnswer(const E: Exception; SendStackTraces: Boolean): TRpcEnvelope;
begin
  Result := Default(TRpcEnvelope);
  Result.Kind := RpcKindError;
  if IsCancellation(E) then
    Result.Error := 'Canceled';
  Result.RemoteClass := E.ClassName;
  if SendStackTraces then
    Result.Trace := E.StackTrace;
  Result.Message := E.Message;
end;

function RpcAnswer(
  const Handlers: TRpcHandlers;
  const Env: TRpcEnvelope;
  const Identity: string;
  const Peer: TRpcPeer;
  SendStackTraces: Boolean
): TRpcEnvelope;
var
  Fn: TFunc<TRpcContext, TBytes, TRpcEnvelope>;
begin
  if not Handlers.TryGet(Env.Method, Fn) then
  begin
    Result := Default(TRpcEnvelope);
    Result.Kind := RpcKindError;
    Result.Error := 'MethodNotFound';
    Result.Message := NoMethodText(Env.Method);
    Exit;
  end;
  try
    Result := InvokeHandler(Fn, NewContext(Env.Method, Identity, Peer), Env);
  except
    on E: Exception do
      Result := ErrorAnswer(E, SendStackTraces);
  end;
end;

{ TRpcPeer }

function TRpcPeer.NotifyRoutine: string;
begin
  Result := 'TRpcPeer.Notify';
end;

function TRpcPeer.GetIdentity: string;
begin
  Result := '';
end;

function TRpcPeer.GetClientId: string;
begin
  Result := '';
end;

procedure TRpcPeer.Notify<TReq>(const Name: string; const Request: TReq);
begin
  RpcCheckName(NotifyRoutine, Name);
  PostNotification(Name, TCbor.Serialize<TReq>(Request));
end;

{ TRpcHandlers }

constructor TRpcHandlers.Create;
begin
  inherited Create;
  FTable := TDictionary<string, TFunc<TRpcContext, TBytes, TRpcEnvelope>>.Create;
end;

destructor TRpcHandlers.Destroy;
begin
  FTable.Free;
  inherited;
end;

// The checks of Register in their order; Routine starts the exceptions' messages.
procedure TRpcHandlers.CheckNew(const Routine, Name: string; HasHandler: Boolean);
begin
  RpcCheckRegistration(Routine, Name, HasHandler, FTable.ContainsKey(Name));
end;

procedure TRpcHandlers.Add<TReq, TRes>(
  const Name: string;
  const Handler: TFunc<TRpcContext, TReq, TRes>
);
begin
  FTable.Add(
    Name,
    function(Context: TRpcContext; Body: TBytes): TRpcEnvelope
    var
      Request: TReq;
    begin
      Result := Default(TRpcEnvelope);
      try
        Request := TCbor.Deserialize<TReq>(Body);
      except
        on E: ESerializationError do
          Exit(RpcUnreadable(Name, E.Message));
      end;
      Result.Kind := RpcKindResponse;
      Result.Body := TCbor.Serialize<TRes>(Handler(Context, Request));
    end
  );
end;

function TRpcHandlers.TryGet(
  const Name: string;
  out Fn: TFunc<TRpcContext, TBytes, TRpcEnvelope>
): Boolean;
begin
  Result := FTable.TryGetValue(Name, Fn);
end;

procedure TRpcHandlers.Register<TReq, TRes>(const Name: string; const Handler: TFunc<TReq, TRes>);
begin
  CheckNew('TRpcHandlers.Register', Name, Assigned(Handler));
  Add<TReq, TRes>(
    Name,
    function(Context: TRpcContext; Request: TReq): TRes
    begin
      Result := Handler(Request);
    end
  );
end;

procedure TRpcHandlers.Register<TReq, TRes>(
  const Name: string;
  const Handler: TFunc<TRpcContext, TReq, TRes>
);
begin
  CheckNew('TRpcHandlers.Register', Name, Assigned(Handler));
  Add<TReq, TRes>(Name, Handler);
end;

function TRpcHandlers.Contains(const Name: string): Boolean;
begin
  Result := FTable.ContainsKey(Name);
end;

{ TRpcEndpoint }

constructor TRpcEndpoint.Create(const Connection: IMessageConnection);
begin
  inherited Create;
  Setup(Connection);
end;

constructor TRpcEndpoint.Create(const Stream: TStream);
begin
  inherited Create;
  if Stream = nil then
    raise EArgumentNilException.Create('TRpcEndpoint.Create: the stream is nil');
  Setup(TMessageStream.Create(Stream));
end;

constructor TRpcEndpoint.Create(const ReadStream, WriteStream: TStream);
begin
  inherited Create;
  if (ReadStream = nil) or (WriteStream = nil) then
    raise EArgumentNilException.Create('TRpcEndpoint.Create: the stream is nil');
  Setup(TMessageStream.Create(ReadStream, WriteStream));
end;

procedure TRpcEndpoint.Setup(const Connection: IMessageConnection);
begin
  if Connection = nil then
    raise EArgumentNilException.Create('TRpcEndpoint.Create: the connection is nil');
  FConnection := Connection;
  FHandlers := TRpcHandlers.Create;
  FPending := TDictionary<UInt64, TChannel<TRpcEnvelope>>.Create;
  FRunning := TDictionary<UInt64, ITask>.Create;
  FCanceledByPeer := TDictionary<UInt64, Boolean>.Create;
  FMaxConcurrentCalls := DefaultMaxConcurrentCalls;
  FAuthenticationTimeout := DefaultAuthenticationTimeout;
  FSendStackTraces := True;
end;

destructor TRpcEndpoint.Destroy;
begin
  FPending.Free;
  FRunning.Free;
  FCanceledByPeer.Free;
  inherited;
end;

procedure TRpcEndpoint.SetMaxConcurrentCalls(Value: Integer);
begin
  if Value < 1 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TRpcEndpoint.MaxConcurrentCalls: %d is less than 1',
      [Value]
    );
  FMaxConcurrentCalls := Value;
end;

procedure TRpcEndpoint.Register<TReq, TRes>(const Name: string; const Handler: TFunc<TReq, TRes>);
begin
  FHandlers.CheckNew('TRpcEndpoint.Register', Name, Assigned(Handler));
  FHandlers.Add<TReq, TRes>(
    Name,
    function(Context: TRpcContext; Request: TReq): TRes
    begin
      Result := Handler(Request);
    end
  );
end;

procedure TRpcEndpoint.Register<TReq, TRes>(
  const Name: string;
  const Handler: TFunc<TRpcContext, TReq, TRes>
);
begin
  FHandlers.CheckNew('TRpcEndpoint.Register', Name, Assigned(Handler));
  FHandlers.Add<TReq, TRes>(Name, Handler);
end;

procedure TRpcEndpoint.SetSharedHandlers(const Value: TRpcHandlers);
begin
  if FServing or FServed then
    raise EInvalidOperation.Create('TRpcEndpoint.SharedHandlers: Serve is already running');
  FSharedHandlers := Value;
end;

// The endpoint's own table first, then the shared one: the same name in both is the endpoint's.
function TRpcEndpoint.FindHandler(
  const Name: string;
  out Fn: TFunc<TRpcContext, TBytes, TRpcEnvelope>
): Boolean;
begin
  Result := FHandlers.TryGet(Name, Fn);
  if not Result and (FSharedHandlers <> nil) then
    Result := FSharedHandlers.TryGet(Name, Fn);
end;

function TRpcEndpoint.NotifyRoutine: string;
begin
  Result := 'TRpcEndpoint.Notify';
end;

function TRpcEndpoint.GetIdentity: string;
begin
  Result := FIdentity;
end;

procedure TRpcEndpoint.SetIdentity(const Value: string);
begin
  if FServing or FServed then
    raise EInvalidOperation.Create('TRpcEndpoint.Identity: Serve is already running');
  FIdentity := Value;
end;

function TRpcEndpoint.Call<TReq, TRes>(const Name: string; const Request: TReq): TRes;
begin
  RpcCheckName('TRpcEndpoint.Call', Name);
  Result := TCbor.Deserialize<TRes>(Exchange(Name, TCbor.Serialize<TReq>(Request)));
end;

procedure TRpcEndpoint.RequireAuthentication(const Authenticate: TRpcAuthenticator);
begin
  if not Assigned(Authenticate) then
    raise EArgumentNilException.Create(
      'TRpcEndpoint.RequireAuthentication: the authenticator is nil'
    );
  if Assigned(FAuthenticator) then
    raise EInvalidOperation.Create(
      'TRpcEndpoint.RequireAuthentication: authentication is already required'
    );
  if FServing or FServed then
    raise EInvalidOperation.Create('TRpcEndpoint.RequireAuthentication: Serve is already running');
  FAuthenticator := Authenticate;
end;

procedure TRpcEndpoint.Authenticate(const Credential: string);
begin
  Call<string, string>(AuthenticationMethod, Credential);
end;

procedure TRpcEndpoint.SetAuthenticationTimeout(Value: Integer);
begin
  if Value < 1 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TRpcEndpoint.AuthenticationTimeout: %d is less than 1',
      [Value]
    );
  FAuthenticationTimeout := Value;
end;

procedure TRpcEndpoint.StopAuthenticationTimer;
begin
  if FAuthenticationTimer <> nil then
  begin
    FAuthenticationTimer.Cancel;
    FAuthenticationTimer := nil;
  end;
end;

procedure TRpcEndpoint.AbortAuthentication;
begin
  if FAuthenticated or FAuthenticationAborted then
    Exit;
  FAuthenticationAborted := True;
  StopAuthenticationTimer;
  Close;
  // Only authentication requests can be running before the peer is authenticated.
  for var Task in FRunning.Values do
    Task.Cancel;
end;

function TRpcEndpoint.CheckCredential(const Body: TBytes; var PeerIdentity: string): Boolean;
begin
  // Check the task outside the credential check's exception handler. An exception raised by
  // the authenticator is a rejection, while a canceled verification leaves no verdict.
  TTask.CheckCanceled;
  try
    Result := FAuthenticator(TCbor.Deserialize<string>(Body), PeerIdentity);
  except
    on E: Exception do
      Result := False;
  end;
  TTask.CheckCanceled;
end;

procedure TRpcEndpoint.RunAuthentication(const Env: TRpcEnvelope);
begin
  // Serialize authentication attempts even when the authenticator waits. A waiting attempt
  // sees the first attempt's result instead of calling the authenticator again.
  FAuthenticationLock.Acquire;
  try
    if FClosing then
      Exit;
    if FAuthenticated then
    begin
      SendError(Env.Id, 'BadRequest', 'the peer has already authenticated');
      Exit;
    end;
    var PeerIdentity := '';
    var Accepted := False;
    if Env.Timeout.HasValue then
    begin
      var TimedOut := False;
      try
        Accepted := TTask.WithTimeout<Boolean>(
          TimeoutSpan(Env.Timeout.Value),
          function: Boolean
          begin
            Result := CheckCredential(Env.Body, PeerIdentity);
          end
        );
      except
        on E: ETimeoutError do
          TimedOut := True;
      end;
      if TimedOut then
      begin
        // The request's scope has ended. If Serve's deadline expired too, this still raises
        // and reaches RunHandler's cancellation path.
        TTask.CheckCanceled;
        AbortAuthentication;
        Exit;
      end;
    end
    else
      Accepted := CheckCredential(Env.Body, PeerIdentity);
    if FAuthenticationAborted then
      Exit;
    if FAuthenticationClock.ElapsedMilliseconds >= FAuthenticationLimit then
    begin
      AbortAuthentication;
      Exit;
    end;
    if not Accepted then
    begin
      if not FCanceledByPeer.ContainsKey(Env.Id) then
        SendError(Env.Id, 'Unauthorized', 'the credential was rejected');
      StopAuthenticationTimer;
      Close;
      Exit;
    end;
    FIdentity := PeerIdentity;
    FAuthenticated := True;
    StopAuthenticationTimer;
    var Answer := Default(TRpcEnvelope);
    Answer.Kind := RpcKindResponse;
    Answer.Id := Env.Id;
    Answer.Body := TCbor.Serialize<string>(FIdentity);
    SendQuietly(Answer);
  finally
    FAuthenticationLock.Release;
  end;
end;

// Call and Notify: this side may still send, and a response can still come.
procedure TRpcEndpoint.CheckCalling(const Method: string);
begin
  if FClosing then
    raise EInvalidOperation.CreateFmt('%s: the endpoint is closed', [Method]);
  if FEnded then
    raise ERemoteError.Create(TRemoteErrorKind.Disconnected, FEndReason);
end;

function TRpcEndpoint.Exchange(const Name: string; const Body: TBytes): TBytes;
begin
  CheckCalling('TRpcEndpoint.Call');
  // A task that has just started Serve runs at its first chance
  if not FServing then
    TTask.Yield;
  if not FServing then
    raise EInvalidOperation.Create('TRpcEndpoint.Call: Serve is not running');
  Inc(FNextId);
  var Id := FNextId;
  var Env := RpcRequest(Name, Body);
  Env.Id := Id;
  var Reply := TChannel<TRpcEnvelope>.Create(1);
  FPending.Add(Id, Reply);
  var Answer := Default(TRpcEnvelope);
  try
    SendEnvelope(Env);
    Answer := Reply.Receive;
  except
    on E: Exception do
    begin
      FPending.Remove(Id);
      if E is EChannelClosed then
        raise ERemoteError.Create(TRemoteErrorKind.Disconnected, FEndReason);
      // The caller gave up: the peer stops the handler (a late response is dropped)
      if IsCancellation(E) and not FEnded and not FSendClosed then
      begin
        var Cancel := Default(TRpcEnvelope);
        Cancel.Kind := RpcKindCancel;
        Cancel.Id := Id;
        SendQuietly(Cancel);
      end;
      raise;
    end;
  end;
  if Answer.Kind = RpcKindError then
    raise RpcRemoteError(Answer);
  Result := Answer.Body;
end;

// The notification's envelope (Notify, docs/spec/stdlib/Puy.IO.Rpc/README.md 3.5)
procedure TRpcEndpoint.PostNotification(const Name: string; const Body: TBytes);
begin
  CheckCalling('TRpcEndpoint.Notify');
  var Env := Default(TRpcEnvelope);
  Env.Kind := RpcKindNotification;
  Env.Method := Name;
  Env.Body := Body;
  SendEnvelope(Env);
end;

procedure TRpcEndpoint.SendEnvelope(const Env: TRpcEnvelope);
begin
  FConnection.SendMessage(TCbor.Serialize<TRpcEnvelope>(Env));
end;

// Sends where a failure changes nothing (the connection is going, the caller gave up).
procedure TRpcEndpoint.SendQuietly(const Env: TRpcEnvelope);
begin
  try
    SendEnvelope(Env);
  except
    on E: Exception do
    begin
      // ignored
    end;
  end;
end;

procedure TRpcEndpoint.SendError(Id: UInt64; const Error, Msg: string);
begin
  var Answer := Default(TRpcEnvelope);
  Answer.Kind := RpcKindError;
  Answer.Id := Id;
  Answer.Error := Error;
  Answer.Message := Msg;
  SendQuietly(Answer);
end;

procedure TRpcEndpoint.Serve;
begin
  if FServing then
    raise EInvalidOperation.Create('TRpcEndpoint.Serve: Serve is already running');
  if FServed then
    raise EInvalidOperation.Create('TRpcEndpoint.Serve: the endpoint has already been served');
  FServing := True;
  try
    FSlots := TSemaphore.Create(FMaxConcurrentCalls);
    if Assigned(FAuthenticator) and not FClosing then
    begin
      FAuthenticationLimit := FAuthenticationTimeout;
      FAuthenticationClock := TStopwatch.StartNew;
      FAuthenticationLock := TMutex.Create;
    end;
    TTask.Group(
      procedure(G: TTaskGroup)
      begin
        FGroup := G;
        if FAuthenticationLock <> nil then
          FAuthenticationTimer := G.Future(
            procedure
            begin
              var Remaining := FAuthenticationLimit - FAuthenticationClock.ElapsedMilliseconds;
              if Remaining > 0 then
                Sleep(Cardinal(Remaining));
              TTask.CheckCanceled;
              FAuthenticationTimer := nil;
              AbortAuthentication;
            end
          );
        ReceiveLoop;
        if FActive = 0 then
          StopAuthenticationTimer;
      end
    );
  finally
    FServing := False;
    FServed := True;
    FGroup := nil;
    FAuthenticationTimer := nil;
    FAuthenticationLock := nil;
    EndPeer(ConnectionClosed);
    if not FSendClosed then
    begin
      FSendClosed := True;
      try
        FConnection.CloseSend;
      except
        on E: Exception do
        begin
          // ignored
        end;
      end;
    end;
    CloseConnection;
  end;
end;

// Reads until the peer's end of messages, a broken connection or the cancellation of Serve.
procedure TRpcEndpoint.ReceiveLoop;
begin
  while True do
  begin
    var Data: TBytes;
    try
      if not FConnection.ReceiveMessage(Data) then
      begin
        // The handlers running go on and send their responses
        EndPeer(PeerEnded);
        Exit;
      end;
    except
      on E: Exception do
      begin
        if IsCancellation(E) then
          raise;
        EndPeer(ConnectionClosed + ': ' + E.Message);
        FGroup.Cancel;
        Exit;
      end;
    end;
    if not Dispatch(Data) then
    begin
      FGroup.Cancel;
      Exit;
    end;
  end;
end;

// False when the message is not an envelope: the peer is not an endpoint, and nothing more from
// it can be trusted.
function TRpcEndpoint.Dispatch(const Data: TBytes): Boolean;
var
  Env: TRpcEnvelope;
  Reply: TChannel<TRpcEnvelope>;
  Fn: TFunc<TRpcContext, TBytes, TRpcEnvelope>;
  Task: ITask;
begin
  Result := True;
  try
    Env := TCbor.Deserialize<TRpcEnvelope>(Data);
  except
    on E: ESerializationError do
    begin
      EndPeer('the peer sent a message that is not of TRpcEndpoint: ' + E.Message);
      Exit(False);
    end;
  end;
  case Env.Kind of
    RpcKindRequest, RpcKindNotification:
    begin
      // After Close, this side sends nothing more; the peer's call ends with our end
      if FClosing then
        Exit;
      if Assigned(FAuthenticator) then
      begin
        if Env.Method = AuthenticationMethod then
        begin
          if (Env.Kind = RpcKindRequest) and not FRunning.ContainsKey(Env.Id) then
            StartHandler(Env, nil);
          Exit;
        end;
        if not FAuthenticated then
        begin
          if Env.Kind = RpcKindRequest then
            SendError(
              Env.Id,
              'Unauthorized',
              Format('authentication is required before calling ''%s''', [Env.Method])
            );
          Exit;
        end;
      end;
      if not FindHandler(Env.Method, Fn) then
      begin
        if Env.Kind = RpcKindRequest then
          SendError(Env.Id, 'MethodNotFound', NoMethodText(Env.Method));
        Exit;
      end;
      StartHandler(Env, Fn);
    end;
    RpcKindResponse, RpcKindError:
      if FPending.TryGetValue(Env.Id, Reply) then
      begin
        FPending.Remove(Env.Id);
        Reply.TrySend(Env);
      end;
    RpcKindCancel:
      if FRunning.TryGetValue(Env.Id, Task) then
      begin
        FCanceledByPeer.AddOrSetValue(Env.Id, True);
        Task.Cancel;
      end;
  end;
  // Other kinds are of a later version of the envelope: ignored
end;

procedure TRpcEndpoint.StartHandler(
  const Env: TRpcEnvelope;
  const Fn: TFunc<TRpcContext, TBytes, TRpcEnvelope>
);
begin
  // At the limit, the next message is read once a handler ends
  FSlots.Acquire;
  // Close may have come while waiting for a slot: dropped like a request after Close
  if FClosing then
  begin
    FSlots.Release;
    Exit;
  end;
  Inc(FActive);
  var Task := FGroup.Future(
    procedure
    begin
      RunHandler(Env, Fn);
    end
  );
  if (Env.Kind = RpcKindRequest) and not Task.IsDone then
    FRunning.AddOrSetValue(Env.Id, Task);
end;

procedure TRpcEndpoint.RunHandler(
  const Env: TRpcEnvelope;
  const Fn: TFunc<TRpcContext, TBytes, TRpcEnvelope>
);
begin
  try
    var IsAuthentication := not Assigned(Fn);
    var Answer := Default(TRpcEnvelope);
    try
      if IsAuthentication then
      begin
        RunAuthentication(Env);
        Exit;
      end;
      Answer := InvokeHandler(Fn, NewContext(Env.Method, FIdentity, Self), Env);
      Answer.Id := Env.Id;
    except
      on E: Exception do
      begin
        if IsAuthentication then
        begin
          if not IsCancellation(E) then
            raise;
          if FAuthenticationAborted then
            Exit;
          AbortAuthentication;
          Exit;
        end;
        Answer := ErrorAnswer(E, FSendStackTraces);
        Answer.Id := Env.Id;
        // The answer goes out here, in the clean-up of a cancellation that may be unwinding
        if (Env.Kind = RpcKindRequest) and not FCanceledByPeer.ContainsKey(Env.Id) then
          SendQuietly(Answer);
        Exit;
      end;
    end;
    if Env.Kind = RpcKindRequest then
      SendQuietly(Answer);
  finally
    HandlerEnded(Env);
  end;
end;

procedure TRpcEndpoint.HandlerEnded(const Env: TRpcEnvelope);
begin
  if Env.Kind = RpcKindRequest then
  begin
    FRunning.Remove(Env.Id);
    FCanceledByPeer.Remove(Env.Id);
  end;
  Dec(FActive);
  FSlots.Release;
  // A canceled handler's task would raise at the wait of sending the end: another task sends it
  if FClosing and (FActive = 0) and not FSendClosed then
    TTask.Detached(
      procedure
      begin
        SendEndIfDone;
      end
    );
end;

// Nothing more comes from the peer: the calls waiting end with ERemoteError (Disconnected).
procedure TRpcEndpoint.EndPeer(const Reason: string);
begin
  if FEnded then
    Exit;
  FEnded := True;
  FEndReason := Reason;
  for var Reply in FPending.Values do
    Reply.Close;
end;

// After Close, the end of messages goes once the handlers sent their responses.
procedure TRpcEndpoint.SendEndIfDone;
begin
  if FClosing and (FActive = 0) and not FSendClosed then
  begin
    FSendClosed := True;
    try
      FConnection.CloseSend;
    except
      on E: Exception do
      begin
        // ignored
      end;
    end;
  end;
end;

procedure TRpcEndpoint.CloseConnection;
begin
  if FConnectionClosed then
    Exit;
  FConnectionClosed := True;
  try
    FConnection.Close;
  except
    on E: Exception do
    begin
      // ignored
    end;
  end;
end;

procedure TRpcEndpoint.Close;
begin
  if FClosing then
    Exit;
  FClosing := True;
  SendEndIfDone;
  // Nothing reads: the connection is done with
  if not FServing then
  begin
    EndPeer(ConnectionClosed);
    CloseConnection;
  end;
end;

{$I Puy.IO.Rpc/RpcEventQueue.Implementation.inc}

end.
