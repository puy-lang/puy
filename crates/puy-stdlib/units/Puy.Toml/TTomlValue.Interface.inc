type
  TTomlKind = (tkString, tkInteger, tkFloat, tkBoolean, tkDateTime, tkArray, tkTable);
  TTomlDateTimeKind = (dkOffsetDateTime, dkLocalDateTime, dkLocalDate, dkLocalTime);

  // An operation of the DOM on a value of another kind, or out of range
  ETomlError = class(Exception);

  // The input is not TOML 1.0: the reason, and where (from 1; the column in UTF-16 code units)
  ETomlParseError = class(ETomlError)
  private
    FLine: Integer;
    FColumn: Integer;
  public
    constructor Create(const Reason: string; ALine, AColumn: Integer);
    property Line: Integer read FLine;
    property Column: Integer read FColumn;
  end;

  TTomlArray = class;
  TTomlTable = class;

  // A value of a TOML document (docs/spec/stdlib/Puy.Toml/README.md 2).
  TTomlValue = class abstract(TRefObject)
  protected
    function Mismatch(const Expected: string): ETomlError;
  public
    function Kind: TTomlKind; virtual; abstract;
    // The kind as the messages name it: 'a string', 'an integer', 'an offset date-time', ...
    function KindName: string; virtual;
    function AsString: string; virtual;
    function AsInt64: Int64; virtual;
    function AsDouble: Double; virtual;
    function AsBoolean: Boolean; virtual;
    function AsDateTime: TDateTime; virtual;
    function AsInstant: TInstant; virtual;
    function AsArray: TTomlArray;
    function AsTable: TTomlTable;
    // The value as TOML: a document for a table, the value as written after '=' for the others
    function ToToml: string; virtual;
    function ToString: string; override;
  end;

  TTomlString = class(TTomlValue)
  private
    FValue: string;
  public
    constructor Create(const AValue: string);
    function Kind: TTomlKind; override;
    function AsString: string; override;
    property Value: string read FValue;
  end;

  TTomlInteger = class(TTomlValue)
  private
    FValue: Int64;
  public
    constructor Create(AValue: Int64);
    function Kind: TTomlKind; override;
    function AsInt64: Int64; override;
    function AsDouble: Double; override;
    property Value: Int64 read FValue;
  end;

  TTomlFloat = class(TTomlValue)
  private
    FValue: Double;
  public
    constructor Create(AValue: Double);
    function Kind: TTomlKind; override;
    function AsDouble: Double; override;
    property Value: Double read FValue;
  end;

  TTomlBoolean = class(TTomlValue)
  private
    FValue: Boolean;
  public
    constructor Create(AValue: Boolean);
    function Kind: TTomlKind; override;
    function AsBoolean: Boolean; override;
    property Value: Boolean read FValue;
  end;

  // A date-time of TOML as its fields: the date fields are 0 for a local time, the time fields
  // 0 for a local date, the offset (minutes from UTC) 0 but for an offset date-time.
  TTomlDateTime = class(TTomlValue)
  private
    FDateTimeKind: TTomlDateTimeKind;
    FYear, FMonth, FDay, FHour, FMinute, FSecond, FNanosecond, FOffsetMinutes: Integer;
  public
    constructor Create(
      AKind: TTomlDateTimeKind;
      AYear, AMonth, ADay, AHour, AMinute, ASecond: Integer;
      ANanosecond: Integer = 0;
      AOffsetMinutes: Integer = 0
    );
    class function FromDateTime(
      const V: TDateTime;
      AKind: TTomlDateTimeKind = TTomlDateTimeKind.dkLocalDateTime
    ): TTomlDateTime; static;
    class function FromInstant(const V: TInstant; AOffsetMinutes: Integer = 0): TTomlDateTime;
        static;
    function Kind: TTomlKind; override;
    function KindName: string; override;
    function AsDateTime: TDateTime; override;
    function AsInstant: TInstant; override;
    property DateTimeKind: TTomlDateTimeKind read FDateTimeKind;
    property Year: Integer read FYear;
    property Month: Integer read FMonth;
    property Day: Integer read FDay;
    property Hour: Integer read FHour;
    property Minute: Integer read FMinute;
    property Second: Integer read FSecond;
    property Nanosecond: Integer read FNanosecond;
    property OffsetMinutes: Integer read FOffsetMinutes;
  end;

  TTomlArray = class(TTomlValue)
  public
    type
      TEnumerator = record
      private
        FArray: TTomlArray;
        FIndex: Integer;
        function GetCurrent: TTomlValue;
      public
        function MoveNext: Boolean;
        property Current: TTomlValue read GetCurrent;
      end;
  private
    FItems: TArray<TTomlValue>;
    FCount: Integer;
    function GetItem(Index: Integer): TTomlValue;
    procedure SetItem(Index: Integer; const V: TTomlValue);
    procedure CheckIndex(Index, Limit: Integer);
  public
    constructor Create;
    function Kind: TTomlKind; override;
    procedure Add(const V: TTomlValue);
    procedure Insert(Index: Integer; const V: TTomlValue);
    procedure Delete(Index: Integer);
    function GetEnumerator: TEnumerator;
    property Count: Integer read FCount;
    property Items[Index: Integer]: TTomlValue read GetItem write SetItem; default;
  end;

  TTomlPair = record
    Key: string;
    Value: TTomlValue;
  end;

  // A table: its keys in the order they were added (parsed); a key is compared as it is
  // written (case-sensitive).
  TTomlTable = class(TTomlValue)
  public
    type
      TEnumerator = record
      private
        FTable: TTomlTable;
        FIndex: Integer;
        function GetCurrent: TTomlPair;
      public
        function MoveNext: Boolean;
        property Current: TTomlPair read GetCurrent;
      end;
  private
    FKeys: TArray<string>;
    FValues: TArray<TTomlValue>;
    FCount: Integer;
    FIndex: TDictionary<string, Integer>;
    FIsInline: Boolean;
    function Find(const Key: string): Integer;
    function GetValue(const Key: string): TTomlValue;
    procedure SetValue(const Key: string; const V: TTomlValue);
    function GetKey(Index: Integer): string;
    function GetPair(Index: Integer): TTomlPair;
  public
    constructor Create;
    destructor Destroy; override;
    function Kind: TTomlKind; override;
    function ContainsKey(const Key: string): Boolean;
    function TryGetValue(const Key: string; out V: TTomlValue): Boolean;
    function Remove(const Key: string): Boolean;
    function GetEnumerator: TEnumerator;
    property Count: Integer read FCount;
    property Keys[Index: Integer]: string read GetKey;
    property Pairs[Index: Integer]: TTomlPair read GetPair;
    property Values[const Key: string]: TTomlValue read GetValue write SetValue; default;
    // Written in braces by ToToml (set for the tables parsed from braces)
    property IsInline: Boolean read FIsInline write FIsInline;
  end;
