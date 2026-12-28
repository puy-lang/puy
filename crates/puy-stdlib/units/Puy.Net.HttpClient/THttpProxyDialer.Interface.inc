type
  // docs/spec/stdlib/Puy.Net.HttpClient/README.md 9.1
  /// Connects to `Host` and `Port` through an `http://` proxy, by a tunnel asked for with
  /// `CONNECT`, for protocols other than HTTP. `THTTPClient` needs none: it has `ProxySettings`.
  THttpProxyDialer = class(TRefObject, IStreamDialer)
  private
    FProxyText: string;
    FProxy: TURI;
    FHost: string;
    FPort: Integer;
    FHeaders: THttpHeaders;
    FLimits: THttpLimits;
    procedure SetLimits(const Value: THttpLimits);
    function DialCore: TIOStream;
  public
    /// `Proxy` is the URL of the proxy, with a user name and a password if it asks for them.
    /// `Headers` go to the proxy, not to `Host`. Does not connect yet. Raises
    /// `ENetHTTPClientException` when the URL cannot be used.
    constructor Create(
      const Proxy, Host: string;
      Port: Integer;
      const Headers: THttpHeaders = nil
    );
    /// Connects and returns the connection to `Host`, without TLS. `Timeout` is in milliseconds for
    /// the whole, -1 for no limit; raises `ETimeoutError` after it. Raises
    /// `ENetHTTPClientException` when the proxy refuses.
    function Dial(Timeout: Integer = -1): TIOStream;
    /// The target and the proxy as text for messages, without the user name and the password.
    function Address: string;
    property Proxy: string read FProxyText;
    property Host: string read FHost;
    property Port: Integer read FPort;
    /// How much of the answer of the proxy is read.
    property Limits: THttpLimits read FLimits write SetLimits;
  end;
