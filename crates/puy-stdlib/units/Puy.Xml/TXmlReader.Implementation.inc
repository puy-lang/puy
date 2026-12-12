class function TXMLParseOptions.Default: TXMLParseOptions;
begin
  Result := System.Default(TXMLParseOptions);
  Result.MaxEntityExpansions := 10000;
  Result.MaxEntityDepth := 8;
  Result.MaxExpansionFactor := 10;
  Result.MinExpansionBudget := 1024 * 1024;
  Result.MaxDepth := 512;
  Result.MaxAttributes := 1024;
  Result.MaxNameLength := 1024;
end;

procedure TXmlReader.Init(const Options: TXMLParseOptions);
begin
  if (Options.MaxEntityExpansions < 0) or (Options.MaxEntityDepth < 0) or
      (Options.MaxExpansionFactor < 0) or (Options.MinExpansionBudget < 0) or
      (Options.MaxDepth < 1) or (Options.MaxAttributes < 0) or (Options.MaxNameLength < 1) then
    raise EArgumentException.Create('invalid XML parse limits');
  FOptions := Options;
  FLine := 1;
  FColumn := 1;
  FDecodedLine := 1;
  FDecodedColumn := 1;
  FTokenLine := 1;
  FTokenColumn := 1;
  FSourceIndex := 1;
  FRawPending := -2;
  FVersion := '1.0';
end;

constructor TXmlReader.Create(const S: string);
begin
  Init(TXMLParseOptions.Default);
  FSource := S;
end;

constructor TXmlReader.Create(const S: string; const Options: TXMLParseOptions);
begin
  Init(Options);
  FSource := S;
end;

constructor TXmlReader.Create(Stream: TStream);
begin
  InitStream(Stream, TXMLParseOptions.Default);
end;

constructor TXmlReader.Create(Stream: TStream; const Options: TXMLParseOptions);
begin
  InitStream(Stream, Options);
end;

procedure TXmlReader.InitStream(Stream: TStream; const Options: TXMLParseOptions);
begin
  if Stream = nil then
    raise EArgumentException.Create('XML input stream is nil');
  Init(Options);
  FStream := Stream;
  SetLength(FBytes, 4096);
end;

destructor TXmlReader.Destroy;
begin
  FEntities.Free;
  inherited Destroy;
end;

procedure TXmlReader.Fail(const Reason: string);
begin
  var AtLine: Integer;
  var AtColumn: Integer;
  SourcePosition(AtLine, AtColumn);
  FailAt(Reason, AtLine, AtColumn);
end;

procedure TXmlReader.FailAt(const Reason: string; Line, Column: Integer);
begin
  FDone := True;
  raise EXmlParseError.Create(Reason, Line, Column);
end;

procedure TXmlReader.FailEncoding(const Reason: string);
begin
  FailAt(Reason, FDecodedLine, FDecodedColumn);
end;

procedure TXmlReader.SourcePosition(out Line, Column: Integer);
begin
  var Top := High(FReplacements);
  if Top < 0 then
  begin
    Line := FLine;
    Column := FColumn;
  end
  else
  begin
    Line := FReplacements[Top].SourceLine;
    Column := FReplacements[Top].SourceColumn;
  end;
end;

procedure TXmlReader.FillBytes(Count: Integer);
begin
  if FToByte - FFromByte >= Count then
    Exit;
  var Remaining := FToByte - FFromByte;
  for var I := 0 to Remaining - 1 do
    FBytes[I] := FBytes[FFromByte + I];
  FFromByte := 0;
  FToByte := Remaining;
  while FToByte < Count do
  begin
    var Got := FStream.Read(FBytes, FToByte, Length(FBytes) - FToByte);
    if Got = 0 then
      Exit;
    Inc(FToByte, Got);
  end;
end;

function TXmlReader.ReadByte: Integer;
begin
  FillBytes(1);
  if FFromByte = FToByte then
    Exit(-1);
  Result := FBytes[FFromByte];
  Inc(FFromByte);
end;

