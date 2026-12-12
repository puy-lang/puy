function RootOf(const Nodes: IXMLNodeList): IXMLNode;
begin
  for var I := 0 to Nodes.Count - 1 do
    if Nodes[I].NodeType = TNodeType.ntElement then
      Exit(Nodes[I]);
  Result := nil;
end;

constructor TXMLNodeList.Create(
  const Owner: IXMLDocument;
  const Parent: IXMLNode;
  IsAttribute: Boolean
);
begin
  FLinks.Owner := Owner;
  FLinks.Parent := Parent;
  FIsAttributeList := IsAttribute;
  FIsDocument := Parent = nil;
end;

function TXMLNodeList.GetCount: Integer;
begin
  Result := FCount;
end;

procedure TXMLNodeList.CheckIndex(Index: Integer);
begin
  if (Index < 0) or (Index >= FCount) then
    raise ERangeError.Create('XML node index out of range');
end;

function TXMLNodeList.GetNode(Index: Integer): IXMLNode;
begin
  CheckIndex(Index);
  Result := FItems[Index];
end;

function TXMLNodeList.GetNamedNode(const Name: DOMString): IXMLNode;
begin
  Result := FindNode(Name);
  if Result = nil then
    raise EXMLDocError.Create('XML node "' + Name + '" was not found');
end;

function TXMLNodeList.First: IXMLNode;
begin
  if FCount = 0 then
    Exit(nil);
  Result := FItems[0];
end;

function TXMLNodeList.Last: IXMLNode;
begin
  if FCount = 0 then
    Exit(nil);
  Result := FItems[FCount - 1];
end;

function TXMLNodeList.IndexOf(const Node: IXMLNode): Integer;
begin
  for var I := 0 to FCount - 1 do
    if FItems[I] = Node then
      Exit(I);
  Result := -1;
end;

function TXMLNodeList.IndexOf(const NodeName: DOMString): Integer;
begin
  for var I := 0 to FCount - 1 do
    if FItems[I].NodeName = NodeName then
      Exit(I);
  Result := -1;
end;

function TXMLNodeList.IndexOf(const LocalName, NamespaceURI: DOMString): Integer;
begin
  for var I := 0 to FCount - 1 do
    if (FItems[I].LocalName = LocalName) and (FItems[I].NamespaceURI = NamespaceURI) then
      Exit(I);
  Result := -1;
end;

function TXMLNodeList.FindNode(const NodeName: DOMString): IXMLNode;
begin
  var Index := IndexOf(NodeName);
  if Index < 0 then
    Exit(nil);
  Result := FItems[Index];
end;

function TXMLNodeList.FindNode(const LocalName, NamespaceURI: DOMString): IXMLNode;
begin
  var Index := IndexOf(LocalName, NamespaceURI);
  if Index < 0 then
    Exit(nil);
  Result := FItems[Index];
end;

procedure TXMLNodeList.CheckInsertion(const Node: IXMLNode);
begin
  if not (Node is TXMLNode) then
    raise EXMLDocError.Create('expected an XML node created by this document');
  if Node.OwnerDocument <> FLinks.Owner then
    raise EXMLDocError.Create('XML node belongs to another document');
  var Kind := Node.NodeType;
  var Parent := FLinks.Parent;
  if FIsAttributeList then
  begin
    if (Parent = nil) or (Parent.NodeType <> TNodeType.ntElement) or
        (Kind <> TNodeType.ntAttribute) then
      raise EXMLDocError.Create('only an XML element can have attributes');
    var Same := FindNode(Node.LocalName, Node.NamespaceURI);
    if (Same <> nil) and (Same <> Node) then
      raise EXMLDocError.Create('duplicate XML attribute "' + Node.NodeName + '"');
    Same := FindNode(Node.NodeName);
    if (Same <> nil) and (Same <> Node) then
      raise EXMLDocError.Create('duplicate XML attribute "' + Node.NodeName + '"');
  end
  else if FIsDocument then
  begin
    if Kind = TNodeType.ntElement then
    begin
      var Root := RootOf(Self);
      if (Root <> nil) and (Root <> Node) then
        raise EXMLDocError.Create('multiple XML document elements');
    end
    else if (Kind <> TNodeType.ntComment) and (Kind <> TNodeType.ntProcessingInstr) then
      raise EXMLDocError.Create('invalid node at the XML document level');
  end
  else if (Parent = nil) or (Parent.NodeType <> TNodeType.ntElement) or
      (Kind = TNodeType.ntAttribute) then
    raise EXMLDocError.Create('only an XML element can have child nodes');
  while Parent <> nil do
  begin
    if Parent = Node then
      raise EXMLDocError.Create('an XML node cannot contain itself');
    Parent := Parent.ParentNode;
  end;
end;

procedure TXMLNodeList.Insert(Index: Integer; const Node: IXMLNode);
begin
  if (Index < 0) or (Index > FCount) then
    raise ERangeError.Create('XML node index out of range');
  CheckInsertion(Node);
  var Child := Node as TXMLNode;
  var Old := Child.FAttachment.List as TXMLNodeList;
  if FCount = Length(FItems) then
    SetLength(FItems, FCount * 2 + 8);
  if Old <> nil then
  begin
    var OldIndex := Old.IndexOf(Node);
    if (Old = Self) and (OldIndex < Index) then
      Dec(Index);
    Old.Delete(OldIndex);
  end;
  for var I := FCount downto Index + 1 do
    FItems[I] := FItems[I - 1];
  FItems[Index] := Node;
  Inc(FCount);
  Child.FLinks.Parent := FLinks.Parent;
  Child.FAttachment.List := Self;
end;

function TXMLNodeList.Add(const Node: IXMLNode): Integer;
begin
  Insert(FCount, Node);
  Result := FCount - 1;
end;

procedure TXMLNodeList.Delete(Index: Integer);
begin
  CheckIndex(Index);
  var Child := FItems[Index] as TXMLNode;
  Child.FLinks.Parent := nil;
  Child.FAttachment.List := nil;
  Dec(FCount);
  for var I := Index to FCount - 1 do
    FItems[I] := FItems[I + 1];
  FItems[FCount] := nil;
end;

procedure TXMLNodeList.Delete(const Name: DOMString);
begin
  var Index := IndexOf(Name);
  if Index >= 0 then
    Delete(Index);
end;

procedure TXMLNodeList.Delete(const LocalName, NamespaceURI: DOMString);
begin
  var Index := IndexOf(LocalName, NamespaceURI);
  if Index >= 0 then
    Delete(Index);
end;

function TXMLNodeList.Remove(const Node: IXMLNode): Integer;
begin
  Result := IndexOf(Node);
  if Result >= 0 then
    Delete(Result);
end;

procedure TXMLNodeList.Clear;
begin
  while FCount > 0 do
    Delete(FCount - 1);
end;
