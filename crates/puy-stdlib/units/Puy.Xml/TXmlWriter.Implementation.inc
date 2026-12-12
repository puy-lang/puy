procedure CheckXmlCharacters(const S: string);
begin
  var I := 1;
  while I <= Length(S) do
    if not XmlCharacter(XmlTakeScalar(S, I)) then
      raise EXMLDocError.Create('invalid XML character');
end;

function EscapeXml(const S: string; Attribute: Boolean): string;
begin
  Result := '';
  var Start := 1;
  var I := 1;
  while I <= Length(S) do
  begin
    var Here := I;
    var C := XmlTakeScalar(S, I);
    if not XmlCharacter(C) then
      raise EXMLDocError.Create('invalid XML character');
    var Replacement := '';
    case C of
      38: Replacement := '&amp;';
      60: Replacement := '&lt;';
      62: Replacement := '&gt;';
      13: Replacement := '&#xD;';
      9: if Attribute then Replacement := '&#x9;';
      10: if Attribute then Replacement := '&#xA;';
      34: if Attribute then Replacement := '&quot;';
    end;
    if Replacement <> '' then
    begin
      Result := Result + Copy(S, Start, Here - Start) + Replacement;
      Start := I;
    end;
  end;
  Result := Result + Copy(S, Start, Length(S) - Start + 1);
end;

function CheckQName(const Name: string; Required: Boolean = True): TXmlNameParts;
begin
  Result := XmlQName(Name);
  if Required and not Result.Valid then
    raise EXMLDocError.Create('invalid XML qualified name "' + Name + '"');
end;

class function TXmlWriter.QualifiedNameParts(
  const Name: string;
  out Prefix, Local: string;
  Required: Boolean
): Boolean;
begin
  var Parts := CheckQName(Name, Required);
  Prefix := Parts.Prefix;
  Local := Parts.Local;
  Result := Parts.Valid;
end;

class function TXmlWriter.PredefinedNamespace(const Prefix: string): string;
begin
  case Prefix of
    'xml': Result := XmlNamespace;
    'xmlns': Result := XmlnsNamespace;
  else
    Result := '';
  end;
end;

constructor TXmlWriter.Create(Indent: Boolean; Fragment: Boolean);
begin
  FIndent := Indent;
  FFragment := Fragment;
end;

procedure TXmlWriter.AddChunk(const S: string; Group: Integer; Depth: Integer);
begin
  if FChunkCount = Length(FChunks) then
    SetLength(FChunks, FChunkCount * 2 + 16);
  FChunks[FChunkCount].Text := S;
  FChunks[FChunkCount].Group := Group;
  FChunks[FChunkCount].Depth := Depth;
  Inc(FChunkCount);
end;

procedure TXmlWriter.WriteDeclaration(const Version: string; const StandAlone: string);
begin
  if FDeclared or (FChunkCount > 0) or (Length(FFrames) > 0) or FFragment then
    raise EXMLDocError.Create('XML declaration must precede document content');
  if Version <> '1.0' then
    raise EXMLDocError.Create('unsupported XML version "' + Version + '"');
  if (StandAlone <> '') and (StandAlone <> 'yes') and (StandAlone <> 'no') then
    raise EXMLDocError.Create('invalid XML standalone declaration');
  var S := '<?xml version="' + Version + '" encoding="UTF-8"';
  if StandAlone <> '' then
    S := S + ' standalone="' + StandAlone + '"';
  AddChunk(S + '?>');
  FDeclared := True;
end;