procedure TXmlReader.DetectEncoding;
begin
  FCodePage := 65001;
  FillBytes(4);
  if FToByte >= 2 then
  begin
    if (FBytes[0] = $FF) and (FBytes[1] = $FE) then
    begin
      FCodePage := 1200;
      FFromByte := 2;
    end
    else if (FBytes[0] = $FE) and (FBytes[1] = $FF) then
    begin
      FCodePage := 1201;
      FFromByte := 2;
    end
    else if (FToByte >= 3) and (FBytes[0] = $EF) and (FBytes[1] = $BB) and
        (FBytes[2] = $BF) then
      FFromByte := 3
    else if (FBytes[0] = 60) and (FBytes[1] = 0) then
      FCodePage := 1200
    else if (FBytes[0] = 0) and (FBytes[1] = 60) then
      FCodePage := 1201;
  end;
end;

function TXmlReader.ReadUtf16Unit: Integer;
begin
  var A := ReadByte;
  if A < 0 then
    Exit(-1);
  var B := ReadByte;
  if B < 0 then
    FailEncoding('incomplete UTF-16 code unit');
  if FCodePage = 1200 then
    Exit(A or (B shl 8));
  Result := (A shl 8) or B;
end;

function TXmlReader.ReadRaw: Integer;
begin
  if FStream = nil then
    Exit(XmlTakeScalar(FSource, FSourceIndex));
  if FCodePage <> 65001 then
  begin
    Result := ReadUtf16Unit;
    if (Result >= $D800) and (Result <= $DBFF) then
    begin
      var Tail := ReadUtf16Unit;
      if (Tail < $DC00) or (Tail > $DFFF) then
        FailEncoding('invalid UTF-16 surrogate pair');
      Result := $10000 + ((Result - $D800) shl 10) + (Tail - $DC00);
    end
    else if (Result >= $DC00) and (Result <= $DFFF) then
      FailEncoding('invalid UTF-16 surrogate pair');
    Exit;
  end;
  var Lead := ReadByte;
  if Lead < $80 then
    Exit(Lead);
  var Count: Integer;
  var Minimum: Integer;
  case Lead of
    $C2..$DF:
    begin
      Count := 1;
      Minimum := $80;
      Result := Lead and $1F;
    end;
    $E0..$EF:
    begin
      Count := 2;
      Minimum := $800;
      Result := Lead and $0F;
    end;
    $F0..$F4:
    begin
      Count := 3;
      Minimum := $10000;
      Result := Lead and $07;
    end;
  else
    begin
      FailEncoding('invalid UTF-8 byte sequence');
      Exit(-1);
    end;
  end;
  for var I := 1 to Count do
  begin
    var Tail := ReadByte;
    if (Tail < $80) or (Tail > $BF) then
      FailEncoding('invalid UTF-8 byte sequence');
    Result := (Result shl 6) or (Tail and $3F);
  end;
  if (Result < Minimum) or (Result > $10FFFF) or
      ((Result >= $D800) and (Result <= $DFFF)) then
    FailEncoding('invalid UTF-8 byte sequence');
end;

function TXmlReader.ReadChar: Integer;
begin
  if FRawPending = -2 then
    Result := ReadRaw
  else
  begin
    Result := FRawPending;
    FRawPending := -2;
  end;
  if Result < 0 then
    Exit;
  Inc(FInputLength);
  if Result > $FFFF then
    Inc(FInputLength);
  if Result in [10, 13] then
  begin
    Inc(FDecodedLine);
    FDecodedColumn := 1;
  end
  else if Result > $FFFF then
    Inc(FDecodedColumn, 2)
  else
    Inc(FDecodedColumn);
  if Result = 13 then
  begin
    FRawPending := ReadRaw;
    if FRawPending = 10 then
    begin
      Inc(FInputLength);
      FRawPending := -2;
    end;
    Result := 10;
  end;
end;

procedure TXmlReader.FillLook(Count: Integer);
begin
  while (FLookCount < Count) and not FInputEnded do
  begin
    var C := ReadChar;
    if C < 0 then
    begin
      FInputEnded := True;
      Break;
    end;
    if FLookStart + FLookCount = Length(FLook) then
    begin
      if FLookStart > Length(FLook) div 2 then
      begin
        for var I := 0 to FLookCount - 1 do
          FLook[I] := FLook[FLookStart + I];
        FLookStart := 0;
      end
      else
        SetLength(FLook, Length(FLook) * 2 + 16);
    end;
    FLook[FLookStart + FLookCount] := C;
    Inc(FLookCount);
  end;
