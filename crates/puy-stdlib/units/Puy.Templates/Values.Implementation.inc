// The values of templates (docs/spec/stdlib/Puy.Templates/README.md chapter 4): how members and
// items are found, and how a value becomes text, a condition or a number. A value is a TValue
// after TplNormal: nil, JSON null and a Nullable<T> without a value are the empty TValue.

type
  // Why a filter or a tag cannot be carried out: the node adds the place in the template.
  TTplProblem = class(Exception)
  end;

  // A string written without escaping.
  TTplSafe = record
    Text: string;
  end;

  // What a record or a class offers, found once per type.
  TTplShape = class(TRefObject)
  public
    // The public fields and readable properties, and their names in lower case. Arrays, not a
    // dictionary: a shape lives in a global variable, and one freed by hand would need a
    // destructor.
    Names: TArray<string>;
    Members: TArray<TRttiMember>;
    // The method giving the items of a list, nil for other types.
    Items: TRttiMethod;
    // TryGetValue of a dictionary and the type of its keys, nil for other types.
    Lookup: TRttiMethod;
    KeyType: TRttiType;
    // The method ToString of a record.
    Text: TRttiMethod;
    IsNullable: Boolean;
    IsPair: Boolean;
    procedure Add(M: TRttiMember);
    // The member of a name in lower case, nil if none.
    function Member(const Name: string): TRttiMember;
  end;

  // The variable `forloop`.
  TTplForLoop = class(TRefObject)
  public
    Index: Integer;
    Count: Integer;
    Parent: TValue;
  end;

var
  // The shapes found so far, by type information number.
  GTplShapes: TArray<TTplShape>;

// Reads a decimal integer with an optional sign; False when S is not one or does not fit.
function TplReadInt64(const S: string; out N: Int64): Boolean;
begin
  N := 0;
  var First := 1;
  if (S <> '') and ((S[1] = '-') or (S[1] = '+')) then
    First := 2;
  if First > Length(S) then
    Exit(False);
  for var I := First to Length(S) do
    if (S[I] < '0') or (S[I] > '9') then
      Exit(False);
  try
    N := StrToInt64(S);
    Result := True;
  except
    // Out of range
    on EConvertError do
      Result := False;
  end;
end;

procedure TTplShape.Add(M: TRttiMember);
begin
  var Name := M.Name.ToLower;
  if Member(Name) <> nil then
    Exit;
  Names := Names + [Name];
  Members := Members + [M];
end;

function TTplShape.Member(const Name: string): TRttiMember;
begin
  for var I := 0 to High(Names) do
    if Names[I] = Name then
      Exit(Members[I]);
  Result := nil;
end;

function TplSafe(const S: string): TValue;
begin
  var R := Default(TTplSafe);
  R.Text := S;
  Result := TValue.From<TTplSafe>(R);
end;

function TplIsSafe(const V: TValue): Boolean;
begin
  Result := (V.Kind = TTypeKind.tkRecord) and V.IsType<TTplSafe>;
end;

// S, marked as safe when Safe.
function TplString(const S: string; Safe: Boolean): TValue;
begin
  if Safe then
    Result := TplSafe(S)
  else
    Result := S;
end;

// The method Name without parameters returning a value of the kind Kind, nil if none.
function TplGetter(T: TRttiType; const Name: string; Kind: TTypeKind): TRttiMethod;
begin
  for var M in T.GetMethods(Name) do
    if (M.ReturnType <> nil) and (M.ReturnType.TypeKind = Kind) and
        not M.IsClassMethod and (Length(M.GetParameters) = 0) then
      Exit(M);
  Result := nil;
end;

