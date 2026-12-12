type
  TTcpClient = class(TIOStream)
  private
    FHandle: TTcpHandle;
    FWriteShut: Boolean;
    constructor Create(const Handle: TTcpHandle);
    function GetLocalEndPoint: TIPEndPoint;
    function GetRemoteEndPoint: TIPEndPoint;
    function GetOption(Which: Integer): Integer;
    procedure SetOption(Which, Value: Integer);
    function GetNoDelay: Boolean;
    procedure SetNoDelay(Value: Boolean);
    function GetKeepAlive: Integer;
    procedure SetKeepAlive(Value: Integer);
    function GetSendBufferSize: Integer;
    procedure SetSendBufferSize(Value: Integer);
    function GetReceiveBufferSize: Integer;
    procedure SetReceiveBufferSize(Value: Integer);
  protected
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    procedure CloseCore; override;
    function PollSourceCore: TPollSource; override;
    function OSHandleCore(Detach: Boolean): TOSHandle; override;
  public
    class function Connect(const Host: string; Port: Word; Timeout: Integer = -1): TTcpClient;
        overload; static;
    class function Connect(const EndPoint: TIPEndPoint; Timeout: Integer = -1): TTcpClient;
        overload; static;
    procedure ShutdownWrite;
    property LocalEndPoint: TIPEndPoint read GetLocalEndPoint;
    property RemoteEndPoint: TIPEndPoint read GetRemoteEndPoint;
    property NoDelay: Boolean read GetNoDelay write SetNoDelay;
    property KeepAlive: Integer read GetKeepAlive write SetKeepAlive;
    property SendBufferSize: Integer read GetSendBufferSize write SetSendBufferSize;
    property ReceiveBufferSize: Integer read GetReceiveBufferSize write SetReceiveBufferSize;
  end;
