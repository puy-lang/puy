type
  THttpReader = class(TRefObject)
  private
    FInner: TStream;
    FLimits: THttpLimits;
    FBuffer: TBytes;
    FStart: Integer;
    FStop: Integer;
    FHead: TRefObject;
    FBodyPending: Boolean;
    FBodyOpened: Boolean;
    FChunked: Boolean;
    FLength: Int64;
    FStatusCode: Integer;
    function FillBuffer: Boolean;
    function ReadByte: Integer;
    function ReadBuffered(var Buffer: TBytes; Offset, Count: Integer): Integer;
    function ReadLine(out Line: string; Limit: Integer; const TooLong, UnexpectedEnd: string;
      Status: Integer; AllowEof: Boolean): Int64;
    function ReadStartLine(out Line: string; IsRequest: Boolean): Int64;
    procedure ReadHeaders(const Headers: THttpHeaders; Total: Int64; const UnexpectedEnd: string);
    procedure CheckBodyFinished;
    function OpenBody(const Head: TRefObject; NoBody: Boolean): TStream;
  public
    constructor Create(const Inner: TStream; const Limits: THttpLimits);
    function ReadRequestHead: THttpRequestHead;
    function ReadResponseHead: THttpResponseHead;
    function OpenRequestBody(const Head: THttpRequestHead): TStream;
    function OpenResponseBody(const Head: THttpResponseHead; const RequestMethod: string): TStream;
    function DiscardBody(const Body: TStream): Boolean;
    property Inner: TStream read FInner;
    property Limits: THttpLimits read FLimits;
  end;

  THttpWriter = class(TRefObject)
  private
    type
      TState = (Idle, WritingHead, BodyOpen, Broken);
  private
    FInner: TStream;
    FState: TState;
    procedure CheckCanWrite(BodyLength: Int64);
    function WriteHead(const StartLine: string; const Headers: THttpHeaders;
      Version: THttpVersion; BodyLength: Int64; NoBody, WriteLength: Boolean): TStream;
  public
    constructor Create(const Inner: TStream);
    function WriteRequestHead(const Head: THttpRequestHead; BodyLength: Int64): TStream;
    function WriteResponseHead(const Head: THttpResponseHead; BodyLength: Int64;
      const RequestMethod: string): TStream;
    property Inner: TStream read FInner;
  end;
