{ TJSONValueSerialWriter }

constructor TJSONValueSerialWriter.Create(const Options: TSerialOptions);
begin
  inherited Create(Options);
end;

procedure TJSONValueSerialWriter.InvalidCall(const Reason: string);
begin
  raise ESerializationError.Create(
    [
      TSerialError.Create(
        Path,
        TSerialErrorKind.sekInvalidValue,
        'invalid writer call: ' + Reason
      )
    ]
  );
end;

// Puts V where the next value goes: the top-level value, the value of the name just written,
// or the next element.
procedure TJSONValueSerialWriter.Add(const V: TJSONValue);
begin
  if FDepth = 0 then
  begin
    if FDone then
      InvalidCall('the top-level value is already written');
    FRoot := V;
    FDone := True;
    Exit;
  end;
  var Top := FStack[FDepth - 1];
  if Top is TJSONObject then
  begin
    if FNames[FDepth - 1] = '' then
      InvalidCall('a value in an object follows its name');
    // The name is kept with a mark in front, so that an empty name is told from none
    TJSONObject(Top).AddPair(Copy(FNames[FDepth - 1], 2, Length(FNames[FDepth - 1]) - 1), V);
    FNames[FDepth - 1] := '';
  end
  else
    TJSONArray(Top).AddElement(V);
end;

procedure TJSONValueSerialWriter.Push(const V: TJSONValue);
begin
  Add(V);
  if FDepth = Length(FStack) then
  begin
    SetLength(FStack, FDepth * 2 + 4);
    SetLength(FNames, FDepth * 2 + 4);
  end;
  FStack[FDepth] := V;
  FNames[FDepth] := '';
  Inc(FDepth);
end;

procedure TJSONValueSerialWriter.Pop(IsObject: Boolean);
begin
  if (FDepth = 0) or ((FStack[FDepth - 1] is TJSONObject) <> IsObject) then
  begin
    if IsObject then
      InvalidCall('there is no object to end')
    else
      InvalidCall('there is no array to end');
  end;
  if FNames[FDepth - 1] <> '' then
    InvalidCall('a name is written without its value');
  Dec(FDepth);
  FStack[FDepth] := nil;
end;

procedure TJSONValueSerialWriter.BeginObject(const TypeName: string);
begin
  CheckDepth;
  Push(TJSONObject.Create);
  Opened(True);
end;

procedure TJSONValueSerialWriter.WriteName(const Name: string);
begin
  if (FDepth = 0) or not (FStack[FDepth - 1] is TJSONObject) then
    InvalidCall('a name is written only in an object');
  if FNames[FDepth - 1] <> '' then
    InvalidCall('a name is written without its value');
  FNames[FDepth - 1] := '.' + Name;
  Named(Name);
end;

procedure TJSONValueSerialWriter.EndObject;
begin
  Pop(True);
  Closed;
end;

procedure TJSONValueSerialWriter.BeginArray(Count: Int64);
begin
  CheckDepth;
  Push(TJSONArray.Create);
  Opened(False);
end;

procedure TJSONValueSerialWriter.EndArray;
begin
  Pop(False);
  Closed;
end;

procedure TJSONValueSerialWriter.WriteNull;
begin
  Add(TJSONNull.Create);
  Written;
end;

procedure TJSONValueSerialWriter.WriteBoolean(V: Boolean);
begin
  if V then
    Add(TJSONTrue.Create)
  else
    Add(TJSONFalse.Create);
  Written;
end;

procedure TJSONValueSerialWriter.AddNumber(const Text: string);
begin
  Add(TJSONNumber.Create(Text));
  Written;
end;

procedure TJSONValueSerialWriter.WriteInt64(V: Int64);
begin
  if Options.LargeIntegersAsString and ((V > JsonSafeInteger) or (V < -JsonSafeInteger)) then
    WriteString(IntToStr(V))
  else
    AddNumber(IntToStr(V));
end;

procedure TJSONValueSerialWriter.WriteUInt64(V: UInt64);
begin
  if Options.LargeIntegersAsString and (V > JsonSafeInteger) then
    WriteString(IntToStr(V))
  else
    AddNumber(IntToStr(V));
