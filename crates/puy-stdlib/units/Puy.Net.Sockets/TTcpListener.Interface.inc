type
  TTcpListener = class(TRefObject, IPollable, IStreamListener)
  private
    FHandle: TTcpListenerHandle;
    constructor Create(const Handle: TTcpListenerHandle);
    procedure CheckOpen;
    function GetLocalEndPoint: TIPEndPoint;
  public
    class function Listen(Port: Word; Backlog: Integer = 128): TTcpListener; overload; static;
    class function Listen(const EndPoint: TIPEndPoint; Backlog: Integer = 128): TTcpListener;
        overload; static;
    class function PassedListeners: TArray<TTcpListener>; static;
    function Accept(Timeout: Integer = -1): TTcpClient;
    function AcceptStream(Timeout: Integer = -1): TIOStream;
    function Address: string;
    procedure Close;
    function PollSource: TPollSource;
    function PollPending(Events: TPollEvents): TPollEvents;
    function OSHandle: TOSHandle;
    function DetachOSHandle: TOSHandle;
    property LocalEndPoint: TIPEndPoint read GetLocalEndPoint;
  end;
