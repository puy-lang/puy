type
  TWebSocket = class;

  // The enumerator of for var Msg in Ws: receives until the closing handshake.
  TWebSocketEnumerator = record
  private
    FSocket: TWebSocket;
    FCurrent: TWebSocketMessage;
  public
    function MoveNext: Boolean;
    property Current: TWebSocketMessage read FCurrent;
  end;

  // One end of a WebSocket connection (docs/spec/stdlib/Puy.Net.WebSocket/README.md). As an
  // IMessageConnection, a binary message is a message and an empty text message the end of
  // messages (README.md 8).
  TWebSocket = class(TRefObject, IMessageConnection)
  private
    FStream: TStream;
    FOwnsStream: Boolean;
    FClient: Boolean;
    FOptions: TWebSocketOptions;
    FState: TWebSocketState;
    FCloseCode: Word;
    FCloseReason: string;
    FSubprotocol: string;
    // The identity Authorize gave (a server's; '' otherwise)
    FIdentity: string;
    // The headers of the server's 101 answer (empty unless Connect made the WebSocket)
    FResponseHeaders: THttpHeaders;
    // Held while a frame is written, so that the frames of two tasks do not mix
    FSendLock: TMutex;
    // Whether the close frame was sent (no frame may follow it)
    FCloseSent: Boolean;
    // Whether a task is reading frames (Receive, or Close waiting for the peer's close frame)
    FReceiving: Boolean;
    // The bytes read from the stream and not used yet: FBuffer[FStart..FStop - 1]
    FBuffer: TBytes;
    FStart: Integer;
    FStop: Integer;
    // The frame being read: its header is read once FHaveHeader is set, and FPayloadRead of
    // its FPayloadLength bytes of payload (kept when a read is canceled)
    FHaveHeader: Boolean;
    FFin: Boolean;
    FOpcode: Integer;
    FMasked: Boolean;
    FMaskKey: TBytes;
    FPayload: TBytes;
    FPayloadLength: Integer;
    FPayloadRead: Integer;
    // The message whose fragments are being joined: FMessage[0..FMessageLength - 1]
    FInMessage: Boolean;
    FMessageType: TWebSocketMessageType;
    FMessage: TBytes;
    FMessageLength: Integer;
    // Where the UTF-8 check of a text message being joined goes on: FMessage[0..FChecked - 1]
    // are whole characters, and the rest is a character cut at the end of the last fragment
    FChecked: Integer;
    // Whether the time limits of the options apply (the host has a clock)
    FTimed: Boolean;
    // Whether Receive sent a ping and nothing came since
    FPingSent: Boolean;
    // When the close frame was sent (a time stamp of TStopwatch)
    FCloseStart: Int64;
    // Whether the peer's close frame came
    FCloseReceived: Boolean;
    // Whether the closing handshake ended by CloseTimeout
    FCloseTimedOut: Boolean;
    // The task that ends the connection at CloseTimeout while another task reads (nil if none)
    FWatchdog: ITask;
    // Whether the end of messages of IMessageConnection was sent, and received
    FEndSent: Boolean;
    FEndReceived: Boolean;
    // The connection of the host's WebSocket client (the browser's) a client goes through
    // instead of FStream, which is nil then (README.md 12); nil otherwise
    FBrowser: TWebSocketBrowserConnection;
    constructor CreateBrowser(
      const Connection: TWebSocketBrowserConnection;
      const Options: TWebSocketOptions
    );
    function BrowserReceive: TWebSocketMessage;
    procedure BrowserWrite(Opcode: Integer; const Payload: TBytes);
    procedure Init(
      const Stream: TStream;
      const Options: TWebSocketOptions;
      Client, OwnsStream: Boolean
    );
    function TimedRead(
      var Buffer: TBytes;
      Offset, Count, Limit: Integer;
      out TimedOut: Boolean
    ): Integer;
    function ReadStream(var Buffer: TBytes; Offset, Count: Integer): Integer;
    function CloseRemaining: Integer;
    procedure MarkCloseSent;
    procedure SendKeepAlive;
    procedure EndCloseTimedOut;
    procedure CloseTimedOut;
    procedure WatchClose;
    function Fill(Count: Integer): Boolean;
    function ReadFrame: Boolean;
    procedure CheckHeader(Length: Int64);
    function CheckText(const Bytes: TBytes; Checked, Count: Integer; Last: Boolean): Integer;
    procedure ReceiveClose;
    function ReceiveCore: TWebSocketMessage;
    procedure WriteFrame(Opcode: Integer; const Payload: TBytes);
    procedure Send(Opcode: Integer; const Payload: TBytes);
    procedure Refuse(Code: Word);
    procedure Fail(Code: Word; const Msg: string);
    procedure Abandon;
    function SendClose(Code: Word; const Reason: TBytes): Boolean;
    procedure AwaitClose;
    procedure GoAway;
    procedure EndAccepted(Code: Word);
    procedure Finish;
    procedure WaitForEnd;
    procedure RaiseClosed;
    procedure TakeBytes(const Bytes: TBytes);
    procedure CloseConnection;
    procedure IMessageConnection.Close = CloseConnection;
    class function ClientHandshake(
      const Stream: TStream;
      const Target: TURI;
      const Options: TWebSocketClientOptions
    ): TWebSocket; static;
    class function Handshake(
      const Target: TURI;
      const ProxyUrl: string;
      const Options: TWebSocketClientOptions
    ): TWebSocket; static;
    class function ConnectBrowser(
      const Url: string;
      const Target: TURI;
      const Options: TWebSocketClientOptions
    ): TWebSocket; static;
  public
    class function Connect(const Url: string): TWebSocket; overload; static;
    class function Connect(
      const Url: string;
      const Options: TWebSocketClientOptions
    ): TWebSocket; overload; static;
    class function Accept(
      const Request: THttpServerRequest;
      const Handler: TProc<TWebSocket>
    ): THttpServerResponse; overload; static;
    class function Accept(
      const Request: THttpServerRequest;
      const Options: TWebSocketAcceptOptions;
      const Handler: TProc<TWebSocket>
    ): THttpServerResponse; overload; static;
    class function IsUpgradeRequest(const Request: THttpServerRequest): Boolean; static;
    constructor CreateClient(const Stream: TStream; OwnsStream: Boolean = True); overload;
    constructor CreateClient(
      const Stream: TStream;
      const Options: TWebSocketOptions;
      OwnsStream: Boolean = True
    ); overload;
    constructor CreateServer(const Stream: TStream; OwnsStream: Boolean = True); overload;
    constructor CreateServer(
      const Stream: TStream;
      const Options: TWebSocketOptions;
      OwnsStream: Boolean = True
    ); overload;
    destructor Destroy; override;
    function Receive: TWebSocketMessage;
    procedure SendText(const S: string);
    procedure SendBinary(const Data: TBytes);
    procedure Ping; overload;
    procedure Ping(const Data: TBytes); overload;
    procedure Close(Code: Word = 1000; const Reason: string = '');
    function GetEnumerator: TWebSocketEnumerator;
    procedure SendMessage(const Data: TBytes);
    function ReceiveMessage(out Data: TBytes): Boolean;
    procedure CloseSend;
    property State: TWebSocketState read FState;
    property Subprotocol: string read FSubprotocol;
    property Identity: string read FIdentity;
    property CloseCode: Word read FCloseCode;
    property CloseReason: string read FCloseReason;
    property ResponseHeaders: THttpHeaders read FResponseHeaders;
  end;