function TplNewShape(T: TRttiType): TTplShape;
begin
  Result := TTplShape.Create;
  // From the type to its ancestors, so that a member hides those of the ancestors
  var Level := T;
  while Level <> nil do
  begin
    for var F in Level.GetDeclaredFields do
      Result.Add(F);
    for var P in Level.GetDeclaredProperties do
      if P.IsReadable then
        Result.Add(P);
    Level := Level.BaseType;
  end;
  Result.IsNullable := T.GenericDefinitionName = 'System.Nullable';
  Result.IsPair := T.GenericDefinitionName = 'System.Generics.Collections.TPair';
  Result.Items := TplGetter(T, 'ToArray', TTypeKind.tkDynArray);
  if Result.Items = nil then
    Result.Items := TplGetter(T, 'ToStringArray', TTypeKind.tkDynArray);
  if T.IsRecord then
    Result.Text := TplGetter(T, 'ToString', TTypeKind.tkUString);
  var Base := T;
  while Base <> nil do
  begin
    if Base.GenericDefinitionName = 'System.Generics.Collections.TDictionary' then
    begin
      Result.Lookup := Base.GetMethod('TryGetValue');
      Result.KeyType := Base.GetGenericArguments[0];
      Break;
    end;
    Base := Base.BaseType;
  end;
end;

// The shape of the type of V, a record or an object.
function TplShape(const V: TValue): TTplShape;
begin
  var P := V.TypeInfo;
  var N := TypeInfoNumber(P);
  if N >= Length(GTplShapes) then
    SetLength(GTplShapes, N * 2 + 16);
  Result := GTplShapes[N];
  if Result = nil then
  begin
    Result := TplNewShape(TRttiContext.Create.GetType(P));
    GTplShapes[N] := Result;
  end;
end;

function TplReadMember(M: TRttiMember; const V: TValue): TValue;
begin
  if M is TRttiField then
    Result := TRttiField(M).GetValue(V)
  else
    Result := TRttiProperty(M).GetValue(V);
end;

// The value of a JSON scalar; objects and arrays stay as they are.
function TplJsonValue(J: TJSONValue): TValue;
begin
  if J.Null then
    Result := TValue.Empty
  else if J is TJSONString then
    Result := J.Value
  else if J is TJSONBool then
    Result := TJSONBool(J).AsBoolean
  else if J is TJSONNumber then
  begin
    var N: Int64 := 0;
    if TplReadInt64(J.Value, N) then
      Result := N
    else
      Result := TJSONNumber(J).AsDouble;
  end
  else
    Result := J;
end;

function TplNormal(const V: TValue): TValue;
begin
  Result := V;
  case V.Kind of
    TTypeKind.tkClass:
      if V.IsEmpty then
        Result := TValue.Empty
      else if V.AsObject is TJSONValue then
        Result := TplJsonValue(TJSONValue(V.AsObject));
    TTypeKind.tkInterface, TTypeKind.tkClassRef, TTypeKind.tkPointer:
      if V.IsEmpty then
        Result := TValue.Empty;
    TTypeKind.tkWChar, TTypeKind.tkLString:
      Result := V.AsString;
    TTypeKind.tkRecord:
      if not TplIsSafe(V) then
      begin
        var Shape := TplShape(V);
        if Shape.IsNullable then
        begin
          if TplReadMember(Shape.Member('hasvalue'), V).AsBoolean then
            Result := TplNormal(TplReadMember(Shape.Member('value'), V))
          else
            Result := TValue.Empty;
        end;
      end;
  end;
end;

function TplIsDateTime(const V: TValue): Boolean;
begin
  Result := (V.Kind = TTypeKind.tkFloat) and
      (V.IsType<TDateTime> or V.IsType<TDate> or V.IsType<TTime>);
end;

