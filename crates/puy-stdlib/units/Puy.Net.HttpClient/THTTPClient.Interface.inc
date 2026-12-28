type
  /// What the client refuses: too many redirects, a URL or a proxy it cannot use, a proxy that
  /// refused, a body larger than `Limits.MaxBodySize`, a charset it cannot read. A connection that
  /// fails is `ESocketError`, one with a bad certificate its descendant `ETlsError`, one that takes
  /// too long `ETimeoutError`, and an answer that is not HTTP `EHttpProtocolError`.
  ENetHTTPClientException = class(ENetHTTPException);

  /// The proxies of a `THTTPClient`. Only `http://` proxies work, for requests to `https://` URLs
  /// too. The URLs are checked when a request uses them: it then raises `ENetHTTPClientException`,
  /// and never goes out without the proxy instead.
  TProxySettings = record
    /// The URL of the proxy for `http://` requests; empty for none.
    HttpProxy: string;
    /// The URL of the proxy for `https://` requests; empty for none.
    HttpsProxy: string;
    /// The hosts to reach without a proxy, separated by commas: a name stands for those below it
    /// too, and an address, a range such as `10.0.0.0/8` or `*` for all can be given. `:` and a
    /// port after a name or an address limit it to that port.
    NoProxy: string;
    /// Whether `localhost` and the loopback addresses are reached without a proxy.
    BypassLoopback: Boolean;
    /// The proxy `URL` for all requests, `localhost` included.
    constructor Create(const URL: string); overload;
    /// The proxy at `Host` and `Port` for all requests, `localhost` included.
    constructor Create(
      const Host: string;
      Port: Integer;
      const UserName: string = '';
      const Password: string = ''
    ); overload;
    /// No proxy, whatever the environment says.
    class function None: TProxySettings; static;
    /// The proxies of the environment variables `http_proxy`, `https_proxy` and `no_proxy`, or the
    /// same in capitals; `HTTP_PROXY` is not read in a CGI program, where a client could set it.
    /// `localhost` is reached without one.
    class function FromEnvironment: TProxySettings; static;
    /// The URL of the proxy that a connection to `URL` goes through; empty when it goes directly.
    /// `ws://` goes as `http://`, `wss://` as `https://`, and any other scheme directly.
    function ProxyFor(const URL: string): string;
  end;

  /// The answer to a request of a `THTTPClient`. Any status is an answer, 404 and 500 too: check
  /// `StatusCode`. Only 407 from a proxy raises.
  IHTTPResponse = interface
    function StatusCode: Integer;
    /// What the server wrote after the code, such as `Not Found`; it may be empty.
    function StatusText: string;
    function Version: THttpVersion;
    /// The headers in the order they came. A name can come more than once.
    function Headers: THttpHeaders;
    /// The first value of a header, ignoring the case of the name; empty when there is none.
    function HeaderValue(const Name: string): string;
    /// The body, decoded from chunks but not decompressed (a browser does decompress it). It is in
    /// memory with the position at its start, or the stream given for it to the request. After
    /// `OpenStream` it comes straight from the connection: read it to the end or close it, and it
    /// cannot seek.
    function ContentStream: TStream;
    /// The body as text, in `Encoding` or else in the charset of `Content-Type`, UTF-8 without one.
    /// Raises `ENetHTTPClientException` for a charset it does not know (only UTF-8, UTF-16LE,
    /// UTF-16BE and ASCII), and `EInvalidOperation` when the body went to a stream given to the
    /// request.
    function ContentAsString(const Encoding: TEncoding = nil): string;
    /// The body. After `OpenStream`, reads what is left. Raises `EInvalidOperation` when the body
    /// went to a stream given to the request.
    function ContentAsBytes: TBytes;
    /// The value of the header `Content-Length`; -1 when the server did not tell the size.
    function ContentLength: Int64;
    /// The type of `Content-Type` in lowercase and without its parameters, such as `text/html`;
    /// empty without one.
    function MimeType: string;
    /// The `charset` of `Content-Type` as it came; empty without one.
    function ContentCharSet: string;
  end;

  /// Sends HTTP/1.1 requests, to `https://` URLs too. Keep one client for many requests: it reuses
  /// its connections, and tasks of the same isolate can use it at the same time. It follows
  /// redirects, keeps cookies, and takes the proxy from the environment.
  ///
  /// A status such as 404 or 500 does not raise: check `StatusCode`. A request raises
  /// `ESocketError` when the connection fails, its descendant `ETlsError` for a certificate that is
  /// not valid, `ETimeoutError` after a time limit, `EHttpProtocolError` for an answer that is not
  /// HTTP and `ENetHTTPClientException` for what the client refuses. Each limit is for one step:
  /// wrap the call in `TTask.WithTimeout` for one over the whole.
  ///
  /// In a browser the requests go through `fetch`: a request that fails there raises
  /// `ENetHTTPClientException`. What only the browser can decide raises `ENotSupportedException`
  /// when a request is sent: a proxy, `Dialer`, `TlsOptions`, `MaxRedirects`,
  /// `AllowInsecureRedirects` and cookies in `CookieManager`. With `HandleRedirects` `False`, a
  /// redirect raises `ENetHTTPClientException`.
  ///
  /// ```pascal no-run
  /// uses Puy.Net.HttpClient;
  ///
  /// var Client := THTTPClient.Create;
  /// var Response := Client.Get('https://example.com/');
  /// if Response.StatusCode = 200 then
  ///   WriteLn(Response.ContentAsString)
  /// else
  ///   WriteLn('failed: ', Response.StatusCode, ' ', Response.StatusText);
  /// ```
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
    /// Reads the proxies from the environment variables (`TProxySettings.FromEnvironment`).
    constructor Create;
    destructor Destroy; override;
    /// Requests `URL` and reads the whole body into memory. `Headers` are for this request; they
    /// replace those of the client with the same name. The other methods take them in the same way.
    function Get(const URL: string; const Headers: THttpHeaders = nil): IHTTPResponse; overload;
    /// Requests `URL` and writes the body to `ResponseContent` as it comes, whatever the status.
    function Get(
      const URL: string;
      const ResponseContent: TStream;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse; overload;
    /// Sends the bytes from the position of `Source` to its end. Set `ContentType`, or the header,
    /// to say what they are.
    function Post(
      const URL: string;
      const Source: TStream;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse; overload;
    /// Sends the text in UTF-8. Set `ContentType`, or the header, to say what it is.
    function Post(const URL, Source: string; const Headers: THttpHeaders = nil): IHTTPResponse;
        overload;
    /// As `Post`, with the method `PUT`.
    function Put(
      const URL: string;
      const Source: TStream;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse; overload;
    function Put(const URL, Source: string; const Headers: THttpHeaders = nil): IHTTPResponse;
        overload;
    /// As `Post`, with the method `PATCH`.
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
    /// Requests only the headers: the body is empty.
    function Head(const URL: string; const Headers: THttpHeaders = nil): IHTTPResponse;
    /// Sends a request with any method, which is sent as it is written. `Source` is the body, `nil`
    /// for none; `ResponseContent` is where the body of the answer goes, `nil` to keep it in
    /// memory.
    function Execute(
      const Method, URL: string;
      const Source: TStream = nil;
      const ResponseContent: TStream = nil;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse;
    /// Sends a request and returns when the headers of the answer have come. `ContentStream` then
    /// reads the body from the connection, for one that is large or does not end. The connection is
    /// kept for that until the body is read to its end, closed or dropped.
    function OpenStream(
      const Method, URL: string;
      const Source: TStream = nil;
      const Headers: THttpHeaders = nil
    ): IHTTPResponse;
    /// The limit in milliseconds for connecting, with the name lookup, the proxy and TLS; -1 for
    /// none. 60000 at first.
    property ConnectionTimeout: Integer read FConnectionTimeout write SetConnectionTimeout;
    /// The limit in milliseconds for each write of the request; -1 for none. 60000 at first.
    property SendTimeout: Integer read FSendTimeout write SetSendTimeout;
    /// The limit in milliseconds for each read of the answer, not for the whole; -1 for none. 60000
    /// at first.
    property ResponseTimeout: Integer read FResponseTimeout write SetResponseTimeout;
    /// Whether to follow redirects, at most `MaxRedirects`; `True` at first. Otherwise the 3xx is
    /// the answer.
    ///
    /// A redirect to another host, port or scheme than those of the first URL does not get
    /// `Authorization`, `Cookie` and `Proxy-Authorization`, whether they are from `CustomHeaders`
    /// or from the `Headers` of the request. It does get any other header, such as an `X-Api-Key`.
    /// The cookies of `CookieManager` go where they belong.
    ///
    /// After 303, except for `HEAD`, and after 301 and 302 for `POST`, the next request is a `GET`
    /// without the body. The other redirects send the body again; when `Source` cannot seek back,
    /// the 3xx is the answer.
    property HandleRedirects: Boolean read FHandleRedirects write FHandleRedirects;
    /// How many redirects to follow, 10 at first. One more raises `ENetHTTPClientException`.
    property MaxRedirects: Integer read FMaxRedirects write SetMaxRedirects;
    /// Whether to follow a redirect from `https://` to `http://`; `False` at first, and then the
    /// 3xx is the answer.
    property AllowInsecureRedirects: Boolean read FAllowInsecureRedirects write FAllowInsecureRedirects;
    /// The proxies; those of the environment at first. Not used when there is a `Dialer`.
    property ProxySettings: TProxySettings read FProxySettings write FProxySettings;
    /// Whether to keep the cookies of the answers and to send them; `True` at first.
    property AllowCookies: Boolean read FAllowCookies write FAllowCookies;
    /// The cookies, empty at first. Assign one manager to several clients to share it. Raises
    /// `EArgumentNilException` for `nil`: use `AllowCookies`.
    property CookieManager: TCookieManager read FCookieManager write SetCookieManager;
    /// A header for every request of the client; empty for none. A redirect to another host leaves
    /// some out: see `HandleRedirects`.
    property CustomHeaders[const Name: string]: string read GetCustomHeader write SetCustomHeader;
    /// The header `User-Agent`; `Puy/` and the version at first, empty for none.
    property UserAgent: string read FUserAgent write FUserAgent;
    /// The header `Accept`; empty, for none, at first.
    property Accept: string read FAccept write FAccept;
    /// The header `Content-Type` of the requests with a body; empty, for none, at first.
    property ContentType: string read FContentType write FContentType;
    /// How much of an answer to accept. At first the size of the body has no limit: set
    /// `MaxBodySize` for servers you do not trust. A larger body raises `ENetHTTPClientException`.
    property Limits: THttpLimits read FLimits write SetLimits;
    /// How to check the server and what certificate to show it. At first the certificate of the
    /// server must be valid for the host of the URL. `Alpn` is not used.
    property TlsOptions: TTlsClientOptions read FTlsOptions write SetTlsOptions;
    /// Makes the connections in place of the client, such as one to a Unix domain socket; `nil` at
    /// first. The host of the URL is then only what the server and TLS are told.
    property Dialer: IStreamDialer read FDialer write SetDialer;
  end;
