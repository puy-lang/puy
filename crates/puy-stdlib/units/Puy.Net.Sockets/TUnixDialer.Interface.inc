type
  TUnixDialer = class(TRefObject, IStreamDialer)
  private
    FPath: string;
  public
    constructor Create(const Path: string);
    function Dial(Timeout: Integer = -1): TIOStream;
    function Address: string;
    property Path: string read FPath;
  end;
