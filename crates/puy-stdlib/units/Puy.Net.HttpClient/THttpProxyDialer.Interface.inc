type
  // Connects to Host:Port through an http:// proxy: a TCP connection to the proxy and a tunnel
  // asked for with CONNECT (docs/spec/stdlib/Puy.Net.HttpClient/README.md 9.1).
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
    constructor Create(
      const Proxy, Host: string;
      Port: Integer;
      const Headers: THttpHeaders = nil
    );
    function Dial(Timeout: Integer = -1): TIOStream;
    function Address: string;
    property Proxy: string read FProxyText;
    property Host: string read FHost;
    property Port: Integer read FPort;
    // The limits the answer to CONNECT is read with (THttpLimits.ClientDefault).
    property Limits: THttpLimits read FLimits write SetLimits;
  end;
