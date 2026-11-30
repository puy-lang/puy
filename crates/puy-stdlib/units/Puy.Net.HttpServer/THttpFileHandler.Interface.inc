type
  THttpFileHandlerOptions = record
    Listing: Boolean;
    IndexFile: string;
    CacheControl: string;
    class function Default: THttpFileHandlerOptions; static;
  end;

  // Serves the files under a directory (docs/spec/stdlib/Puy.Net.HttpServer/THttpFileHandler.md).
  THttpFileHandler = class
  public
    class function Create(const Root: string): THttpHandler; overload; static;
    class function Create(const Root: string;
      const Options: THttpFileHandlerOptions): THttpHandler; overload; static;
  end;
