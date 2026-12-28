// The modes of ValueMake / ValueTest (docs/spec/rtti.md 7.6, docs/spec/bytecode.md 2.24).
const
  SerialMakeDefault = 0;
  SerialMakeRetype = 1;
  SerialMakeArray = 2;
  SerialMakeSetInclude = 3;
  SerialMakeNullable = 4;
  SerialTestSetHas = 5;
  SerialTestWeakField = 6;
  SerialTestDefault = 7;
  SerialTestAbstract = 8;
  SerialTestFlags = 9;
  // The flags of a type entry ValueTest reads (docs/spec/bytecode.md 3.2): TDateTime or a type
  // made from it, a class without a constructor Create to read it with
  SerialFlagDateTime = 32;
  SerialFlagNoCtor = 64;
  // The table of RttiBridge whose functions, by type information number, tell whether a value is
  // the default value (a record or static array) or give the elements of a container
  SerialBridgeValues = 3;
  // The member tables and fields RttiMemberField reads: a property's write accessor's kind (a
  // method from SerialTargetFunc on)
  SerialTableProps = 1;
  SerialPropWriteKind = 8;
  SerialTargetFunc = 2;
  // The fields of a type entry RttiTypeField reads: the first field of a record or class in the
  // field table
  SerialFieldFieldsFirst = 21;
  SerialFieldPropsFirst = 23;

type
  // The function telling whether a TValue of a record or static array holds its default value
  // (the key equality of the generated code; docs/spec/rtti.md 7.6), the one giving the elements
  // of a container as an array (7.6), and a bridge calling a property's method (7.3)
  TSerialIsDefault = function(const V: TValue): Boolean;
  TSerialItems = function(const V: TValue): TValue;
  TSerialBridge = function(
    const Target: TProc;
    const Instance: TValue;
    const Args: TArray<TValue>
  ): TValue;

  // What a type is to the conversion (docs/spec/stdlib/Puy.Serialization/README.md 8.1, 8.2),
  // as the code the compiler generates sees it.
  TSerialRttiKind = (
    rkBad,
    rkInt,
    rkUInt64,
    rkBool,
    rkSingle,
    rkDouble,
    rkCurrency,
    rkChar,
    rkStr,
    rkUtf8,
    rkDateTime,
    rkInstant,
    rkTimeSpan,
    rkGuid,
    rkBytes,
    rkEnum,
    rkSet,
    rkNullable,
    rkRecord,
    rkClass,
    rkStaticArray,
    rkDynArray,
    rkList,
    rkDict,
    rkJsonValue
  );

  // A member written and read (4.3) with its attributes (4.1, 4.2).
  TSerialRttiMember = record
    Name: string;
    Field: TRttiField;
    Prop: TRttiProperty;
    // The property's index in the property table
    PropIndex: Integer;
    MemberType: TRttiType;
    // The names of the format attributes ([JsonName] … [YamlName], by the format's ordinal)
    FormatNames: TArray<string>;
    HasFormat: TArray<Boolean>;
    // [SerialName], or the name in the naming of the declaring type's [SerialNaming]
    Fixed: string;
    HasFixed: Boolean;
    Required: Boolean;
    Omit: Boolean;
    AsOrdinal: Boolean;
    ReadOnly: Boolean;
    WriteOnly: Boolean;
  end;

  // What the conversion knows of a type, made once per isolate.
  TSerialRttiMeta = class(TRefObject)
  public
    Kind: TSerialRttiKind;
    RType: TRttiType;
    // The name in BeginObject and in the messages (TPair<string,Integer>)
    TypeName: string;
    // The range of an integer, an enumeration or a set's elements; a static array's length
    Lo: Int64;
    Hi: Int64;
    // The names of an enumeration's values Lo..Hi as TSerialGen takes them, the type the
    // messages name, and whether the values are written as ordinals ([SerialAsOrdinal] on the
    // enumeration type, or the elements of a set of integers or characters)
    Names: string;
    Shown: string;
    EnumOrdinal: Boolean;
    // The element of an array, a list, a set or a Nullable<T>; a dictionary's value and key
    Elem: TRttiType;
    KeyType: TRttiType;
    Owns: Boolean;
    // A record's or class's members, and whether an unknown key is an error
    MembersDone: Boolean;
    Members: TArray<TSerialRttiMember>;
    Deny: Boolean;
    // A class's [SerialSubtypes]: the type key, the classes a value may be and their type names
    SubtypesDone: Boolean;
    HasSubtypes: Boolean;
    TypeKey: string;
    Classes: TArray<TClass>;
    ClassNames: TArray<string>;
  end;

var
  // The types' metadata made so far, by type information number.
  GSerialMetas: TArray<TSerialRttiMeta>;

// The type information "none" (the argument ValueMake and ValueTest do not read).
function SerialNoType: PTypeInfo;
begin
  Result := TypeInfoOfNumber(0);
end;

function SerialRttiType(P: PTypeInfo): TRttiType;
begin
  var Context := TRttiContext.Create;
  Result := Context.GetType(P);
end;

function SerialRttiClassType(C: TClass): TRttiType;
begin
  var Context := TRttiContext.Create;
  Result := Context.GetType(C);
end;

// The type an ordinal type is made from, followed to its end (TSerialRules.OrdinalRoot).
function SerialOrdRoot(T: TRttiType): TRttiType;
begin
  Result := SerialRttiType(TSerialRules.OrdinalRoot(T.Handle));
end;

// The name of a type in BeginObject and in the messages: the name with the type arguments of an
// instantiation named the same way (TPair<string,Integer>).
function SerialTypeName(T: TRttiType): string;
begin
  if T.GenericDefinitionName = '' then
    Exit(T.Name);
  var Name := T.Name;
  Result := Copy(Name, 1, Pos('<', Name) - 1) + '<';
  var Args := T.GetGenericArguments;
  for var I := 0 to High(Args) do
  begin
    if I > 0 then
      Result := Result + ',';
    Result := Result + SerialTypeName(Args[I]);
  end;
  Result := Result + '>';
end;

function SerialBareName(const Name: string): string;
begin
  Result := Name;
  if (Result <> '') and (Result[1] = '&') then
    Result := Copy(Result, 2, Length(Result) - 1);
end;

