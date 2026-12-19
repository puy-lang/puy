// ===== The HTTP entry (docs/spec/stdlib/Puy.IO.Rpc/Http.md 4, 5) =====

type
  // The settings of TRpcHttpServer (Http.md 5.5).
  TRpcHttpServerOptions = record
    // Checks every request (rpc.poll too); the identity it gives is the context's. nil: no
    // check, and the identity is ''
    Authorize: THttpRequestAuthorizer;
    // The queues of the clients' events; nil: a TRpcMemoryEventQueue with the default limits
    Queue: IRpcEventQueue;
    // The events one rpc.poll gives at most
    MaxBatchEvents: Integer;
    // The bytes of a request's body at most; a longer one is answered with 413
    MaxRequestSize: Integer;
    // Whether error envelopes carry the stack trace
    SendStackTraces: Boolean;
    class function Default: TRpcHttpServerOptions; static;
  end;

  // Answers the envelopes POSTed to it with one table of handlers. Handle has the form of
  // THttpHandler: the application's handler calls it for the path it chooses.
  TRpcHttpServer = class(TRefObject)
  private
    FHandlers: TRpcHandlers;
    FOptions: TRpcHttpServerOptions;
    FQueue: IRpcEventQueue;
    procedure Setup(const Handlers: TRpcHandlers; const Options: TRpcHttpServerOptions);
    function ReadBody(const Request: THttpServerRequest; out Body: TBytes): Boolean;
    function Poll(const Env: TRpcEnvelope; const Identity, ClientId: string): THttpServerResponse;
  public
    constructor Create(const Handlers: TRpcHandlers); overload;
    constructor Create(const Handlers: TRpcHandlers; const Options: TRpcHttpServerOptions);
        overload;
    function Handle(const Request: THttpServerRequest): THttpServerResponse;
    // The side of the client ClientId under Identity, to notify it later.
    function Peer(const Identity, ClientId: string): TRpcPeer;
    // The sides of all the live clients under Identity, the oldest client ID first.
    function Peers(const Identity: string): TArray<TRpcPeer>;
    property Handlers: TRpcHandlers read FHandlers;
    property Queue: IRpcEventQueue read FQueue;
  end;
