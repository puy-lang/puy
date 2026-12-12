type
  DOMString = string;

  EXMLDocError = class(Exception)
  private
    FLine, FColumn: Integer;
  public
    constructor Create(const Msg: string; ALine: Integer = 1; AColumn: Integer = 1);
    property Line: Integer read FLine;
    property Column: Integer read FColumn;
  end;

  TNodeType = (
    ntReserved,
    ntElement,
    ntAttribute,
    ntText,
    ntCData,
    ntEntityRef,
    ntEntity,
    ntProcessingInstr,
    ntComment,
    ntDocument,
    ntDocType,
    ntDocFragment,
    ntNotation
  );
  TXMLDocOption = (doNodeAutoIndent);
  TXMLDocOptions = set of TXMLDocOption;

  IXMLNode = interface;
  IXMLNodeList = interface;

  IXMLDocument = interface
    function GetDocumentElement: IXMLNode;
    procedure SetDocumentElement(const Value: IXMLNode);
    function GetEncoding: DOMString;
    procedure SetEncoding(const Value: DOMString);
    function GetVersion: DOMString;
    procedure SetVersion(const Value: DOMString);
    function GetStandAlone: DOMString;
    procedure SetStandAlone(const Value: DOMString);
    function GetChildNodes: IXMLNodeList;
    function GetOptions: TXMLDocOptions;
    procedure SetOptions(Value: TXMLDocOptions);
    function AddChild(const TagName: DOMString): IXMLNode; overload;
    function AddChild(const TagName, NamespaceURI: DOMString): IXMLNode; overload;
    function CreateElement(const TagName, NamespaceURI: DOMString): IXMLNode;
    function CreateNode(
      const NameOrData: DOMString;
      NodeType: TNodeType = TNodeType.ntElement;
      const AddlData: DOMString = ''
    ): IXMLNode;
    procedure LoadFromFile(const FileName: DOMString);
    procedure LoadFromXML(const XML: DOMString);
    procedure LoadFromStream(const Stream: TStream);
    procedure SaveToFile(const FileName: DOMString = '');
    procedure SaveToXML(var XML: DOMString);
    procedure SaveToStream(const Stream: TStream);
    property DocumentElement: IXMLNode read GetDocumentElement write SetDocumentElement;
    property Encoding: DOMString read GetEncoding write SetEncoding;
    property Version: DOMString read GetVersion write SetVersion;
    property StandAlone: DOMString read GetStandAlone write SetStandAlone;
    property ChildNodes: IXMLNodeList read GetChildNodes;
    property Options: TXMLDocOptions read GetOptions write SetOptions;
  end;

  IXMLNode = interface
    function GetNodeName: DOMString;
    function GetLocalName: DOMString;
    function GetPrefix: DOMString;
    function GetNamespaceURI: DOMString;
    function GetNodeType: TNodeType;
    function GetNodeValue: TValue;
    procedure SetNodeValue(const Value: TValue);
    function GetText: DOMString;
    procedure SetText(const Value: DOMString);
    function GetIsTextElement: Boolean;
    function HasChildNodes: Boolean;
    function GetChildNodes: IXMLNodeList;
    function GetAttributeNodes: IXMLNodeList;
    function GetAttribute(const AttrName: DOMString): TValue;
    procedure SetAttribute(const AttrName: DOMString; const Value: TValue);
    function HasAttribute(const AttrName: DOMString): Boolean; overload;
    function HasAttribute(const AttrName, NamespaceURI: DOMString): Boolean; overload;
    procedure SetAttributeNS(const AttrName, NamespaceURI: DOMString; const Value: TValue);
    function AddChild(const TagName: DOMString; Index: Integer = -1): IXMLNode; overload;
    function AddChild(
      const TagName, NamespaceURI: DOMString;
      GenPrefix: Boolean = False;
      Index: Integer = -1
    ): IXMLNode; overload;
    function GetParentNode: IXMLNode;
    function GetOwnerDocument: IXMLDocument;
    function GetXML: DOMString;
    property NodeName: DOMString read GetNodeName;
    property LocalName: DOMString read GetLocalName;
    property Prefix: DOMString read GetPrefix;
    property NamespaceURI: DOMString read GetNamespaceURI;
    property NodeType: TNodeType read GetNodeType;
    property NodeValue: TValue read GetNodeValue write SetNodeValue;
    property Text: DOMString read GetText write SetText;
    property IsTextElement: Boolean read GetIsTextElement;
    property ChildNodes: IXMLNodeList read GetChildNodes;
    property AttributeNodes: IXMLNodeList read GetAttributeNodes;
    property Attributes[const AttrName: DOMString]: TValue read GetAttribute write SetAttribute;
    property ParentNode: IXMLNode read GetParentNode;
    property OwnerDocument: IXMLDocument read GetOwnerDocument;
    property XML: DOMString read GetXML;
  end;

  IXMLNodeList = interface
    function GetCount: Integer;
    function GetNode(Index: Integer): IXMLNode;
    function GetNamedNode(const Name: DOMString): IXMLNode;
    function First: IXMLNode;
    function Last: IXMLNode;
    function FindNode(const NodeName: DOMString): IXMLNode; overload;
    function FindNode(const LocalName, NamespaceURI: DOMString): IXMLNode; overload;
    function IndexOf(const Node: IXMLNode): Integer; overload;
    function IndexOf(const NodeName: DOMString): Integer; overload;
    function IndexOf(const LocalName, NamespaceURI: DOMString): Integer; overload;
    function Add(const Node: IXMLNode): Integer;
    procedure Insert(Index: Integer; const Node: IXMLNode);
    procedure Delete(Index: Integer); overload;
    procedure Delete(const Name: DOMString); overload;
    procedure Delete(const LocalName, NamespaceURI: DOMString); overload;
    function Remove(const Node: IXMLNode): Integer;
    procedure Clear;
    property Count: Integer read GetCount;
    property Nodes[Index: Integer]: IXMLNode read GetNode; default;
    property Nodes[const Name: DOMString]: IXMLNode read GetNamedNode; default;
  end;
