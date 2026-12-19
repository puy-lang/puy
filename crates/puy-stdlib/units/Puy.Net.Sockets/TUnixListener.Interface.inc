type
  TUnixListener = class(TRefObject, IPollable, IStreamListener)
  private
    FHandle: TUnixListenerHandle;
    FPath: string;
    constructor Create(const Handle: TUnixListenerHandle; const Path: string);
    procedure CheckOpen;
    function GetPath: string;
  public
    class function Listen(const Path: string; Backlog: Integer = 128): TUnixListener; static;
    function Accept(Timeout: Integer = -1): TUnixClient;
    function AcceptStream(Timeout: Integer = -1): TIOStream;
    function Address: string;
    procedure Close;
    function PollSource: TPollSource;
    function PollPending(Events: TPollEvents): TPollEvents;
    function OSHandle: TOSHandle;
    function DetachOSHandle: TOSHandle;
    property Path: string read GetPath;
  end;
