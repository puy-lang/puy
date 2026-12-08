function TJSONValue.GetText: string;
begin
  Result := '';
end;

function TJSONValue.GetNull: Boolean;
begin
  Result := Self is TJSONNull;
end;

class function TJSONValue.Parse(const S: string): TJSONValue;
begin
  Result := Parse(S, TJSONParseOptions.Default);
end;

class function TJSONValue.Parse(const S: string; const Options: TJSONParseOptions): TJSONValue;
begin
  Result := ReadJsonTree(TJsonTextReader.Create(S, Options));
end;

class function TJSONValue.Parse(const Data: TBytes): TJSONValue;
begin
  Result := Parse(Data, TJSONParseOptions.Default);
end;

class function TJSONValue.Parse(const Data: TBytes; const Options: TJSONParseOptions): TJSONValue;
begin
  var BytesOptions := Options;
  BytesOptions.MaxBytes := 0;
  Result := Parse(TBytesStream.Create(Data), BytesOptions);
end;

class function TJSONValue.Parse(const Stream: TStream): TJSONValue;
begin
  Result := Parse(Stream, TJSONParseOptions.Default);
end;

class function TJSONValue.Parse(const Stream: TStream; const Options: TJSONParseOptions): TJSONValue;
begin
  Result := ReadJsonTree(TJsonTextReader.Create(Stream, Options));
end;

function TJSONValue.ToJSON: string;
begin
  var Writer := TJsonTextWriter.Create;
  WriteTo(Writer);
  Result := Writer.ToString;
end;

function TJSONValue.ToString: string;
begin
  Result := ToJSON;
end;

function TJSONValue.Format(Indentation: Integer): string;
begin
  var Writer := TJsonTextWriter.Create;
  Writer.Formatting := TJsonFormatting.Indented;
  Writer.Indentation := Indentation;
  WriteTo(Writer);
  Result := Writer.ToString;
end;

procedure TJSONValue.WriteTo(const Writer: TJsonTextWriter);
begin
  if Writer = nil then
    raise EArgumentException.Create('the JSON writer is nil');
  var Walk := Default(TJsonWalk);
  Walk.FRoot := Self;
  var Event: TJsonWalkEvent;
  while Walk.Next(Event) do
  begin
    var Node := Event.Node;
    if Event.Closing then
    begin
      if Node is TJSONObject then
        Writer.WriteEndObject
      else
        Writer.WriteEndArray;
      Continue;
    end;

    if Event.HasName then
      Writer.WritePropertyName(Event.Name);

    if Node is TJSONObject then
      Writer.WriteStartObject
    else if Node is TJSONArray then
      Writer.WriteStartArray
    else if Node is TJSONString then
      Writer.WriteValue(Node.Value)
    else if Node is TJSONNumber then
      Writer.WriteNumber(Node.Value)
    else if Node is TJSONBool then
      Writer.WriteValue(TJSONBool(Node).AsBoolean)
    else if Node is TJSONNull then
      Writer.WriteNull
    else
      raise EJSONException.Create('unsupported JSON value class ' + Node.ClassName);
  end;
end;

function TJSONValue.Clone: TJSONValue;
begin
  var Tree := Default(TJsonTreeBuilder);
  var Walk := Default(TJsonWalk);
  Walk.FRoot := Self;
  var Event: TJsonWalkEvent;
  while Walk.Next(Event) do
    if Event.Closing then
      Tree.CloseContainer
    else
      Tree.Add(Event.Name, CopyJsonNode(Event.Node));
  Result := Tree.Root;
end;

