const
  // TDateTime of 1970-01-01, and the nanoseconds of a day
  TomlUnixEpoch = 25569;
  TomlNanosPerDay: Int64 = 86400000000000;

{ ETomlParseError }

constructor ETomlParseError.Create(const Reason: string; ALine, AColumn: Integer);
begin
  inherited Create(Reason + ' at line ' + IntToStr(ALine) + ', column ' + IntToStr(AColumn));
  FLine := ALine;
  FColumn := AColumn;
end;

{ Writing TOML }

type
  // The pieces of a text, joined once at the end (so that a long document takes time in
  // proportion to its length)
  TTomlText = record
    Parts: TArray<string>;
    Count: Integer;
    procedure Add(const S: string);
    function ToString: string;
  end;

procedure TTomlText.Add(const S: string);
begin
  if Count = Length(Parts) then
    SetLength(Parts, Count * 2 + 16);
  Parts[Count] := S;
  Inc(Count);
end;

function TTomlText.ToString: string;
begin
  SetLength(Parts, Count);
  Result := string.Join('', Parts);
end;

// S as a basic string: the escapes of TOML for the quote, the backslash and the control
// characters; a lone surrogate written as U+FFFD.
function TomlQuote(const S: string): string;
begin
  var Text := Default(TTomlText);
  Text.Add('"');
  var First := 1;
  var I := 1;
  while I <= Length(S) do
  begin
    var C := S[I];
    var Escaped := '';
    var Width := 1;
    case C of
      '"': Escaped := '\"';
      '\': Escaped := '\\';
      #8: Escaped := '\b';
      #9: Escaped := '\t';
      #10: Escaped := '\n';
      #12: Escaped := '\f';
      #13: Escaped := '\r';
      #0..#7, #11, #14..#31, #127: Escaped := '\u' + IntToHex(Ord(C), 4);
      #$D800..#$DBFF:
        if (I < Length(S)) and (S[I + 1] >= #$DC00) and (S[I + 1] <= #$DFFF) then
          Width := 2
        else
          Escaped := #$FFFD;
      #$DC00..#$DFFF: Escaped := #$FFFD;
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

// A key: bare when it is letters, digits, '_' and '-', quoted otherwise.
function TomlKey(const Key: string): string;
begin
  var Bare := Key <> '';
  for var C in Key do
    if not (((C >= 'A') and (C <= 'Z')) or ((C >= 'a') and (C <= 'z')) or
        ((C >= '0') and
        (C <= '9')) or (C = '_') or (C = '-')) then
    begin
      Bare := False;
      Break;
    end;
  if Bare then
    Result := Key
  else
    Result := TomlQuote(Key);
end;

// A float as TOML writes it: the shortest digits that read back as V, with a fraction or an
// exponent; nan, inf and -inf.
function TomlFloatText(V: Double): string;
begin
  if IsNan(V) then
    Exit('nan');
  if IsInfinite(V) then
  begin
    if V > 0 then
      Exit('inf');
    Exit('-inf');
  end;
  Result := LowerCase(FloatToStr(V));
  if (Pos('.', Result) = 0) and (Pos('e', Result) = 0) then
    Result := Result + '.0';
end;

function TomlDigits(V, Width: Integer): string;
begin
  Result := IntToStr(V);
  while Length(Result) < Width do
    Result := '0' + Result;
end;

function TomlDateTimeText(const D: TTomlDateTime): string;
begin
  Result := '';
  if D.DateTimeKind <> TTomlDateTimeKind.dkLocalTime then
    Result := TomlDigits(D.Year, 4) + '-' + TomlDigits(D.Month, 2) + '-' + TomlDigits(D.Day, 2);
  if D.DateTimeKind = TTomlDateTimeKind.dkLocalDate then
    Exit;
  if D.DateTimeKind <> TTomlDateTimeKind.dkLocalTime then
    Result := Result + 'T';
  Result := Result + TomlDigits(D.Hour, 2) + ':' + TomlDigits(D.Minute, 2) + ':' +
      TomlDigits(D.Second, 2);
  // The fraction in 3, 6 or 9 digits, the fewest that hold it
  var N := D.Nanosecond;
  if N mod 1000000 = 0 then
  begin
    if N <> 0 then
      Result := Result + '.' + TomlDigits(N div 1000000, 3);
  end
  else if N mod 1000 = 0 then
    Result := Result + '.' + TomlDigits(N div 1000, 6)
  else
    Result := Result + '.' + TomlDigits(N, 9);
  if D.DateTimeKind <> TTomlDateTimeKind.dkOffsetDateTime then
    Exit;
  var Offset := D.OffsetMinutes;
  if Offset = 0 then
    Exit(Result + 'Z');
  if Offset < 0 then
  begin
    Result := Result + '-';
    Offset := -Offset;
  end
  else
    Result := Result + '+';
  Result := Result + TomlDigits(Offset div 60, 2) + ':' + TomlDigits(Offset mod 60, 2);
end;

// V as written after '=': tables in braces, whatever their IsInline.
procedure TomlInline(const V: TTomlValue; var Text: TTomlText);
begin
  case V.Kind of
    TTomlKind.tkString: Text.Add(TomlQuote(TTomlString(V).Value));
    TTomlKind.tkInteger: Text.Add(IntToStr(TTomlInteger(V).Value));
    TTomlKind.tkFloat: Text.Add(TomlFloatText(TTomlFloat(V).Value));
    TTomlKind.tkBoolean:
      if TTomlBoolean(V).Value then
        Text.Add('true')
      else
        Text.Add('false');
    TTomlKind.tkDateTime: Text.Add(TomlDateTimeText(TTomlDateTime(V)));
    TTomlKind.tkArray:
    begin
      var A := TTomlArray(V);
      Text.Add('[');
      for var I := 0 to A.Count - 1 do
      begin
        if I > 0 then
          Text.Add(', ');
        TomlInline(A[I], Text);
      end;
      Text.Add(']');
    end;
    TTomlKind.tkTable:
    begin
      var T := TTomlTable(V);
      if T.Count = 0 then
      begin
        Text.Add('{}');
        Exit;
      end;
      Text.Add('{ ');
      for var I := 0 to T.Count - 1 do
      begin
        if I > 0 then
          Text.Add(', ');
        Text.Add(TomlKey(T.Keys[I]));
        Text.Add(' = ');
        TomlInline(T.Pairs[I].Value, Text);
      end;
      Text.Add(' }');
    end;
  end;
end;

// Whether V is written under a header: a table not marked inline, or an array of such
// tables (an array of tables).
function TomlIsTableArray(const V: TTomlValue): Boolean;
begin
  if (V.Kind <> TTomlKind.tkArray) or (TTomlArray(V).Count = 0) then
    Exit(False);
  for var E in TTomlArray(V) do
    if (E.Kind <> TTomlKind.tkTable) or TTomlTable(E).IsInline then
      Exit(False);
  Result := True;
end;

function TomlIsSection(const V: TTomlValue): Boolean;
begin
  Result := ((V.Kind = TTomlKind.tkTable) and not TTomlTable(V).IsInline) or
      TomlIsTableArray(V);
end;

procedure TomlStartSection(var Text: TTomlText; const Header: string);
begin
  if Text.Count > 0 then
    Text.Add(#10);
  Text.Add(Header);
  Text.Add(#10);
end;

// The key/value pairs of T, then its tables under headers named Prefix and their keys.
procedure TomlDocument(const T: TTomlTable; const Prefix: string; var Text: TTomlText);
begin
  for var P in T do
    if not TomlIsSection(P.Value) then
    begin
      Text.Add(TomlKey(P.Key));
      Text.Add(' = ');
      TomlInline(P.Value, Text);
      Text.Add(#10);
    end;
  for var P in T do
  begin
    if not TomlIsSection(P.Value) then
      Continue;
    var Path := TomlKey(P.Key);
    if Prefix <> '' then
      Path := Prefix + '.' + Path;
    if P.Value.Kind = TTomlKind.tkTable then
    begin
      var Sub := TTomlTable(P.Value);
      // A table with only tables in it needs no header of its own
      var OnlySections := Sub.Count > 0;
      for var Q in Sub do
        if not TomlIsSection(Q.Value) then
        begin
          OnlySections := False;
          Break;
        end;
      if not OnlySections then
        TomlStartSection(Text, '[' + Path + ']');
      TomlDocument(Sub, Path, Text);
    end
    else
      for var E in TTomlArray(P.Value) do
      begin
        TomlStartSection(Text, '[[' + Path + ']]');
        TomlDocument(TTomlTable(E), Path, Text);
      end;
  end;
end;

{ TTomlValue }

function TTomlValue.Mismatch(const Expected: string): ETomlError;
begin
  Result := ETomlError.Create('expected ' + Expected + ' but found ' + KindName);
end;

function TTomlValue.KindName: string;
begin
  case Kind of
    TTomlKind.tkString: Result := 'a string';
    TTomlKind.tkInteger: Result := 'an integer';
    TTomlKind.tkFloat: Result := 'a float';
    TTomlKind.tkBoolean: Result := 'a boolean';
    TTomlKind.tkArray: Result := 'an array';
    TTomlKind.tkTable: Result := 'a table';
  else
    Result := 'a date-time';
  end;
end;

function TTomlValue.AsString: string;
begin
  raise Mismatch('a string');
end;

function TTomlValue.AsInt64: Int64;
begin
  raise Mismatch('an integer');
end;

function TTomlValue.AsDouble: Double;
begin
  raise Mismatch('a float');
end;

function TTomlValue.AsBoolean: Boolean;
begin
  raise Mismatch('a boolean');
end;

function TTomlValue.AsDateTime: TDateTime;
begin
  raise Mismatch('a local date-time');
end;

function TTomlValue.AsInstant: TInstant;
begin
  raise Mismatch('an offset date-time');
end;

function TTomlValue.AsArray: TTomlArray;
begin
  if Kind <> TTomlKind.tkArray then
    raise Mismatch('an array');
  Result := TTomlArray(Self);
end;

function TTomlValue.AsTable: TTomlTable;
begin
  if Kind <> TTomlKind.tkTable then
    raise Mismatch('a table');
  Result := TTomlTable(Self);
end;

function TTomlValue.ToToml: string;
begin
  var Text := Default(TTomlText);
  if Kind = TTomlKind.tkTable then
    TomlDocument(TTomlTable(Self), '', Text)
  else
    TomlInline(Self, Text);
  Result := Text.ToString;
end;

function TTomlValue.ToString: string;
begin
  Result := ToToml;
end;

{ TTomlString }

constructor TTomlString.Create(const AValue: string);
begin
  inherited Create;
  FValue := AValue;
end;

function TTomlString.Kind: TTomlKind;
begin
  Result := TTomlKind.tkString;
end;

function TTomlString.AsString: string;
begin
  Result := FValue;
end;

{ TTomlInteger }

constructor TTomlInteger.Create(AValue: Int64);
begin
  inherited Create;
  FValue := AValue;
end;

function TTomlInteger.Kind: TTomlKind;
begin
  Result := TTomlKind.tkInteger;
end;

function TTomlInteger.AsInt64: Int64;
begin
  Result := FValue;
end;

function TTomlInteger.AsDouble: Double;
begin
  Result := FValue;
end;

{ TTomlFloat }

constructor TTomlFloat.Create(AValue: Double);
begin
  inherited Create;
  FValue := AValue;
end;

function TTomlFloat.Kind: TTomlKind;
begin
  Result := TTomlKind.tkFloat;
end;

function TTomlFloat.AsDouble: Double;
begin
  Result := FValue;
end;

{ TTomlBoolean }

constructor TTomlBoolean.Create(AValue: Boolean);
begin
  inherited Create;
  FValue := AValue;
end;

function TTomlBoolean.Kind: TTomlKind;
begin
  Result := TTomlKind.tkBoolean;
end;

function TTomlBoolean.AsBoolean: Boolean;
begin
  Result := FValue;
end;

{ TTomlDateTime }

// The days of the month in the proleptic Gregorian calendar (the year 0 is a leap year).
function TomlDaysInMonth(Year, Month: Integer): Integer;
begin
  case Month of
    4, 6, 9, 11: Result := 30;
    2:
      if ((Year mod 4 = 0) and (Year mod 100 <> 0)) or (Year mod 400 = 0) then
        Result := 29
      else
        Result := 28;
  else
    Result := 31;
  end;
end;

constructor TTomlDateTime.Create(
  AKind: TTomlDateTimeKind;
  AYear, AMonth, ADay, AHour, AMinute, ASecond: Integer;
  ANanosecond: Integer;
  AOffsetMinutes: Integer
);
begin
  inherited Create;
  FDateTimeKind := AKind;
  if AKind <> TTomlDateTimeKind.dkLocalTime then
  begin
    if (AYear < 0) or (AYear > 9999) or (AMonth < 1) or (AMonth > 12) or (ADay < 1) or
        (ADay > TomlDaysInMonth(AYear, AMonth)) then
      raise EArgumentException.Create(
        'invalid TOML date ' + IntToStr(AYear) + '-' +
            IntToStr(AMonth) + '-' + IntToStr(ADay)
      );
    FYear := AYear;
    FMonth := AMonth;
    FDay := ADay;
  end;
  if AKind <> TTomlDateTimeKind.dkLocalDate then
  begin
    if (AHour < 0) or (AHour > 23) or (AMinute < 0) or (AMinute > 59) or (ASecond < 0) or
        (ASecond > 59) or (ANanosecond < 0) or (ANanosecond > 999999999) then
      raise EArgumentException.Create(
        'invalid TOML time ' + IntToStr(AHour) + ':' +
            IntToStr(AMinute) + ':' + IntToStr(ASecond) + '.' + IntToStr(ANanosecond)
      );
    FHour := AHour;
    FMinute := AMinute;
    FSecond := ASecond;
    FNanosecond := ANanosecond;
  end;
  if AKind = TTomlDateTimeKind.dkOffsetDateTime then
  begin
    if (AOffsetMinutes <= -1440) or (AOffsetMinutes >= 1440) then
      raise EArgumentException.Create(
        'invalid TOML offset of ' + IntToStr(AOffsetMinutes) +
            ' minutes'
      );
    FOffsetMinutes := AOffsetMinutes;
  end;
end;

class function TTomlDateTime.FromDateTime(
  const V: TDateTime;
  AKind: TTomlDateTimeKind
): TTomlDateTime;
begin
  if AKind = TTomlDateTimeKind.dkOffsetDateTime then
    raise EArgumentException.Create('a TDateTime has no offset; use TTomlDateTime.FromInstant');
  var Y: Word := 0;
  var M: Word := 0;
  var D: Word := 0;
  var H: Word := 0;
  var Mi: Word := 0;
  var S: Word := 0;
  var Ms: Word := 0;
  DecodeDate(V, Y, M, D);
  DecodeTime(V, H, Mi, S, Ms);
  if (AKind <> TTomlDateTimeKind.dkLocalTime) and ((Y < 1) or (Y > 9999)) then
    raise EArgumentException.Create('the date is outside the years 1 to 9999');
  Result := TTomlDateTime.Create(AKind, Y, M, D, H, Mi, S, Ms * 1000000);
end;

class function TTomlDateTime.FromInstant(
  const V: TInstant;
  AOffsetMinutes: Integer
): TTomlDateTime;
begin
  if (AOffsetMinutes <= -1440) or (AOffsetMinutes >= 1440) then
    raise EArgumentException.Create(
      'invalid TOML offset of ' + IntToStr(AOffsetMinutes) +
          ' minutes'
    );
  // The wall-clock time at the offset, as days since 1970-01-01 and nanoseconds in the day
  var Nanos := V.ToUnixNanos;
  var Days := Nanos div TomlNanosPerDay;
  var InDay := Nanos mod TomlNanosPerDay;
  if InDay < 0 then
  begin
    Dec(Days);
    InDay := InDay + TomlNanosPerDay;
  end;
  InDay := InDay + Int64(AOffsetMinutes) * 60000000000;
  if InDay < 0 then
  begin
    Dec(Days);
    InDay := InDay + TomlNanosPerDay;
  end
  else if InDay >= TomlNanosPerDay then
  begin
    Inc(Days);
    InDay := InDay - TomlNanosPerDay;
  end;
  var Y: Word := 0;
  var M: Word := 0;
  var D: Word := 0;
  DecodeDate(Days + TomlUnixEpoch, Y, M, D);
  var Seconds := InDay div 1000000000;
  Result := TTomlDateTime.Create(
    TTomlDateTimeKind.dkOffsetDateTime,
    Y,
    M,
    D,
    Seconds div 3600,
    Seconds div 60 mod 60,
    Seconds mod 60,
    InDay mod 1000000000,
    AOffsetMinutes
  );
end;

function TTomlDateTime.Kind: TTomlKind;
begin
  Result := TTomlKind.tkDateTime;
end;

function TTomlDateTime.KindName: string;
begin
  case FDateTimeKind of
    TTomlDateTimeKind.dkOffsetDateTime: Result := 'an offset date-time';
    TTomlDateTimeKind.dkLocalDateTime: Result := 'a local date-time';
    TTomlDateTimeKind.dkLocalDate: Result := 'a local date';
  else
    Result := 'a local time';
  end;
end;

function TTomlDateTime.AsDateTime: TDateTime;
begin
  if FDateTimeKind = TTomlDateTimeKind.dkOffsetDateTime then
    raise Mismatch('a local date-time');
  Result := 0;
  if FDateTimeKind <> TTomlDateTimeKind.dkLocalTime then
  begin
    if FYear = 0 then
      raise ETomlError.Create('the year 0 is outside the range of TDateTime');
    Result := EncodeDate(FYear, FMonth, FDay);
  end;
  if FDateTimeKind <> TTomlDateTimeKind.dkLocalDate then
    Result := Result + EncodeTime(FHour, FMinute, FSecond, FNanosecond div 1000000);
end;

function TTomlDateTime.AsInstant: TInstant;
begin
  if FDateTimeKind <> TTomlDateTimeKind.dkOffsetDateTime then
    raise Mismatch('an offset date-time');
  // TInstant holds the nanoseconds since 1970 in an Int64 (the years 1677 to 2262)
  if (FYear < 1677) or (FYear > 2262) then
    raise ETomlError.Create(TomlDateTimeText(Self) + ' is outside the range of TInstant');
  var Days := Int64(Trunc(EncodeDate(FYear, FMonth, FDay))) - TomlUnixEpoch;
  var Seconds := Days * 86400 + FHour * 3600 + FMinute * 60 + FSecond - Int64(FOffsetMinutes) * 60;
  if (Seconds <= -9223372036) or (Seconds >= 9223372036) then
    raise ETomlError.Create(TomlDateTimeText(Self) + ' is outside the range of TInstant');
  Result := TInstant.FromUnixSeconds(Seconds).AddNanos(FNanosecond);
end;

{ TTomlArray }

function TTomlArray.TEnumerator.GetCurrent: TTomlValue;
begin
  Result := FArray.FItems[FIndex];
end;

function TTomlArray.TEnumerator.MoveNext: Boolean;
begin
  Inc(FIndex);
  Result := FIndex < FArray.FCount;
end;

constructor TTomlArray.Create;
begin
  inherited Create;
end;

function TTomlArray.Kind: TTomlKind;
begin
  Result := TTomlKind.tkArray;
end;

procedure TTomlArray.CheckIndex(Index, Limit: Integer);
begin
  if (Index < 0) or (Index >= Limit) then
    raise EArgumentOutOfRangeException.Create(
      'index ' + IntToStr(Index) +
          ' is out of the bounds of the TOML array'
    );
end;

function TTomlArray.GetItem(Index: Integer): TTomlValue;
begin
  CheckIndex(Index, FCount);
  Result := FItems[Index];
end;

procedure TTomlArray.SetItem(Index: Integer; const V: TTomlValue);
begin
  CheckIndex(Index, FCount);
  if V = nil then
    raise EArgumentException.Create('a TOML array cannot hold nil');
  FItems[Index] := V;
end;

procedure TTomlArray.Add(const V: TTomlValue);
begin
  Insert(FCount, V);
end;

procedure TTomlArray.Insert(Index: Integer; const V: TTomlValue);
begin
  CheckIndex(Index, FCount + 1);
  if V = nil then
    raise EArgumentException.Create('a TOML array cannot hold nil');
  if FCount = Length(FItems) then
    SetLength(FItems, FCount * 2 + 4);
  for var I := FCount downto Index + 1 do
    FItems[I] := FItems[I - 1];
  FItems[Index] := V;
  Inc(FCount);
end;

procedure TTomlArray.Delete(Index: Integer);
begin
  CheckIndex(Index, FCount);
  for var I := Index to FCount - 2 do
    FItems[I] := FItems[I + 1];
  Dec(FCount);
  FItems[FCount] := nil;
end;

function TTomlArray.GetEnumerator: TEnumerator;
begin
  Result := Default(TEnumerator);
  Result.FArray := Self;
  Result.FIndex := -1;
end;

{ TTomlTable }

function TTomlTable.TEnumerator.GetCurrent: TTomlPair;
begin
  Result := Default(TTomlPair);
  Result.Key := FTable.FKeys[FIndex];
  Result.Value := FTable.FValues[FIndex];
end;

function TTomlTable.TEnumerator.MoveNext: Boolean;
begin
  Inc(FIndex);
  Result := FIndex < FTable.FCount;
end;

constructor TTomlTable.Create;
begin
  inherited Create;
end;

destructor TTomlTable.Destroy;
begin
  FIndex.Free;
  inherited Destroy;
end;

function TTomlTable.Kind: TTomlKind;
begin
  Result := TTomlKind.tkTable;
end;

// The position of Key, or -1; a table of more than 8 keys looks it up in an index.
function TTomlTable.Find(const Key: string): Integer;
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

function TTomlTable.GetValue(const Key: string): TTomlValue;
begin
  var I := Find(Key);
  if I < 0 then
    Result := nil
  else
    Result := FValues[I];
end;

procedure TTomlTable.SetValue(const Key: string; const V: TTomlValue);
begin
  if V = nil then
    raise EArgumentException.Create('a TOML table cannot hold nil');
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

function TTomlTable.GetKey(Index: Integer): string;
begin
  if (Index < 0) or (Index >= FCount) then
    raise EArgumentOutOfRangeException.Create(
      'index ' + IntToStr(Index) +
          ' is out of the bounds of the TOML table'
    );
  Result := FKeys[Index];
end;

function TTomlTable.GetPair(Index: Integer): TTomlPair;
begin
  Result := Default(TTomlPair);
  Result.Key := GetKey(Index);
  Result.Value := FValues[Index];
end;

function TTomlTable.ContainsKey(const Key: string): Boolean;
begin
  Result := Find(Key) >= 0;
end;

function TTomlTable.TryGetValue(const Key: string; out V: TTomlValue): Boolean;
begin
  V := GetValue(Key);
  Result := V <> nil;
end;

function TTomlTable.Remove(const Key: string): Boolean;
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

function TTomlTable.GetEnumerator: TEnumerator;
begin
  Result := Default(TEnumerator);
  Result.FTable := Self;
  Result.FIndex := -1;
end;
