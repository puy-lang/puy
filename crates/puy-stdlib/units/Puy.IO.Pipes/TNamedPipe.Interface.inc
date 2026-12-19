type
  TNamedPipeClient = class(TIOStream)
  private
    FHandle: TPipeHandle;
    constructor Create(const Handle: TPipeHandle);
  protected
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    procedure CloseCore; override;
    function PollSourceCore: TPollSource; override;
    function OSHandleCore(Detach: Boolean): TOSHandle; override;
  end;

  TNamedPipe = record
    class function Connect(const Name: string; Timeout: Integer = -1): TNamedPipeClient; static;
  end;

  TNamedPipeListener = class(TRefObject, IPollable, IStreamListener)
  private
    FHandle: TNamedPipeListenerHandle;
    FPath: string;
    FName: string;
    constructor Create(const Handle: TNamedPipeListenerHandle; const Path, Name: string);
    procedure CheckOpen;
    function GetPath: string;
  public
    class function Listen(const Name: string): TNamedPipeListener; static;
    function Accept(Timeout: Integer = -1): TNamedPipeClient;
    function AcceptStream(Timeout: Integer = -1): TIOStream;
    function Address: string;
    procedure Close;
    function PollSource: TPollSource;
    function PollPending(Events: TPollEvents): TPollEvents;
    function OSHandle: TOSHandle;
    function DetachOSHandle: TOSHandle;
    property Path: string read GetPath;
  end;

  TNamedPipeDialer = class(TRefObject, IStreamDialer)
  private
    FName: string;
  public
    constructor Create(const Name: string);
    function Dial(Timeout: Integer = -1): TIOStream;
    function Address: string;
  end;
