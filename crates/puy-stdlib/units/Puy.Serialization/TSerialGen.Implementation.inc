// A key in a message: a JSON string ("zip"), with \", \\ and the control characters escaped.
function SerialQuotedKey(const Name: string): string;
const
  Hex = '0123456789abcdef';
begin
  Result := '"';
  for var C in Name do
    case C of
      '"': Result := Result + '\"';
      '\': Result := Result + '\\';
      #8: Result := Result + '\b';
      #9: Result := Result + '\t';
      #10: Result := Result + '\n';
      #12: Result := Result + '\f';
      #13: Result := Result + '\r';
    else
      if Ord(C) < $20 then
        Result := Result + '\u00' + Hex[Ord(C) div 16 + 1] + Hex[Ord(C) mod 16 + 1]
      else
        Result := Result + C;
    end;
  Result := Result + '"';
end;

// The name of the ordinal Ord among Names (Low first), or '' when it has none.
function SerialEnumName(const Names: string; Low, Ord: Int64): string;
begin
  Result := '';
  var Index := Low;
  var Start := 1;
  for var I := 1 to Length(Names) + 1 do
    if (I > Length(Names)) or (Names[I] = ',') then
    begin
      if Index = Ord then
        Exit(Copy(Names, Start, I - Start));
      Inc(Index);
      Start := I + 1;
    end;
end;

// The ordinal named Name among Names (Low first), as Options.CaseInsensitiveKeys compares.
function SerialEnumOrdinal(
  const R: TSerialReader;
  const Names, Name: string;
  Low: Int64;
  out Ord: Int64
): Boolean;
begin
  var Index := Low;
  var Start := 1;
  for var I := 1 to Length(Names) + 1 do
    if (I > Length(Names)) or (Names[I] = ',') then
    begin
      var Candidate := Copy(Names, Start, I - Start);
      if (Candidate <> '') and TSerialGen.KeyIs(R, Name, Candidate) then
      begin
        Ord := Index;
        Exit(True);
      end;
      Inc(Index);
      Start := I + 1;
    end;
  Ord := 0;
  Result := False;
end;

class function TSerialGen.WriterNaming(const W: TSerialWriter): TSerialNaming;
begin
  Result := W.Options.Naming;
end;

class function TSerialGen.WriterFormat(const W: TSerialWriter): TSerialFormat;
begin
  Result := W.Format;
end;

class function TSerialGen.OmitDefaults(const W: TSerialWriter): Boolean;
begin
  Result := W.Options.OmitDefaults;
end;

class function TSerialGen.ReaderNaming(const R: TSerialReader): TSerialNaming;
begin
  Result := R.Options.Naming;
end;

class function TSerialGen.ReaderFormat(const R: TSerialReader): TSerialFormat;
begin
  Result := R.Format;
end;

class function TSerialGen.Choose(
  Naming: TSerialNaming;
  const AsDeclared, Camel, Snake, Kebab, UpperSnake: string
): string;
begin
  case Naming of
    TSerialNaming.snCamelCase: Result := Camel;
    TSerialNaming.snSnakeCase: Result := Snake;
    TSerialNaming.snKebabCase: Result := Kebab;
    TSerialNaming.snUpperSnakeCase: Result := UpperSnake;
  else
    Result := AsDeclared;
  end;
end;

class function TSerialGen.EnumText(
  Ord: Int64;
  const Names: string;
  Low: Int64;
  AsOrdinal: Boolean
): string;
begin
  if AsOrdinal then
    Exit(IntToStr(Ord));
  Result := SerialEnumName(Names, Low, Ord);
  if Result = '' then
    Result := IntToStr(Ord);
end;

class procedure TSerialGen.WriteEnum(
  const W: TSerialWriter;
  Ord: Int64;
  const Names: string;
  Low: Int64;
  AsOrdinal: Boolean
);
begin
  if AsOrdinal then
    W.WriteInt64(Ord)
  else
    W.WriteEnum(EnumText(Ord, Names, Low, False), Ord);
end;

class procedure TSerialGen.WriteChar(const W: TSerialWriter; V: Char);
begin
  W.WriteString(V);
end;

class procedure TSerialGen.WriteUtf8(const W: TSerialWriter; const V: UTF8String);
begin
  W.WriteString(string(V));
end;

class procedure TSerialGen.WriteTimeSpan(const W: TSerialWriter; const V: TTimeSpan);
begin
  W.WriteString(TSerialRules.TimeSpanToString(V));