end;

function TXmlReader.Peek(Offset: Integer): Integer;
begin
  var Top := High(FReplacements);
  if Top >= 0 then
  begin
    Result := -1;
    var Index := FReplacements[Top].Index;
    for var I := 0 to Offset do
      Result := XmlTakeScalar(FReplacements[Top].Text, Index);
    Exit;
  end;
  FillLook(Offset + 1);
  if Offset >= FLookCount then
    Exit(-1);
  Result := FLook[FLookStart + Offset];
end;

procedure TXmlReader.Charge(Units: Integer);
begin
  Inc(FExpanded, Units);
  if FExpanded <= FOptions.MinExpansionBudget then
    Exit;
  if FStream = nil then
  begin
    if FExpanded <= Int64(Length(FSource)) * FOptions.MaxExpansionFactor then
      Exit;
  end
  else if FOptions.MaxExpansionFactor > 0 then
  begin
    // Read ahead only if the prefix cannot justify an expansion. Keep the unread
    // units for subsequent tokens, including on a stream without Seek or Size.
    var Needed := (FExpanded - 1) div FOptions.MaxExpansionFactor + 1;
    while (FInputLength < Needed) and not FInputEnded do
      FillLook(FLookCount + 1);
    if FInputLength >= Needed then
      Exit;
  end;
  Fail('XML entity expansion size limit exceeded');
end;

function TXmlReader.Take: Integer;
begin
  Result := Peek;
  if Result < 0 then
    Fail('unexpected end of XML input');
  if not XmlCharacter(Result) then
    Fail('invalid XML character');
  var Width := 1;
  if Result > $FFFF then
    Width := 2;
  var Top := High(FReplacements);
  if Top >= 0 then
  begin
    if not FReadingReference then
      Charge(Width);
    Inc(FReplacements[Top].Index, Width);
    Exit;
  end;
  Inc(FLookStart);
  Dec(FLookCount);
  if FLookCount = 0 then
    FLookStart := 0;
  if Result = 10 then
  begin
    Inc(FLine);
    FColumn := 1;
  end
  else
    Inc(FColumn, Width);
end;

procedure TXmlReader.FinishReplacement;
begin
  var Top := High(FReplacements);
  if Length(FElements) <> FReplacements[Top].ElementDepth then
    Fail('XML entity replacement is not balanced');
  SetLength(FReplacements, Top);
end;

function TXmlReader.Match(const S: string): Boolean;
begin
  for var I := 1 to Length(S) do
    if Peek(I - 1) <> Ord(S[I]) then
      Exit(False);
  Result := True;
end;

function TXmlReader.Accept(const S: string): Boolean;
begin
  if not Match(S) then
    Exit(False);
  for var I := 1 to Length(S) do
    Take;
  Result := True;
end;

procedure TXmlReader.Expect(const S: string);
begin
  if not Accept(S) then
    Fail('expected "' + S + '"');
end;

function TXmlReader.Space: Boolean;
begin
  Result := XmlSpace(Peek);
  while XmlSpace(Peek) do
    Take;
end;

procedure TXmlReader.RequireSpace;
begin
  if not Space then
    Fail('expected XML whitespace');
end;

function TXmlReader.ReadName(Qualified: Boolean): string;
begin
  if not XmlNameStart(Peek) then
    Fail('expected an XML name');
  Result := '';
  var Count := 0;
  while XmlNameChar(Peek) do
  begin
    if Count = FOptions.MaxNameLength then
      Fail('XML name length limit exceeded');
    XmlAppend(Result, Take);
    Inc(Count);
  end;
  if Qualified and not XmlQName(Result).Valid then
    Fail('invalid XML qualified name "' + Result + '"');
end;

function TXmlReader.ReadLiteral: string;
begin
  var Quote := Peek;
  if not (Quote in [34, 39]) then
    Fail('expected an XML quoted value');
  Take;
  Result := '';
  while Peek <> Quote do
    XmlAppend(Result, Take);
  Take;
end;