// The names of the values Lo..Hi of the enumeration Root in the naming of its [SerialNaming]
// (a value without a name has an empty name).
function SerialEnumNames(Root: TRttiType; Lo, Hi: Int64): string;
begin
  var Naming := TSerialNaming.snAsDeclared;
  var A := Root.GetAttribute<SerialNamingAttribute>;
  if A <> nil then
    Naming := A.Naming;
  Result := '';
  for var O := Lo to Hi do
  begin
    if O > Lo then
      Result := Result + ',';
    var S := TValue.FromOrdinal(Root.Handle, O).ToString;
    if (S <> '') and (((S[1] >= '0') and (S[1] <= '9')) or (S[1] = '-')) then
      Continue;
    Result := Result + TSerialRules.ConvertName(SerialBareName(S), Naming);
  end;
end;

function SerialIsJsonValue(T: TRttiType): Boolean;
begin
  var C := T;
  while C <> nil do
  begin
    if C.QualifiedName = 'System.JSON.TJSONValue' then
      Exit(True);
    C := C.BaseType;
  end;
  Result := False;
end;

procedure SerialClassify(M: TSerialRttiMeta);
begin
  var T := M.RType;
  var Q := T.QualifiedName;
  M.Kind := TSerialRttiKind.rkBad;
  case T.TypeKind of
    TTypeKind.tkInteger, TTypeKind.tkInt64, TTypeKind.tkWChar, TTypeKind.tkEnumeration:
    begin
      var Root := SerialOrdRoot(T);
      var RootName := Root.QualifiedName;
      M.Lo := T.AsOrdinal.MinValue;
      M.Hi := T.AsOrdinal.MaxValue;
      M.Shown := T.Name;
      if RootName = 'System.Boolean' then
        M.Kind := TSerialRttiKind.rkBool
      else if RootName = 'System.UInt64' then
        M.Kind := TSerialRttiKind.rkUInt64
      else if T.TypeKind = TTypeKind.tkWChar then
        M.Kind := TSerialRttiKind.rkChar
      else if T.TypeKind = TTypeKind.tkEnumeration then
      begin
        M.Kind := TSerialRttiKind.rkEnum;
        M.Names := SerialEnumNames(Root, M.Lo, M.Hi);
        M.Shown := Root.Name;
        M.EnumOrdinal := Root.HasAttribute<SerialAsOrdinalAttribute>;
      end
      else
        M.Kind := TSerialRttiKind.rkInt;
    end;
    TTypeKind.tkFloat:
      case (T as TRttiFloatType).FloatType of
        TFloatType.ftSingle: M.Kind := TSerialRttiKind.rkSingle;
        TFloatType.ftCurr: M.Kind := TSerialRttiKind.rkCurrency;
      else
        if ValueTest(SerialTestFlags, T.Handle, SerialFlagDateTime, TValue.Empty) then
          M.Kind := TSerialRttiKind.rkDateTime
        else
          M.Kind := TSerialRttiKind.rkDouble;
      end;
    TTypeKind.tkUString:
      M.Kind := TSerialRttiKind.rkStr;
    TTypeKind.tkLString:
      M.Kind := TSerialRttiKind.rkUtf8;
    TTypeKind.tkSet:
    begin
      M.Kind := TSerialRttiKind.rkSet;
      M.Elem := T.AsSet.ElementType;
      M.Lo := M.Elem.AsOrdinal.MinValue;
      M.Hi := M.Elem.AsOrdinal.MaxValue;
      var Root := SerialOrdRoot(M.Elem);
      if Root.TypeKind = TTypeKind.tkEnumeration then
      begin
        M.Names := SerialEnumNames(Root, M.Lo, M.Hi);
        M.Shown := Root.Name;
        M.EnumOrdinal := Root.HasAttribute<SerialAsOrdinalAttribute>;
      end
      else
      begin
        M.Shown := M.Elem.Name;
        M.EnumOrdinal := True;
      end;
    end;
    TTypeKind.tkRecord:
      if Q = 'System.TInstant' then
        M.Kind := TSerialRttiKind.rkInstant
      else if Q = 'System.TTimeSpan' then
        M.Kind := TSerialRttiKind.rkTimeSpan
      else if Q = 'System.TGUID' then
        M.Kind := TSerialRttiKind.rkGuid
      else if Q = 'System.TValue' then
        M.Kind := TSerialRttiKind.rkBad
      else if T.GenericDefinitionName = 'System.Nullable' then
      begin
        M.Kind := TSerialRttiKind.rkNullable;
        M.Elem := T.GetGenericArguments[0];
      end
      else
        M.Kind := TSerialRttiKind.rkRecord;
    TTypeKind.tkArray:
    begin
      M.Kind := TSerialRttiKind.rkStaticArray;
      M.Elem := (T as TRttiArrayType).ElementType;
      M.Hi := (T as TRttiArrayType).TotalElementCount;
    end;
    TTypeKind.tkDynArray:
    begin
      M.Elem := (T as TRttiDynamicArrayType).ElementType;
      M.Kind := TSerialRttiKind.rkDynArray;
      if M.Elem.IsOrdinal and (SerialOrdRoot(M.Elem).QualifiedName = 'System.Byte') and
          (M.Elem.AsOrdinal.MinValue = 0) and (M.Elem.AsOrdinal.MaxValue = 255) then
        M.Kind := TSerialRttiKind.rkBytes;
    end;
    TTypeKind.tkClass:
      if Q = 'System.TObject' then
        M.Kind := TSerialRttiKind.rkBad
      else if SerialIsJsonValue(T) then
        M.Kind := TSerialRttiKind.rkJsonValue
      else
      begin
        var Def := T.GenericDefinitionName;
        var Args := T.GetGenericArguments;
        M.Kind := TSerialRttiKind.rkClass;
        if ((Def = 'System.Generics.Collections.TList') or
            (Def = 'System.Generics.Collections.TObjectList') or
            (Def = 'System.Generics.Collections.THashSet')) and (Length(Args) = 1) then
        begin
          M.Kind := TSerialRttiKind.rkList;
          M.Elem := Args[0];
          M.Owns := Def = 'System.Generics.Collections.TObjectList';
        end
        else if ((Def = 'System.Generics.Collections.TDictionary') or
            (Def = 'System.Generics.Collections.TObjectDictionary')) and (Length(Args) = 2) then
        begin
          M.Kind := TSerialRttiKind.rkDict;
          M.KeyType := Args[0];
          M.Elem := Args[1];
          M.Owns := Def = 'System.Generics.Collections.TObjectDictionary';
        end
        else if (Def <> '') and
            ((Pos('System.Generics.Collections.', Def) = 1) or
            (Pos('Puy.Collections.', Def) = 1)) then
          M.Kind := TSerialRttiKind.rkBad;
      end;
  end;
end;

