type
  THttpServerOptions = record
    Limits: THttpLimits;
    ReadHeaderTimeout: Integer;
    ReadTimeout: Integer;
    WriteTimeout: Integer;
    IdleTimeout: Integer;
    MaxConnections: Integer;
    HandleSignals: Boolean;
    ShutdownTimeout: Integer;
    TrustRequestIdHeader: Boolean;
    EventStreamHeartbeat: Integer;
    class function Default: THttpServerOptions; static;
  end;

  THttpServerResponseInfo = record
    Status: Integer;
    BodyBytes: Int64;
    Elapsed: TTimeSpan;
  end;

  THttpServer = class(TRefObject)
  private
    FHandler: THttpHandler;
    FOptions: THttpServerOptions;
    FRequestIds: TRandom;
    FListeners: TArray<IStreamListener>;
    FListenerTls: TArray<Boolean>;
    FListenerTlsOptions: TArray<TTlsServerOptions>;
    FEndPoints: TArray<TIPEndPoint>;
    FRun: TRefObject;
    FOnError: TProc<THttpServerRequest, Exception>;
    FOnResponse: TProc<THttpServerRequest, THttpServerResponseInfo>;
    FDateSecond: Int64;
    FDateText: string;
    procedure Setup(const Handler: THttpHandler; const Options: THttpServerOptions);
    procedure AddListener(
      const Listener: IStreamListener;
      IsTls: Boolean;
      const Tls: TTlsServerOptions
    );
    procedure CloseListeners;
    function RequestId(const Headers: THttpHeaders): string;
    function Date: string;
    procedure Report(const Request: THttpServerRequest; const E: Exception; const Msg: string);
  public
    constructor Create(const Handler: THttpHandler); overload;
    constructor Create(const Handler: THttpHandler; const Options: THttpServerOptions); overload;
    procedure Listen(Port: Word); overload;
    procedure Listen(const EndPoint: TIPEndPoint); overload;
    /// Adds a listener made elsewhere: a TTcpListener the parent process passed, a TUnixListener,
    /// a TNamedPipeListener, a TTlsListener or a class of your own. The server owns it from now
    /// on and closes it when Run ends. LocalEndPoints holds 0.0.0.0:0 for a listener other than
    /// TTcpListener.
    procedure Listen(const Listener: IStreamListener); overload;
    procedure ListenTls(Port: Word; const Tls: TTlsServerOptions); overload;
    procedure ListenTls(const EndPoint: TIPEndPoint; const Tls: TTlsServerOptions); overload;
    procedure Run;
    procedure Shutdown;
    procedure ServeConnection(const Connection: TStream; const Remote: TIPEndPoint);
    class procedure Serve(Port: Word; const Handler: THttpHandler); static;
    property LocalEndPoints: TArray<TIPEndPoint> read FEndPoints;
    property OnError: TProc<THttpServerRequest, Exception> read FOnError write FOnError;
    property OnResponse: TProc<
      THttpServerRequest,
      THttpServerResponseInfo
    > read FOnResponse write FOnResponse;
  end;