function TXmlReader.ReadCharacterReference: Integer;
begin
  var Radix := 10;
  if Accept('x') then
    Radix := 16;
  var C := Peek;
  var Seen := False;
  Result := 0;
  while C <> 59 do
  begin
    var Digit: Integer;
    case C of
      48..57: Digit := C - 48;
      65..70: Digit := C - 55;
      97..102: Digit := C - 87;
    else
      Digit := Radix;
    end;
    if (Digit >= Radix) or (Result > ($10FFFF - Digit) div Radix) then
      Fail('invalid XML character reference');
    Result := Result * Radix + Digit;
    Seen := True;
    Take;
    C := Peek;
  end;
  Expect(';');
  if not Seen or not XmlCharacter(Result) then
    Fail('invalid XML character reference');
end;

function TXmlReader.ReadReference: Integer;
begin
  var Name := '';
  var AtLine: Integer;
  var AtColumn: Integer;
  SourcePosition(AtLine, AtColumn);
  FReadingReference := True;
  try
    Expect('&');
    if Accept('#') then
      Result := ReadCharacterReference
    else
    begin
      Name := ReadName(False);
      Expect(';');
      case Name of
        'amp': Result := 38;
        'apos': Result := 39;
        'gt': Result := 62;
        'lt': Result := 60;
        'quot': Result := 34;
      else
        Result := -1;
      end;
    end;
  finally
    FReadingReference := False;
  end;
  if Result >= 0 then
  begin
    // A reference in the source itself consumes input without growing the replacement text.
    if Length(FReplacements) > 0 then
    begin
      if Result <= $FFFF then
        Charge(1)
      else
        Charge(2);
    end;
    Exit;
  end;
  var Entity := Default(TEntity);
  if (FEntities = nil) or not FEntities.TryGetValue(Name, Entity) then
    Fail('undeclared XML entity "' + Name + '"');
  if Entity.External then
    Fail('external XML entity "' + Name + '" is forbidden');
  if FExpansionCount = FOptions.MaxEntityExpansions then
    FailAt('XML entity expansion count limit exceeded', AtLine, AtColumn);
  Inc(FExpansionCount);
  var Count := Length(FReplacements);
  if Count = FOptions.MaxEntityDepth then
    Fail('XML entity nesting limit exceeded');
  var Frame := Default(TReplacement);
  Frame.Text := Entity.Text;
  Frame.Index := 1;
  Frame.ElementDepth := Length(FElements);
  Frame.SourceLine := AtLine;
  Frame.SourceColumn := AtColumn;
  SetLength(FReplacements, Count + 1);
  FReplacements[Count] := Frame;
end;

function TXmlReader.ReadAttributeValue: string;
begin
  var Quote := Peek;
  if not (Quote in [34, 39]) then
    Fail('expected an XML attribute value');
  Take;
  var Outer := Length(FReplacements);
  Result := '';
  while True do
  begin
    var C := Peek;
    if (C = Quote) and (Length(FReplacements) = Outer) then
    begin
      Take;
      Exit;
    end;
    if (C < 0) and (Length(FReplacements) > Outer) then
      FinishReplacement
    else if C = 38 then
    begin
      C := ReadReference;
      if C >= 0 then
        XmlAppend(Result, C);
    end
    else
    begin
      if C = 60 then
        Fail('"<" is forbidden in XML attribute values');
      C := Take;
      if XmlSpace(C) then
        C := 32;
      XmlAppend(Result, C);
    end;
  end;
end;

function TXmlReader.ReadDelimited(const Delimiter: string; IsComment: Boolean): string;
begin
  Result := '';
  while not Accept(Delimiter) do
  begin
    if IsComment and Match('--') then
      Fail('"--" is forbidden in XML comments');
    XmlAppend(Result, Take);
  end;
end;

