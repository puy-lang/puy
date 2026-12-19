// ===== The HTTP client (docs/spec/stdlib/Puy.IO.Rpc/Http.md 7) =====

type
  // Calls and notifies a TRpcHttpServer by POSTing envelopes, and takes the events the server
  // queued for it with Poll. The server cannot call it: it has no Register.
  TRpcHttpClient = class(TRefObject)
  private
    FUrl: string;
    FHttp: THTTPClient;
    FOwnsHttp: Boolean;
    FHeaders: THttpHeaders;
    FClientId: string;
    // The number of the last event handled (0 for none), sent as after; kept from one Poll to
    // the next, and 0 again when the server gives a new ID
    FAfter: UInt64;
    FOnMissed: TProc;
    FOnPollError: TProc<Exception>;
    // The handlers of the events by name; each makes its T of the body and calls the handler
    FEvents: TDictionary<string, TProc<TBytes>>;
    FClosed: Boolean;
    FPolling: Boolean;
    // Closed by Close: wakes Poll from its wait and from a poll under way
    FWake: TChannel<Boolean>;
    // Closed once the first rpc.poll of the running Poll is answered (or has failed): Call and
    // Notify wait for it, to send the client's ID
    FFirstPoll: TChannel<Boolean>;
    procedure Setup(const Url: string; const Http: THTTPClient; OwnsHttp: Boolean);
    procedure CheckOpen(const Routine: string);
    procedure AwaitClientId;
    function Post(const Routine: string; const Env: TRpcEnvelope): IHTTPResponse;
    function Exchange(const Name: string; const Body: TBytes): TBytes;
    procedure PostNotification(const Name: string; const Body: TBytes);
    function PollOnce(out More: Boolean; out RetryAfter: Int64): Boolean;
    procedure RunEvent(const Method: string; const Body: TBytes; Seq: UInt64);
    procedure SetOnMissed(const Value: TProc);
    procedure SetOnPollError(const Value: TProc<Exception>);
    procedure ReportPollError(const E: Exception);
    procedure ReleaseFirstPoll;
  public
    constructor Create(const Url: string); overload;
    constructor Create(const Url: string; const Http: THTTPClient); overload;
    destructor Destroy; override;
    function Call<TReq, TRes>(const Name: string; const Request: TReq): TRes;
    procedure Notify<TReq>(const Name: string; const Request: TReq);
    procedure OnEvent<T>(const Name: string; const Handler: TProc<T>);
    procedure Poll(Interval: Integer; Jitter: Integer = 0);
    procedure Close;
    property Url: string read FUrl;
    // Added to every request; Content-Type and Puy-Rpc-Client are the client's own
    property Headers: THttpHeaders read FHeaders;
    // The ID the server gave in the answer to rpc.poll ('' until then)
    property ClientId: string read FClientId;
    property OnMissed: TProc read FOnMissed write SetOnMissed;
    property OnPollError: TProc<Exception> read FOnPollError write SetOnPollError;
  end;
