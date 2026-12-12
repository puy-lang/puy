class function TXmlDomWriter.SplitName(const Name: DOMString; Required: Boolean): TDomName;
begin
  Result := Default(TDomName);
  Result.Valid := QualifiedNameParts(Name, Result.Prefix, Result.Local, Required);
end;

class function TXmlDomWriter.BuiltInNamespace(const Prefix: DOMString): DOMString;
begin
  Result := PredefinedNamespace(Prefix);
end;

procedure WriteXmlNode(Writer: TXmlWriter; const Root: IXMLNode);
begin
  var Stack: TArray<TXmlWriteFrame>;
  SetLength(Stack, 16);
  var Count := 1;
  Stack[0].Node := Root;
  Stack[0].NextChild := -1;
  while Count > 0 do
  begin
    var Top := Count - 1;
    var Node := Stack[Top].Node;
    if Stack[Top].NextChild < 0 then
    begin
      case Node.NodeType of
        TNodeType.ntElement:
        begin
          Writer.WriteStartElement(Node.NodeName, Node.NamespaceURI);
          var Attrs := Node.AttributeNodes;
          for var I := 0 to Attrs.Count - 1 do
          begin
            var Attr := Attrs[I];
            Writer.WriteAttribute(Attr.NodeName, Attr.NamespaceURI, Attr.Text);
          end;
          Stack[Top].NextChild := 0;
          Continue;
        end;
        TNodeType.ntAttribute: Writer.WriteAttribute(Node.NodeName, Node.Text);
        TNodeType.ntText: Writer.WriteText(Node.Text);
        TNodeType.ntCData: Writer.WriteCData(Node.Text);
        TNodeType.ntComment: Writer.WriteComment(Node.Text);
        TNodeType.ntProcessingInstr: Writer.WriteProcessingInstruction(Node.NodeName, Node.Text);
      else
        raise EXMLDocError.Create('unsupported XML node kind');
      end;
    end
    else
    begin
      var Children := Node.ChildNodes;
      var I := Stack[Top].NextChild;
      if I < Children.Count then
      begin
        Inc(Stack[Top].NextChild);
        if Count = Length(Stack) then
          SetLength(Stack, Count * 2);
        Stack[Count].Node := Children[I];
        Stack[Count].NextChild := -1;
        Inc(Count);
        Continue;
      end;
      Writer.WriteEndElement;
    end;
    Stack[Top].Node := nil;
    Dec(Count);
  end;
end;

constructor TXMLNode.Create(
  const Doc: IXMLDocument;
  Kind: TNodeType;
  const Name, URI: DOMString;
  const Value: TValue
);
begin
  FLinks.Owner := Doc;
  FKind := Kind;
  FName := Name;
  FURI := URI;
  FValue := XmlStoredValue(Value);
  if (Kind = TNodeType.ntElement) or (Kind = TNodeType.ntAttribute) then
  begin
    var Parts := TXmlDomWriter.SplitName(Name);
    FPrefix := Parts.Prefix;
    FLocal := Parts.Local;
  end
  else
    FLocal := Name;
end;

function TXMLNode.GetNodeName: DOMString;
begin
  Result := FName;
end;

function TXMLNode.GetLocalName: DOMString;
begin
  Result := FLocal;
end;

function TXMLNode.GetPrefix: DOMString;
begin
  Result := FPrefix;
end;

function TXMLNode.GetNamespaceURI: DOMString;
begin
  Result := FURI;
end;

function TXMLNode.GetNodeType: TNodeType;
begin
  Result := FKind;
end;

function TXMLNode.GetNodeValue: TValue;
begin
  if FKind <> TNodeType.ntElement then
    Exit(FValue);
  if (FChildren = nil) or (FChildren.Count = 0) or not GetIsTextElement then
    Exit(TValue.Empty);
  if FChildren.Count = 1 then
  begin
    var Child := FChildren[0];
    if (Child.NodeType = TNodeType.ntText) or (Child.NodeType = TNodeType.ntCData) then
      Exit(Child.NodeValue);
  end;
  Result := TValue.From<string>(GetText);
end;