end;

// A Double or Single with the digits TJsonTextWriter writes; NaN and the infinities as for
// TJsonSerialWriter.
procedure TJSONValueSerialWriter.AddReal(V: Double; IsSingle: Boolean);
begin
  if IsNan(V) or IsInfinite(V) then
  begin
    var Name := 'NaN';
    if IsInfinite(V) and (V > 0) then
      Name := 'Infinity'
    else if IsInfinite(V) then
      Name := '-Infinity';
    if not Options.FloatSpecials then
      Fail(TSerialErrorKind.sekInvalidValue, Name + ' cannot be written as a JSON number');
    WriteString(Name);
    Exit;
  end;
  var Digits := TJsonTextWriter.Create;
  if IsSingle then
    Digits.WriteValue(Single(V))
  else
    Digits.WriteValue(V);
  AddNumber(Digits.ToString);
end;

procedure TJSONValueSerialWriter.WriteDouble(V: Double);
begin
  AddReal(V, False);
end;

procedure TJSONValueSerialWriter.WriteSingle(V: Single);
begin
  AddReal(V, True);
end;

procedure TJSONValueSerialWriter.WriteCurrency(V: Currency);
begin
  var Digits := TJsonTextWriter.Create;
  Digits.WriteValue(V);
  AddNumber(Digits.ToString);
end;

procedure TJSONValueSerialWriter.WriteString(const V: string);
begin
  Add(TJSONString.Create(V));
  Written;
end;

procedure TJSONValueSerialWriter.WriteBytes(const V: TBytes);
begin
  WriteString(TNetEncoding.Base64.EncodeBytesToString(V));
end;

procedure TJSONValueSerialWriter.WriteDateTime(V: TDateTime);
begin
  WriteString(DateTimeText(V));
end;

procedure TJSONValueSerialWriter.WriteInstant(V: TInstant);
begin
  WriteString(V.ToString);
end;

procedure TJSONValueSerialWriter.WriteEnum(const Name: string; Ordinal: Int64);
begin
  WriteString(Name);
end;

procedure TJSONValueSerialWriter.WriteNumber(const Text: string);
begin
  var Number: TJSONNumber := nil;
  try
    Number := TJSONNumber.Create(Text);
  except
    on E: EJSONException do
      Exception.RaiseOuterException(
        ESerializationError.Create(
          [
            TSerialError.Create(
              Path,
              TSerialErrorKind.sekInvalidValue,
              'invalid writer call: ' + E.Message
            )
          ]
        )
      );
  end;
  Add(Number);
  Written;
end;

function TJSONValueSerialWriter.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfJson;
end;

function TJSONValueSerialWriter.Value: TJSONValue;
begin
  if FDone and (FDepth = 0) then
    Result := FRoot
  else
    Result := nil;
end;

{ TJSONValueSerialReader }

// The tokens of the JSON text of a tree, in order.
procedure JsonDomTokens(
  const V: TJSONValue;
  var Tokens: TArray<TJsonSerialReader.TToken>;
  var Count: Integer
);
  procedure Put(Kind: TJsonToken; const Text: string);
  begin
    if Count = Length(Tokens) then
      SetLength(Tokens, Count * 2 + 16);
    Tokens[Count].Kind := Kind;
    Tokens[Count].Text := Text;
    Inc(Count);
  end;

begin
  if (V = nil) or (V is TJSONNull) then
    Put(TJsonToken.Null, 'null')
  else if V is TJSONBool then
  begin
    if TJSONBool(V).AsBoolean then
      Put(TJsonToken.&Boolean, 'true')
    else
      Put(TJsonToken.&Boolean, 'false');
  end
  else if V is TJSONNumber then
  begin
    var Text := V.Value;
    if (Pos('.', Text) > 0) or (Pos('e', Text) > 0) or (Pos('E', Text) > 0) then
      Put(TJsonToken.Float, Text)
    else
      Put(TJsonToken.&Integer, Text);
  end
  else if V is TJSONString then
    Put(TJsonToken.&String, V.Value)
  else if V is TJSONArray then
  begin
    Put(TJsonToken.StartArray, '');
    for var E in TJSONArray(V) do
      JsonDomTokens(E, Tokens, Count);
    Put(TJsonToken.EndArray, '');
  end
  else
  begin
    Put(TJsonToken.StartObject, '');
    for var P in TJSONObject(V) do
    begin
      Put(TJsonToken.PropertyName, P.JsonString.Value);
      JsonDomTokens(P.JsonValue, Tokens, Count);
    end;
    Put(TJsonToken.EndObject, '');
  end;