procedure TXmlReader.ReadDeclaration;
begin
  if not Match('<?xml') or not XmlSpace(Peek(5)) then
    Exit;
  Expect('<?xml');
  FHasDeclaration := True;
  RequireSpace;
  if ReadName(False) <> 'version' then
    Fail('XML declaration must begin with version');
  Space;
  Expect('=');
  Space;
  FVersion := ReadLiteral;
  if FVersion <> '1.0' then
    Fail('unsupported XML version "' + FVersion + '"');
  var HadSpace := Space;
  if HadSpace and Match('encoding') then
  begin
    Expect('encoding');
    Space;
    Expect('=');
    Space;
    FEncoding := ReadLiteral;
    var Encoding := UpperCase(FEncoding);
    if (Encoding <> 'UTF-8') and (Encoding <> 'UTF-16') and
        (Encoding <> 'UTF-16LE') and (Encoding <> 'UTF-16BE') then
      Fail('unsupported XML encoding "' + FEncoding + '"');
    if (FStream <> nil) and
        (((Encoding = 'UTF-8') and (FCodePage <> 65001)) or
        ((Encoding = 'UTF-16') and (FCodePage = 65001)) or
        ((Encoding = 'UTF-16LE') and (FCodePage <> 1200)) or
        ((Encoding = 'UTF-16BE') and (FCodePage <> 1201))) then
      Fail('XML encoding declaration does not match the input');
    HadSpace := Space;
  end;
  if HadSpace and Match('standalone') then
  begin
    Expect('standalone');
    Space;
    Expect('=');
    Space;
    FStandalone := ReadLiteral;
    if (FStandalone <> 'yes') and (FStandalone <> 'no') then
      Fail('invalid XML standalone declaration');
    Space;
  end;
  Expect('?>');
end;

