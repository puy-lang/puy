type
  TXmlWriter = class(TRefObject)
  private
    type
      TAttribute = record
        Name, URI, Value: string;
        HasURI: Boolean;
      end;
      TFrame = record
        Name, URI: string;
        HasURI, Open, HasMarkup: Boolean;
        Group, SavedBindings: Integer;
        Attributes: TArray<TAttribute>;
      end;
      TBinding = record
        Prefix, URI: string;
      end;
      TChunk = record
        Text: string;
        Group, Depth: Integer;
      end;
  private
    FIndent, FFragment, FHasRoot, FDeclared: Boolean;
    FFrames: TArray<TFrame>;
    FBindings: TArray<TBinding>;
    FChunks: TArray<TChunk>;
    FChunkCount: Integer;
    FGroups: TArray<Boolean>;
    FGroupCount: Integer;
    procedure AddChunk(const S: string; Group: Integer = -1; Depth: Integer = 0);
    procedure BeforeMarkup;
    procedure BeforeText;
    procedure Start(const Name, NamespaceURI: string; HasURI: Boolean);
    procedure Attribute(const Name, NamespaceURI, Value: string; HasURI: Boolean);
    procedure Bind(const Prefix, URI: string);
    function Lookup(const Prefix: string): string;
    procedure RequireBinding(
      const Prefix, URI: string;
      First: Integer;
      var List: TArray<TAttribute>
    );
    procedure FlushStart(Empty: Boolean);
    procedure WriteOutput(Stream: TStream);
  protected
    class function QualifiedNameParts(
      const Name: string;
      out Prefix, Local: string;
      Required: Boolean
    ): Boolean; static;
    class function PredefinedNamespace(const Prefix: string): string; static;
  public
    constructor Create(Indent: Boolean = False; Fragment: Boolean = False);
    procedure WriteDeclaration(const Version: string = '1.0'; const StandAlone: string = '');
    procedure WriteStartElement(const Name: string); overload;
    procedure WriteStartElement(const Name, NamespaceURI: string); overload;
    procedure WriteEndElement;
    procedure WriteAttribute(const Name, Value: string); overload;
    procedure WriteAttribute(const Name, NamespaceURI, Value: string); overload;
    procedure WriteText(const Value: string);
    procedure WriteCData(const Value: string);
    procedure WriteComment(const Value: string);
    procedure WriteProcessingInstruction(const Target, Value: string);
    function Finish: string;
    procedure SaveToStream(Stream: TStream);
  end;
