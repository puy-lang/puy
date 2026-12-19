type
  TTlsListener = class(TRefObject, IStreamListener)
  private
    FInner: IStreamListener;
    FOptions: TTlsServerOptions;
  public
    constructor Create(const Inner: IStreamListener; const Options: TTlsServerOptions);
    function AcceptStream(Timeout: Integer = -1): TIOStream;
    procedure Close;
    function Address: string;
  end;
