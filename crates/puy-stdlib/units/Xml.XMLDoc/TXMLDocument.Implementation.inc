constructor TXMLDocument.Create;
begin
  FChildren := TXMLNodeList.Create(Self, nil, False);
end;

function TXMLDocument.GetDocumentElement: IXMLNode;
begin
  Result := RootOf(FChildren);
end;

procedure TXMLDocument.SetDocumentElement(const Value: IXMLNode);
begin
  var Old := GetDocumentElement;
  if Value = Old then
    Exit;
  if (Value <> nil) and
      (not (Value is TXMLNode) or
      (Value.NodeType <> TNodeType.ntElement) or (Value.OwnerDocument <> Self)) then
    raise EXMLDocError.Create('document element must be an element of this XML document');
  var Index := FChildren.Remove(Old);
  if Value <> nil then
  begin
    if Index < 0 then
      FChildren.Add(Value)
    else
      FChildren.Insert(Index, Value);
  end;
end;

function TXMLDocument.GetEncoding: DOMString;
begin
  Result := FEncoding;
end;

procedure TXMLDocument.SetEncoding(const Value: DOMString);
begin
  FEncoding := Value;
end;

function TXMLDocument.GetVersion: DOMString;
begin
  Result := FVersion;
end;

procedure TXMLDocument.SetVersion(const Value: DOMString);
begin
  FVersion := Value;
end;

function TXMLDocument.GetStandAlone: DOMString;
begin
  Result := FStandalone;
end;

procedure TXMLDocument.SetStandAlone(const Value: DOMString);
begin
  FStandalone := Value;
end;

function TXMLDocument.GetChildNodes: IXMLNodeList;
begin
  Result := FChildren;
end;

function TXMLDocument.GetOptions: TXMLDocOptions;
begin
  Result := FOptions;
end;

procedure TXMLDocument.SetOptions(Value: TXMLDocOptions);
begin
  FOptions := Value;
end;

function TXMLDocument.AddChild(const TagName: DOMString): IXMLNode;
begin
  Result := AddChild(TagName, '');
end;

function TXMLDocument.AddChild(const TagName, NamespaceURI: DOMString): IXMLNode;
begin
  Result := CreateElement(TagName, NamespaceURI);
  FChildren.Add(Result);
end;

function TXMLDocument.CreateElement(const TagName, NamespaceURI: DOMString): IXMLNode;
begin
  Result := TXMLNode.Create(Self, TNodeType.ntElement, TagName, NamespaceURI, TValue.Empty);
end;

function TXMLDocument.CreateNode(
  const NameOrData: DOMString;
  NodeType: TNodeType;
  const AddlData: DOMString
): IXMLNode;
begin
  case NodeType of
    TNodeType.ntElement:
      Result := CreateElement(NameOrData, AddlData);
    TNodeType.ntAttribute:
      Result := TXMLNode.Create(Self, NodeType, NameOrData, '', TValue.From<string>(AddlData));
    TNodeType.ntText:
      Result := TXMLNode.Create(Self, NodeType, '#text', '', TValue.From<string>(NameOrData));
    TNodeType.ntCData:
      Result := TXMLNode.Create(
        Self,
        NodeType,
        '#cdata-section',
        '',
        TValue.From<string>(NameOrData)
      );
    TNodeType.ntComment:
      Result := TXMLNode.Create(Self, NodeType, '#comment', '', TValue.From<string>(NameOrData));
    TNodeType.ntProcessingInstr:
      Result := TXMLNode.Create(Self, NodeType, NameOrData, '', TValue.From<string>(AddlData));
  else
    raise EXMLDocError.Create('unsupported XML node kind');
  end;
end;