procedure TXmlWriter.BeforeMarkup;
begin
  var Parent := High(FFrames);
  if Parent < 0 then
  begin
    if FIndent and (FChunkCount > 0) and not FFragment then
      AddChunk(#10);
    Exit;
  end;
  FlushStart(False);
  if FIndent then
    AddChunk('', FFrames[Parent].Group, Parent + 1);
  FFrames[Parent].HasMarkup := True;
end;

procedure TXmlWriter.BeforeText;
begin
  var Parent := High(FFrames);
  if Parent < 0 then
  begin
    if not FFragment then
      raise EXMLDocError.Create('XML text is outside the document element');
    Exit;
  end;
  FlushStart(False);
  if FIndent then
    FGroups[FFrames[Parent].Group] := False;
end;

procedure TXmlWriter.Start(const Name, NamespaceURI: string; HasURI: Boolean);
begin
  if CheckQName(Name).Prefix = 'xmlns' then
    raise EXMLDocError.Create('invalid XML namespace binding');
  var Count := Length(FFrames);
  if Count = 0 then
  begin
    if FHasRoot and not FFragment then
      raise EXMLDocError.Create('multiple XML document elements');
    FHasRoot := True;
  end;
  BeforeMarkup;
  SetLength(FFrames, Count + 1);
  FFrames[Count].Name := Name;
  FFrames[Count].URI := NamespaceURI;
  FFrames[Count].HasURI := HasURI;
  FFrames[Count].Open := True;
  FFrames[Count].SavedBindings := Length(FBindings);
  if FIndent then
  begin
    if FGroupCount = Length(FGroups) then
      SetLength(FGroups, FGroupCount * 2 + 16);
    FFrames[Count].Group := FGroupCount;
    FGroups[FGroupCount] := True;
    Inc(FGroupCount);
  end;
end;

procedure TXmlWriter.WriteStartElement(const Name: string);
begin
  Start(Name, '', False);
end;

procedure TXmlWriter.WriteStartElement(const Name, NamespaceURI: string);
begin
  Start(Name, NamespaceURI, True);
end;

procedure TXmlWriter.Attribute(const Name, NamespaceURI, Value: string; HasURI: Boolean);
begin
  var Top := High(FFrames);
  CheckQName(Name);
  if (Top < 0) and FFragment and (FChunkCount = 0) then
  begin
    AddChunk(Name + '="' + EscapeXml(Value, True) + '"');
    Exit;
  end;
  if (Top < 0) or not FFrames[Top].Open then
    raise EXMLDocError.Create('XML attributes must follow a start element');
  for var I := 0 to High(FFrames[Top].Attributes) do
    if FFrames[Top].Attributes[I].Name = Name then
      raise EXMLDocError.Create('duplicate XML attribute "' + Name + '"');
  var Count := Length(FFrames[Top].Attributes);
  SetLength(FFrames[Top].Attributes, Count + 1);
  FFrames[Top].Attributes[Count].Name := Name;
  FFrames[Top].Attributes[Count].URI := NamespaceURI;
  FFrames[Top].Attributes[Count].Value := Value;
  FFrames[Top].Attributes[Count].HasURI := HasURI;
end;

procedure TXmlWriter.WriteAttribute(const Name, Value: string);
begin
  Attribute(Name, '', Value, False);
end;

procedure TXmlWriter.WriteAttribute(const Name, NamespaceURI, Value: string);
begin
  Attribute(Name, NamespaceURI, Value, True);
end;

procedure TXmlWriter.Bind(const Prefix, URI: string);
begin
  if not XmlValidBinding(Prefix, URI) then
    raise EXMLDocError.Create('invalid XML namespace binding');
  var Count := Length(FBindings);
  SetLength(FBindings, Count + 1);
  FBindings[Count].Prefix := Prefix;
  FBindings[Count].URI := URI;
end;

function TXmlWriter.Lookup(const Prefix: string): string;
begin
  if Prefix = 'xml' then
    Exit(XmlNamespace);
  for var I := High(FBindings) downto 0 do
    if FBindings[I].Prefix = Prefix then
      Exit(FBindings[I].URI);
  Result := '';
end;

procedure TXmlWriter.RequireBinding(
  const Prefix, URI: string;
  First: Integer;
  var List: TArray<TAttribute>
);
begin
  if Lookup(Prefix) = URI then
    Exit;
  for var I := First to High(FBindings) do
    if FBindings[I].Prefix = Prefix then
      raise EXMLDocError.Create('conflicting XML namespace binding for "' + Prefix + '"');
  Bind(Prefix, URI);
  var Count := Length(List);
  SetLength(List, Count + 1);
  List[Count].Name := 'xmlns';
  if Prefix <> '' then
    List[Count].Name := 'xmlns:' + Prefix;
  List[Count].Value := URI;
end;

procedure TXmlWriter.FlushStart(Empty: Boolean);
begin
  var Top := High(FFrames);
  if not FFrames[Top].Open then
    Exit;
  var Frame := FFrames[Top];
  var Names: TArray<TXmlNameParts>;
  SetLength(Names, Length(Frame.Attributes));
  for var I := 0 to High(Frame.Attributes) do
  begin
    var Attr := Frame.Attributes[I];
    var Parts := XmlQName(Attr.Name);
    Names[I] := Parts;
    if Attr.Name = 'xmlns' then
      Bind('', Attr.Value)
    else if Parts.Prefix = 'xmlns' then
      Bind(Parts.Local, Attr.Value);
  end;
  var Prefix := XmlQName(Frame.Name).Prefix;
  var Added: TArray<TAttribute> := nil;
  if Frame.HasURI then
    RequireBinding(Prefix, Frame.URI, Frame.SavedBindings, Added);
  if (Prefix <> '') and (Lookup(Prefix) = '') then
    raise EXMLDocError.Create('undeclared XML namespace prefix "' + Prefix + '"');

  // Resolve all typed attributes before checking expanded-name uniqueness.
  for var I := 0 to High(Frame.Attributes) do
  begin
    var Attr := Frame.Attributes[I];
    Prefix := Names[I].Prefix;
    if Attr.HasURI and (Attr.Name <> 'xmlns') and (Prefix <> 'xmlns') then
    begin
      if (Prefix = '') and (Attr.URI <> '') then
        raise EXMLDocError.Create('a namespaced XML attribute requires a prefix');
      if Prefix <> '' then
        RequireBinding(Prefix, Attr.URI, Frame.SavedBindings, Added);
    end;
  end;
  var Expanded: TArray<string>;
  SetLength(Expanded, Length(Frame.Attributes));
  var S := '<' + Frame.Name;
  for var I := 0 to High(Frame.Attributes) do
  begin
    var Attr := Frame.Attributes[I];
    Prefix := Names[I].Prefix;
    var URI := '';
    if (Attr.Name = 'xmlns') or (Prefix = 'xmlns') then
      URI := XmlnsNamespace
    else if Prefix <> '' then
    begin
      URI := Lookup(Prefix);
      if URI = '' then
        raise EXMLDocError.Create('undeclared XML namespace prefix "' + Prefix + '"');
    end;
    Expanded[I] := URI + #0 + Names[I].Local;
    for var J := 0 to I - 1 do
      if Expanded[J] = Expanded[I] then
        raise EXMLDocError.Create('duplicate XML attribute "' + Attr.Name + '"');
    S := S + ' ' + Attr.Name + '="' + EscapeXml(Attr.Value, True) + '"';
  end;
  for var I := 0 to High(Added) do
    S := S + ' ' + Added[I].Name + '="' + EscapeXml(Added[I].Value, True) + '"';
  if Empty then
    AddChunk(S + '/>')
  else
    AddChunk(S + '>');
  FFrames[Top].Open := False;
  FFrames[Top].Attributes := nil;
end;

procedure TXmlWriter.WriteEndElement;
begin
  var Top := High(FFrames);
  if Top < 0 then
    raise EXMLDocError.Create('no XML element is open');
  var Frame := FFrames[Top];
  if Frame.Open then
    FlushStart(True)
  else
  begin
    if FIndent and Frame.HasMarkup then
      AddChunk('', Frame.Group, Top);
    AddChunk('</' + Frame.Name + '>');
  end;
  SetLength(FBindings, Frame.SavedBindings);
  SetLength(FFrames, Top);
end;

procedure TXmlWriter.WriteText(const Value: string);
begin
  var Escaped := EscapeXml(Value, False);
  BeforeText;
  AddChunk(Escaped);
end;

procedure TXmlWriter.WriteCData(const Value: string);
begin
  CheckXmlCharacters(Value);
  BeforeText;
  AddChunk(
    '<![CDATA[' + StringReplace(Value, ']]>', ']]]]><![CDATA[>', [TReplaceFlag.rfReplaceAll]) +
        ']]>'
  );
end;

procedure TXmlWriter.WriteComment(const Value: string);
begin
  CheckXmlCharacters(Value);
  if (Pos('--', Value) > 0) or ((Length(Value) > 0) and (Value[Length(Value)] = '-')) then
    raise EXMLDocError.Create('"--" is forbidden in XML comments');
  BeforeMarkup;
  AddChunk('<!--' + Value + '-->');
end;

procedure TXmlWriter.WriteProcessingInstruction(const Target, Value: string);
begin
  var I := 1;
  if not XmlNameStart(XmlTakeScalar(Target, I)) or (UpperCase(Target) = 'XML') then
    raise EXMLDocError.Create('invalid XML processing instruction target');
  while I <= Length(Target) do
    if not XmlNameChar(XmlTakeScalar(Target, I)) then
      raise EXMLDocError.Create('invalid XML processing instruction target');
  CheckXmlCharacters(Value);
  if Pos('?>', Value) > 0 then
    raise EXMLDocError.Create('"?>" is forbidden in XML processing instruction data');
  BeforeMarkup;
  if Value = '' then
    AddChunk('<?' + Target + '?>')
  else
    AddChunk('<?' + Target + ' ' + Value + '?>');
end;

procedure TXmlWriter.WriteOutput(Stream: TStream);
begin
  if Length(FFrames) <> 0 then
    raise EXMLDocError.Create('unclosed XML element "' + FFrames[High(FFrames)].Name + '"');
  if not FFragment and not FHasRoot then
    raise EXMLDocError.Create('XML document element is missing');
  var Writer := TStreamWriter.Create(Stream, TEncoding.Default);
  for var I := 0 to FChunkCount - 1 do
  begin
    var Chunk := FChunks[I];
    if Chunk.Group < 0 then
      Writer.Write(Chunk.Text)
    else if FGroups[Chunk.Group] then
      Writer.Write(#10 + StringOfChar(' ', Chunk.Depth * 2));
  end;
  Writer.Flush;
end;

procedure TXmlWriter.SaveToStream(Stream: TStream);
begin
  if Stream = nil then
    raise EArgumentException.Create('XML output stream is nil');
  WriteOutput(Stream);
end;

function TXmlWriter.Finish: string;
begin
  var Memory := TMemoryStream.Create;
  WriteOutput(Memory);
  Memory.Position := 0;
  var Reader := TStreamReader.Create(Memory, False);
  Result := Reader.ReadToEnd;
end;
