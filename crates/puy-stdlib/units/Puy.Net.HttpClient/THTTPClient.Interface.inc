type
  // A decision of the client failed: too many redirects, a URL it cannot send to, a body
  // larger than THTTPClient.Limits.MaxBodySize, a charset it cannot read, a proxy it cannot use
  // or one that refused the request.
  ENetHTTPClientException = class(ENetHTTPException);

  // The proxies of a THTTPClient: the URL of the proxy for http:// requests and for https://
  // requests ('' for none), the hosts reached without one (NoProxy, as in no_proxy), and whether
  // loopback hosts are reached without one (True only from FromEnvironment). The URLs are
  // checked when a request uses them.
  TProxySettings = record
    HttpProxy: string;
    HttpsProxy: string;
    NoProxy: string;
    BypassLoopback: Boolean;
    constructor Create(const URL: string); overload;
    constructor Create(
      const Host: string;
      Port: Integer;
      const UserName: string = '';
      const Password: string = ''
    ); overload;
    class function None: TProxySettings; static;
    class function FromEnvironment: TProxySettings; static;
    // The proxy URL for a connection to URL ('' when it goes directly): HttpProxy for http://
    // and ws://, HttpsProxy for https:// and wss://, none for other schemes, NoProxy and
    // BypassLoopback as for a request of THTTPClient.
    function ProxyFor(const URL: string): string;
  end;

  IHTTPResponse = interface
    function StatusCode: Integer;
    function StatusText: string;
    function Version: THttpVersion;
    function Headers: THttpHeaders;
    function HeaderValue(const Name: string): string;
    function ContentStream: TStream;
    function ContentAsString(const Encoding: TEncoding = nil): string;
    function ContentAsBytes: TBytes;
    function ContentLength: Int64;
    function MimeType: string;
    function ContentCharSet: string;
  end;

  THTTPClient = class(TRefObject)
  private
    FPool: TRefObject;
    FConnectionTimeout: Integer;
    FSendTimeout: Integer;
    FResponseTimeout: Integer;
    FHandleRedirects: Boolean;
    FMaxRedirects: Integer;
    FAllowInsecureRedirects: Boolean;
    FProxySettings: TProxySettings;
    FAllowCookies: Boolean;
    FCookieManager: TCookieManager;
    FTlsOptions: TTlsClientOptions;
    FDialer: IStreamDialer;
    FCustomHeaders: THttpHeaders;
    FUserAgent: string;
    FAccept: string;
    FContentType: string;
    FLimits: THttpLimits;
    FConnectionVersion: Integer;
    procedure SetConnectionTimeout(Value: Integer);
    procedure SetSendTimeout(Value: Integer);
    procedure SetResponseTimeout(Value: Integer);
    procedure SetMaxRedirects(Value: Integer);
    procedure SetLimits(const Value: THttpLimits);
    procedure SetTlsOptions(const Value: TTlsClientOptions);
    procedure SetDialer(const Value: IStreamDialer);
    procedure SetCookieManager(const Value: TCookieManager);
    function GetCustomHeader(const Name: string): string;
    procedure SetCustomHeader(const Name, Value: string);
    function Send(
      const Method, URL: string;
      const Source, ResponseContent: TStream;
      const Headers: THttpHeaders;
      Streaming: Boolean
    ): IHTTPResponse;
  public
    constructor Create;
    destructor Destroy; override;
    function Get(const URL: string; const Headers: THttpHeaders = nil): IHTTPResponse; overload;
    function Get(
      const URL: string;
      const ResponseContent: TStream;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse; overload;
    function Post(
      const URL: string;
      const Source: TStream;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse; overload;
    function Post(const URL, Source: string; const Headers: THttpHeaders = nil): IHTTPResponse;
        overload;
    function Put(
      const URL: string;
      const Source: TStream;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse; overload;
    function Put(const URL, Source: string; const Headers: THttpHeaders = nil): IHTTPResponse;
        overload;
    function Patch(
      const URL: string;
      const Source: TStream;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse; overload;
    function Patch(const URL, Source: string; const Headers: THttpHeaders = nil): IHTTPResponse;
        overload;
    function Delete(const URL: string; const Headers: THttpHeaders = nil): IHTTPResponse; overload;
    function Delete(
      const URL: string;
      const ResponseContent: TStream;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse; overload;
    function Options(const URL: string; const Headers: THttpHeaders = nil): IHTTPResponse; overload;
    function Options(
      const URL: string;
      const ResponseContent: TStream;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse; overload;
    function Head(const URL: string; const Headers: THttpHeaders = nil): IHTTPResponse;
    function Execute(
      const Method, URL: string;
      const Source: TStream = nil;
      const ResponseContent: TStream = nil;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse;
    function OpenStream(
      const Method, URL: string;
      const Source: TStream = nil;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse;
    property ConnectionTimeout: Integer read FConnectionTimeout write SetConnectionTimeout;
    property SendTimeout: Integer read FSendTimeout write SetSendTimeout;
    property ResponseTimeout: Integer read FResponseTimeout write SetResponseTimeout;
    property HandleRedirects: Boolean read FHandleRedirects write FHandleRedirects;
    property MaxRedirects: Integer read FMaxRedirects write SetMaxRedirects;
    property AllowInsecureRedirects: Boolean read FAllowInsecureRedirects write FAllowInsecureRedirects;
    property ProxySettings: TProxySettings read FProxySettings write FProxySettings;
    property AllowCookies: Boolean read FAllowCookies write FAllowCookies;
    property CookieManager: TCookieManager read FCookieManager write SetCookieManager;
    property CustomHeaders[const Name: string]: string read GetCustomHeader write SetCustomHeader;
    property UserAgent: string read FUserAgent write FUserAgent;
    property Accept: string read FAccept write FAccept;
    property ContentType: string read FContentType write FContentType;
    property Limits: THttpLimits read FLimits write SetLimits;
    property TlsOptions: TTlsClientOptions read FTlsOptions write SetTlsOptions;
    property Dialer: IStreamDialer read FDialer write SetDialer;
  end;
