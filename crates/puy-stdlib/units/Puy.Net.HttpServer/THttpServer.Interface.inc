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
    FListeners: TArray<TTcpListener>;
    FListenerTls: TArray<Boolean>;
    FListenerTlsOptions: TArray<TTlsServerOptions>;
    FEndPoints: TArray<TIPEndPoint>;
    FRun: TRefObject;
    FOnError: TProc<THttpServerRequest, Exception>;
    FOnResponse: TProc<THttpServerRequest, THttpServerResponseInfo>;
    procedure Setup(const Handler: THttpHandler; const Options: THttpServerOptions);
    procedure AddListener(const Listener: TTcpListener; IsTls: Boolean; const Tls: TTlsServerOptions);
    procedure CloseListeners;
    procedure Report(const Request: THttpServerRequest; const E: Exception);
  public
    constructor Create(const Handler: THttpHandler); overload;
    constructor Create(const Handler: THttpHandler; const Options: THttpServerOptions); overload;
    procedure Listen(Port: Word); overload;
    procedure Listen(const EndPoint: TIPEndPoint); overload;
    procedure ListenTls(Port: Word; const Tls: TTlsServerOptions); overload;
    procedure ListenTls(const EndPoint: TIPEndPoint; const Tls: TTlsServerOptions); overload;
    procedure Run;
    procedure Shutdown;
    procedure ServeConnection(const Connection: TStream; const Remote: TIPEndPoint);
    class procedure Serve(Port: Word; const Handler: THttpHandler); static;
    property LocalEndPoints: TArray<TIPEndPoint> read FEndPoints;
    property OnError: TProc<THttpServerRequest, Exception> read FOnError write FOnError;
    property OnResponse: TProc<THttpServerRequest, THttpServerResponseInfo> read FOnResponse
      write FOnResponse;
  end;