end;

class procedure TSerialGen.WriteGuid(const W: TSerialWriter; const V: TGUID);
begin
  W.WriteString(TSerialRules.GuidToString(V));
end;

class procedure TSerialGen.Unlisted(
  const W: TSerialWriter;
  const Actual, Declared: string;
  Listed: Boolean
);
begin
  if Listed then
    SerialFail(
      TSerialErrorKind.sekUnlistedSubtype,
      W.Path,
      'the actual class `' + Actual +
          '` is not listed in [SerialSubtypes] of `' + Declared + '`'
    )
  else
    SerialFail(
      TSerialErrorKind.sekUnlistedSubtype,
      W.Path,
      'the actual class `' + Actual +
          '` differs from the declared type `' + Declared + '`; list it in [SerialSubtypes]'
    );
end;

class function TSerialGen.ReadInt(
  const R: TSerialReader;
  Low, High: Int64;
  const TypeName: string;
  out V: Int64
): Boolean;
begin
  Result := R.ReadInt64(V);
  if Result and ((V < Low) or (V > High)) then
  begin
    R.AddError(
      TSerialErrorKind.sekOutOfRange,
      R.Path,
      IntToStr(V) + ' is out of range for `' +
          TypeName + '`'
    );
    V := 0;
    Result := False;
  end;
end;

class function TSerialGen.ReadChar(const R: TSerialReader; out V: Char): Boolean;
begin
  V := #0;
  var S: string;
  Result := R.ReadString(S);
  if not Result then
    Exit;
  if Length(S) <> 1 then
  begin
    R.AddError(
      TSerialErrorKind.sekInvalidValue,
      R.Path,
      'expected a single character but found ' + IntToStr(Length(S)) + ' characters'
    );
    Exit(False);
  end;
  V := S[1];
end;

class function TSerialGen.ReadUtf8(const R: TSerialReader; out V: UTF8String): Boolean;
begin
  var S: string;
  Result := R.ReadString(S);
  V := UTF8String(S);
end;

class function TSerialGen.ReadTimeSpan(const R: TSerialReader; out V: TTimeSpan): Boolean;
begin
  V := System.Default(TTimeSpan);
  var S: string;
  Result := R.ReadString(S);
  if not Result then
    Exit;
  if not TSerialRules.TryStringToTimeSpan(S, V) then
  begin
    R.AddError(
      TSerialErrorKind.sekInvalidValue,
      R.Path,
      '''' + SerialShownValue(S) +
          ''' is not a valid ISO 8601 duration'
    );
    V := System.Default(TTimeSpan);
    Result := False;
  end;
end;

class function TSerialGen.ReadGuid(const R: TSerialReader; out V: TGUID): Boolean;
begin
  V := System.Default(TGUID);
  var S: string;
  Result := R.ReadString(S);
  if not Result then
    Exit;
  if not TSerialRules.TryStringToGuid(S, V) then
  begin
    R.AddError(
      TSerialErrorKind.sekInvalidValue,
      R.Path,
      '''' + SerialShownValue(S) +
          ''' is not a valid GUID'
    );
    V := System.Default(TGUID);
    Result := False;
  end;
end;

class function TSerialGen.ReadEnum(
  const R: TSerialReader;
  const Names: string;
  Low, High: Int64;
  const TypeName: string;
  AsOrdinal: Boolean;
  out V: Int64
): Boolean;
begin
  V := 0;
  if AsOrdinal then
    Exit(ReadInt(R, Low, High, TypeName, V));
  var S: string;
  Result := R.ReadString(S);
  if not Result then
    Exit;
  if not SerialEnumOrdinal(R, Names, S, Low, V) then
  begin
    R.AddError(
      TSerialErrorKind.sekInvalidValue,
      R.Path,
      '''' + SerialShownValue(S) +
          ''' is not a value of `' + TypeName + '`'
    );
    Result := False;
  end;
end;

class function TSerialGen.KeyIs(const R: TSerialReader; const Name, Key: string): Boolean;
begin
  if R.Options.CaseInsensitiveKeys then
    Result := SameText(Name, Key)
  else
    Result := Name = Key;
end;

