type
  // A filter written in Pascal, without and with an argument (Empty when it is optional and left
  // out). Strings come as plain strings, whether or not they are marked as safe.
  TTemplateFilter = reference to function(const Value: TValue): TValue;
  TTemplateArgFilter = reference to function(const Value, Arg: TValue): TValue;

  // The variables a template is rendered with.
  TTemplateContext = class(TRefObject)
  private
    // Where the value of each name is in FValues.
    FIndexes: TDictionary<string, Integer>;
    FValues: TArray<TValue>;
    // The object whose members are variables too (FromObject), or Empty.
    FRoot: TValue;
    function GetValue(const Name: string): TValue;
    procedure SetValue(const Name: string; const Value: TValue);
    function Find(const Name: string; out Value: TValue): Boolean;
  public
    constructor Create; overload;
    // Names and values in turn: ['title', 'Home', 'items', Items].
    constructor Create(const Vars: array of const); overload;
    destructor Destroy; override;
    // The fields and properties of a record or an object, the keys of a dictionary or of a
    // TJSONObject, as variables.
    class function FromObject<T>(const Data: T): TTemplateContext; static;
    // Sets a variable to a value of any type (an array, a record), without TValue.From.
    procedure Add<T>(const Name: string; const Value: T);
    property Values[const Name: string]: TValue read GetValue write SetValue; default;
  end;

  // The nodes of a loaded template, shared by the templates of its name; does not refer to the
  // engine, whose cache keeps it.
  TTemplateCode = class(TRefObject)
  end;

  // The template code of a user's filter and what it takes.
  TTemplateUserFilter = class(TRefObject)
  private
    FName: string;
    FPlain: TTemplateFilter;
    FWithArg: TTemplateArgFilter;
    FArgRequired: Boolean;
  end;

  TTemplate = class;

  // Loads templates by name, keeps them, and knows the user's filters.
  TTemplateEngine = class(TRefObject)
  private
    FLoaders: TArray<ITemplateLoader>;
    FCache: TDictionary<string, TTemplateCode>;
    FFilters: TDictionary<string, TTemplateUserFilter>;
    procedure Init;
    procedure AddFilter(const F: TTemplateUserFilter);
    // Nil when no loader has the template.
    function FindCode(const Name: string): TTemplateCode;
  public
    // Without a loader only Parse can be used.
    constructor Create; overload;
    // The files under the directory Root of the disk.
    constructor Create(const Root: string); overload;
    // The loaders, asked in order.
    constructor Create(const Loaders: array of ITemplateLoader); overload;
    destructor Destroy; override;
    procedure RegisterFilter(const Name: string; const Filter: TTemplateFilter); overload;
    procedure RegisterFilter(
      const Name: string;
      const Filter: TTemplateArgFilter;
      ArgRequired: Boolean = True
    ); overload;
    // The template Name, read once and kept.
    function GetTemplate(const Name: string): TTemplate;
    // A template from its text; it is not kept. Name is for the messages and for the relative
    // names in it.
    function Parse(const Source: string; const Name: string = ''): TTemplate;
    // GetTemplate(Name).Render(...).
    function Render(const Name: string; const Vars: array of const): string; overload;
    function Render(const Name: string; const Context: TTemplateContext): string; overload;
    function Render<T>(const Name: string; const Data: T): string; overload;
    // Forgets the templates kept, so that they are read again.
    procedure ClearCache;
  end;

  // A template ready to be rendered, any number of times.
  TTemplate = class(TRefObject)
  private
    FEngine: TTemplateEngine;
    FCode: TTemplateCode;
    FName: string;
    constructor CreateFor(
      const AEngine: TTemplateEngine;
      const ACode: TTemplateCode;
      const AName: string
    );
  public
    // A template on its own, with the built-in filters only and nothing to include.
    class function Parse(const Source: string): TTemplate; static;
    function Render: string; overload;
    function Render(const Vars: array of const): string; overload;
    function Render(const Context: TTemplateContext): string; overload;
    function Render<T>(const Data: T): string; overload;
    // For filters: S as a value that is written without escaping, the text a value is written
    // as, and the HTML escaping.
    class function MarkSafe(const S: string): TValue; static;
    class function ToText(const Value: TValue): string; static;
    class function EscapeHtml(const S: string): string; static;
    property Name: string read FName;
  end;