end;

constructor TJSONValueSerialReader.Create(
  const Value: TJSONValue;
  const Options: TSerialOptions
);
begin
  inherited CreateTokens(Options);
  var Count := 0;
  JsonDomTokens(Value, FTokens, Count);
  SetLength(FTokens, Count);
end;

procedure TJSONValueSerialReader.ReadToken;
begin
  if FNext < Length(FTokens) then
  begin
    FCurrentKind := FTokens[FNext].Kind;
    FCurrentText := FTokens[FNext].Text;
    FTokens[FNext] := Default(TJsonSerialReader.TToken);
    Inc(FNext);
  end
  else
  begin
    FCurrentKind := TJsonToken.None;
    FCurrentText := '';
  end;
end;

{ TJsonDom }

class procedure TJsonDom.WriteValue(const W: TSerialWriter; const V: TJSONValue);
begin
  if (V = nil) or (V is TJSONNull) then
    W.WriteNull
  else if V is TJSONBool then
    W.WriteBoolean(TJSONBool(V).AsBoolean)
  else if V is TJSONNumber then
    W.WriteNumber(V.Value)
  else if V is TJSONString then
    W.WriteString(V.Value)
  else if V is TJSONArray then
  begin
    var A := TJSONArray(V);
    W.BeginArray(A.Count);
    for var E in A do
      WriteValue(W, E);
    W.EndArray;
  end
  else
  begin
    W.BeginObject('TJSONObject');
    for var P in TJSONObject(V) do
    begin
      W.WriteName(P.JsonString.Value);
      WriteValue(W, P.JsonValue);
    end;
    W.EndObject;
  end;
end;

// The kind of a value as the errors name it.
function JsonDomKindText(Kind: TSerialKind): string;
begin
  case Kind of
    TSerialKind.skObject: Result := 'an object';
    TSerialKind.skArray: Result := 'an array';
    TSerialKind.skString: Result := 'a string';
    TSerialKind.skNumber: Result := 'a number';
    TSerialKind.skBoolean: Result := 'a boolean';
  else
    Result := 'null';
  end;
end;

// The tree of the next value (a value read is always of its kind).
function JsonDomRead(const R: TSerialReader): TJSONValue;
begin
  case R.Peek of
    TSerialKind.skNull:
    begin
      R.TryReadNull;
      Result := TJSONNull.Create;
    end;
    TSerialKind.skBoolean:
    begin
      var B: Boolean;
      R.ReadBoolean(B);
      if B then
        Result := TJSONTrue.Create
      else
        Result := TJSONFalse.Create;
    end;
    TSerialKind.skNumber:
    begin
      var Text: string;
      R.ReadNumberText(Text);
      Result := TJSONNumber.Create(Text);
    end;
    TSerialKind.skString:
    begin
      var S: string;
      R.ReadString(S);
      Result := TJSONString.Create(S);
    end;
    TSerialKind.skArray:
    begin
      var A := TJSONArray.Create;
      R.BeginArray;
      while R.NextElement do
        A.AddElement(JsonDomRead(R));
      Result := A;
    end;
  else
    begin
      var O := TJSONObject.Create;
      R.BeginObject;
      var Name: string;
      while R.NextName(Name) do
        O.AddPair(Name, JsonDomRead(R));
      Result := O;
    end;
  end;
end;

