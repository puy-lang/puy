{ TDbValue }

const
  // The integer part of the largest Currency (High(Currency) is 922337203685477.5807)
  DbCurrencyWhole = 922337203685477;

// What V is, for a message: NULL, the integer 5, the real 1.5, the text 'abc', a blob of 3
// bytes.
function DbValueWhat(const V: TDbValue): string;
begin
  case V.FKind of
    TDbValueKind.dvNull: Result := 'NULL';
    TDbValueKind.dvInteger: Result := 'the integer ' + IntToStr(V.FInteger);
    TDbValueKind.dvFloat: Result := 'the real ' + FloatToStr(V.FFloat);
    TDbValueKind.dvText: Result := 'the text ' + DbShownText(V.FText);
  else
    Result := 'a blob of ' + IntToStr(Length(V.FBlob)) + ' bytes';
  end;
end;

// Raises the error of reading V as the type TypeName; Where names the column ('' for none).
procedure DbReadError(const V: TDbValue; const TypeName, Where: string);
var
  Msg: string;
begin
  Msg := 'cannot read ' + DbValueWhat(V) + ' as `' + TypeName + '`';
  if Where <> '' then
    Msg := Where + ': ' + Msg;
  raise EDbError.Create(Msg);
end;

function DbReadInt64(const V: TDbValue; const Where: string): Int64;
begin
  if V.FKind <> TDbValueKind.dvInteger then
    DbReadError(V, 'Int64', Where);
  Result := V.FInteger;
end;

function DbReadDouble(const V: TDbValue; const Where: string): Double;
begin
  case V.FKind of
    TDbValueKind.dvInteger: Result := V.FInteger;
    TDbValueKind.dvFloat: Result := V.FFloat;
  else
    DbReadError(V, 'Double', Where);
    Result := 0;
  end;
end;

function DbReadString(const V: TDbValue; const Where: string): string;
begin
  if V.FKind <> TDbValueKind.dvText then
    DbReadError(V, 'string', Where);
  Result := V.FText;
end;

function DbReadBytes(const V: TDbValue; const Where: string): TBytes;
begin
  case V.FKind of
    TDbValueKind.dvBlob: Result := V.FBlob;
    TDbValueKind.dvText: Result := TEncoding.UTF8.GetBytes(V.FText);
  else
    DbReadError(V, 'TBytes', Where);
    Result := nil;
  end;
end;

function DbReadBoolean(const V: TDbValue; const Where: string): Boolean;
begin
  if (V.FKind <> TDbValueKind.dvInteger) or (V.FInteger < 0) or (V.FInteger > 1) then
    DbReadError(V, 'Boolean', Where);
  Result := V.FInteger = 1;
end;

function DbReadCurrency(const V: TDbValue; const Where: string): Currency;
begin
  Result := 0;
  case V.FKind of
    TDbValueKind.dvInteger:
    begin
      if (V.FInteger > DbCurrencyWhole) or (V.FInteger < -DbCurrencyWhole) then
        DbReadError(V, 'Currency', Where);
      Result := V.FInteger;
    end;
    TDbValueKind.dvText:
      // The integer part may have leading zeros ('007.5'), unlike a JSON number
      if not TSerialRules.TryDecimalToCurrency(V.FText, True, Result) then
        DbReadError(V, 'Currency', Where);
  else
    DbReadError(V, 'Currency', Where);
  end;
end;

function DbReadDateTime(const V: TDbValue; const Where: string): TDateTime;
var
  S: string;
begin
  Result := 0;
  if V.FKind <> TDbValueKind.dvText then
    DbReadError(V, 'TDateTime', Where);
  // The space SQLite writes between the date and the time, or the T of ISO 8601
  S := V.FText;
  if (Length(S) > 10) and (S[11] = ' ') then
    S[11] := 'T';
  if not TSerialRules.TryStringToDateTime(S, Result) then
    DbReadError(V, 'TDateTime', Where);
end;

function DbReadInstant(const V: TDbValue; const Where: string): TInstant;
begin
  Result := TInstant.FromUnixNanos(0);
  if (V.FKind <> TDbValueKind.dvText) or not TInstant.TryParse(V.FText, Result) then
    DbReadError(V, 'TInstant', Where);
end;

function DbReadGuid(const V: TDbValue; const Where: string): TGUID;
begin
  Result := Default(TGUID);
  if (V.FKind <> TDbValueKind.dvText) or not TSerialRules.TryStringToGuid(V.FText, Result) then
    DbReadError(V, 'TGUID', Where);
end;

class function TDbValue.Null: TDbValue;
begin
  Result := Default(TDbValue);
end;

class function TDbValue.FromInt64(V: Int64): TDbValue;
begin
  Result := Default(TDbValue);
  Result.FKind := TDbValueKind.dvInteger;
  Result.FInteger := V;
end;

class function TDbValue.FromDouble(V: Double): TDbValue;
begin
  if V <> V then
    raise EDbError.Create('NaN cannot be stored in a database');
  Result := Default(TDbValue);
  Result.FKind := TDbValueKind.dvFloat;
  Result.FFloat := V;
end;

class function TDbValue.FromText(const V: string): TDbValue;
begin
  Result := Default(TDbValue);
  Result.FKind := TDbValueKind.dvText;
  Result.FText := V;
end;

class function TDbValue.FromBlob(const V: TBytes): TDbValue;
begin
  Result := Default(TDbValue);
  Result.FKind := TDbValueKind.dvBlob;
  Result.FBlob := V;
end;

class function TDbValue.FromBoolean(V: Boolean): TDbValue;
begin
  Result := FromInt64(Ord(V));
end;

