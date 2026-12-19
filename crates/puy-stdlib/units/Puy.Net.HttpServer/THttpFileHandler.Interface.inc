type
  // Why THttpFileHandlerOptions.OnMissing is called: the path cannot be resolved, or it names a
  // directory without an index file to serve and the listing is off.
  THttpFileMissingKind = (mkNotFound, mkNoIndex);

  // What THttpFileHandlerOptions.OnMissing is given.
  THttpFileMissing = record
    Request: THttpServerRequest;
    // The file system the handler reads
    FileSystem: IFileSystem;
    // The real path of the root (IFileSystem.Canonicalize)
    Root: string;
    // The parts of the request's path joined by `/`, from the root ('users/42'; '' for the root)
    Path: string;
    Kind: THttpFileMissingKind;
  end;

  // Answers a request THttpFileHandler finds nothing for; nil goes on to the handler's own
  // answer (the index of ServeIndexForMissing, or 404).
  THttpFileMissingHandler = reference to function(
    const Missing: THttpFileMissing
  ): THttpServerResponse;

  THttpFileHandlerOptions = record
    Listing: Boolean;
    IndexFile: string;
    CacheControl: string;
    ServeIndexForMissing: Boolean;
    OnMissing: THttpFileMissingHandler;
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