class function TJsonDom.ReadValue(
  const R: TSerialReader;
  StaticClass: TClass;
  out V: TJSONValue
): Boolean;
begin
  V := nil;
  var Kind := R.Peek;
  var Expected := '';
  if StaticClass.InheritsFrom(TJSONObject) and (Kind <> TSerialKind.skObject) then
    Expected := 'an object'
  else if StaticClass.InheritsFrom(TJSONArray) and (Kind <> TSerialKind.skArray) then
    Expected := 'an array'
  else if StaticClass.InheritsFrom(TJSONString) and (Kind <> TSerialKind.skString) then
    Expected := 'a string'
  else if StaticClass.InheritsFrom(TJSONNumber) and (Kind <> TSerialKind.skNumber) then
    Expected := 'a number'
  else if StaticClass.InheritsFrom(TJSONBool) and (Kind <> TSerialKind.skBoolean) then
    Expected := 'a boolean'
  else if StaticClass.InheritsFrom(TJSONNull) and (Kind <> TSerialKind.skNull) then
    Expected := 'null';
  if Expected <> '' then
  begin
    R.AddError(
      TSerialErrorKind.sekTypeMismatch,
      R.Path,
      'expected ' + Expected +
          ' but found ' + JsonDomKindText(Kind)
    );
    R.Skip;
    Exit(False);
  end;
  V := JsonDomRead(R);
  Result := True;
end;

// The functions TSerialRtti calls for a member of the type TJSONValue.
procedure JsonDomRttiWrite(const W: TSerialWriter; const V: TObject);
begin
  TJsonDom.WriteValue(W, TJSONValue(V));
end;

function JsonDomRttiRead(const R: TSerialReader; StaticClass: TClass; out V: TObject): Boolean;
begin
  var J: TJSONValue;
  Result := TJsonDom.ReadValue(R, StaticClass, J);
  V := J;
end;

// Whether a value of the type is written by JsonRttiText: a record but TInstant and TValue, a
// class but an exception, or an array of them (an array of exceptions is written by the writer
// of the log, each with its stack trace).
function JsonRttiTextType(T: TRttiType): Boolean;
begin
  while T <> nil do
    case T.TypeKind of
      TTypeKind.tkRecord:
        Exit((T.Handle <> System.TypeInfo(TInstant)) and (T.Handle <> System.TypeInfo(TValue)));
      TTypeKind.tkClass:
        Exit(not T.AsInstance.MetaclassType.InheritsFrom(Exception));
      TTypeKind.tkDynArray:
        T := (T as TRttiDynamicArrayType).ElementType;
      TTypeKind.tkArray:
        T := (T as TRttiArrayType).ElementType;
    else
      Exit(False);
    end;
  Result := False;
end;

// SerialJsonText: the JSON text of V through RTTI (TSerialJsonText).
function JsonRttiText(const V: TValue; out Text: string): TSerialTextKind;
begin
  Text := '';
  var Name: string;
  if V.Kind = TTypeKind.tkClass then
  begin
    // nil and an exception are written by the writer of the log
    if not V.IsObject or (V.AsObject = nil) or (V.AsObject is Exception) then
      Exit(TSerialTextKind.stNone);
    Name := V.AsObject.ClassName;
  end
  else
  begin
    var Context := TRttiContext.Create;
    var T := Context.GetType(V.TypeInfo);
    if not JsonRttiTextType(T) then
      Exit(TSerialTextKind.stNone);
    Name := T.Name;
  end;
  try
    var Writer := TJsonTextWriter.Create;
    TSerialRtti.Write(TJsonSerialWriter.Create(Writer, TSerialOptions.Default), V);
    Text := Writer.ToString;
    Result := TSerialTextKind.stJson;
  except
    on E: ESerializationError do
    begin
      Text := Name + ' (' + E.Errors[0].Message + ')';
      Result := TSerialTextKind.stError;
    end;
    // Any other (a property getter that raises): the call of the log does not raise, but for a
    // cancellation, which goes on as from a handler
    on E: Exception do
    begin
      if (E is ECanceledError) or (E is EInterrupted) then
        raise;
      Text := Name + ' (' + E.ClassName + ': ' + E.Message + ')';
      Result := TSerialTextKind.stError;
    end;
  end;
end;

class procedure TJsonDom.UseInRtti;
begin
  TSerialRtti.JsonWrite := JsonDomRttiWrite;
  TSerialRtti.JsonRead := JsonDomRttiRead;
  SerialJsonText := JsonRttiText;
end;
