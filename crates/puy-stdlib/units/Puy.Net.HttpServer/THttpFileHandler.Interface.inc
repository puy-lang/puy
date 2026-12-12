type
  THttpFileHandlerOptions = record
    Listing: Boolean;
    IndexFile: string;
    CacheControl: string;
    class function Default: THttpFileHandlerOptions; static;
  end;

  // Serves the files under a directory (docs/spec/stdlib/Puy.Net.HttpServer/THttpFileHandler.md):
  // of the file system in use at each request, or of the file system FS
  // (THttpFileHandler.Create(TResources.FileSystem, 'static')).
  THttpFileHandler = class
  private
    class function CreateOn(
      const FS: IFileSystem;
      const Root: string;
      const Options: THttpFileHandlerOptions
    ): THttpHandler; static;
  public
    class function Create(const Root: string): THttpHandler; overload; static;
    class function Create(
      const Root: string;
      const Options: THttpFileHandlerOptions
    ): THttpHandler; overload; static;
    class function Create(const FS: IFileSystem; const Root: string): THttpHandler; overload;
        static;
    class function Create(
      const FS: IFileSystem;
      const Root: string;
      const Options: THttpFileHandlerOptions
    ): THttpHandler; overload; static;
  end;