function SerialMeta(T: TRttiType): TSerialRttiMeta;
begin
  var N := TypeInfoNumber(T.Handle);
  if N >= Length(GSerialMetas) then
    SetLength(GSerialMetas, N * 2 + 16);
  Result := GSerialMetas[N];
  if Result <> nil then
    Exit;
  Result := TSerialRttiMeta.Create;
  Result.RType := T;
  Result.TypeName := SerialTypeName(T);
  GSerialMetas[N] := Result;
  SerialClassify(Result);
end;

// A member with the attributes written on it (False for one with [SerialIgnore]).
function SerialMemberOf(
  const Attrs: TArray<TCustomAttribute>;
  const Name: string;
  MemberType: TRttiType;
  Owner: TRttiType;
  out Member: TSerialRttiMember
): Boolean;
begin
  Member := Default(TSerialRttiMember);
  Member.Name := SerialBareName(Name);
  Member.MemberType := MemberType;
  SetLength(Member.FormatNames, Ord(TSerialFormat.sfYaml) + 1);
  SetLength(Member.HasFormat, Ord(TSerialFormat.sfYaml) + 1);
  for var A in Attrs do
  begin
    if A is SerialIgnoreAttribute then
      Exit(False);
    if A is SerialNameAttribute then
    begin
      Member.Fixed := SerialNameAttribute(A).Name;
      Member.HasFixed := True;
    end
    else if A is JsonNameAttribute then
    begin
      Member.FormatNames[Ord(TSerialFormat.sfJson)] := JsonNameAttribute(A).Name;
      Member.HasFormat[Ord(TSerialFormat.sfJson)] := True;
    end
    else if A is TomlNameAttribute then
    begin
      Member.FormatNames[Ord(TSerialFormat.sfToml)] := TomlNameAttribute(A).Name;
      Member.HasFormat[Ord(TSerialFormat.sfToml)] := True;
    end
    else if A is CsvNameAttribute then
    begin
      Member.FormatNames[Ord(TSerialFormat.sfCsv)] := CsvNameAttribute(A).Name;
      Member.HasFormat[Ord(TSerialFormat.sfCsv)] := True;
    end
    else if A is EnvNameAttribute then
    begin
      Member.FormatNames[Ord(TSerialFormat.sfEnv)] := EnvNameAttribute(A).Name;
      Member.HasFormat[Ord(TSerialFormat.sfEnv)] := True;
    end
    else if A is XmlNameAttribute then
    begin
      Member.FormatNames[Ord(TSerialFormat.sfXml)] := XmlNameAttribute(A).Name;
      Member.HasFormat[Ord(TSerialFormat.sfXml)] := True;
    end
    else if A is YamlNameAttribute then
    begin
      Member.FormatNames[Ord(TSerialFormat.sfYaml)] := YamlNameAttribute(A).Name;
      Member.HasFormat[Ord(TSerialFormat.sfYaml)] := True;
    end
    else if A is RequiredAttribute then
      Member.Required := True
    else if A is SerialOmitDefaultAttribute then
      Member.Omit := True
    else if A is SerialAsOrdinalAttribute then
      Member.AsOrdinal := True;
  end;
  if not Member.HasFixed then
  begin
    var Naming := Owner.GetAttribute<SerialNamingAttribute>;
    if Naming <> nil then
    begin
      Member.Fixed := TSerialRules.ConvertName(Member.Name, Naming.Naming);
      Member.HasFixed := True;
    end;
  end;
  if Owner.HasAttribute<SerialOmitDefaultAttribute> then
    Member.Omit := True;
  Result := True;
end;

// The members of a record or class written and read, in order (4.3): the ancestors' first, each
// type's fields then its properties, in declaration order.
procedure SerialMembers(M: TSerialRttiMeta);
begin
  if M.MembersDone then
    Exit;
  var Chain: TArray<TRttiType> := nil;
  var T := M.RType;
  while (T <> nil) and (T.QualifiedName <> 'System.TObject') do
  begin
    Chain := [T] + Chain;
    if T.TypeKind <> TTypeKind.tkClass then
      Break;
    T := T.BaseType;
  end;
  var Members: TArray<TSerialRttiMember> := nil;
  for var Owner in Chain do
  begin
    if Owner.HasAttribute<DenyUnknownKeysAttribute> then
      M.Deny := True;
    var First := RttiTypeField(Owner.Handle, SerialFieldFieldsFirst, 0);
    var Fields := Owner.GetDeclaredFields;
    for var I := 0 to High(Fields) do
    begin
      var F := Fields[I];
      // A [weak] field is not written
      if ValueTest(SerialTestWeakField, SerialNoType, First + I, TValue.Empty) then
        Continue;
      var Member: TSerialRttiMember;
      if SerialMemberOf(F.GetAttributes, F.Name, F.FieldType, Owner, Member) then
      begin
        Member.Field := F;
        Members := Members + [Member];
      end;
    end;
    var FirstProp := RttiTypeField(Owner.Handle, SerialFieldPropsFirst, 0);
    var Props := Owner.GetDeclaredProperties;
    for var I := 0 to High(Props) do
    begin
      var P := Props[I];
      var Member: TSerialRttiMember;
      if SerialMemberOf(P.GetAttributes, P.Name, P.PropertyType, Owner, Member) then
      begin
        Member.Prop := P;
        Member.PropIndex := Integer(FirstProp) + I;
        Member.ReadOnly := not P.IsWritable;
        Member.WriteOnly := not P.IsReadable;
        Members := Members + [Member];
      end;
    end;
  end;
  M.Members := Members;
  M.MembersDone := True;
end;

// The key of a member in the format and naming of a writer or reader (4.2).
function SerialMemberKey(
  const Member: TSerialRttiMember;
  Format: TSerialFormat;
  Naming: TSerialNaming
): string;
begin
  var F := Ord(Format);
  if (F < Length(Member.HasFormat)) and Member.HasFormat[F] then
    Exit(Member.FormatNames[F]);
  if Member.HasFixed then
    Exit(Member.Fixed);
  Result := TSerialRules.ConvertName(Member.Name, Naming);
end;

// The keys of the members of M, and the message of two members (or a member and the type key)
// written with the same key ('' when there are none).
function SerialMemberKeys(
  M: TSerialRttiMeta;
  Format: TSerialFormat;
  Naming: TSerialNaming;
  HasTypeKey: Boolean;
  const TypeKey: string;
  out Clash: string
): TArray<string>;
begin
  SerialMembers(M);
  Clash := '';
  SetLength(Result, Length(M.Members));
  for var I := 0 to High(M.Members) do
  begin
    var Key := SerialMemberKey(M.Members[I], Format, Naming);
    Result[I] := Key;
    var Dup := HasTypeKey and (Key = TypeKey);
    for var J := 0 to I - 1 do
      if Result[J] = Key then
        Dup := True;
    if Dup and (Clash = '') then
      Clash := 'two members of `' + M.TypeName + '` are serialized as ' + SerialQuotedKey(Key);
  end;
