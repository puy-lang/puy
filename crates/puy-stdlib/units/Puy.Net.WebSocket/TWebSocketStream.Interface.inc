type
  // A WebSocket seen as a TIOStream: binary messages carry the bytes, without their boundaries
  // (docs/spec/stdlib/Puy.Net.WebSocket/README.md 9).
  TWebSocketStream = class(TIOStream)
  private
    FSocket: TWebSocket;
    // The message being read: FMessage[FOffset..]
    FMessage: TBytes;
    FOffset: Integer;
    // Whether the closing handshake ended the bytes
    FEnded: Boolean;
    // The server's opening handshake still to make over FInner on the first Read or Write (a
    // stream of TWebSocketListener; nil once made)
    FInner: TIOStream;
    FPath: string;
    FAcceptOptions: TWebSocketAcceptOptions;
    FHandshakeLock: TMutex;
    // Whether the destructor closes the stream (no closing handshake)
    FDestroying: Boolean;
    constructor CreateAccepted(
      const Inner: TIOStream;
      const Path: string;
      const Options: TWebSocketAcceptOptions
    );
    procedure Open;
    function Authorize(
      const Inner: TIOStream;
      const Request: THttpRequestHead;
      out Identity: string
    ): Boolean;
    procedure AcceptHandshake(const Inner: TIOStream);
  protected
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    procedure CloseCore; override;
  public
    constructor Create(const Socket: TWebSocket);
    destructor Destroy; override;
    // The WebSocket under the stream (nil for a stream of TWebSocketListener before its
    // handshake)
    property Socket: TWebSocket read FSocket;
  end;

  // Connects through an inner dialer and makes the client's opening handshake: Dial returns a
  // TWebSocketStream.
  TWebSocketDialer = class(TRefObject, IStreamDialer)
  private
    FInner: IStreamDialer;
    FUrl: string;
    FTarget: TURI;
    FOptions: TWebSocketClientOptions;
    procedure Setup(
      const Inner: IStreamDialer;
      const Url: string;
      const Options: TWebSocketClientOptions
    );
    function DialCore: TIOStream;
    function Handshake: TIOStream;
  public
    constructor Create(const Inner: IStreamDialer; const Url: string); overload;
    constructor Create(
      const Inner: IStreamDialer;
      const Url: string;
      const Options: TWebSocketClientOptions
    ); overload;
    function Dial(Timeout: Integer = -1): TIOStream;
    function Address: string;
    property Url: string read FUrl;
  end;

  // Accepts through an inner listener; the server's opening handshake waits for the first Read
  // or Write of the TWebSocketStream returned.
  TWebSocketListener = class(TRefObject, IStreamListener)
  private
    FInner: IStreamListener;
    FPath: string;
    FOptions: TWebSocketAcceptOptions;
    procedure Setup(
      const Inner: IStreamListener;
      const Path: string;
      const Options: TWebSocketAcceptOptions
    );
  public
    constructor Create(const Inner: IStreamListener; const Path: string); overload;
    constructor Create(
      const Inner: IStreamListener;
      const Path: string;
      const Options: TWebSocketAcceptOptions
    ); overload;
    function AcceptStream(Timeout: Integer = -1): TIOStream;
    procedure Close;
    function Address: string;
    property Path: string read FPath;
  end;
