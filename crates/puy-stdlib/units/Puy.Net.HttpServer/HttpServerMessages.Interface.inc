type
  THttpServerRequest = class(TRefObject)
  private
    FHead: THttpRequestHead;
    FPath: string;
    FQuery: string;
    FBody: TStream;
    FRemote: TIPEndPoint;
    FLocal: TIPEndPoint;
    FIsTls: Boolean;
    FId: string;
    function GetMethod: string;
    function GetTarget: string;
    function GetVersion: THttpVersion;
    function GetHeaders: THttpHeaders;
    constructor Create(
      const Head: THttpRequestHead;
      const Path, Query: string;
      const Body: TStream;
      const Remote, Local: TIPEndPoint;
      IsTls: Boolean;
      const Id: string
    );
  public
    function QueryParam(const Name: string): string;
    function ContentAsString(const Encoding: TEncoding = nil): string;
    function ContentAsBytes: TBytes;
    property Method: string read GetMethod;
    property Target: string read GetTarget;
    property Path: string read FPath;
    property Query: string read FQuery;
    property Version: THttpVersion read GetVersion;
    property Headers: THttpHeaders read GetHeaders;
    property Body: TStream read FBody;
    property RemoteEndPoint: TIPEndPoint read FRemote;
    property LocalEndPoint: TIPEndPoint read FLocal;
    property IsTls: Boolean read FIsTls;
    property Id: string read FId;
  end;

  THttpServerResponse = class(TRefObject)
  private
    type
      TBodyKind = (Empty, Bytes, Stream, Writer, Redirect);
  private
    FStatus: Integer;
    FHeaders: THttpHeaders;
    FKind: TBodyKind;
    FBytes: TBytes;
    FStream: TStream;
    FWriter: TProc<TStream>;
    procedure SetStatus(Value: Integer);
    constructor Create(Status: Integer; Kind: TBodyKind; const ContentType: string);
  public
    class function Text(const S: string; Status: Integer = 200): THttpServerResponse; static;
    class function Html(const S: string; Status: Integer = 200): THttpServerResponse; static;
    class function Bytes(
      const B: TBytes;
      const ContentType: string;
      Status: Integer = 200
    ): THttpServerResponse; static;
    class function Stream(
      const S: TStream;
      const ContentType: string;
      Status: Integer = 200
    ): THttpServerResponse; static;
    class function Writer(
      const Write: TProc<TStream>;
      const ContentType: string;
      Status: Integer = 200
    ): THttpServerResponse; static;
    class function Empty(Status: Integer = 204): THttpServerResponse; static;
    class function Redirect(const Location: string; Status: Integer = 302): THttpServerResponse;
        static;
    function WithHeader(const Name, Value: string): THttpServerResponse;
    property Status: Integer read FStatus write SetStatus;
    property Headers: THttpHeaders read FHeaders;
  end;

  THttpHandler = reference to function(const Request: THttpServerRequest): THttpServerResponse;