end;

// A class's [SerialSubtypes] (8.3): the classes a value of the static class may be (itself
// unless abstract, then the listed ones) and their type names.
procedure SerialSubtypes(M: TSerialRttiMeta);
begin
  if M.SubtypesDone then
    Exit;
  var Listed: TArray<TClass> := nil;
  for var A in M.RType.GetAttributes do
    if A is SerialSubtypesAttribute then
    begin
      M.HasSubtypes := True;
      Listed := Listed + SerialSubtypesAttribute(A).Types;
    end
    else if A is SerialTypeKeyAttribute then
      M.TypeKey := SerialTypeKeyAttribute(A).Key;
  if M.HasSubtypes and (M.TypeKey = '') then
    M.TypeKey := '$type';
  var Candidates: TArray<TClass> := nil;
  if not ValueTest(SerialTestAbstract, M.RType.Handle, 0, TValue.Empty) then
    Candidates := [M.RType.AsInstance.MetaclassType];
  for var C in Listed do
  begin
    var Known := False;
    for var K in Candidates do
      if K = C then
        Known := True;
    if not Known then
      Candidates := Candidates + [C];
  end;
  M.Classes := Candidates;
  SetLength(M.ClassNames, Length(Candidates));
  for var I := 0 to High(Candidates) do
  begin
    var CT := SerialRttiClassType(Candidates[I]);
    var TN := CT.GetAttribute<SerialTypeNameAttribute>;
    if TN <> nil then
      M.ClassNames[I] := TN.Name
    else
      M.ClassNames[I] := SerialTypeName(CT);
  end;
  M.SubtypesDone := True;
end;

// V as a value of T, which holds it the same way (TDateTime from Double, a distinct type).
function SerialRetype(const V: TValue; T: TRttiType): TValue;
begin
  if V.TypeInfo = T.Handle then
    Exit(V);
  Result := ValueMake(SerialMakeRetype, T.Handle, 0, V);
end;

// The value of a UInt64 (or a type made from it), by its bits.
function SerialUInt64(const V: TValue): UInt64;
begin
  Result := SerialRetype(V, SerialRttiType(TypeInfo(UInt64))).AsType<UInt64>;
end;

// Whether V holds the default value of its type (4.5): a record or static array by the key
// equality of the generated code, any other value by ValueTest.
function SerialIsDefault(const V: TValue): Boolean;
begin
  if V.Kind in [TTypeKind.tkRecord, TTypeKind.tkArray] then
  begin
    var F := RttiBridge(TSerialIsDefault, SerialBridgeValues, TypeInfoNumber(V.TypeInfo), 0);
    if Assigned(F) then
      Exit(F(V));
  end;
  Result := ValueTest(SerialTestDefault, SerialNoType, 0, V);
end;

// Writes the property Member of the record Inst with the value V: through its method, on Inst
// itself (the bridge writes Self back into the element after the arguments; docs/spec/rtti.md
// 7.3), as the generated code does.
procedure SerialSetProp(var Inst: TValue; const Member: TSerialRttiMember; const V: TValue);
begin
  if (Inst.Kind <> TTypeKind.tkRecord) or
      (RttiMemberField(SerialTableProps, Member.PropIndex, SerialPropWriteKind) <
      SerialTargetFunc) then
  begin
    Member.Prop.SetValue(Inst, V);
    Exit;
  end;
  var Target := RttiPropRef(Member.PropIndex, 1, Inst);
  var Bridge := RttiBridge(TSerialBridge, SerialTableProps, Member.PropIndex, 1);
  var Args: TArray<TValue> := [V, TValue.Empty];
  Bridge(Target, Inst, Args);
  Inst := Args[1];
end;

function SerialDefault(T: TRttiType): TValue;
begin
  Result := ValueMake(SerialMakeDefault, T.Handle, 0, TValue.Empty);
end;

// The method Name of the type T or of an ancestor with Count parameters (the first declared).
function SerialMethod(T: TRttiType; const Name: string; Count: Integer): TRttiMethod;
begin
  for var M in T.GetMethods(Name) do
    if Length(M.GetParameters) = Count then
      Exit(M);
  Result := nil;
end;

function SerialInvoke(
  const Instance: TValue;
  const Name: string;
  const Args: array of TValue
): TValue;
begin
  var T := SerialRttiType(Instance.TypeInfo);
  Result := SerialMethod(T, Name, Length(Args)).Invoke(Instance, Args);
end;

// The elements of the container V holds, of the static type T, as an array (its ToArray, called
// without TRttiMethod.Invoke: a program that only writes keeps no other method through it).
function SerialItems(const V: TValue; T: TRttiType): TValue;
begin
  var F := RttiBridge(TSerialItems, SerialBridgeValues, TypeInfoNumber(T.Handle), 0);
  // The compiler makes the function of every type SerialClassify takes for a container
  if not Assigned(F) then
    raise EInvalidOperation.Create('no function gives the elements of `' + T.QualifiedName + '`');
  Result := F(V);
end;

{ Writing }

procedure SerialRttiWriteValue(
  const W: TSerialWriter;
  const V: TValue;
  T: TRttiType;
  AsOrdinal: Boolean
); forward;

procedure SerialRttiWriteMembers(
  const W: TSerialWriter;
  const Inst: TValue;
  M: TSerialRttiMeta;
  const Keys: TArray<string>
);
begin
  for var I := 0 to High(M.Members) do
  begin
    var Member := M.Members[I];
    if Member.WriteOnly then
      Continue;
    var Value: TValue;
    if Member.Field <> nil then
      Value := Member.Field.GetValue(Inst)
    else
      Value := Member.Prop.GetValue(Inst);
    // [SerialOmitDefault] / Options.OmitDefaults (4.5)
    if (Member.Omit or W.Options.OmitDefaults) and SerialIsDefault(Value) then
      Continue;
    W.WriteName(Keys[I]);
    SerialRttiWriteValue(W, Value, Member.MemberType, Member.AsOrdinal);
  end;
end;

