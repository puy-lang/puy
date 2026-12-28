type
  TYamlKind = (ykNull, ykString, ykInteger, ykFloat, ykBoolean, ykSequence, ykMapping);

  // Which plain scalars are booleans: true and false, or yes, no, on and off too
  TYamlVersion = (yv12, yv11);

  // An operation of the DOM on a value of another kind
  EYamlError = class(Exception);

  // The input is not YAML this unit reads: the reason, and where (from 1; the column in UTF-16
  // code units)
  EYamlParseError = class(EYamlError)
  private
    FLine: Integer;
    FColumn: Integer;
  public
    constructor Create(const Reason: string; ALine, AColumn: Integer);
    property Line: Integer read FLine;
    property Column: Integer read FColumn;
  end;

  TYamlSequence = class;
  TYamlMapping = class;

  // A value of a YAML document (docs/spec/stdlib/Puy.Yaml/README.md 2).
  TYamlValue = class abstract(TRefObject)
  protected
    function Mismatch(const Expected: string): EYamlError;
  public
    function Kind: TYamlKind; virtual; abstract;
    // The kind as the messages name it: 'null', 'a string', 'an integer', ...
    function KindName: string;
    function IsNull: Boolean;
    function AsString: string; virtual;
    function AsInt64: Int64; virtual;
    function AsDouble: Double; virtual;
    function AsBoolean: Boolean; virtual;
    function AsSequence: TYamlSequence;
    function AsMapping: TYamlMapping;
    // The value as a document, without its ---
    function ToYaml: string;
    function ToString: string; override;
  end;

  TYamlNull = class(TYamlValue)
  public
    constructor Create;
    function Kind: TYamlKind; override;
  end;

  TYamlString = class(TYamlValue)
  private
    FValue: string;
  public
    constructor Create(const AValue: string);
    function Kind: TYamlKind; override;
    function AsString: string; override;
    property Value: string read FValue;
  end;

  TYamlInteger = class(TYamlValue)
  private
    FValue: Int64;
  public
    constructor Create(AValue: Int64);
    function Kind: TYamlKind; override;
    function AsInt64: Int64; override;
    function AsDouble: Double; override;
    property Value: Int64 read FValue;
  end;

  TYamlFloat = class(TYamlValue)
  private
    FValue: Double;
  public
    constructor Create(AValue: Double);
    function Kind: TYamlKind; override;
    function AsDouble: Double; override;
    property Value: Double read FValue;
  end;

  TYamlBoolean = class(TYamlValue)
  private
    FValue: Boolean;
  public
    constructor Create(AValue: Boolean);
    function Kind: TYamlKind; override;
    function AsBoolean: Boolean; override;
    property Value: Boolean read FValue;
  end;

  TYamlSequence = class(TYamlValue)
  public
    type
      TEnumerator = record
      private
        FSequence: TYamlSequence;
        FIndex: Integer;
        function GetCurrent: TYamlValue;
      public
        function MoveNext: Boolean;
        property Current: TYamlValue read GetCurrent;
      end;
  private
    FItems: TArray<TYamlValue>;
    FCount: Integer;
    FIsFlow: Boolean;
    function GetItem(Index: Integer): TYamlValue;
    procedure SetItem(Index: Integer; const V: TYamlValue);
    procedure CheckIndex(Index, Limit: Integer);
  public
    constructor Create;
    function Kind: TYamlKind; override;
    procedure Add(const V: TYamlValue);
    procedure Insert(Index: Integer; const V: TYamlValue);
    procedure Delete(Index: Integer);
    function GetEnumerator: TEnumerator;
    property Count: Integer read FCount;
    property Items[Index: Integer]: TYamlValue read GetItem write SetItem; default;
    // Written in brackets by ToYaml (set for the sequences parsed from brackets)
    property IsFlow: Boolean read FIsFlow write FIsFlow;
  end;

  TYamlPair = record
    Key: string;
    Value: TYamlValue;
  end;

  // A mapping: its keys in the order they were added (parsed); a key is compared as it is
  // written (case-sensitive).
  TYamlMapping = class(TYamlValue)
  public
    type
      TEnumerator = record
      private
        FMapping: TYamlMapping;
        FIndex: Integer;
        function GetCurrent: TYamlPair;
      public
        function MoveNext: Boolean;
        property Current: TYamlPair read GetCurrent;
      end;
  private
    FKeys: TArray<string>;
    FValues: TArray<TYamlValue>;
    FCount: Integer;
    FIndex: TDictionary<string, Integer>;
    FIsFlow: Boolean;
    function Find(const Key: string): Integer;
    function GetValue(const Key: string): TYamlValue;
    procedure SetValue(const Key: string; const V: TYamlValue);
    function GetKey(Index: Integer): string;
    function GetPair(Index: Integer): TYamlPair;
  public
    constructor Create;
    destructor Destroy; override;
    function Kind: TYamlKind; override;
    function ContainsKey(const Key: string): Boolean;
    function TryGetValue(const Key: string; out V: TYamlValue): Boolean;
    function Remove(const Key: string): Boolean;
    function GetEnumerator: TEnumerator;
    property Count: Integer read FCount;
    property Keys[Index: Integer]: string read GetKey;
    property Pairs[Index: Integer]: TYamlPair read GetPair;
    property Values[const Key: string]: TYamlValue read GetValue write SetValue; default;
    // Written in braces by ToYaml (set for the mappings parsed from braces)
    property IsFlow: Boolean read FIsFlow write FIsFlow;
  end;
