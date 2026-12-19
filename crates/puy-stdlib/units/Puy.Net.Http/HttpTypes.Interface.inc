type
  ENetHTTPException = class(EInOutError);

  EHttpProtocolError = class(ENetHTTPException)
  private
    FStatusCode: Integer;
  public
    constructor Create(const Msg: string; StatusCode: Integer = 400);
    property StatusCode: Integer read FStatusCode;
  end;

  THttpVersion = (Http10, Http11);

  THttpStatus = record
  public
    const
      SwitchingProtocols = 101;
      OK = 200;
      Created = 201;
      Accepted = 202;
      NoContent = 204;
      PartialContent = 206;
      MovedPermanently = 301;
      Found = 302;
      SeeOther = 303;
      NotModified = 304;
      TemporaryRedirect = 307;
      PermanentRedirect = 308;
      BadRequest = 400;
      Unauthorized = 401;
      Forbidden = 403;
      NotFound = 404;
      MethodNotAllowed = 405;
      RequestTimeout = 408;
      Conflict = 409;
      Gone = 410;
      LengthRequired = 411;
      ContentTooLarge = 413;
      URITooLong = 414;
      UnsupportedMediaType = 415;
      RangeNotSatisfiable = 416;
      ExpectationFailed = 417;
      TooManyRequests = 429;
      RequestHeaderFieldsTooLarge = 431;
      InternalServerError = 500;
      NotImplemented = 501;
      BadGateway = 502;
      ServiceUnavailable = 503;
      GatewayTimeout = 504;
      HTTPVersionNotSupported = 505;
    class function ReasonPhrase(Code: Integer): string; static;
  end;

  THttpLimits = record
    MaxStartLine: Integer;
    MaxHeaderLine: Integer;
    MaxHeaderBytes: Integer;
    MaxHeaderCount: Integer;
    MaxChunkLine: Integer;
    MaxBodySize: Int64;
    class function ServerDefault: THttpLimits; static;
    class function ClientDefault: THttpLimits; static;
  end;

  THttpHeader = record
    Name: string;
    Value: string;
  end;

  THttpHeaders = class;

  THttpHeadersEnumerator = class(TRefObject)
  private
    FHeaders: THttpHeaders;
    FRevision: UInt64;
    FIndex: Integer;
    function GetCurrent: THttpHeader;
  public
    function MoveNext: Boolean;
    property Current: THttpHeader read GetCurrent;
  end;

  THttpHeaders = class(TRefObject)
  private
    FFields: TArray<THttpHeader>;
    FCount: Integer;
    FRevision: UInt64;
    function FieldAt(Index: Integer): THttpHeader;
    function GetName(Index: Integer): string;
    function GetItem(Index: Integer): string;
    function FindName(const Name: string): Integer;
    procedure AddField(const Name, Value: string);
    procedure AssignParts(const Text: string; const Spans: TBytes; Span, Pos: Integer);
    procedure ChangeFields(const Name, Value: string; Replace: Boolean);
  public
    constructor Create;
    procedure Add(const Name, Value: string);
    procedure SetValue(const Name, Value: string);
    procedure Remove(const Name: string);
    procedure Clear;
    function Contains(const Name: string): Boolean;
    function Value(const Name: string): string;
    function Values(const Name: string): TArray<string>;
    // The comma-separated elements of all the values of Name, trimmed, the empty ones dropped.
    function ListItems(const Name: string): TArray<string>;
    function Count: Integer;
    property Names[Index: Integer]: string read GetName;
    property Items[Index: Integer]: string read GetItem;
    function GetEnumerator: THttpHeadersEnumerator;
  end;

// Whether S is an RFC 9110 token (the form of a method and a header name).
function IsHttpToken(const S: string): Boolean;

type
  THttpRequestHead = class(TRefObject)
  private
    FMethod: string;
    FTarget: string;
    FVersion: THttpVersion;
    FHeaders: THttpHeaders;
  public
    constructor Create;
    property Method: string read FMethod write FMethod;
    property Target: string read FTarget write FTarget;
    property Version: THttpVersion read FVersion write FVersion;
    property Headers: THttpHeaders read FHeaders;
    function KeepAlive: Boolean;
  end;

  THttpResponseHead = class(TRefObject)
  private
    FVersion: THttpVersion;
    FStatusCode: Integer;
    FReasonPhrase: string;
    FHeaders: THttpHeaders;
  public
    constructor Create;
    property Version: THttpVersion read FVersion write FVersion;
    property StatusCode: Integer read FStatusCode write FStatusCode;
    property ReasonPhrase: string read FReasonPhrase write FReasonPhrase;
    property Headers: THttpHeaders read FHeaders;
    function KeepAlive: Boolean;
  end;
