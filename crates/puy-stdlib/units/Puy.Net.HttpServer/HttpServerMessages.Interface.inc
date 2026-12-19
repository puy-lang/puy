type
  THttpServerRequest = class(TRefObject)
  private
    FHead: THttpRequestHead;
    FPath: string;
    FQuery: string;
    FBody: TStream;
    FRemote: TIPEndPoint;
    FLocal: TIPEndPoint;
    FIsTls: Boolean;
    FId: string;
    function GetMethod: string;
    function GetTarget: string;
    function GetVersion: THttpVersion;
    function GetHeaders: THttpHeaders;
    constructor Create(
      const Head: THttpRequestHead;
      const Path, Query: string;
      const Body: TStream;
      const Remote, Local: TIPEndPoint;
      IsTls: Boolean;
      const Id: string
    );
  protected
    // A request whose head was read off Connection without THttpServer (the handshake of
    // TWebSocketListener): Path and Query by the server's rules (EHttpProtocolError 400 for a
    // target they refuse), the end points and IsTls from Connection, an empty body and Id.
    constructor CreateFromHead(const Head: THttpRequestHead; const Connection: TStream);
  public
    function QueryParam(const Name: string): string;
    // The values of all the pairs named Name in the query, in order.
    function QueryParams(const Name: string): TArray<string>;
    // The value of the first cookie named Name in the Cookie headers ('' if none).
    function Cookie(const Name: string): string;
    // The credentials of an Authorization: Bearer header ('' if none).
    function BearerToken: string;
    function ContentAsString(const Encoding: TEncoding = nil): string;
    function ContentAsBytes: TBytes;
    property Method: string read GetMethod;
    property Target: string read GetTarget;
    property Path: string read FPath;
    property Query: string read FQuery;
    property Version: THttpVersion read GetVersion;
    property Headers: THttpHeaders read GetHeaders;
    property Body: TStream read FBody;
    property RemoteEndPoint: TIPEndPoint read FRemote;
    property LocalEndPoint: TIPEndPoint read FLocal;
    property IsTls: Boolean read FIsTls;
    property Id: string read FId;
  end;

  // A connection that left HTTP after a 101 answer (THttpServerResponse.Upgrade).
  THttpUpgradedConnection = class(TRefObject)
  private
    FRequest: THttpServerRequest;
    FStream: TStream;
    FOnShutdown: TProc;
    // Whether the server began to shut down (the second stage of THttpServer.Shutdown)
    FShutdownRequested: Boolean;
    // Whether OnShutdown was called (it is called at most once)
    FShutdownCalled: Boolean;
    procedure SetOnShutdown(const Value: TProc);
    function TakeShutdown: TProc;
    constructor Create(const Request: THttpServerRequest; const Stream: TStream);
  public
    property Request: THttpServerRequest read FRequest;
    // The bytes after the head of the request: the ones read ahead first, then the connection.
    property Stream: TStream read FStream;
    // Called once when the server shuts down (at once if it already began to).
    property OnShutdown: TProc read FOnShutdown write SetOnShutdown;
  end;

  THttpServerResponse = class(TRefObject)
  private
    type
      TBodyKind = (Empty, Bytes, Stream, Writer, Redirect, Upgrade, EventStream);
  private
    FStatus: Integer;
    FHeaders: THttpHeaders;
    FKind: TBodyKind;
    FBytes: TBytes;
    FStream: TStream;
    FWriter: TProc<TStream>;
    FProtocol: string;
    FRun: TProc<THttpUpgradedConnection>;
    FEvents: TProc<TEventStreamWriter>;
    procedure SetStatus(Value: Integer);
    constructor Create(Status: Integer; Kind: TBodyKind; const ContentType: string);
  public
    class function Text(const S: string; Status: Integer = 200): THttpServerResponse; static;
    class function Html(const S: string; Status: Integer = 200): THttpServerResponse; static;
    class function Bytes(
      const B: TBytes;
      const ContentType: string;
      Status: Integer = 200
    ): THttpServerResponse; static;
    class function Stream(
      const S: TStream;
      const ContentType: string;
      Status: Integer = 200
    ): THttpServerResponse; static;
    class function Writer(
      const Write: TProc<TStream>;
      const ContentType: string;
      Status: Integer = 200
    ): THttpServerResponse; static;
    class function Empty(Status: Integer = 204): THttpServerResponse; static;
    class function Redirect(const Location: string; Status: Integer = 302): THttpServerResponse;
        static;
    class function Upgrade(
      const Protocol: string;
      const Run: TProc<THttpUpgradedConnection>
    ): THttpServerResponse; static;
    // Server-sent events: Write sends them until it returns; the client's disconnection and
    // the server's shutdown cancel it (docs/spec/stdlib/Puy.Net.HttpServer/README.md 6.2).
    class function EventStream(
      const Write: TProc<TEventStreamWriter>;
      Status: Integer = 200
    ): THttpServerResponse; static;
    function WithHeader(const Name, Value: string): THttpServerResponse;
    property Status: Integer read FStatus write SetStatus;
    property Headers: THttpHeaders read FHeaders;
  end;

  THttpHandler = reference to function(const Request: THttpServerRequest): THttpServerResponse;

  // Checks who sent a request before it is served (the WebSocket handshake): True with the
  // peer's identity lets it in, False refuses it with 401.
  THttpRequestAuthorizer = reference to function(
    const Request: THttpServerRequest;
    var Identity: string
  ): Boolean;
