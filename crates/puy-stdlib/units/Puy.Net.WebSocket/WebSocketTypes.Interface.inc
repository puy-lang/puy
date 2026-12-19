type
  TWebSocketMessageType = (Text, Binary);

  // One message, its fragments joined. A text message holds its UTF-8 bytes.
  TWebSocketMessage = record
    MessageType: TWebSocketMessageType;
    Data: TBytes;
    // The text of a text message (EInvalidOperation for a binary one).
    function Text: string;
    function IsText: Boolean;
  end;

  TWebSocketState = (Connecting, Open, Closing, Closed);

  // The status codes of a closing handshake (RFC 6455 7.4.1).
  TWebSocketCloseCode = record
  public
    const
      NormalClosure = 1000;
      GoingAway = 1001;
      ProtocolError = 1002;
      UnsupportedData = 1003;
      NoStatusReceived = 1005;
      AbnormalClosure = 1006;
      InvalidPayload = 1007;
      PolicyViolation = 1008;
      MessageTooBig = 1009;
      MandatoryExtension = 1010;
      InternalError = 1011;
  end;

  TWebSocketOptions = record
    // The largest message, its fragments joined, in bytes (125 or more).
    MaxMessageSize: Integer;
    // Milliseconds without anything received after which Receive sends a ping (0 for none).
    PingInterval: Integer;
    // Milliseconds after that ping within which something must come (-1 for no limit).
    PongTimeout: Integer;
    // Milliseconds from the close frame sent to the end of the connection (-1 for no limit).
    CloseTimeout: Integer;
    // Milliseconds for writing one frame (-1 for no limit).
    WriteTimeout: Integer;
    class function Default: TWebSocketOptions; static;
  end;

  // Where a client puts its ticket (docs/spec/stdlib/Puy.Net.WebSocket/README.md 2.1): in
  // Sec-WebSocket-Protocol as puy.ticket.<ticket> with the mark puy.ticket, or as the query
  // parameter ticket.
  TWebSocketTicketPlacement = (Subprotocol, Query);

  // The settings of TWebSocket.Connect (docs/spec/stdlib/Puy.Net.WebSocket/README.md 2.1).
  TWebSocketClientOptions = record
    // The settings of the connection once it is open.
    WebSocket: TWebSocketOptions;
    // More headers of the handshake request (nil for none).
    Headers: THttpHeaders;
    // The subprotocols offered, the preferred first.
    Subprotocols: TArray<string>;
    // The Origin header ('' to send none).
    Origin: string;
    // The TLS settings of a wss:// connection.
    Tls: TTlsClientOptions;
    Proxy: TProxySettings;
    // Milliseconds for the whole of Connect (-1 for no limit).
    HandshakeTimeout: Integer;
    // The limits the head of the server's answer is read with.
    Limits: THttpLimits;
    // A ticket sent with the handshake ('' for none): letters, digits, '-', '_' and '.' only.
    Ticket: string;
    // Where the ticket goes (default Subprotocol).
    TicketPlacement: TWebSocketTicketPlacement;
    class function Default: TWebSocketClientOptions; static;
  end;

  // The settings of TWebSocket.Accept (docs/spec/stdlib/Puy.Net.WebSocket/README.md 2.2).
  TWebSocketAcceptOptions = record
    // The settings of the connection once it is open.
    WebSocket: TWebSocketOptions;
    // The subprotocols the server speaks, the preferred first.
    Subprotocols: TArray<string>;
    // The origins (scheme://host[:port]) let in besides the server's own; '*' lets in any.
    AllowedOrigins: TArray<string>;
    // Checks the request after its Origin and gives the peer's identity (nil: no check).
    Authorize: THttpRequestAuthorizer;
    class function Default: TWebSocketAcceptOptions; static;
  end;

  // A violation of the protocol, a limit, or a connection lost without a closing handshake.
  EWebSocketError = class(ESocketError)
  private
    FCloseCode: Word;
  public
    constructor Create(const Msg: string; CloseCode: Word = 1006);
    // The code of the close frame sent (or 1006 when none could be).
    property CloseCode: Word read FCloseCode;
  end;

  // An operation on a WebSocket that is closed or closing, or a receive that met the peer's
  // closing handshake.
  EWebSocketClosed = class(EWebSocketError)
  private
    FCloseReason: string;
  public
    constructor Create(const Msg: string; CloseCode: Word; const CloseReason: string);
    property CloseReason: string read FCloseReason;
  end;

  // The opening handshake of a client failed: the server did not answer with 101, or its answer
  // does not accept the WebSocket the client asked for.
  EWebSocketHandshakeError = class(EWebSocketError)
  private
    FStatusCode: Integer;
    // The headers as records of strings, so that the exception can pass between isolates
    FHeaders: TArray<THttpHeader>;
    function GetResponseHeaders: THttpHeaders;
  public
    constructor Create(
      const Msg: string;
      StatusCode: Integer;
      const ResponseHeaders: THttpHeaders
    );
    // The status code of the answer (0 when none came).
    property StatusCode: Integer read FStatusCode;
    // The headers of the answer (empty when none came), a new copy each time.
    property ResponseHeaders: THttpHeaders read GetResponseHeaders;
  end;