procedure TXMLNode.SetNodeValue(const Value: TValue);
begin
  if FKind <> TNodeType.ntElement then
  begin
    FValue := XmlStoredValue(Value);
    Exit;
  end;
  var Children := GetChildNodes;
  for var I := 0 to Children.Count - 1 do
    if Children[I].NodeType = TNodeType.ntElement then
      raise EXMLDocError.Create('cannot set the value of an XML element with element children');
  var Text: IXMLNode := TXMLNode.Create(FLinks.Owner, TNodeType.ntText, '#text', '', Value);
  Children.Clear;
  Children.Add(Text);
end;

function TXMLNode.GetText: DOMString;
begin
  if FKind <> TNodeType.ntElement then
    Exit(TXmlConvert.ToXmlString(FValue));
  Result := '';
  if FChildren = nil then
    Exit;
  for var I := 0 to FChildren.Count - 1 do
  begin
    var Child := FChildren[I];
    if (Child.NodeType = TNodeType.ntText) or (Child.NodeType = TNodeType.ntCData) then
      Result := Result + TXmlConvert.ToXmlString(Child.NodeValue);
  end;
end;

procedure TXMLNode.SetText(const Value: DOMString);
begin
  SetNodeValue(TValue.From<string>(Value));
end;

function TXMLNode.GetIsTextElement: Boolean;
begin
  if (FKind <> TNodeType.ntElement) or (FChildren = nil) or (FChildren.Count = 0) then
    Exit(False);
  for var I := 0 to FChildren.Count - 1 do
  begin
    var Kind := FChildren[I].NodeType;
    if (Kind <> TNodeType.ntText) and (Kind <> TNodeType.ntCData) then
      Exit(False);
  end;
  Result := True;
end;

function TXMLNode.HasChildNodes: Boolean;
begin
  Result := (FChildren <> nil) and (FChildren.Count > 0);
end;

function TXMLNode.GetChildNodes: IXMLNodeList;
begin
  if FChildren = nil then
    FChildren := TXMLNodeList.Create(FLinks.Owner, Self, False);
  Result := FChildren;
end;

function TXMLNode.GetAttributeNodes: IXMLNodeList;
begin
  if FAttributes = nil then
    FAttributes := TXMLNodeList.Create(FLinks.Owner, Self, True);
  Result := FAttributes;
end;

function TXMLNode.GetAttribute(const AttrName: DOMString): TValue;
begin
  if FAttributes <> nil then
  begin
    var Attr := FAttributes.FindNode(AttrName);
    if Attr <> nil then
      Exit(Attr.NodeValue);
  end;
  Result := TValue.Empty;
end;

function TXMLNode.HasAttribute(const AttrName: DOMString): Boolean;
begin
  Result := (FAttributes <> nil) and (FAttributes.IndexOf(AttrName) >= 0);
end;

function TXMLNode.HasAttribute(const AttrName, NamespaceURI: DOMString): Boolean;
begin
  var Parts := TXmlDomWriter.SplitName(AttrName, False);
  Result := Parts.Valid and (FAttributes <> nil) and
      (FAttributes.IndexOf(Parts.Local, NamespaceURI) >= 0);
end;

function TXMLNode.FindNamespace(const Prefix: DOMString): DOMString;
begin
  Result := TXmlDomWriter.BuiltInNamespace(Prefix);
  if Result <> '' then
    Exit;
  var Decl := 'xmlns';
  if Prefix <> '' then
    Decl := Decl + ':' + Prefix;
  var Current := Self;
  while Current <> nil do
  begin
    if Current.HasAttribute(Decl) then
      Exit(TXmlConvert.ToXmlString(Current.GetAttribute(Decl)));
    if (Current.FKind = TNodeType.ntElement) and (Current.FPrefix = Prefix) then
      Exit(Current.FURI);
    if (Prefix <> '') and (Current.FAttributes <> nil) then
      for var I := 0 to Current.FAttributes.Count - 1 do
      begin
        var Attr := Current.FAttributes[I];
        if Attr.Prefix = Prefix then
          Exit(Attr.NamespaceURI);
      end;
    Current := Current.FLinks.Parent as TXMLNode;
  end;
  Result := '';
end;

