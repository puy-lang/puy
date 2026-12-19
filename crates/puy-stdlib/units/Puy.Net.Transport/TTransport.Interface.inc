type
  TTransportOptions = record
    Tls: TTlsClientOptions;
    // The settings of ws:// and wss://. Proxy is none in Default; one set here is used
    // (docs/spec/stdlib/Puy.Net.Transport/README.md 3).
    WebSocket: TWebSocketClientOptions;
    class function Default: TTransportOptions; static;
  end;

  TTransport = record
    class function Dialer(const Address: string): IStreamDialer; overload; static;
    class function Dialer(
      const Address: string;
      const Options: TTransportOptions
    ): IStreamDialer; overload; static;
    class function Dial(const Address: string; Timeout: Integer = -1): TIOStream; static;
    class function Listen(const Address: string): IStreamListener; static;
  end;