function JsonPathError(const Path: string): EJSONException;
begin
  Result := EJSONException.Create('invalid JSON path ''' + Path + '''');
end;

function JsonPathName(const Path: string; var Index: Integer): string;
begin
  var First := Index;
  while (Index <= Length(Path)) and not (Path[Index] in ['.', '[', ']']) do
    Inc(Index);
  if Index = First then
    raise JsonPathError(Path);
  Result := Copy(Path, First, Index - First);
end;

function JsonPathQuotedName(const Path: string; var Index: Integer): string;
begin
  var Quote := Path[Index];
  Inc(Index);
  var First := Index;
  var Escapes := 0;
  while (Index <= Length(Path)) and (Path[Index] <> Quote) do
  begin
    if Path[Index] = '\' then
    begin
      Inc(Index);
      Inc(Escapes);
    end;
    Inc(Index);
  end;
  if Index > Length(Path) then
    raise JsonPathError(Path);
  if Escapes = 0 then
    Result := Copy(Path, First, Index - First)
  else
  begin
    SetLength(Result, Index - First - Escapes);
    var Source := First;
    for var Dest := 1 to Length(Result) do
    begin
      if Path[Source] = '\' then
        Inc(Source);
      Result[Dest] := Path[Source];
      Inc(Source);
    end;
  end;
  Inc(Index);
end;

function JsonPathArrayIndex(const Path: string; var Index: Integer): Integer;
begin
  var First := Index;
  if Path[Index] = '0' then
    Inc(Index)
  else
    while (Index <= Length(Path)) and (Path[Index] >= '0') and (Path[Index] <= '9') do
      Inc(Index);
  if First = Index then
    raise JsonPathError(Path);
  if not Integer.TryParse(Copy(Path, First, Index - First), Result) then
    Result := -1;
end;

function JsonChild(const Node: TJSONValue; const Name: string): TJSONValue;
begin
  if Node is TJSONObject then
    Exit(TJSONObject(Node).GetValue(Name));
  Result := nil;
end;

function TJSONValue.FindValue(const Path: string): TJSONValue;
begin
  Result := Self;
  var I := 1;
  var Size := Length(Path);
  if (Size > 0) and not (Path[I] in ['.', '[']) then
    Result := JsonChild(Result, JsonPathName(Path, I));
  // Finish checking the path even if one of its components is already missing.
  while I <= Size do
  begin
    case Path[I] of
      '.':
        begin
          Inc(I);
          Result := JsonChild(Result, JsonPathName(Path, I));
        end;
      '[':
        begin
          Inc(I);
          if I > Size then
            raise JsonPathError(Path);
          if Path[I] in ['''', '"'] then
            Result := JsonChild(Result, JsonPathQuotedName(Path, I))
          else
          begin
            var Index := JsonPathArrayIndex(Path, I);
            if (Result is TJSONArray) and (Index >= 0) and (Index < TJSONArray(Result).Count) then
              Result := TJSONArray(Result)[Index]
            else
              Result := nil;
          end;
          if (I > Size) or (Path[I] <> ']') then
            raise JsonPathError(Path);
          Inc(I);
        end;
      else raise JsonPathError(Path);
    end;
  end;
end;

function JsonConversionError(const TargetName: string): EJSONException;
begin
  Result := EJSONException.Create('cannot convert a JSON value to `' + TargetName + '`');
end;

procedure RequireJsonKind(const Node: TJSONValue; Kind: TClass; const TargetName: string);
begin
  if not Node.InheritsFrom(Kind) then
    raise EJSONException.Create('cannot convert JSON ' + JsonValueKind(Node) + ' to `' +
      TargetName + '`');
end;

function TJSONValue.ConvertTo(const Target: PTypeInfo): TValue;
begin
  var Context := TRttiContext.Create;
  var Typ := Context.GetType(Target);
  var Name := Typ.Name;
  case Typ.TypeKind of
    TTypeKind.tkClass:
      begin
        var ClassType := Typ.AsInstance.MetaclassType;
        if not ClassType.InheritsFrom(TJSONValue) then
          raise JsonConversionError(Name);
        RequireJsonKind(Self, ClassType, Name);
        Exit(TValue.From<TJSONValue>(Self));
      end;
    TTypeKind.tkUString:
      if Target = TypeInfo(string) then
      begin
        if not ((Self is TJSONString) or (Self is TJSONNumber) or (Self is TJSONBool)) then
          raise EJSONException.Create('cannot convert JSON ' + JsonValueKind(Self) + ' to `' +
            Name + '`');
        Exit(TValue.From<string>(Value));
      end;
    TTypeKind.tkInteger, TTypeKind.tkInt64:
      if (Target = TypeInfo(Byte)) or (Target = TypeInfo(ShortInt)) or
        (Target = TypeInfo(Word)) or (Target = TypeInfo(SmallInt)) or
        (Target = TypeInfo(Integer)) or (Target = TypeInfo(Cardinal)) or
        (Target = TypeInfo(Int64)) or (Target = TypeInfo(UInt64)) then
      begin
        RequireJsonKind(Self, TJSONNumber, Name);
        var Number := TJSONNumber(Self);
        if Target = TypeInfo(UInt64) then
          Exit(TValue.From<UInt64>(Number.AsUInt64));
        var Ordinal := Typ.AsOrdinal;
        Exit(TValue.FromOrdinal(Target,
          Number.ReadInt64(Name, Ordinal.MinValue, Ordinal.MaxValue)));
      end;
    TTypeKind.tkFloat:
      begin
        if Target = TypeInfo(Single) then
        begin
          RequireJsonKind(Self, TJSONNumber, Name);
          var SingleValue := Single(TJSONNumber(Self).ReadDouble(Name));
          if IsInfinite(SingleValue) then
            raise JsonNumberRangeError(Value, Name);
          Exit(TValue.From<Single>(SingleValue));
        end;
        if Target = TypeInfo(Double) then
        begin
          RequireJsonKind(Self, TJSONNumber, Name);
          Exit(TValue.From<Double>(TJSONNumber(Self).AsDouble));
        end;
        if Target = TypeInfo(Currency) then
        begin
          RequireJsonKind(Self, TJSONNumber, Name);
          Exit(TValue.From<Currency>(TJSONNumber(Self).AsCurrency));
        end;
        // The distinct types of Double for dates and times: the days as a number
        if Target = TypeInfo(TDateTime) then
        begin
          RequireJsonKind(Self, TJSONNumber, Name);
          Exit(TValue.From<TDateTime>(TJSONNumber(Self).AsDouble));
        end;
        if Target = TypeInfo(TDate) then
        begin
          RequireJsonKind(Self, TJSONNumber, Name);
          Exit(TValue.From<TDate>(TJSONNumber(Self).AsDouble));
        end;
        if Target = TypeInfo(TTime) then
        begin
          RequireJsonKind(Self, TJSONNumber, Name);
          Exit(TValue.From<TTime>(TJSONNumber(Self).AsDouble));
        end;
      end;
    TTypeKind.tkEnumeration:
      if Target = TypeInfo(Boolean) then
      begin
        RequireJsonKind(Self, TJSONBool, Name);
        Exit(TValue.From<Boolean>(TJSONBool(Self).AsBoolean));
      end;
  end;
  raise JsonConversionError(Name);
end;

function TJSONValue.AsType<T>: T;
begin
  Result := ConvertTo(System.TypeInfo(T)).AsType<T>;
end;

function TJSONValue.GetValue<T>(const Path: string): T;
begin
  var Node := FindValue(Path);
  if Node = nil then
    raise EJSONException.Create('no JSON value at path ''' + Path + '''');
  Result := Node.AsType<T>;
end;

function TJSONValue.TryGetValue<T>(out Value: T): Boolean;
begin
  Result := TryGetValue<T>('', Value);
end;

function TJSONValue.TryGetValue<T>(const Path: string; out Value: T): Boolean;
begin
  try
    Value := GetValue<T>(Path);
    Result := True;
  except
    on EJSONException do
    begin
      Value := Default(T);
      Result := False;
    end;
  end;
end;
