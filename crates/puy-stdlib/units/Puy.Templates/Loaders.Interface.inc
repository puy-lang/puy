type
  // Where an engine looks for templates.
  ITemplateLoader = interface
    // Source is the text of the template Name; False when this loader does not have it.
    function TryLoad(const Name: string; out Source: string): Boolean;
  end;

  // Templates kept as strings.
  TTemplateMemoryLoader = class(TRefObject, ITemplateLoader)
  private
    FSources: TDictionary<string, string>;
  public
    constructor Create;
    destructor Destroy; override;
    // Adds the template Name, or replaces it. Returns the loader, so that calls can be chained.
    function Add(const Name, Source: string): TTemplateMemoryLoader;
    function TryLoad(const Name: string; out Source: string): Boolean;
  end;

  // Templates in the files under a directory, of the disk or of any IFileSystem
  // (TResources.FileSystem for the files embedded in the program).
  TTemplateFileLoader = class(TRefObject, ITemplateLoader)
  private
    FFileSystem: IFileSystem;
    FRoot: string;
  public
    constructor Create(const Root: string); overload;
    constructor Create(const FS: IFileSystem; const Root: string); overload;
    function TryLoad(const Name: string; out Source: string): Boolean;
  end;
