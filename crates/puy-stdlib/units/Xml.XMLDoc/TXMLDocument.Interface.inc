type
  TXMLDocument = class(TRefObject, IXMLDocument)
  private
    FChildren: IXMLNodeList;
    FEncoding, FVersion, FStandalone, FFileName: DOMString;
    FOptions: TXMLDocOptions;
    procedure Load(Input: TXmlReader);
    function CreateWriter: TXmlWriter;
  public
    constructor Create;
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
