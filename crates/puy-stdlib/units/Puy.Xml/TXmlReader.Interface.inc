type
  EXmlParseError = class(EXMLDocError);

  TXMLParseOptions = record
    MaxEntityExpansions: Integer;
    MaxEntityDepth: Integer;
    MaxExpansionFactor: Integer;
    MinExpansionBudget: Integer;
    MaxDepth: Integer;
    MaxAttributes: Integer;
    MaxNameLength: Integer;
    class function Default: TXMLParseOptions; static;
  end;

  TXmlReadNodeType = (None, Element, EndElement, Text, CData, Comment, ProcessingInstruction);

  TXmlAttribute = record
    Name: string;
    LocalName: string;
    Prefix: string;
    NamespaceURI: string;
    Value: string;
  end;

  TXmlReader = class(TRefObject)
  private
    type
      TName = record
        Qualified, Prefix, Local, URI: string;
      end;
      TBinding = record
        Prefix, URI: string;
      end;
      TElement = record
        Name: TName;
        SavedBindings: Integer;
      end;
      TEntity = record
        Text: string;
        External: Boolean;
      end;
      TReplacement = record
        Text: string;
        Index, ElementDepth, SourceLine, SourceColumn: Integer;
      end;
  private
    FOptions: TXMLParseOptions;
    FSource: string;
    FSourceIndex: Integer;
    FStream: TStream;
    FBytes: TBytes;
    FFromByte, FToByte: Integer;
    FCodePage: Integer;
    FLook: TArray<Integer>;
    FLookStart, FLookCount: Integer;
    FRawPending: Integer;
    FInputLength, FExpanded: Int64;
    FInputEnded, FReadingReference: Boolean;
    FLine, FColumn, FDecodedLine, FDecodedColumn: Integer;
    FTokenLine, FTokenColumn, FTokenDepth: Integer;
    FToken: TXmlReadNodeType;
    FName: TName;
    FValue, FVersion, FEncoding, FStandalone: string;
    FEmpty, FStarted, FRootSeen, FDone, FPopElement: Boolean;
    FHasDeclaration: Boolean;
    FHasDoctype: Boolean;
    FAttributes: TArray<TXmlAttribute>;
    FElements: TArray<TElement>;
    FBindings: TArray<TBinding>;
    FEntities: TDictionary<string, TEntity>;
    FReplacements: TArray<TReplacement>;
    FExpansionCount: Integer;
    procedure Init(const Options: TXMLParseOptions);
    procedure InitStream(Stream: TStream; const Options: TXMLParseOptions);
    procedure Fail(const Reason: string);
    procedure FailAt(const Reason: string; Line, Column: Integer);
    procedure FailEncoding(const Reason: string);
    procedure SourcePosition(out Line, Column: Integer);
    procedure FillBytes(Count: Integer);
    function ReadByte: Integer;
    function ReadUtf16Unit: Integer;
    procedure DetectEncoding;
    function ReadRaw: Integer;
    function ReadChar: Integer;
    procedure FillLook(Count: Integer);
    function Peek(Offset: Integer = 0): Integer;
    function Take: Integer;
    procedure Charge(Units: Integer);
    procedure FinishReplacement;
    function Match(const S: string): Boolean;
    function Accept(const S: string): Boolean;
    procedure Expect(const S: string);
    function Space: Boolean;
    procedure RequireSpace;
    function ReadName(Qualified: Boolean): string;
    function ReadLiteral: string;
    function ReadReference: Integer;
    function ReadCharacterReference: Integer;
    function ReadAttributeValue: string;
    function ReadDelimited(const Delimiter: string; IsComment: Boolean = False): string;
    procedure ReadDeclaration;
    procedure ReadExternalId;
    procedure ReadEntity;
    procedure SkipDtdDeclaration;
    procedure ReadDoctype;
    function Resolve(const Prefix: string; UseDefault: Boolean): string;
    procedure Bind(const Prefix, URI: string);
    procedure StartElement;
    procedure EndElement;
    procedure PopElement;
    procedure ReadText;
    procedure ReadPI;
    function GetName: string;
    function GetLocalName: string;
    function GetPrefix: string;
    function GetNamespaceURI: string;
    function GetAttributeCount: Integer;
  public
    constructor Create(const S: string); overload;
    constructor Create(const S: string; const Options: TXMLParseOptions); overload;
    constructor Create(Stream: TStream); overload;
    constructor Create(Stream: TStream; const Options: TXMLParseOptions); overload;
    destructor Destroy; override;
    function Read: Boolean;
    function GetAttribute(const Name: string): string; overload;
    function GetAttribute(Index: Integer): TXmlAttribute; overload;
    property NodeType: TXmlReadNodeType read FToken;
    property Name: string read GetName;
    property LocalName: string read GetLocalName;
    property Prefix: string read GetPrefix;
    property NamespaceURI: string read GetNamespaceURI;
    property Value: string read FValue;
    property Depth: Integer read FTokenDepth;
    property AttributeCount: Integer read GetAttributeCount;
    property IsEmptyElement: Boolean read FEmpty;
    property Line: Integer read FTokenLine;
    property Column: Integer read FTokenColumn;
    property HasDeclaration: Boolean read FHasDeclaration;
    property Version: string read FVersion;
    property Encoding: string read FEncoding;
    property StandAlone: string read FStandalone;
  end;