// An object of M's members: BeginObject, the type key of [SerialSubtypes] (TypeName ''
// without one), the members, EndObject.
procedure SerialRttiWriteObject(
  const W: TSerialWriter;
  const Inst: TValue;
  M: TSerialRttiMeta;
  HasTypeKey: Boolean;
  const TypeKey, TypeName: string
);
begin
  var Clash: string;
  var Keys := SerialMemberKeys(M, W.Format, W.Options.Naming, HasTypeKey, TypeKey, Clash);
  if Clash <> '' then
    SerialFail(TSerialErrorKind.sekDuplicateName, W.Path, Clash);
  W.BeginObject(M.TypeName);
  if HasTypeKey then
  begin
    W.WriteName(TypeKey);
    W.WriteString(TypeName);
  end;
  SerialRttiWriteMembers(W, Inst, M, Keys);
  W.EndObject;
end;

procedure SerialRttiWriteClass(const W: TSerialWriter; const V: TValue; M: TSerialRttiMeta);
begin
  var O := V.AsObject;
  if O = nil then
  begin
    W.WriteNull;
    Exit;
  end;
  SerialSubtypes(M);
  for var I := 0 to High(M.Classes) do
    if O.ClassType = M.Classes[I] then
    begin
      SerialRttiWriteObject(
        W,
        V,
        SerialMeta(SerialRttiClassType(M.Classes[I])),
        M.HasSubtypes,
        M.TypeKey,
        M.ClassNames[I]
      );
      Exit;
    end;
  TSerialGen.Unlisted(W, O.ClassName, M.TypeName, M.HasSubtypes);
end;

procedure SerialRttiWriteArray(const W: TSerialWriter; const A: TValue; Elem: TRttiType);
begin
  var N := A.GetArrayLength;
  W.BeginArray(N);
  for var I := 0 to N - 1 do
    SerialRttiWriteValue(W, A.GetArrayElement(I), Elem, False);
  W.EndArray;
end;

// The text of a dictionary's key (8.1).
function SerialRttiKeyText(const K: TValue; M: TSerialRttiMeta): string;
begin
  case M.Kind of
    TSerialRttiKind.rkStr:
      Result := K.AsString;
    TSerialRttiKind.rkEnum:
      Result := TSerialGen.EnumText(K.AsOrdinal, M.Names, M.Lo, M.EnumOrdinal);
    TSerialRttiKind.rkUInt64:
      Result := TSerialGen.UIntText(SerialUInt64(K));
  else
    Result := TSerialGen.EnumText(K.AsOrdinal, '', 0, True);
  end;
end;

function SerialIsDictKey(M: TSerialRttiMeta): Boolean;
begin
  Result := M.Kind in
      [
        TSerialRttiKind.rkStr,
        TSerialRttiKind.rkInt,
        TSerialRttiKind.rkUInt64,
        TSerialRttiKind.rkEnum
      ];
end;

procedure SerialRttiWriteValue(
  const W: TSerialWriter;
  const V: TValue;
  T: TRttiType;
  AsOrdinal: Boolean
);
begin
  var M := SerialMeta(T);
  case M.Kind of
    TSerialRttiKind.rkInt:
      W.WriteInt64(V.AsOrdinal);
    TSerialRttiKind.rkUInt64:
      W.WriteUInt64(SerialUInt64(V));
    TSerialRttiKind.rkBool:
      W.WriteBoolean(V.AsOrdinal <> 0);
    TSerialRttiKind.rkSingle:
      W.WriteSingle(V.AsExtended);
    TSerialRttiKind.rkDouble:
      W.WriteDouble(V.AsExtended);
    TSerialRttiKind.rkDateTime:
      W.WriteDateTime(V.AsExtended);
    TSerialRttiKind.rkCurrency:
      W.WriteCurrency(V.AsCurrency);
    TSerialRttiKind.rkChar:
      TSerialGen.WriteChar(W, Char(V.AsOrdinal));
    TSerialRttiKind.rkStr, TSerialRttiKind.rkUtf8:
      W.WriteString(V.AsString);
    TSerialRttiKind.rkInstant:
      W.WriteInstant(V.AsType<TInstant>);
    TSerialRttiKind.rkTimeSpan:
      TSerialGen.WriteTimeSpan(W, V.AsType<TTimeSpan>);
    TSerialRttiKind.rkGuid:
      TSerialGen.WriteGuid(W, V.AsType<TGUID>);
    TSerialRttiKind.rkBytes:
      W.WriteBytes(SerialRetype(V, SerialRttiType(TypeInfo(TBytes))).AsType<TBytes>);
    TSerialRttiKind.rkEnum:
      TSerialGen.WriteEnum(W, V.AsOrdinal, M.Names, M.Lo, AsOrdinal or M.EnumOrdinal);
    TSerialRttiKind.rkSet:
    begin
      var N := 0;
      for var O := M.Lo to M.Hi do
        if ValueTest(SerialTestSetHas, SerialNoType, O, V) then
          Inc(N);
      W.BeginArray(N);
      for var O := M.Lo to M.Hi do
        if ValueTest(SerialTestSetHas, SerialNoType, O, V) then
          TSerialGen.WriteEnum(W, O, M.Names, M.Lo, AsOrdinal or M.EnumOrdinal);
      W.EndArray;
    end;
    TSerialRttiKind.rkNullable:
      if T.GetProperty('HasValue').GetValue(V).AsBoolean then
        SerialRttiWriteValue(W, T.GetProperty('Value').GetValue(V), M.Elem, AsOrdinal)
      else
        W.WriteNull;
    TSerialRttiKind.rkRecord:
      SerialRttiWriteObject(W, V, M, False, '', '');
    TSerialRttiKind.rkClass:
      SerialRttiWriteClass(W, V, M);
    TSerialRttiKind.rkStaticArray, TSerialRttiKind.rkDynArray:
      SerialRttiWriteArray(W, V, M.Elem);
    TSerialRttiKind.rkList:
      if V.AsObject = nil then
        W.WriteNull
      else
        SerialRttiWriteArray(W, SerialItems(V, T), M.Elem);
    TSerialRttiKind.rkDict:
    begin
      var KM := SerialMeta(M.KeyType);
      if not SerialIsDictKey(KM) then
        SerialFail(
          TSerialErrorKind.sekNotSerializable,
          W.Path,
          'type `' + M.TypeName +
              '` cannot be serialized'
        );
      if V.AsObject = nil then
      begin
        W.WriteNull;
        Exit;
      end;
      var Pairs := SerialItems(V, T);
      var PairType := (SerialRttiType(Pairs.TypeInfo) as TRttiDynamicArrayType).ElementType;
      var KeyField := PairType.GetField('Key');
      var ValueField := PairType.GetField('Value');
      W.BeginObject(M.TypeName);
      for var I := 0 to Pairs.GetArrayLength - 1 do
      begin
        var Pair := Pairs.GetArrayElement(I);
        W.WriteName(SerialRttiKeyText(KeyField.GetValue(Pair), KM));
        SerialRttiWriteValue(W, ValueField.GetValue(Pair), M.Elem, False);
      end;
      W.EndObject;
    end;
    TSerialRttiKind.rkJsonValue:
      if not Assigned(TSerialRtti.JsonWrite) then
        SerialFail(
          TSerialErrorKind.sekNotSerializable,
          W.Path,
          'type `' + M.TypeName +
              '` cannot be serialized'
        )
      else
        TSerialRtti.JsonWrite(W, V.AsObject);
  else
    SerialFail(
      TSerialErrorKind.sekNotSerializable,
      W.Path,
      'type `' + M.TypeName +
          '` cannot be serialized'
    );
  end;