class procedure TSerialGen.UnknownKey(
  const R: TSerialReader;
  const Name: string;
  Deny: Boolean
);
begin
  if Deny or (R.Options.UnknownKeys = TSerialUnknownKeys.ukError) then
    R.AddError(TSerialErrorKind.sekUnknownKey, R.Path, 'unknown key ' + SerialQuotedKey(Name));
  R.Skip;
end;

class procedure TSerialGen.Missing(const R: TSerialReader; const Path, Key: string);
begin
  R.AddError(
    TSerialErrorKind.sekMissingRequired,
    Path + '/' + SerialPointerSegment(Key),
    'missing required key ' + SerialQuotedKey(Key)
  );
end;

class procedure TSerialGen.WrongLength(const R: TSerialReader; Expected, Found: Int64);
begin
  R.AddError(
    TSerialErrorKind.sekInvalidValue,
    R.Path,
    'expected ' + IntToStr(Expected) +
        ' elements but found ' + IntToStr(Found)
  );
end;

class procedure TSerialGen.UnknownSubtype(const R: TSerialReader; const Value, TypeName: string);
begin
  R.AddError(
    TSerialErrorKind.sekUnknownSubtype,
    R.Path,
    'unknown type name ' +
        SerialQuotedKey(Value) + ' for `' + TypeName + '`'
  );
  R.Skip;
end;

class procedure TSerialGen.MissingTypeKey(const R: TSerialReader; const Key, TypeName: string);
begin
  R.AddError(
    TSerialErrorKind.sekUnknownSubtype,
    R.Path,
    'missing type key ' +
        SerialQuotedKey(Key) + ' for abstract class `' + TypeName + '`'
  );
  R.Skip;
end;

function SerialNotKey(const R: TSerialReader; const Name, DictName: string): Boolean;
begin
  R.AddError(
    TSerialErrorKind.sekInvalidValue,
    R.Path,
    '''' + SerialShownValue(Name) +
        ''' is not a valid key of `' + DictName + '`'
  );
  R.Skip;
  Result := False;
end;

class function TSerialGen.DictKeyInt(
  const R: TSerialReader;
  const Name: string;
  Low, High: Int64;
  const DictName: string;
  out V: Int64
): Boolean;
begin
  V := 0;
  var Negative: Boolean;
  var Magnitude: UInt64;
  if not SerialTryParseInteger(Name, Negative, Magnitude) then
    Exit(SerialNotKey(R, Name, DictName));
  if Negative then
  begin
    if Magnitude > UInt64(9223372036854775808) then
      Exit(SerialNotKey(R, Name, DictName));
    // -0 is 0; 2^63 is the only magnitude that does not fit Int64 (Low(Int64))
    if Magnitude <= UInt64(System.High(Int64)) then
      V := -Int64(Magnitude)
    else
      V := System.Low(Int64);
  end
  else
  begin
    if Magnitude > UInt64(System.High(Int64)) then
      Exit(SerialNotKey(R, Name, DictName));
    V := Int64(Magnitude);
  end;
  if (V < Low) or (V > High) then
  begin
    V := 0;
    Exit(SerialNotKey(R, Name, DictName));
  end;
  Result := True;
end;

class function TSerialGen.DictKeyUInt(
  const R: TSerialReader;
  const Name, DictName: string;
  out V: UInt64
): Boolean;
begin
  V := 0;
  var Negative: Boolean;
  var Magnitude: UInt64;
  if not SerialTryParseInteger(Name, Negative, Magnitude) or (Negative and (Magnitude <> 0)) then
    Exit(SerialNotKey(R, Name, DictName));
  V := Magnitude;
  Result := True;
end;

class function TSerialGen.UIntText(V: UInt64): string;
begin
  Result := IntToStr(V);
end;

class function TSerialGen.DictKeyEnum(
  const R: TSerialReader;
  const Name, Names: string;
  Low, High: Int64;
  const DictName: string;
  AsOrdinal: Boolean;
  out V: Int64
): Boolean;
begin
  if AsOrdinal then
    Exit(DictKeyInt(R, Name, Low, High, DictName, V));
  Result := SerialEnumOrdinal(R, Names, Name, Low, V);
  if not Result then
    Result := SerialNotKey(R, Name, DictName);
end;

procedure SerialWrite<T>(const W: TSerialWriter; const V: T; Shapes: TSerialShapes);
begin
  // The compiler makes the body of each instantiation
end;

procedure SerialRead<T>(const R: TSerialReader; var V: T; Shapes: TSerialShapes);
begin
  // The compiler makes the body of each instantiation
end;