function TplToText(const V: TValue): string;
begin
  case V.Kind of
    TTypeKind.tkUnknown:
      Result := '';
    TTypeKind.tkUString:
      Result := V.AsString;
    TTypeKind.tkFloat:
      if V.IsType<TDateTime> then
        Result := DateTimeToStr(V.AsType<TDateTime>)
      else if V.IsType<TDate> then
        Result := DateToStr(V.AsType<TDate>)
      else if V.IsType<TTime> then
        Result := TimeToStr(V.AsType<TTime>)
      else
        Result := V.ToString;
    TTypeKind.tkClass:
      if V.IsEmpty then
        Result := ''
      else if V.AsObject is TJSONValue then
        Result := TJSONValue(V.AsObject).ToJSON
      else
        Result := V.AsObject.ToString;
    TTypeKind.tkRecord:
      if TplIsSafe(V) then
        Result := V.AsType<TTplSafe>.Text
      else if TplShape(V).Text <> nil then
        Result := TplShape(V).Text.Invoke(V, []).AsString
      else
        Result := V.ToString;
  else
    Result := V.ToString;
  end;
end;

const
  // The largest finite Double
  TplMaxDouble = 1.7976931348623157E308;
  TplHtmlSpecial: array[0..4] of Char = ('&', '<', '>', '"', '''');

function TplEscape(const S: string): string;
begin
  var At := S.IndexOfAny(TplHtmlSpecial);
  if At < 0 then
    Exit(S);
  Result := '';
  var From := 0;
  while At >= 0 do
  begin
    Result := Result + S.Substring(From, At - From);
    case S[At + 1] of
      '&': Result := Result + '&amp;';
      '<': Result := Result + '&lt;';
      '>': Result := Result + '&gt;';
      '"': Result := Result + '&quot;';
    else
      Result := Result + '&#x27;';
    end;
    From := At + 1;
    At := S.IndexOfAny(TplHtmlSpecial, From);
  end;
  Result := Result + S.Substring(From);
end;

// The text of V as it is written: escaped unless it is safe or Escaping is off.
function TplWritten(const V: TValue; Escaping: Boolean): string;
begin
  Result := TplToText(V);
  if Escaping and not TplIsSafe(V) then
    Result := TplEscape(Result);
end;

// The characters of S, a surrogate pair as one.
function TplChars(const S: string): TArray<string>;
begin
  SetLength(Result, Length(S));
  var N := 0;
  var I := 1;
  while I <= Length(S) do
  begin
    var Count := 1;
    if (I < Length(S)) and S[I].IsHighSurrogate and S[I + 1].IsLowSurrogate then
      Count := 2;
    Result[N] := Copy(S, I, Count);
    Inc(N);
    Inc(I, Count);
  end;
  SetLength(Result, N);
end;

function TplCharCount(const S: string): Integer;
begin
  Result := Length(S);
  for var I := 2 to Length(S) do
    if S[I].IsLowSurrogate and S[I - 1].IsHighSurrogate then
      Dec(Result);
end;

function TplStrings(const Items: TArray<string>): TArray<TValue>;
begin
  SetLength(Result, Length(Items));
  for var I := 0 to High(Items) do
    Result[I] := Items[I];
end;

function TplArrayItems(const V: TValue): TArray<TValue>;
begin
  SetLength(Result, V.GetArrayLength);
  for var I := 0 to High(Result) do
    Result[I] := TplNormal(V.GetArrayElement(I));
end;

// The entries of a dictionary or of a JSON object, each a TPair; False for other values.
function TplEntries(const V: TValue; out Entries: TArray<TValue>): Boolean;
begin
  Entries := [];
  Result := False;
  if (V.Kind <> TTypeKind.tkClass) or V.IsEmpty then
    Exit;
  if V.AsObject is TJSONObject then
  begin
    var J := TJSONObject(V.AsObject);
    SetLength(Entries, J.Count);
    for var I := 0 to J.Count - 1 do
      Entries[I] := TValue.From<TPair<string, TValue>>(
        TPair<string, TValue>.Create(
          J.Pairs[I].JsonString.Value,
          TplJsonValue(J.Pairs[I].JsonValue)
        )
      );
    Exit(True);
  end;
  if (V.AsObject is TJSONValue) or (V.AsObject is TTplForLoop) then
    Exit;
  var Shape := TplShape(V);
  if (Shape.Lookup = nil) or (Shape.Items = nil) then
    Exit;
  Entries := TplArrayItems(Shape.Items.Invoke(V, []));
  Result := True;
end;

function TplPairPart(const Pair: TValue; const Part: string): TValue;
begin
  Result := TplNormal(TplReadMember(TplShape(Pair).Member(Part), Pair));
end;

// What `for` walks: the items of an array, a list or a JSON array, the keys of a dictionary or a
// JSON object, the characters of a string. False for a value that has none of them.
function TplItems(const V: TValue; out Items: TArray<TValue>): Boolean;
begin
  Items := [];
  Result := True;
  case V.Kind of
    TTypeKind.tkUnknown:
      Exit;
    TTypeKind.tkArray, TTypeKind.tkDynArray:
    begin
      Items := TplArrayItems(V);
      Exit;
    end;
    TTypeKind.tkUString:
    begin
      Items := TplStrings(TplChars(V.AsString));
      Exit;
    end;
    TTypeKind.tkClass:
    begin
      if V.IsEmpty then
        Exit;
      if V.AsObject is TJSONArray then
      begin
        var J := TJSONArray(V.AsObject);
        SetLength(Items, J.Count);
        for var I := 0 to J.Count - 1 do
          Items[I] := TplJsonValue(J.Items[I]);
        Exit;
      end;
      if TplEntries(V, Items) then
      begin
        for var I := 0 to High(Items) do
          Items[I] := TplPairPart(Items[I], 'key');
        Exit;
      end;
      if V.AsObject is TTplForLoop then
        Exit(False);
    end;
    TTypeKind.tkRecord:
      if TplIsSafe(V) then
      begin
        Items := TplStrings(TplChars(TplToText(V)));
        Exit;
      end;
  else
    Exit(False);
  end;
  var Shape := TplShape(V);
  if Shape.Items = nil then
    Exit(False);
  Items := TplArrayItems(Shape.Items.Invoke(V, []));
end;

function TplList(const Items: TArray<TValue>): TValue;
begin
  Result := TValue.From<TArray<TValue>>(Items);
end;

function TplIsText(const V: TValue): Boolean;
begin
  Result := (V.Kind = TTypeKind.tkUString) or TplIsSafe(V);
end;

// The number of items or characters; False for a value without a length.
function TplLength(const V: TValue; out Count: Integer): Boolean;
begin
  Count := 0;
  if TplIsText(V) then
  begin
    Count := TplCharCount(TplToText(V));
    Exit(True);
  end;
  if V.IsArray then
  begin
    Count := V.GetArrayLength;
    Exit(True);
  end;
  if (V.Kind = TTypeKind.tkClass) and not V.IsEmpty then
  begin
    if V.AsObject is TJSONArray then
    begin
      Count := TJSONArray(V.AsObject).Count;
      Exit(True);
    end;
    if V.AsObject is TJSONObject then
    begin
      Count := TJSONObject(V.AsObject).Count;
      Exit(True);
    end;
    // The containers have a Count, read without making an array
    var M := TplShape(V).Member('count');
    if (TplShape(V).Items <> nil) and (M <> nil) then
    begin
      var N := TplReadMember(M, V);
      if N.Kind = TTypeKind.tkInteger then
      begin
        Count := N.AsInteger;
        Exit(True);
      end;
    end;
  end;
  if (V.Kind = TTypeKind.tkClass) or (V.Kind = TTypeKind.tkRecord) then
  begin
    var Items: TArray<TValue> := [];
    if TplItems(V, Items) then
    begin
      Count := Length(Items);
      Exit(True);
    end;
  end;
  Result := False;
end;

function TplIsNumber(const V: TValue): Boolean;
begin
  Result := (V.Kind = TTypeKind.tkInteger) or (V.Kind = TTypeKind.tkInt64) or
      ((V.Kind = TTypeKind.tkFloat) and not TplIsDateTime(V));
end;

// The value of an integer that fits in Int64.
function TplTryInt(const V: TValue; out N: Int64): Boolean;
begin
  N := 0;
  if (V.Kind <> TTypeKind.tkInteger) and (V.Kind <> TTypeKind.tkInt64) then
    Exit(False);
  if V.IsType<UInt64> and (V.AsType<UInt64> > UInt64(High(Int64))) then
    Exit(False);
  N := V.AsInt64;
  Result := True;
end;

function TplToDouble(const V: TValue): Double;
begin
  if V.IsType<UInt64> then
    Result := V.AsType<UInt64>
  else
    Result := V.AsExtended;
end;

function TplTrue(const V: TValue): Boolean;
begin
  if V.Kind = TTypeKind.tkUnknown then
    Exit(False);
  if V.IsType<Boolean> then
    Exit(V.AsBoolean);
  if TplIsNumber(V) then
    Exit(TplToDouble(V) <> 0);
  if TplIsText(V) then
    Exit(TplToText(V) <> '');
  var Count := 0;
  Result := not TplLength(V, Count) or (Count > 0);
end;

// Whether A and B are equal: numbers by value, strings, Booleans, dates, enumeration values (also
// with a string, by name), the same object.
function TplEqual(const A, B: TValue): Boolean;
begin
  if (A.Kind = TTypeKind.tkUnknown) or (B.Kind = TTypeKind.tkUnknown) then
    Exit(A.Kind = B.Kind);
  if TplIsNumber(A) and TplIsNumber(B) then
  begin
    var X: Int64 := 0;
    var Y: Int64 := 0;
    if TplTryInt(A, X) and TplTryInt(B, Y) then
      Result := X = Y
    else if A.IsType<Currency> and B.IsType<Currency> then
      Result := A.AsCurrency = B.AsCurrency
    else
      Result := TplToDouble(A) = TplToDouble(B);
    Exit;
  end;
  if TplIsText(A) and TplIsText(B) then
    Exit(TplToText(A) = TplToText(B));
  if TplIsDateTime(A) and TplIsDateTime(B) then
    Exit(A.AsExtended = B.AsExtended);
  if (A.Kind = TTypeKind.tkEnumeration) and not A.IsType<Boolean> and TplIsText(B) then
    Exit(SameText(A.ToString, TplToText(B)));
  if (B.Kind = TTypeKind.tkEnumeration) and not B.IsType<Boolean> and TplIsText(A) then
    Exit(SameText(B.ToString, TplToText(A)));
  if A.Kind <> B.Kind then
    Exit(False);
  case A.Kind of
    TTypeKind.tkEnumeration:
      Result := (A.TypeInfo = B.TypeInfo) and (A.AsOrdinal = B.AsOrdinal);
    TTypeKind.tkClass:
      Result := A.AsObject = B.AsObject;
    TTypeKind.tkClassRef:
      Result := A.AsClass = B.AsClass;
  else
    Result := False;
  end;
end;

const
  // What TplCompare gives for values without an order.
  TplNoOrder = 2;

function TplSign(Less, Greater: Boolean): Integer;
begin
  Result := Ord(Greater) - Ord(Less);
end;

// Compares two numbers, strings, dates or values of one enumeration: -1, 0, 1 or TplNoOrder.
function TplCompare(const A, B: TValue): Integer;
begin
  Result := TplNoOrder;
  if TplIsText(A) and TplIsText(B) then
    Exit(CompareStr(TplToText(A), TplToText(B)));
  if (TplIsNumber(A) and TplIsNumber(B)) or (TplIsDateTime(A) and TplIsDateTime(B)) then
  begin
    var X: Int64 := 0;
    var Y: Int64 := 0;
    if TplTryInt(A, X) and TplTryInt(B, Y) then
      Exit(TplSign(X < Y, X > Y));
    var P := TplToDouble(A);
    var Q := TplToDouble(B);
    // NaN has no order
    if (P < Q) or (P >= Q) then
      Result := TplSign(P < Q, P > Q);
  end
  else if (A.Kind = TTypeKind.tkEnumeration) and (A.TypeInfo = B.TypeInfo) then
    Result := TplSign(A.AsOrdinal < B.AsOrdinal, A.AsOrdinal > B.AsOrdinal);
end;

// The value of the key Name of a dictionary whose keys are strings or integers.
function TplLookupKey(
  Shape: TTplShape;
  const V: TValue;
  const Name: string;
  out Value: TValue
): Boolean;
begin
  Value := TValue.Empty;
  var Key: TValue := Name;
  var K := Shape.KeyType;
  if K.TypeKind <> TTypeKind.tkUString then
  begin
    var N: Int64 := 0;
    if ((K.TypeKind <> TTypeKind.tkInteger) and (K.TypeKind <> TTypeKind.tkInt64)) or
        not TplReadInt64(Name, N) or (K.AsOrdinal.MinValue > N) or
        ((K.AsOrdinal.MaxValue < N) and (K.AsOrdinal.MaxValue >= 0)) then
      Exit(False);
    Key := TValue.FromOrdinal(K.Handle, N);
  end;
  // The value comes back in the array (docs/spec/rtti.md 5.7)
  var Args: TArray<TValue> := [Key, TValue.Empty];
  Result := Shape.Lookup.Invoke(V, Args).AsBoolean;
  if Result then
    Value := TplNormal(Args[1]);
end;

function TplForLoopMember(L: TTplForLoop; const Name: string; out Value: TValue): Boolean;
begin
  Result := True;
  if Name = 'counter' then
    Value := L.Index + 1
  else if Name = 'counter0' then
    Value := L.Index
  else if Name = 'revcounter' then
    Value := L.Count - L.Index
  else if Name = 'revcounter0' then
    Value := L.Count - L.Index - 1
  else if Name = 'first' then
    Value := L.Index = 0
  else if Name = 'last' then
    Value := L.Index = L.Count - 1
  else if Name = 'length' then
    Value := L.Count
  else if Name = 'parentloop' then
    Value := L.Parent
  else
  begin
    Value := TValue.Empty;
    Result := False;
  end;
end;

function TplIsIndex(const Name: string; out Index: Integer): Boolean;
begin
  Index := 0;
  for var C in Name do
    if (C < '0') or (C > '9') then
      Exit(False);
  Result := TryStrToInt(Name, Index);
end;

// The part Name of V: a key, else a field or property, else `items` of a dictionary, else the
// item at an index. False when there is none.
function TplMember(const V: TValue; const Name: string; out Value: TValue): Boolean;
begin
  Value := TValue.Empty;
  var IsObject := (V.Kind = TTypeKind.tkClass) and not V.IsEmpty;
  if IsObject and (V.AsObject is TTplForLoop) then
    Exit(TplForLoopMember(TTplForLoop(V.AsObject), Name, Value));
  var IsJson := IsObject and (V.AsObject is TJSONValue);
  if IsJson and (V.AsObject is TJSONObject) then
  begin
    var P := TJSONObject(V.AsObject).Get(Name);
    if P <> nil then
    begin
      Value := TplJsonValue(P.JsonValue);
      Exit(True);
    end;
  end;
  if not IsJson and (IsObject or ((V.Kind = TTypeKind.tkRecord) and not TplIsSafe(V))) then
  begin
    var Shape := TplShape(V);
    if (Shape.Lookup <> nil) and TplLookupKey(Shape, V, Name, Value) then
      Exit(True);
    var M := Shape.Member(Name.ToLower);
    if M <> nil then
    begin
      Value := TplNormal(TplReadMember(M, V));
      Exit(True);
    end;
  end;
  var Items: TArray<TValue> := [];
  if (Name = 'items') or (Name = 'keys') or (Name = 'values') then
  begin
    if not TplEntries(V, Items) then
      Exit(False);
    if Name <> 'items' then
      for var I := 0 to High(Items) do
        Items[I] := TplPairPart(Items[I], Name.Substring(0, Name.Length - 1));
    Value := TplList(Items);
    Exit(True);
  end;
  var Index := 0;
  if not TplIsIndex(Name, Index) then
    Exit(False);
  // A pair is the key and the value, as `for k, v in d.items` splits it
  if (V.Kind = TTypeKind.tkRecord) and TplShape(V).IsPair and (Index <= 1) then
  begin
    if Index = 0 then
      Value := TplPairPart(V, 'key')
    else
      Value := TplPairPart(V, 'value');
    Exit(True);
  end;
  if V.IsArray then
  begin
    if Index >= V.GetArrayLength then
      Exit(False);
    Value := TplNormal(V.GetArrayElement(Index));
    Exit(True);
  end;
  if TplEntries(V, Items) or not TplItems(V, Items) or (Index >= Length(Items)) then
    Exit(False);
  Value := Items[Index];
  Result := True;
end;

// The value at the end of Path (`name.0.key`) from V, from the part First on. Missing is -1, or the
// index of a part that is missing; the result is then the value that does not have it.
function TplFollow(
  const V: TValue;
  const Path: TArray<string>;
  First: Integer;
  out Missing: Integer
): TValue;
begin
  Missing := -1;
  Result := V;
  var Next := TValue.Empty;
  for var I := First to High(Path) do
  begin
    if not TplMember(Result, Path[I], Next) then
    begin
      Missing := I;
      Exit;
    end;
    Result := Next;
  end;
end;

// V as JSON, for json_script: scalars, lists, dictionaries and TJSONValue.
function TplToJson(const V: TValue; Depth: Integer): string;
begin
  if Depth > 64 then
    raise TTplProblem.Create('the value is nested too deeply');
  if V.Kind = TTypeKind.tkUnknown then
    Exit('null');
  if V.IsType<Boolean> then
  begin
    if V.AsBoolean then
      Exit('true');
    Exit('false');
  end;
  if TplIsNumber(V) then
  begin
    if V.Kind = TTypeKind.tkFloat then
    begin
      if V.IsType<Currency> then
        Exit(TJSONNumber.Create(V.AsCurrency).ToJSON);
      var D := V.AsExtended;
      // Infinity and NaN
      if not (Abs(D) <= TplMaxDouble) then
        raise TTplProblem.Create(FloatToStr(D) + ' has no JSON form');
      Exit(TJSONNumber.Create(D).ToJSON);
    end;
    Exit(TplToText(V));
  end;
  if TplIsText(V) or TplIsDateTime(V) or (V.Kind = TTypeKind.tkEnumeration) then
    Exit(TJSONString.Create(TplToText(V)).ToJSON);
  if (V.Kind = TTypeKind.tkClass) and (V.AsObject is TJSONValue) then
    Exit(TJSONValue(V.AsObject).ToJSON);
  var Items: TArray<TValue> := [];
  if TplEntries(V, Items) then
  begin
    Result := '';
    for var E in Items do
    begin
      if Result <> '' then
        Result := Result + ',';
      Result := Result + TJSONString.Create(TplToText(TplPairPart(E, 'key'))).ToJSON + ':' +
          TplToJson(TplPairPart(E, 'value'), Depth + 1);
    end;
    Exit('{' + Result + '}');
  end;
  if TplItems(V, Items) then
  begin
    Result := '';
    for var E in Items do
    begin
      if Result <> '' then
        Result := Result + ',';
      Result := Result + TplToJson(E, Depth + 1);
    end;
    Exit('[' + Result + ']');
  end;
  raise TTplProblem.Create(
    '`' + TRttiContext.Create.GetType(V.TypeInfo).Name +
        '` has no JSON form in a template; pass a TJSONValue (TJson.ToJSONValue)'
  );
end;