end;

{ Reading }

procedure SerialRttiReadValue(
  const R: TSerialReader;
  var V: TValue;
  T: TRttiType;
  AsOrdinal: Boolean
); forward;

// The type could not be read: the error recorded, the value skipped.
procedure SerialRttiNotReadable(const R: TSerialReader; M: TSerialRttiMeta);
begin
  R.AddError(
    TSerialErrorKind.sekNotSerializable,
    R.Path,
    'type `' + M.TypeName +
        '` cannot be deserialized'
  );
  R.Skip;
end;

// The members read into the record or instance Inst (4.4–4.6): the keys matched in order, the
// type key of [SerialSubtypes] skipped, the missing [Required] members after the object.
procedure SerialRttiReadMembers(
  const R: TSerialReader;
  var Inst: TValue;
  M: TSerialRttiMeta;
  HasTypeKey: Boolean;
  const TypeKey: string
);
begin
  var Clash: string;
  var Keys := SerialMemberKeys(M, R.Format, R.Options.Naming, HasTypeKey, TypeKey, Clash);
  if Clash <> '' then
  begin
    R.AddError(TSerialErrorKind.sekDuplicateName, R.Path, Clash);
    R.Skip;
    Exit;
  end;
  if not R.BeginObject then
    Exit;
  // The place of the object, kept for the errors of missing members only (Path builds a string)
  var Path := '';
  for var I := 0 to High(M.Members) do
    if M.Members[I].Required then
    begin
      Path := R.Path;
      Break;
    end;
  var Seen: TArray<Boolean>;
  SetLength(Seen, Length(M.Members));
  var Name: string;
  while R.NextName(Name) do
  begin
    var Found := False;
    for var I := 0 to High(M.Members) do
    begin
      var Member := M.Members[I];
      if Member.WriteOnly or not TSerialGen.KeyIs(R, Name, Keys[I]) then
        Continue;
      Found := True;
      if Member.ReadOnly then
      begin
        R.Skip;
        Break;
      end;
      Seen[I] := True;
      if Member.Field <> nil then
      begin
        var Cur := Member.Field.GetValue(Inst);
        SerialRttiReadValue(R, Cur, Member.MemberType, Member.AsOrdinal);
        Member.Field.SetValue(Inst, Cur);
      end
      else
      begin
        var Cur: TValue;
        if Member.Prop.IsReadable then
          Cur := Member.Prop.GetValue(Inst)
        else
          Cur := SerialDefault(Member.MemberType);
        SerialRttiReadValue(R, Cur, Member.MemberType, Member.AsOrdinal);
        SerialSetProp(Inst, Member, Cur);
      end;
      Break;
    end;
    if not Found and HasTypeKey and TSerialGen.KeyIs(R, Name, TypeKey) then
    begin
      R.Skip;
      Found := True;
    end;
    if not Found then
      TSerialGen.UnknownKey(R, Name, M.Deny);
  end;
  for var I := 0 to High(M.Members) do
    if M.Members[I].Required and not Seen[I] then
      TSerialGen.Missing(R, Path, Keys[I]);
end;

// Frees (a manually managed class) or releases the instance V holds and makes V nil of T.
procedure SerialRttiRelease(var V: TValue; T: TRttiType);
begin
  var O := V.AsObject;
  V := SerialDefault(T);
  if (O <> nil) and not IsRefCountedObject(O) then
    O.Free;
end;

// A new instance of C made with its constructor without parameters (or the one taking the
// ownership of the owning containers, with Arg); False with the error recorded and the value
// skipped when it has none.
function SerialRttiCreate(
  const R: TSerialReader;
  C: TClass;
  Owning: Boolean;
  const Arg: TValue;
  out V: TValue
): Boolean;
begin
  var T := SerialRttiClassType(C);
  if Owning then
  begin
    V := SerialMethod(T, 'Create', 1).Invoke(C, [Arg]);
    Exit(True);
  end;
  // The nearest class declaring Create declares no public one without parameters
  var Cur := T;
  if ValueTest(SerialTestFlags, T.Handle, SerialFlagNoCtor, TValue.Empty) then
    Cur := nil;
  while Cur <> nil do
  begin
    var Ctors: TArray<TRttiMethod> := nil;
    for var M in Cur.GetDeclaredMethods do
      if M.IsConstructor and SameText(M.Name, 'Create') then
        Ctors := Ctors + [M];
    if Length(Ctors) > 0 then
    begin
      for var M in Ctors do
        if Length(M.GetParameters) = 0 then
        begin
          V := M.Invoke(C, []);
          Exit(True);
        end;
      Break;
    end;
    Cur := Cur.BaseType;
  end;
  R.AddError(
    TSerialErrorKind.sekNoConstructor,
    R.Path,
    '`' + SerialTypeName(T) +
        '` has no constructor without parameters'
  );
  R.Skip;
  V := TValue.Empty;
  Result := False;
end;

// V made again as an instance of C unless it already is one (8.4); False when C has no
// constructor to call.
function SerialRttiRenew(
  const R: TSerialReader;
  var V: TValue;
  T: TRttiType;
  C: TClass;
  Owning: Boolean;
  const Arg: TValue
): Boolean;
begin
  var O := V.AsObject;
  if (O <> nil) and (O.ClassType = C) then
    Exit(True);
  var Made: TValue;
  if not SerialRttiCreate(R, C, Owning, Arg, Made) then
    Exit(False);
  SerialRttiRelease(V, T);
  V := Made;
  Result := True;
end;