function TXMLNode.SelectPrefix(const NamespaceURI: DOMString): DOMString;
begin
  if NamespaceURI = TXmlDomWriter.BuiltInNamespace('xml') then
    Exit('xml');
  if NamespaceURI = TXmlDomWriter.BuiltInNamespace('xmlns') then
    Exit('xmlns');
  var Current := Self;
  while Current <> nil do
  begin
    var Candidate := Current.FPrefix;
    if (Candidate <> '') and (FindNamespace(Candidate) = NamespaceURI) then
      Exit(Candidate);
    if Current.FAttributes <> nil then
      for var I := 0 to Current.FAttributes.Count - 1 do
      begin
        var Attr := Current.FAttributes[I];
        Candidate := Attr.Prefix;
        if Candidate = 'xmlns' then
          Candidate := Attr.LocalName;
        if (Candidate <> '') and (FindNamespace(Candidate) = NamespaceURI) then
          Exit(Candidate);
      end;
    Current := Current.FLinks.Parent as TXMLNode;
  end;
  var Number := 1;
  Result := 'ns1';
  while FindNamespace(Result) <> '' do
  begin
    Inc(Number);
    Result := 'ns' + IntToStr(Number);
  end;
end;

function TXMLNode.AttributeNamespace(const AttrName: DOMString): DOMString;
begin
  if AttrName = 'xmlns' then
    Exit(TXmlDomWriter.BuiltInNamespace('xmlns'));
  var Prefix := TXmlDomWriter.SplitName(AttrName).Prefix;
  if Prefix = '' then
    Exit('');
  Result := FindNamespace(Prefix);
  if Result = '' then
    raise EXMLDocError.Create('undeclared XML namespace prefix "' + Prefix + '"');
end;

procedure TXMLNode.SetAttribute(const AttrName: DOMString; const Value: TValue);
begin
  if FAttributes <> nil then
  begin
    var Existing := FAttributes.FindNode(AttrName);
    if Existing <> nil then
    begin
      Existing.NodeValue := Value;
      Exit;
    end;
  end;
  SetAttributeNS(AttrName, AttributeNamespace(AttrName), Value);
end;

procedure TXMLNode.SetAttributeNS(const AttrName, NamespaceURI: DOMString; const Value: TValue);
begin
  if FKind <> TNodeType.ntElement then
    raise EXMLDocError.Create('only an XML element can have attributes');
  var Parts := TXmlDomWriter.SplitName(AttrName);
  var List := GetAttributeNodes;
  var Existing := List.FindNode(Parts.Local, NamespaceURI);
  if Existing <> nil then
  begin
    Existing.NodeValue := Value;
    Exit;
  end;
  var Name := AttrName;
  if (Parts.Prefix = '') and (NamespaceURI <> '') and
      not ((Name = 'xmlns') and (NamespaceURI = TXmlDomWriter.BuiltInNamespace('xmlns'))) then
    Name := SelectPrefix(NamespaceURI) + ':' + Name;
  List.Add(TXMLNode.Create(FLinks.Owner, TNodeType.ntAttribute, Name, NamespaceURI, Value));
end;

function TXMLNode.AddChild(const TagName: DOMString; Index: Integer): IXMLNode;
begin
  var Prefix := TXmlDomWriter.SplitName(TagName).Prefix;
  var URI := FindNamespace(Prefix);
  if (Prefix <> '') and (URI = '') then
    raise EXMLDocError.Create('undeclared XML namespace prefix "' + Prefix + '"');
  Result := AddChild(TagName, URI, False, Index);
end;

function TXMLNode.AddChild(
  const TagName, NamespaceURI: DOMString;
  GenPrefix: Boolean;
  Index: Integer
): IXMLNode;
begin
  var Name := TagName;
  if GenPrefix and (NamespaceURI <> '') and (TXmlDomWriter.SplitName(Name).Prefix = '') then
    Name := SelectPrefix(NamespaceURI) + ':' + Name;
  Result := TXMLNode.Create(FLinks.Owner, TNodeType.ntElement, Name, NamespaceURI, TValue.Empty);
  var List := GetChildNodes;
  if Index = -1 then
    List.Add(Result)
  else
    List.Insert(Index, Result);
end;

function TXMLNode.GetParentNode: IXMLNode;
begin
  Result := FLinks.Parent;
end;

function TXMLNode.GetOwnerDocument: IXMLDocument;
begin
  Result := FLinks.Owner;
end;

function TXMLNode.GetXML: DOMString;
begin
  var Writer := TXmlWriter.Create(False, True);
  WriteXmlNode(Writer, Self);
  Result := Writer.Finish;
end;
