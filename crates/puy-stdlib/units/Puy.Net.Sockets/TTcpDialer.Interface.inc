type
  TTcpDialer = class(TRefObject, IStreamDialer)
  private
    FHost: string;
    FPort: Word;
  public
    constructor Create(const Host: string; Port: Word);
    function Dial(Timeout: Integer = -1): TIOStream;
    function Address: string;
    property Host: string read FHost;
    property Port: Word read FPort;
  end;