procedure SerialRttiReadClass(const R: TSerialReader; var V: TValue; M: TSerialRttiMeta);
begin
  if R.TryReadNull then
  begin
    SerialRttiRelease(V, M.RType);
    Exit;
  end;
  SerialSubtypes(M);
  var Sel := 0;
  if M.HasSubtypes then
  begin
    var TN: string;
    if R.PeekObjectKey(M.TypeKey, TN) then
    begin
      Sel := -1;
      for var I := 0 to High(M.ClassNames) do
        if (Sel < 0) and (M.ClassNames[I] = TN) then
          Sel := I;
      if Sel < 0 then
      begin
        TSerialGen.UnknownSubtype(R, TN, M.TypeName);
        Exit;
      end;
    end
    else if ValueTest(SerialTestAbstract, M.RType.Handle, 0, TValue.Empty) then
    begin
      TSerialGen.MissingTypeKey(R, M.TypeKey, M.TypeName);
      Exit;
    end;
  end;
  if Sel > High(M.Classes) then
    Exit;
  var C := M.Classes[Sel];
  if not SerialRttiRenew(R, V, M.RType, C, False, TValue.Empty) then
    Exit;
  SerialRttiReadMembers(R, V, SerialMeta(SerialRttiClassType(C)), M.HasSubtypes, M.TypeKey);
end;

// The elements of an array read in order: each from the default value of Elem.
function SerialRttiReadElements(
  const R: TSerialReader;
  Elem: TRttiType;
  out Items: TArray<TValue>
): Boolean;
begin
  Items := nil;
  if not R.BeginArray then
    Exit(False);
  var N := 0;
  while R.NextElement do
  begin
    var E := SerialDefault(Elem);
    SerialRttiReadValue(R, E, Elem, False);
    if N = Length(Items) then
      SetLength(Items, N * 2 + 4);
    Items[N] := E;
    Inc(N);
  end;
  SetLength(Items, N);
  Result := True;
end;

// The ownership argument of an owning container's constructor: True for TObjectList<T>,
// [doOwnsValues] for TObjectDictionary<K, V>.
function SerialRttiOwnership(M: TSerialRttiMeta): TValue;
begin
  if M.Kind = TSerialRttiKind.rkList then
    Exit(TValue.From<Boolean>(True));
  var SetType := SerialMethod(M.RType, 'Create', 1).GetParameters[0].ParamType;
  var Base := SetType.AsSet.ElementType;
  Result := SerialDefault(SetType);
  for var O := Base.AsOrdinal.MinValue to Base.AsOrdinal.MaxValue do
    if TValue.FromOrdinal(Base.Handle, O).ToString = 'doOwnsValues' then
      Result := ValueMake(SerialMakeSetInclude, SerialNoType, O, Result);
end;

procedure SerialRttiReadDict(const R: TSerialReader; var V: TValue; M: TSerialRttiMeta);
begin
  var KM := SerialMeta(M.KeyType);
  if not SerialIsDictKey(KM) then
  begin
    SerialRttiNotReadable(R, M);
    Exit;
  end;
  if R.TryReadNull then
  begin
    SerialRttiRelease(V, M.RType);
    Exit;
  end;
  var Arg := TValue.Empty;
  if M.Owns then
    Arg := SerialRttiOwnership(M);
  if not SerialRttiRenew(R, V, M.RType, M.RType.AsInstance.MetaclassType, M.Owns, Arg) then
    Exit;
  SerialInvoke(V, 'Clear', []);
  if not R.BeginObject then
    Exit;
  var Name: string;
  while R.NextName(Name) do
  begin
    var Key := TValue.Empty;
    var Ok := True;
    case KM.Kind of
      TSerialRttiKind.rkStr:
        Key := SerialRetype(TValue.From<string>(Name), M.KeyType);
      TSerialRttiKind.rkEnum:
      begin
        var O: Int64;
        Ok := TSerialGen.DictKeyEnum(
          R,
          Name,
          KM.Names,
          KM.Lo,
          KM.Hi,
          M.TypeName,
          KM.EnumOrdinal,
          O
        );
        if Ok then
          Key := TValue.FromOrdinal(M.KeyType.Handle, O);
      end;
      TSerialRttiKind.rkInt:
      begin
        var O: Int64;
        Ok := TSerialGen.DictKeyInt(R, Name, KM.Lo, KM.Hi, M.TypeName, O);
        if Ok then
          Key := TValue.FromOrdinal(M.KeyType.Handle, O);
      end;
    else
      begin
        var U: UInt64;
        Ok := TSerialGen.DictKeyUInt(R, Name, M.TypeName, U);
        if Ok then
          Key := SerialRetype(TValue.From<UInt64>(U), M.KeyType);
      end;
    end;
    if not Ok then
      Continue;
    var E := SerialDefault(M.Elem);
    SerialRttiReadValue(R, E, M.Elem, False);
    SerialInvoke(V, 'AddOrSetValue', [Key, E]);
  end;
end;