class function TDbValue.FromCurrency(V: Currency): TDbValue;
begin
  // Up to 4 decimals without the zeros at the end (12.5, -0.0001, 100)
  Result := FromText(TValue.From<Currency>(V).ToString);
end;

class function TDbValue.FromDateTime(V: TDateTime): TDbValue;
var
  S: string;
begin
  try
    S := TSerialRules.DateTimeToString(V);
  except
    on E: ESerializationError do
      raise EDbError.Create(
        'the date and time ' + FloatToStr(V) +
            ' is outside the years 1 to 9999'
      );
  end;
  // The form the date and time functions of SQLite read: a space between the date and the time
  S[11] := ' ';
  Result := FromText(S);
end;

class function TDbValue.FromInstant(const V: TInstant): TDbValue;
begin
  Result := FromText(V.ToString);
end;

class function TDbValue.FromGUID(const V: TGUID): TDbValue;
begin
  Result := FromText(TSerialRules.GuidToString(V));
end;

class function TDbValue.FromValue(const V: TValue): TDbValue;
const
  // Fields of a type entry (RttiTypeField; docs/spec/bytecode.md 2.24)
  FieldName = 2;
begin
  case V.Kind of
    TTypeKind.tkUnknown:
      Exit(Null);
    TTypeKind.tkInteger:
      Exit(FromInt64(V.AsInt64));
    TTypeKind.tkInt64:
    begin
      if (V.TypeInfo = System.TypeInfo(UInt64)) and (V.AsOrdinal < 0) then
        raise EDbError.Create(
          'the UInt64 value ' + V.ToString +
              ' does not fit in a database integer'
        );
      Exit(FromInt64(V.AsInt64));
    end;
    TTypeKind.tkFloat:
      if V.TypeInfo = System.TypeInfo(Currency) then
        Exit(FromCurrency(V.AsCurrency))
        // The distinct types of Double for dates and times are text, as FromDateTime makes them
      else if (V.TypeInfo = System.TypeInfo(TDateTime)) or (V.TypeInfo = System.TypeInfo(TDate)) or
          (V.TypeInfo = System.TypeInfo(TTime)) then
        Exit(FromDateTime(V.AsExtended))
      else
        Exit(FromDouble(V.AsExtended));
    TTypeKind.tkWChar:
      Exit(FromText(Chr(Integer(V.AsOrdinal))));
    TTypeKind.tkUString, TTypeKind.tkLString:
      Exit(FromText(V.AsString));
    TTypeKind.tkEnumeration:
    begin
      if V.TypeInfo = System.TypeInfo(Boolean) then
        Exit(FromBoolean(V.AsBoolean));
      // Follow a subrange's base to the enumerated type with its attributes, as the conversion
      // does.
      var Ctx := Default(TRttiContext);
      if Ctx.GetType(TSerialRules.OrdinalRoot(V.TypeInfo)).HasAttribute<
        SerialAsOrdinalAttribute
      > then
        Exit(FromInt64(V.AsOrdinal));
      Exit(FromText(V.ToString));
    end;
    TTypeKind.tkDynArray:
      if V.IsType<TBytes> then
        Exit(FromBlob(V.AsType<TBytes>));
    TTypeKind.tkRecord:
    begin
      if V.IsType<TDbValue> then
        Exit(V.AsType<TDbValue>)
      else if V.IsType<TInstant> then
        Exit(FromInstant(V.AsType<TInstant>))
      else if V.IsType<TGUID> then
        Exit(FromGUID(V.AsType<TGUID>));
      var Ctx := Default(TRttiContext);
      var T := Ctx.GetType(V.TypeInfo);
      if T.GenericDefinitionName = 'System.Nullable' then
      begin
        if not T.GetProperty('HasValue').GetValue(V).AsBoolean then
          Exit(Null);
        Exit(FromValue(T.GetProperty('Value').GetValue(V)));
      end;
    end;
  end;
  raise EDbError.Create(
    'a value of type `' +
        RttiName(Integer(RttiTypeField(V.TypeInfo, FieldName, 0))) +
        '` cannot be given to a database'
  );
end;

function TDbValue.IsNull: Boolean;
begin
  Result := FKind = TDbValueKind.dvNull;
end;

function TDbValue.AsInt64: Int64;
begin
  Result := DbReadInt64(Self, '');
end;

function TDbValue.AsDouble: Double;
begin
  Result := DbReadDouble(Self, '');
end;

function TDbValue.AsString: string;
begin
  Result := DbReadString(Self, '');
end;

function TDbValue.AsBytes: TBytes;
begin
  Result := DbReadBytes(Self, '');
end;

function TDbValue.AsBoolean: Boolean;
begin
  Result := DbReadBoolean(Self, '');
end;

function TDbValue.AsCurrency: Currency;
begin
  Result := DbReadCurrency(Self, '');
end;

function TDbValue.AsDateTime: TDateTime;
begin
  Result := DbReadDateTime(Self, '');
end;

function TDbValue.AsInstant: TInstant;
begin
  Result := DbReadInstant(Self, '');
end;

function TDbValue.AsGUID: TGUID;
begin
  Result := DbReadGuid(Self, '');
end;

function TDbValue.ToString: string;
const
  Hex = '0123456789abcdef';
var
  I: Integer;
begin
  case FKind of
    TDbValueKind.dvNull: Result := 'NULL';
    TDbValueKind.dvInteger: Result := IntToStr(FInteger);
    TDbValueKind.dvFloat: Result := FloatToStr(FFloat);
    TDbValueKind.dvText: Result := '''' + FText + '''';
  else
    begin
      Result := 'x''';
      for I := 0 to High(FBlob) do
        Result := Result + Hex[FBlob[I] shr 4 + 1] + Hex[FBlob[I] and 15 + 1];
      Result := Result + '''';
    end;
  end;
end;
