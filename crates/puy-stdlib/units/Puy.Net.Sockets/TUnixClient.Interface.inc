type
  TUnixClient = class(TIOStream)
  private
    FHandle: TUnixHandle;
    FWriteShut: Boolean;
    constructor Create(const Handle: TUnixHandle);
  protected
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    procedure CloseCore; override;
    function PollSourceCore: TPollSource; override;
    function OSHandleCore(Detach: Boolean): TOSHandle; override;
  public
    class function Connect(const Path: string; Timeout: Integer = -1): TUnixClient; static;
    procedure ShutdownWrite;
  end;