procedure SerialRttiReadValue(
  const R: TSerialReader;
  var V: TValue;
  T: TRttiType;
  AsOrdinal: Boolean
);
begin
  var M := SerialMeta(T);
  case M.Kind of
    TSerialRttiKind.rkInt:
    begin
      var I: Int64;
      if TSerialGen.ReadInt(R, M.Lo, M.Hi, M.Shown, I) then
        V := TValue.FromOrdinal(T.Handle, I);
    end;
    TSerialRttiKind.rkUInt64:
    begin
      var U: UInt64;
      if R.ReadUInt64(U) then
        V := SerialRetype(TValue.From<UInt64>(U), T);
    end;
    TSerialRttiKind.rkBool:
    begin
      var B: Boolean;
      if R.ReadBoolean(B) then
        V := TValue.FromOrdinal(T.Handle, Ord(B));
    end;
    TSerialRttiKind.rkSingle:
    begin
      var S: Single;
      if R.ReadSingle(S) then
        V := SerialRetype(TValue.From<Single>(S), T);
    end;
    TSerialRttiKind.rkDouble:
    begin
      var D: Double;
      if R.ReadDouble(D) then
        V := SerialRetype(TValue.From<Double>(D), T);
    end;
    TSerialRttiKind.rkDateTime:
    begin
      var D: TDateTime;
      if R.ReadDateTime(D) then
        V := SerialRetype(TValue.From<TDateTime>(D), T);
    end;
    TSerialRttiKind.rkCurrency:
    begin
      var C: Currency;
      if R.ReadCurrency(C) then
        V := SerialRetype(TValue.From<Currency>(C), T);
    end;
    TSerialRttiKind.rkChar:
    begin
      var C: Char;
      if TSerialGen.ReadChar(R, C) then
        V := TValue.FromOrdinal(T.Handle, Ord(C));
    end;
    TSerialRttiKind.rkStr:
    begin
      var S: string;
      if R.ReadString(S) then
        V := SerialRetype(TValue.From<string>(S), T);
    end;
    TSerialRttiKind.rkUtf8:
    begin
      var S: UTF8String;
      if TSerialGen.ReadUtf8(R, S) then
        V := SerialRetype(TValue.From<UTF8String>(S), T);
    end;
    TSerialRttiKind.rkInstant:
    begin
      var I: TInstant;
      if R.ReadInstant(I) then
        V := TValue.From<TInstant>(I);
    end;
    TSerialRttiKind.rkTimeSpan:
    begin
      var S: TTimeSpan;
      if TSerialGen.ReadTimeSpan(R, S) then
        V := TValue.From<TTimeSpan>(S);
    end;
    TSerialRttiKind.rkGuid:
    begin
      var G: TGUID;
      if TSerialGen.ReadGuid(R, G) then
        V := TValue.From<TGUID>(G);
    end;
    TSerialRttiKind.rkBytes:
    begin
      var B: TBytes;
      if R.ReadBytes(B) then
        V := SerialRetype(TValue.From<TBytes>(B), T);
    end;
    TSerialRttiKind.rkEnum:
    begin
      var O: Int64;
      if TSerialGen.ReadEnum(R, M.Names, M.Lo, M.Hi, M.Shown, AsOrdinal or M.EnumOrdinal, O) then
        V := TValue.FromOrdinal(T.Handle, O);
    end;
    TSerialRttiKind.rkSet:
      if R.BeginArray then
      begin
        var S := SerialDefault(T);
        while R.NextElement do
        begin
          var O: Int64;
          if TSerialGen.ReadEnum(
            R,
            M.Names,
            M.Lo,
            M.Hi,
            M.Shown,
            AsOrdinal or M.EnumOrdinal,
            O
          ) then
            S := ValueMake(SerialMakeSetInclude, SerialNoType, O, S);
        end;
        V := S;
      end;
    TSerialRttiKind.rkNullable:
      if R.TryReadNull then
        V := SerialDefault(T)
      else
      begin
        var Inner: TValue;
        if T.GetProperty('HasValue').GetValue(V).AsBoolean then
          Inner := T.GetProperty('Value').GetValue(V)
        else
          Inner := SerialDefault(M.Elem);
        var Count := R.ErrorCount;
        SerialRttiReadValue(R, Inner, M.Elem, AsOrdinal);
        if R.ErrorCount = Count then
          V := ValueMake(SerialMakeNullable, T.Handle, 0, Inner);
      end;
    TSerialRttiKind.rkRecord:
      SerialRttiReadMembers(R, V, M, False, '');
    TSerialRttiKind.rkClass:
      SerialRttiReadClass(R, V, M);
    TSerialRttiKind.rkStaticArray:
      if R.BeginArray then
      begin
        var N: Int64 := 0;
        while R.NextElement do
        begin
          if N < M.Hi then
          begin
            var E := V.GetArrayElement(Integer(N));
            SerialRttiReadValue(R, E, M.Elem, False);
            V.SetArrayElement(Integer(N), E);
          end
          else
            R.Skip;
          Inc(N);
        end;
        if N <> M.Hi then
          TSerialGen.WrongLength(R, M.Hi, N);
      end;
    TSerialRttiKind.rkDynArray:
    begin
      var Items: TArray<TValue>;
      if SerialRttiReadElements(R, M.Elem, Items) then
      begin
        var A := ValueMake(SerialMakeArray, T.Handle, Length(Items), TValue.Empty);
        for var I := 0 to High(Items) do
          A.SetArrayElement(I, Items[I]);
        V := A;
      end;
    end;
    TSerialRttiKind.rkList:
      if R.TryReadNull then
        SerialRttiRelease(V, T)
      else
      begin
        var Arg := TValue.Empty;
        if M.Owns then
          Arg := SerialRttiOwnership(M);
        if not SerialRttiRenew(R, V, T, T.AsInstance.MetaclassType, M.Owns, Arg) then
          Exit;
        SerialInvoke(V, 'Clear', []);
        if R.BeginArray then
          while R.NextElement do
          begin
            var E := SerialDefault(M.Elem);
            SerialRttiReadValue(R, E, M.Elem, False);
            SerialInvoke(V, 'Add', [E]);
          end;
      end;
    TSerialRttiKind.rkDict:
      SerialRttiReadDict(R, V, M);
    TSerialRttiKind.rkJsonValue:
      if not Assigned(TSerialRtti.JsonRead) then
        SerialRttiNotReadable(R, M)
      else
      begin
        var O: TObject;
        if TSerialRtti.JsonRead(R, T.AsInstance.MetaclassType, O) then
          V := TValue.From<TObject>(O);
      end;
  else
    SerialRttiNotReadable(R, M);
  end;
end;

{ TSerialRtti }

class procedure TSerialRtti.Write(const W: TSerialWriter; const V: TValue);
begin
  SerialRttiUseJson<Integer>;
  if V.IsEmpty then
  begin
    W.WriteNull;
    Exit;
  end;
  if V.IsObject then
  begin
    // The top-level instance is written as its actual class (8.3)
    var M := SerialMeta(SerialRttiClassType(V.AsObject.ClassType));
    if M.Kind = TSerialRttiKind.rkClass then
      SerialRttiWriteClass(W, V, M)
    else
      SerialRttiWriteValue(W, V, M.RType, False);
    Exit;
  end;
  SerialRttiWriteValue(W, V, SerialRttiType(V.TypeInfo), False);
end;

class function TSerialRtti.Read(const R: TSerialReader; AType: TRttiType): TValue;
begin
  SerialRttiReadJson<Integer>;
  if AType = nil then
    raise EArgumentException.Create('the type read by TSerialRtti.Read is nil');
  var V := SerialDefault(AType);
  try
    SerialRttiReadValue(R, V, AType, False);
  except
    // The instance made is freed (a manually managed one) or released before the error goes on
    var O: TObject := nil;
    if V.IsObject then
      O := V.AsObject;
    if (O <> nil) and not IsRefCountedObject(O) then
      O.Free;
    raise;
  end;
  Result := V;
end;

class procedure TSerialRtti.ReadInto(const R: TSerialReader; const Target: TObject);
begin
  SerialRttiReadJson<Integer>;
  if Target = nil then
    raise EArgumentException.Create('the target of TSerialRtti.ReadInto is nil');
  var V := TValue.From<TObject>(Target);
  var M := SerialMeta(SerialRttiClassType(Target.ClassType));
  SerialSubtypes(M);
  SerialRttiReadMembers(R, V, M, M.HasSubtypes, M.TypeKey);
end;
