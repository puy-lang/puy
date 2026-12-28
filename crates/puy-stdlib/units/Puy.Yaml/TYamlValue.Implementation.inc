const
  // A key on one line has at most 1024 characters; a longer one is written after a ?
  YamlLongKey = 1000;

{ EYamlParseError }

constructor EYamlParseError.Create(const Reason: string; ALine, AColumn: Integer);
begin
  inherited Create(Reason + ' at line ' + IntToStr(ALine) + ', column ' + IntToStr(AColumn));
  FLine := ALine;
  FColumn := AColumn;
end;

{ Writing YAML }

type
  // The pieces of a text, joined once at the end (so that a long document takes time in
  // proportion to its length)
  TYamlText = record
    Parts: TArray<string>;
    Count: Integer;
    procedure Add(const S: string);
    function ToString: string;
  end;

procedure TYamlText.Add(const S: string);
begin
  if Count = Length(Parts) then
    SetLength(Parts, Count * 2 + 16);
  Parts[Count] := S;
  Inc(Count);
end;

function TYamlText.ToString: string;
begin
  SetLength(Parts, Count);
  Result := string.Join('', Parts);
end;

// Whether the character at I is only written escaped: the control characters, the characters
// that end a line for some readers of YAML, U+FEFF and the ones that are not characters, and a
// lone surrogate. Width is 2 for a surrogate pair.
function YamlNeedsEscape(const S: string; I: Integer; out Width: Integer): Boolean;
begin
  Width := 1;
  case S[I] of
    #0..#31, #127..#159, #$2028, #$2029, #$FEFF, #$FFFE, #$FFFF: Result := True;
    #$D800..#$DBFF:
    begin
      Result := (I = Length(S)) or (S[I + 1] < #$DC00) or (S[I + 1] > #$DFFF);
      if not Result then
        Width := 2;
    end;
    #$DC00..#$DFFF: Result := True;
  else
    Result := False;
  end;
end;

// S in double quotes; a lone surrogate written as U+FFFD.
function YamlQuote(const S: string): string;
begin
  var Text := Default(TYamlText);
  Text.Add('"');
  var First := 1;
  var I := 1;
  while I <= Length(S) do
  begin
    var C := S[I];
    var Escaped := '';
    var Width := 1;
    if (C = '"') or (C = '\') then
      Escaped := '\' + C
    else if YamlNeedsEscape(S, I, Width) then
      case C of
        #0: Escaped := '\0';
        #7: Escaped := '\a';
        #8: Escaped := '\b';
        #9: Escaped := '\t';
        #10: Escaped := '\n';
        #11: Escaped := '\v';
        #12: Escaped := '\f';
        #13: Escaped := '\r';
        #27: Escaped := '\e';
        #$D800..#$DFFF: Escaped := #$FFFD;
      else
        if C < #256 then
          Escaped := '\x' + IntToHex(Ord(C), 2)
        else
          Escaped := '\u' + IntToHex(Ord(C), 4);
      end;
    if Escaped <> '' then
    begin
      Text.Add(Copy(S, First, I - First));
      Text.Add(Escaped);
      First := I + 1;
    end;
    Inc(I, Width);
  end;
  Text.Add(Copy(S, First, Length(S) - First + 1));
  Text.Add('"');
  Result := Text.ToString;
end;

// Whether a reader of YAML 1.2 or 1.1 may take the word S for something else than a string.
function YamlIsWord(const S: string): Boolean;
begin
  if Length(S) > 5 then
    Exit(False);
  case LowerCase(S) of
    '~', 'null', 'true', 'false', 'yes', 'no', 'on', 'off', 'y', 'n': Result := True;
    '<<', '.nan', '.inf', '+.inf', '-.inf': Result := True;
  else
    Result := False;
  end;
end;

// Whether S looks like a number or a date of some version of YAML: more than what is one, as
// 1.1 has numbers such as 0b1, 012, 1_000 and 1:30 and a date in many forms.
function YamlIsNumeric(const S: string): Boolean;
begin
  var First := S[1];
  if (First = '+') or (First = '-') or (First = '.') then
  begin
    if Length(S) = 1 then
      Exit(False);
    First := S[2];
  end;
  if (First <> '.') and ((First < '0') or (First > '9')) then
    Exit(False);
  for var C in S do
    case C of
      '0'..'9', 'A'..'F', 'a'..'f', 'X', 'x', 'O', 'o', 'T', 't', 'Z', 'z': Continue;
      '_', ':', '.', '+', '-', ' ': Continue;
    else
      Exit(False);
    end;
  Result := True;
end;

// Whether S reads back as the same string without quotes; in brackets when InFlow.
function YamlIsPlain(const S: string; InFlow: Boolean): Boolean;
begin
  if (S = '') or (S[1] = ' ') or (S[Length(S)] = ' ') or (S[Length(S)] = ':') then
    Exit(False);
  case S[1] of
    ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>': Exit(False);
    '''', '"', '%', '@', '`', '=', '?', ':': Exit(False);
    '-':
      if (Length(S) = 1) or (S[2] = ' ') or S.StartsWith('---') then
        Exit(False);
    '.':
      if S.StartsWith('...') then
        Exit(False);
  end;
  if YamlIsWord(S) or YamlIsNumeric(S) then
    Exit(False);
  var I := 1;
  while I <= Length(S) do
  begin
    var Width := 1;
    if YamlNeedsEscape(S, I, Width) then
      Exit(False);
    case S[I] of
      ':':
        // Some readers refuse a : after it in brackets, and a ? anywhere
        if (S[I + 1] = ' ') or (InFlow and (S[I + 1] = ':')) then
          Exit(False);
      '#':
        if S[I - 1] = ' ' then
          Exit(False);
      ',', '[', ']', '{', '}', '?':
        if InFlow then
          Exit(False);
    end;
    Inc(I, Width);
  end;
  Result := True;
end;

// Whether S can be written as a literal scalar (|): more than one line, no character that needs
// an escape, no line that starts with a tab, and a first and a last line that show where the
// text begins and ends.
function YamlIsLiteral(const S: string): Boolean;
begin
  if (Pos(#10, S) = 0) or (S[1] = ' ') or (S[1] = #10) then
    Exit(False);
  var AtStart := True;
  // Whether the last line with a character has one that is not a blank
  var Solid := False;
  var I := 1;
  while I <= Length(S) do
  begin
    var C := S[I];
    var Width := 1;
    if C = #10 then
      AtStart := True
    else
    begin
      if AtStart then
      begin
        if C = #9 then
          Exit(False);
        AtStart := False;
        Solid := False;
      end;
      if (C <> #9) and YamlNeedsEscape(S, I, Width) then
        Exit(False);
      if (C <> ' ') and (C <> #9) then
        Solid := True;
    end;
    Inc(I, Width);
  end;
  Result := Solid;
end;

function YamlString(const S: string; InFlow: Boolean): string;
begin
  if YamlIsPlain(S, InFlow) then
    Result := S
  else
    Result := YamlQuote(S);
end;

// A float with a point and the sign of its exponent, which YAML 1.1 asks for: the shortest
// digits that read back as V.
function YamlFloatText(V: Double): string;
begin
  if IsNan(V) then
    Exit('.nan');
  if IsInfinite(V) then
  begin
    if V > 0 then
      Exit('.inf');
    Exit('-.inf');
  end;
  Result := LowerCase(FloatToStr(V));
  var Exponent := '';
  var E := Pos('e', Result);
  if E > 0 then
  begin
    Exponent := Copy(Result, E + 1, Length(Result) - E);
    if (Exponent[1] <> '-') and (Exponent[1] <> '+') then
      Exponent := '+' + Exponent;
    Exponent := 'e' + Exponent;
    Result := Copy(Result, 1, E - 1);
  end;
  if Pos('.', Result) = 0 then
    Result := Result + '.0';
  Result := Result + Exponent;
end;

// Whether V is written on lines of its own (a sequence or a mapping in the block style).
function YamlIsBlock(const V: TYamlValue): Boolean;
begin
  case V.Kind of
    TYamlKind.ykSequence: Result := (TYamlSequence(V).Count > 0) and not TYamlSequence(V).IsFlow;
    TYamlKind.ykMapping: Result := (TYamlMapping(V).Count > 0) and not TYamlMapping(V).IsFlow;
  else
    Result := False;
  end;
end;

// V on one line.
procedure YamlInline(const V: TYamlValue; InFlow: Boolean; var Text: TYamlText);
begin
  case V.Kind of
    TYamlKind.ykNull: Text.Add('null');
    TYamlKind.ykString: Text.Add(YamlString(TYamlString(V).Value, InFlow));
    TYamlKind.ykInteger: Text.Add(IntToStr(TYamlInteger(V).Value));
    TYamlKind.ykFloat: Text.Add(YamlFloatText(TYamlFloat(V).Value));
    TYamlKind.ykBoolean:
      if TYamlBoolean(V).Value then
        Text.Add('true')
      else
        Text.Add('false');
    TYamlKind.ykSequence:
    begin
      var S := TYamlSequence(V);
      Text.Add('[');
      for var I := 0 to S.Count - 1 do
      begin
        if I > 0 then
          Text.Add(', ');
        YamlInline(S[I], True, Text);
      end;
      Text.Add(']');
    end;
    TYamlKind.ykMapping:
    begin
      var M := TYamlMapping(V);
      Text.Add('{');
      for var I := 0 to M.Count - 1 do
      begin
        if I > 0 then
          Text.Add(', ');
        var P := M.Pairs[I];
        var Key := YamlString(P.Key, True);
        if Length(Key) > YamlLongKey then
          Text.Add('? ');
        Text.Add(Key);
        Text.Add(': ');
        YamlInline(P.Value, True, Text);
      end;
      Text.Add('}');
    end;
  end;
end;

// The lines of S under a |, each after Indent (an empty one has none), with their line breaks.
procedure YamlLiteral(const S, Indent: string; var Text: TYamlText);
begin
  var L := Length(S);
  if S[L] <> #10 then
    Text.Add('|-'#10)
  else if S[L - 1] <> #10 then
    Text.Add('|'#10)
  else
    Text.Add('|+'#10);
  var First := 1;
  while First <= L do
  begin
    var Last := S.IndexOf(#10, First - 1) + 1;
    if Last = 0 then
      Last := L + 1;
    if Last > First then
    begin
      Text.Add(Indent);
      Text.Add(Copy(S, First, Last - First));
    end;
    Text.Add(#10);
    First := Last + 1;
  end;
end;

// V from the place on the line to the end of a line. The lines after the first one begin with
// Indent; what is in V is two spaces deeper, a literal scalar in Inner.
procedure YamlBlock(const V: TYamlValue; const Indent, Inner: string; var Text: TYamlText);
begin
  if not YamlIsBlock(V) then
  begin
    if (V.Kind = TYamlKind.ykString) and YamlIsLiteral(TYamlString(V).Value) then
      YamlLiteral(TYamlString(V).Value, Inner, Text)
    else
    begin
      YamlInline(V, False, Text);
      Text.Add(#10);
    end;
    Exit;
  end;
  var Deeper := Indent + '  ';
  if V.Kind = TYamlKind.ykSequence then
  begin
    var S := TYamlSequence(V);
    for var I := 0 to S.Count - 1 do
    begin
      if I > 0 then
        Text.Add(Indent);
      Text.Add('- ');
      YamlBlock(S[I], Deeper, Deeper, Text);
    end;
    Exit;
  end;
  var M := TYamlMapping(V);
  for var I := 0 to M.Count - 1 do
  begin
    if I > 0 then
      Text.Add(Indent);
    var P := M.Pairs[I];
    var Key := YamlString(P.Key, False);
    if Length(Key) > YamlLongKey then
    begin
      Text.Add('? ');
      Text.Add(Key);
      Text.Add(#10);
      Text.Add(Indent);
    end
    else
      Text.Add(Key);
    Text.Add(':');
    if YamlIsBlock(P.Value) then
    begin
      Text.Add(#10);
      Text.Add(Deeper);
    end
    else
      Text.Add(' ');
    YamlBlock(P.Value, Deeper, Deeper, Text);
  end;
end;

{ TYamlValue }

function TYamlValue.Mismatch(const Expected: string): EYamlError;
begin
  Result := EYamlError.Create('expected ' + Expected + ' but found ' + KindName);
end;

function TYamlValue.KindName: string;
begin
  case Kind of
    TYamlKind.ykNull: Result := 'null';
    TYamlKind.ykString: Result := 'a string';
    TYamlKind.ykInteger: Result := 'an integer';
    TYamlKind.ykFloat: Result := 'a float';
    TYamlKind.ykBoolean: Result := 'a boolean';
    TYamlKind.ykSequence: Result := 'a sequence';
  else
    Result := 'a mapping';
  end;
end;

function TYamlValue.IsNull: Boolean;
begin
  Result := Kind = TYamlKind.ykNull;
end;

function TYamlValue.AsString: string;
begin
  raise Mismatch('a string');
end;

function TYamlValue.AsInt64: Int64;
begin
  raise Mismatch('an integer');
end;

function TYamlValue.AsDouble: Double;
begin
  raise Mismatch('a float');
end;

function TYamlValue.AsBoolean: Boolean;
begin
  raise Mismatch('a boolean');
end;

function TYamlValue.AsSequence: TYamlSequence;
begin
  if Kind <> TYamlKind.ykSequence then
    raise Mismatch('a sequence');
  Result := TYamlSequence(Self);
end;

function TYamlValue.AsMapping: TYamlMapping;
begin
  if Kind <> TYamlKind.ykMapping then
    raise Mismatch('a mapping');
  Result := TYamlMapping(Self);
end;

function TYamlValue.ToYaml: string;
begin
  var Text := Default(TYamlText);
  if YamlIsBlock(Self) or
      ((Kind = TYamlKind.ykString) and YamlIsLiteral(TYamlString(Self).Value)) then
    YamlBlock(Self, '', '  ', Text)
  else
    YamlInline(Self, False, Text);
  Result := Text.ToString;
end;

function TYamlValue.ToString: string;
begin
  Result := ToYaml;
end;

{ TYamlNull }

constructor TYamlNull.Create;
begin
  inherited Create;
end;

function TYamlNull.Kind: TYamlKind;
begin
  Result := TYamlKind.ykNull;
end;

{ TYamlString }

constructor TYamlString.Create(const AValue: string);
begin
  inherited Create;
  FValue := AValue;
end;

function TYamlString.Kind: TYamlKind;
begin
  Result := TYamlKind.ykString;
end;

function TYamlString.AsString: string;
begin
  Result := FValue;
end;

{ TYamlInteger }

constructor TYamlInteger.Create(AValue: Int64);
begin
  inherited Create;
  FValue := AValue;
end;

function TYamlInteger.Kind: TYamlKind;
begin
  Result := TYamlKind.ykInteger;
end;

function TYamlInteger.AsInt64: Int64;
begin
  Result := FValue;
end;

function TYamlInteger.AsDouble: Double;
begin
  Result := FValue;
end;

{ TYamlFloat }

constructor TYamlFloat.Create(AValue: Double);
begin
  inherited Create;
  FValue := AValue;
end;

function TYamlFloat.Kind: TYamlKind;
begin
  Result := TYamlKind.ykFloat;
end;

function TYamlFloat.AsDouble: Double;
begin
  Result := FValue;
end;

{ TYamlBoolean }

constructor TYamlBoolean.Create(AValue: Boolean);
begin
  inherited Create;
  FValue := AValue;
end;

function TYamlBoolean.Kind: TYamlKind;
begin
  Result := TYamlKind.ykBoolean;
end;

function TYamlBoolean.AsBoolean: Boolean;
begin
  Result := FValue;
end;

{ TYamlSequence }

function TYamlSequence.TEnumerator.GetCurrent: TYamlValue;
begin
  Result := FSequence.FItems[FIndex];
end;

function TYamlSequence.TEnumerator.MoveNext: Boolean;
begin
  Inc(FIndex);
  Result := FIndex < FSequence.FCount;
end;

constructor TYamlSequence.Create;
begin
  inherited Create;
end;

function TYamlSequence.Kind: TYamlKind;
begin
  Result := TYamlKind.ykSequence;
end;

procedure TYamlSequence.CheckIndex(Index, Limit: Integer);
begin
  if (Index < 0) or (Index >= Limit) then
    raise EArgumentOutOfRangeException.Create(
      'index ' + IntToStr(Index) +
          ' is out of the bounds of the YAML sequence'
    );
end;

function TYamlSequence.GetItem(Index: Integer): TYamlValue;
begin
  CheckIndex(Index, FCount);
  Result := FItems[Index];
end;

procedure TYamlSequence.SetItem(Index: Integer; const V: TYamlValue);
begin
  CheckIndex(Index, FCount);
  if V = nil then
    raise EArgumentException.Create('a YAML sequence cannot hold nil');
  FItems[Index] := V;
end;

procedure TYamlSequence.Add(const V: TYamlValue);
begin
  Insert(FCount, V);
end;

procedure TYamlSequence.Insert(Index: Integer; const V: TYamlValue);
begin
  CheckIndex(Index, FCount + 1);
  if V = nil then
    raise EArgumentException.Create('a YAML sequence cannot hold nil');
  if FCount = Length(FItems) then
    SetLength(FItems, FCount * 2 + 4);
  for var I := FCount downto Index + 1 do
    FItems[I] := FItems[I - 1];
  FItems[Index] := V;
  Inc(FCount);
end;

procedure TYamlSequence.Delete(Index: Integer);
begin
  CheckIndex(Index, FCount);
  for var I := Index to FCount - 2 do
    FItems[I] := FItems[I + 1];
  Dec(FCount);
  FItems[FCount] := nil;
end;

function TYamlSequence.GetEnumerator: TEnumerator;
begin
  Result := Default(TEnumerator);
  Result.FSequence := Self;
  Result.FIndex := -1;
end;

{ TYamlMapping }

function TYamlMapping.TEnumerator.GetCurrent: TYamlPair;
begin
  Result := Default(TYamlPair);
  Result.Key := FMapping.FKeys[FIndex];
  Result.Value := FMapping.FValues[FIndex];
end;

function TYamlMapping.TEnumerator.MoveNext: Boolean;
begin
  Inc(FIndex);
  Result := FIndex < FMapping.FCount;
end;

constructor TYamlMapping.Create;
begin
  inherited Create;
end;

destructor TYamlMapping.Destroy;
begin
  FIndex.Free;
  inherited Destroy;
end;

function TYamlMapping.Kind: TYamlKind;
begin
  Result := TYamlKind.ykMapping;
end;

// The position of Key, or -1; a mapping of more than 8 keys looks it up in an index.
function TYamlMapping.Find(const Key: string): Integer;
begin
  if FCount > 8 then
  begin
    if FIndex = nil then
    begin
      FIndex := TDictionary<string, Integer>.Create;
      for var I := 0 to FCount - 1 do
        FIndex.Add(FKeys[I], I);
    end;
    if not FIndex.TryGetValue(Key, Result) then
      Result := -1;
    Exit;
  end;
  for var I := 0 to FCount - 1 do
    if FKeys[I] = Key then
      Exit(I);
  Result := -1;
end;

function TYamlMapping.GetValue(const Key: string): TYamlValue;
begin
  var I := Find(Key);
  if I < 0 then
    Result := nil
  else
    Result := FValues[I];
end;

procedure TYamlMapping.SetValue(const Key: string; const V: TYamlValue);
begin
  if V = nil then
    raise EArgumentException.Create('a YAML mapping cannot hold nil');
  var I := Find(Key);
  if I >= 0 then
  begin
    FValues[I] := V;
    Exit;
  end;
  if FCount = Length(FKeys) then
  begin
    SetLength(FKeys, FCount * 2 + 4);
    SetLength(FValues, FCount * 2 + 4);
  end;
  FKeys[FCount] := Key;
  FValues[FCount] := V;
  if FIndex <> nil then
    FIndex.Add(Key, FCount);
  Inc(FCount);
end;

function TYamlMapping.GetKey(Index: Integer): string;
begin
  if (Index < 0) or (Index >= FCount) then
    raise EArgumentOutOfRangeException.Create(
      'index ' + IntToStr(Index) +
          ' is out of the bounds of the YAML mapping'
    );
  Result := FKeys[Index];
end;

function TYamlMapping.GetPair(Index: Integer): TYamlPair;
begin
  Result := Default(TYamlPair);
  Result.Key := GetKey(Index);
  Result.Value := FValues[Index];
end;

function TYamlMapping.ContainsKey(const Key: string): Boolean;
begin
  Result := Find(Key) >= 0;
end;

function TYamlMapping.TryGetValue(const Key: string; out V: TYamlValue): Boolean;
begin
  V := GetValue(Key);
  Result := V <> nil;
end;

function TYamlMapping.Remove(const Key: string): Boolean;
begin
  var I := Find(Key);
  if I < 0 then
    Exit(False);
  for var J := I to FCount - 2 do
  begin
    FKeys[J] := FKeys[J + 1];
    FValues[J] := FValues[J + 1];
  end;
  Dec(FCount);
  FKeys[FCount] := '';
  FValues[FCount] := nil;
  // The positions after I moved: the index is made again when it is needed
  FIndex.Free;
  FIndex := nil;
  Result := True;
end;

function TYamlMapping.GetEnumerator: TEnumerator;
begin
  Result := Default(TEnumerator);
  Result.FMapping := Self;
  Result.FIndex := -1;
end;
