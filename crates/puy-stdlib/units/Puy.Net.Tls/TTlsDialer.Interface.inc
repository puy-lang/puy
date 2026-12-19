type
  TTlsDialer = class(TRefObject, IStreamDialer)
  private
    FInner: IStreamDialer;
    FOptions: TTlsClientOptions;
    function DialCore: TIOStream;
  public
    constructor Create(const Inner: IStreamDialer; const Options: TTlsClientOptions);
    function Dial(Timeout: Integer = -1): TIOStream;
    function Address: string;
  end;