procedure TXMLDocument.Load(Input: TXmlReader);
begin
  var Children: IXMLNodeList := TXMLNodeList.Create(Self, nil, False);
  var Stack: TArray<IXMLNode>;
  SetLength(Stack, 16);
  var Count := 0;
  while Input.Read do
  begin
    if Input.NodeType = TXmlReadNodeType.EndElement then
    begin
      Dec(Count);
      var Element := Stack[Count];
      if not Element.HasChildNodes then
        Element.ChildNodes.Add(CreateNode('', TNodeType.ntText));
      Stack[Count] := nil;
      Continue;
    end;
    var Node: IXMLNode := nil;
    case Input.NodeType of
      TXmlReadNodeType.Element:
      begin
        Node := CreateElement(Input.Name, Input.NamespaceURI);
        for var I := 0 to Input.AttributeCount - 1 do
        begin
          var Attr := Input.GetAttribute(I);
          var Attribute: IXMLNode := TXMLNode.Create(
            Self,
            TNodeType.ntAttribute,
            Attr.Name,
            Attr.NamespaceURI,
            TValue.From<string>(Attr.Value)
          );
          Node.AttributeNodes.Add(Attribute);
        end;
      end;
      TXmlReadNodeType.Text: Node := CreateNode(Input.Value, TNodeType.ntText);
      TXmlReadNodeType.CData: Node := CreateNode(Input.Value, TNodeType.ntCData);
      TXmlReadNodeType.Comment: Node := CreateNode(Input.Value, TNodeType.ntComment);
      TXmlReadNodeType.ProcessingInstruction:
        Node := CreateNode(Input.Name, TNodeType.ntProcessingInstr, Input.Value);
    end;
    if Count = 0 then
      Children.Add(Node)
    else
      Stack[Count - 1].ChildNodes.Add(Node);
    if (Input.NodeType = TXmlReadNodeType.Element) and not Input.IsEmptyElement then
    begin
      if Count = Length(Stack) then
        SetLength(Stack, Count * 2);
      Stack[Count] := Node;
      Inc(Count);
    end;
  end;
  FChildren := Children;
  FEncoding := Input.Encoding;
  FVersion := '';
  if Input.HasDeclaration then
    FVersion := Input.Version;
  FStandalone := Input.StandAlone;
end;

procedure TXMLDocument.LoadFromFile(const FileName: DOMString);
begin
  LoadFromStream(TFileStream.Create(FileName, fmOpenRead));
  FFileName := FileName;
end;

procedure TXMLDocument.LoadFromXML(const XML: DOMString);
begin
  Load(TXmlReader.Create(XML));
  FFileName := '';
end;

procedure TXMLDocument.LoadFromStream(const Stream: TStream);
begin
  Load(TXmlReader.Create(Stream));
  FFileName := '';
end;

function TXMLDocument.CreateWriter: TXmlWriter;
begin
  if GetDocumentElement = nil then
    raise EXMLDocError.Create('XML document element is missing');
  var Writer := TXmlWriter.Create(TXMLDocOption.doNodeAutoIndent in FOptions);
  if (FEncoding <> '') or (FVersion <> '') or (FStandalone <> '') then
  begin
    var Version := FVersion;
    if Version = '' then
      Version := '1.0';
    Writer.WriteDeclaration(Version, FStandalone);
  end;
  for var I := 0 to FChildren.Count - 1 do
    WriteXmlNode(Writer, FChildren[I]);
  Result := Writer;
end;

procedure TXMLDocument.SaveToFile(const FileName: DOMString);
begin
  var Path := FileName;
  if Path = '' then
    Path := FFileName;
  if Path = '' then
    raise EXMLDocError.Create('XML file name is missing');
  var Writer := CreateWriter;
  Writer.SaveToStream(TFileStream.Create(Path, fmCreate));
end;

procedure TXMLDocument.SaveToXML(var XML: DOMString);
begin
  var Writer := CreateWriter;
  XML := Writer.Finish;
end;

procedure TXMLDocument.SaveToStream(const Stream: TStream);
begin
  var Writer := CreateWriter;
  Writer.SaveToStream(Stream);
end;

function LoadXMLDocument(const FileName: DOMString): IXMLDocument;
begin
  Result := NewXMLDocument;
  Result.LoadFromFile(FileName);
end;

function LoadXMLData(const XMLData: DOMString): IXMLDocument;
begin
  Result := NewXMLDocument;
  Result.LoadFromXML(XMLData);
end;

function NewXMLDocument: IXMLDocument;
begin
  Result := TXMLDocument.Create;
end;