procedure TXmlReader.ReadExternalId;
begin
  if Accept('PUBLIC') then
  begin
    RequireSpace;
    var PublicId := ReadLiteral;
    for var I := 1 to Length(PublicId) do
      if not (PublicId[I] in
          [
            #10,
            #13,
            ' ',
            'a'..'z',
            'A'..'Z',
            '0'..'9',
            '-',
            '''',
            '(',
            ')',
            '+',
            ',',
            '.',
            '/',
            ':',
            '=',
            '?',
            ';',
            '!',
            '*',
            '#',
            '@',
            '$',
            '_',
            '%'
          ]) then
        Fail('invalid XML public identifier');
  end
  else
  begin
    Expect('SYSTEM');
    RequireSpace;
    ReadLiteral;
    Exit;
  end;
  RequireSpace;
  ReadLiteral;
end;

procedure TXmlReader.ReadEntity;
begin
  RequireSpace;
  var Parameter := Accept('%');
  if Parameter then
    RequireSpace;
  var Entity := Default(TEntity);
  var Name := ReadName(False);
  RequireSpace;
  Entity.External := not (Peek in [34, 39]);
  if Entity.External then
  begin
    ReadExternalId;
    var HadSpace := Space;
    if not Parameter and HadSpace and Accept('NDATA') then
    begin
      RequireSpace;
      ReadName(False);
    end;
  end
  else
  begin
    var Quote := Take;
    while Peek <> Quote do
    begin
      if Match('%') then
        Fail('XML parameter entity references are forbidden');
      if Accept('&#') then
        XmlAppend(Entity.Text, ReadCharacterReference)
      else if Accept('&') then
      begin
        Entity.Text := Entity.Text + '&' + ReadName(False) + ';';
        Expect(';');
      end
      else
        XmlAppend(Entity.Text, Take);
    end;
    Take;
    Space;
  end;
  Expect('>');
  if Parameter then
    Exit;
  if FEntities = nil then
    FEntities := TDictionary<string, TEntity>.Create;
  FEntities.TryAdd(Name, Entity);
end;

procedure TXmlReader.SkipDtdDeclaration;
begin
  RequireSpace;
  ReadName(False);
  while not Accept('>') do
  begin
    if Match('%') then
      Fail('XML parameter entity references are forbidden');
    if Peek in [34, 39] then
      ReadLiteral
    else if Peek = 60 then
      Fail('invalid XML DTD declaration')
    else
      Take;
  end;
end;

procedure TXmlReader.ReadDoctype;
begin
  if FHasDoctype or FRootSeen then
    Fail('unexpected XML DOCTYPE');
  RequireSpace;
  ReadName(False);
  FHasDoctype := True;
  if Space and (Match('SYSTEM') or Match('PUBLIC')) then
  begin
    ReadExternalId;
    Space;
  end;
  if Accept('[') then
  begin
    while True do
    begin
      Space;
      if Accept(']') then
        Break;
      if Match('%') then
        Fail('XML parameter entity references are forbidden');
      if Accept('<!ENTITY') then
        ReadEntity
      else if Accept('<!--') then
        ReadDelimited('-->', True)
      else if Accept('<?') then
        ReadPI
      else if Accept('<!ELEMENT') or Accept('<!ATTLIST') or Accept('<!NOTATION') then
        SkipDtdDeclaration
      else
        Fail('invalid XML internal subset');
    end;
    Space;
  end;
  Expect('>');
end;

procedure TXmlReader.Bind(const Prefix, URI: string);
begin
  if not XmlValidBinding(Prefix, URI) then
    Fail('invalid XML namespace binding');
  var Count := Length(FBindings);
  SetLength(FBindings, Count + 1);
  FBindings[Count].Prefix := Prefix;
  FBindings[Count].URI := URI;
end;

function TXmlReader.Resolve(const Prefix: string; UseDefault: Boolean): string;
begin
  if Prefix = 'xml' then
    Exit(XmlNamespace);
  if (Prefix = '') and not UseDefault then
    Exit('');
  for var I := High(FBindings) downto 0 do
    if FBindings[I].Prefix = Prefix then
      Exit(FBindings[I].URI);
  if Prefix <> '' then
    Fail('undeclared XML namespace prefix "' + Prefix + '"');
  Result := '';
end;

procedure TXmlReader.StartElement;
begin
  var Level := Length(FElements);
  if Level = FOptions.MaxDepth then
    Fail('XML element nesting limit exceeded');
  if Level = 0 then
  begin
    if FRootSeen then
      Fail('multiple XML document elements');
    FRootSeen := True;
  end;
  var Name := ReadName(True);
  var Frame := Default(TElement);
  Frame.SavedBindings := Length(FBindings);

  while True do
  begin
    var Separated := Space;
    if Accept('/>') then
    begin
      FEmpty := True;
      Break;
    end;
    if Accept('>') then
      Break;
    if not Separated then
      Fail('expected XML whitespace before an attribute');
    var Count := Length(FAttributes);
    if Count = FOptions.MaxAttributes then
      Fail('XML attribute count limit exceeded');
    var Attr := Default(TXmlAttribute);
    Attr.Name := ReadName(True);
    var Parts := XmlQName(Attr.Name);
    Attr.Prefix := Parts.Prefix;
    Attr.LocalName := Parts.Local;
    for var I := 0 to Count - 1 do
      if FAttributes[I].Name = Attr.Name then
        Fail('duplicate XML attribute "' + Attr.Name + '"');
    Space;
    Expect('=');
    Space;
    Attr.Value := ReadAttributeValue;
    Attr.NamespaceURI := '';
    if Attr.Name = 'xmlns' then
    begin
      Attr.NamespaceURI := XmlnsNamespace;
      Bind('', Attr.Value);
    end
    else if Attr.Prefix = 'xmlns' then
    begin
      Attr.NamespaceURI := XmlnsNamespace;
      Bind(Attr.LocalName, Attr.Value);
    end;
    SetLength(FAttributes, Count + 1);
    FAttributes[Count] := Attr;
  end;

  for var I := 0 to High(FAttributes) do
  begin
    var Attr := FAttributes[I];
    if Attr.NamespaceURI <> XmlnsNamespace then
      Attr.NamespaceURI := Resolve(Attr.Prefix, False);
    for var J := 0 to I - 1 do
      if (FAttributes[J].NamespaceURI = Attr.NamespaceURI) and
          (FAttributes[J].LocalName = Attr.LocalName) then
        Fail('duplicate XML attribute "' + Attr.Name + '"');
    FAttributes[I] := Attr;
  end;
  FName.Qualified := Name;
  var Parts := XmlQName(Name);
  FName.Prefix := Parts.Prefix;
  FName.Local := Parts.Local;
  FName.URI := Resolve(FName.Prefix, True);
  Frame.Name := FName;
  SetLength(FElements, Level + 1);
  FElements[Level] := Frame;
  FPopElement := FEmpty;
  FToken := TXmlReadNodeType.Element;
end;

procedure TXmlReader.EndElement;
begin
  var Level := High(FElements);
  if Level < 0 then
    Fail('unexpected XML end tag');
  var Entity := High(FReplacements);
  if (Entity >= 0) and (Level < FReplacements[Entity].ElementDepth) then
    Fail('XML entity replacement is not balanced');
  var Name := ReadName(True);
  if Name <> FElements[Level].Name.Qualified then
    Fail(
      'mismatched XML end tag "' + Name + '", expected "' +
          FElements[Level].Name.Qualified + '"'
    );
  Space;
  Expect('>');
  FName := FElements[Level].Name;
  FToken := TXmlReadNodeType.EndElement;
  FTokenDepth := Level;
  FPopElement := True;
end;

procedure TXmlReader.PopElement;
begin
  var Last := High(FElements);
  SetLength(FBindings, FElements[Last].SavedBindings);
  SetLength(FElements, Last);
  FPopElement := False;
end;

procedure TXmlReader.ReadText;
begin
  FToken := TXmlReadNodeType.Text;
  while True do
  begin
    var C := Peek;
    if (C < 0) and (Length(FReplacements) > 0) then
      FinishReplacement
    else if (C < 0) or (C = 60) then
      Exit
    else if C = 38 then
    begin
      C := ReadReference;
      if C >= 0 then
        XmlAppend(FValue, C);
    end
    else
    begin
      if Match(']]>') then
        Fail('"]]>" is forbidden in XML text');
      XmlAppend(FValue, Take);
    end;
  end;
end;

procedure TXmlReader.ReadPI;
begin
  var Target := ReadName(False);
  if UpperCase(Target) = 'XML' then
    Fail('reserved XML processing instruction target');
  FName.Qualified := Target;
  FName.Local := Target;
  if not Accept('?>') then
  begin
    RequireSpace;
    FValue := ReadDelimited('?>');
  end;
  FToken := TXmlReadNodeType.ProcessingInstruction;
end;

function TXmlReader.Read: Boolean;
begin
  Result := False;
  if FDone then
    Exit;
  if not FStarted then
  begin
    FStarted := True;
    if FStream <> nil then
      DetectEncoding
    else if Peek = $FEFF then
    begin
      Take;
      FColumn := 1;
    end;
    ReadDeclaration;
  end;
  if FPopElement then
    PopElement;
  while True do
  begin
    while (Peek < 0) and (Length(FReplacements) > 0) do
      FinishReplacement;
    if Length(FElements) = 0 then
      Space;
    SourcePosition(FTokenLine, FTokenColumn);
    FTokenDepth := Length(FElements);
    FToken := TXmlReadNodeType.None;
    FName := Default(TName);
    FValue := '';
    FAttributes := nil;
    FEmpty := False;
    if Peek < 0 then
    begin
      if FTokenDepth > 0 then
        Fail('unclosed XML element "' + FElements[High(FElements)].Name.Qualified + '"');
      if not FRootSeen then
        Fail('XML document element is missing');
      FDone := True;
      Exit(False);
    end;
    if Accept('</') then
      EndElement
    else if Accept('<!--') then
    begin
      FToken := TXmlReadNodeType.Comment;
      FValue := ReadDelimited('-->', True);
    end
    else if Accept('<?') then
      ReadPI
    else if Accept('<!DOCTYPE') then
    begin
      ReadDoctype;
      Continue;
    end
    else if Accept('<![CDATA[') then
    begin
      if FTokenDepth = 0 then
        Fail('XML CDATA is outside the document element');
      FToken := TXmlReadNodeType.CData;
      FValue := ReadDelimited(']]>');
    end
    else if Accept('<') then
      StartElement
    else
    begin
      if FTokenDepth = 0 then
        Fail('XML text is outside the document element');
      ReadText;
      if FValue = '' then
        Continue;
    end;
    Exit(True);
  end;
end;

function TXmlReader.GetName: string;
begin
  Result := FName.Qualified;
end;

function TXmlReader.GetLocalName: string;
begin
  Result := FName.Local;
end;

function TXmlReader.GetPrefix: string;
begin
  Result := FName.Prefix;
end;

function TXmlReader.GetNamespaceURI: string;
begin
  Result := FName.URI;
end;

function TXmlReader.GetAttributeCount: Integer;
begin
  Result := Length(FAttributes);
end;

function TXmlReader.GetAttribute(const Name: string): string;
begin
  for var I := 0 to High(FAttributes) do
    if FAttributes[I].Name = Name then
      Exit(FAttributes[I].Value);
  Result := '';
end;

function TXmlReader.GetAttribute(Index: Integer): TXmlAttribute;
begin
  if (Index < 0) or (Index >= Length(FAttributes)) then
    raise ERangeError.Create('XML attribute index out of range');
  Result := FAttributes[Index];
end;
