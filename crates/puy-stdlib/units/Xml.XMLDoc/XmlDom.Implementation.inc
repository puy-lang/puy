type
  TXMLNodeList = class;

  TXMLNode = class(TRefObject, IXMLNode)
  private
    FName, FLocal, FPrefix, FURI: DOMString;
    FKind: TNodeType;
    FValue: TValue;
    FChildren, FAttributes: IXMLNodeList;
    FLinks: TXmlOwnerLinks;
    FAttachment: TXmlListLink;
    function FindNamespace(const Prefix: DOMString): DOMString;
    function SelectPrefix(const NamespaceURI: DOMString): DOMString;
    function AttributeNamespace(const AttrName: DOMString): DOMString;
  public
    constructor Create(
      const Doc: IXMLDocument;
      Kind: TNodeType;
      const Name, URI: DOMString;
      const Value: TValue
    );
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
  end;

  TXMLNodeList = class(TRefObject, IXMLNodeList)
  private
    FItems: TArray<IXMLNode>;
    FCount: Integer;
    FIsAttributeList, FIsDocument: Boolean;
    FLinks: TXmlOwnerLinks;
    procedure CheckIndex(Index: Integer);
    procedure CheckInsertion(const Node: IXMLNode);
  public
    constructor Create(const Owner: IXMLDocument; const Parent: IXMLNode; IsAttribute: Boolean);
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
  end;

  TDomName = record
    Prefix, Local: DOMString;
    Valid: Boolean;
  end;

  TXmlDomWriter = class(TXmlWriter)
  public
    class function SplitName(const Name: DOMString; Required: Boolean = True): TDomName; static;
    class function BuiltInNamespace(const Prefix: DOMString): DOMString; static;
  end;

  TXmlWriteFrame = record
    Node: IXMLNode;
    NextChild: Integer;
  end;

function XmlStoredValue(const Value: TValue): TValue;
begin
  if Value.TypeInfo = nil then
    Exit(TValue.From<string>(''));
  Result := Value;
end;
