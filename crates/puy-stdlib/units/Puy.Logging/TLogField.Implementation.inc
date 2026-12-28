// ===== TLogField (docs/spec/stdlib/Puy.Logging/README.md 3) =====

const
  // The key of an element that is not a key where one is expected, or of a key without a value.
  BadKey = '!BADKEY';

function TLogField.IsGroup: Boolean;
begin
  Result := Value.IsType<TArray<TLogField>>;
end;

function LogField(const Key: string; const Value: TValue): TLogField;
begin
  Result := Default(TLogField);
  Result.Key := Key;
  Result.Value := Value;
end;

// The fields of a call (docs/spec/stdlib/Puy.Logging/README.md 3.1): a TLogField is a field, a
// string is a key whose value is the next element, and anything else (or a key without a value)
// is the value of a field whose key is !BADKEY.
// A key (string) is looked at first and read in the same call (TryAsType), so the common shape
// ['key', Value, ...] costs one read of the element; a key of UTF8String is looked at last. The
// array is made for that shape (a field from each 2 elements) and grown for the others.
function ReadFields(const Fields: array of const): TArray<TLogField>;
begin
  var Count := Length(Fields);
  SetLength(Result, (Count + 1) div 2);
  var N := 0;
  var I := 0;
  var Key: string;
  while I < Count do
  begin
    if N = Length(Result) then
      SetLength(Result, Count);
    var HasValue := I + 1 < Count;
    if HasValue and Fields[I].TryAsType<string>(Key) then
    begin
      Result[N].Key := Key;
      Result[N].Value := Fields[I + 1];
      Inc(I, 2);
    end
    else if Fields[I].TryAsType<TLogField>(Result[N]) then
      Inc(I)
    else if HasValue and Fields[I].IsType<UTF8String> then
    begin
      Result[N].Key := Fields[I].AsString;
      Result[N].Value := Fields[I + 1];
      Inc(I, 2);
    end
    else
    begin
      Result[N].Key := BadKey;
      Result[N].Value := Fields[I];
      Inc(I);
    end;
    Inc(N);
  end;
  if N < Length(Result) then
    SetLength(Result, N);
end;

function LogGroup(const Key: string; const Fields: array of const): TLogField;
begin
  Result := Default(TLogField);
  Result.Key := Key;
  Result.Value := TValue.From<TArray<TLogField>>(ReadFields(Fields));
end;

// The fields of A followed by those of B.
function JoinFields(const A, B: TArray<TLogField>): TArray<TLogField>;
begin
  if Length(B) = 0 then
    Exit(A);
  if Length(A) = 0 then
    Exit(B);
  SetLength(Result, Length(A) + Length(B));
  for var I := 0 to High(A) do
    Result[I] := A[I];
  for var I := 0 to High(B) do
    Result[Length(A) + I] := B[I];
end;

const
  // The shape of an entry whose value is the JSON text of the typed conversion of the value of
  // the field (docs/spec/bytecode.md 2.28)
  ShapeJson = -2;

// The JSON text of the typed conversion of V (README 5), or why it cannot be written; nothing
// for the values the writer of the log writes itself, and without Puy.Json in the program (it
// sets SerialJsonText: the typed conversion through RTTI weighs nothing on the programs without
// it, nor on those that give no such value to a log; docs/spec/units.md 6.1). A TLogField where
// a value is expected is written as without Puy.Json, so that LogField and LogGroup do not count
// as such values.
function TypedText(const V: TValue; out Text: string): TSerialTextKind;
begin
  Text := '';
  case V.Kind of
    TTypeKind.tkClass, TTypeKind.tkRecord, TTypeKind.tkDynArray, TTypeKind.tkArray:
    begin
      SerialLogUseJson<Integer>;
      if Assigned(SerialJsonText) and not V.IsType<TLogField> then
        Exit(SerialJsonText(V, Text));
    end;
  end;
  Result := TSerialTextKind.stNone;
end;

type
  // The fields of a record laid out for LogWrite (docs/spec/bytecode.md 2.28): for each entry a
  // key, a value and a shape (-1 for a field of the value, N for a group of the next N entries).
  TLogLayout = record
    Keys: TArray<string>;
    Values: TArray<TValue>;
    Shape: TArray<Integer>;
    Count: Integer;
    procedure Add(const Key: string; const Value: TValue; AShape: Integer);
    procedure AddField(const F: TLogField);
    procedure AddFields(const Fields: TArray<TLogField>);
    procedure Finish;
  end;

procedure TLogLayout.Add(const Key: string; const Value: TValue; AShape: Integer);
begin
  if Count = Length(Keys) then
  begin
    var Room := Count * 2 + 4;
    SetLength(Keys, Room);
    SetLength(Values, Room);
    SetLength(Shape, Room);
  end;
  Keys[Count] := Key;
  Values[Count] := Value;
  Shape[Count] := AShape;
  Inc(Count);
end;

procedure TLogLayout.AddField(const F: TLogField);
begin
  if F.IsGroup then
  begin
    var Inner := F.Value.AsType<TArray<TLogField>>;
    Add(F.Key, TValue.Empty, Length(Inner));
    for var G in Inner do
      AddField(G);
  end
  else
  begin
    // A record or an instance as the JSON text of the typed conversion, or as why it cannot be
    // written
    var Text: string;
    case TypedText(F.Value, Text) of
      TSerialTextKind.stJson:
        Add(F.Key, Text, ShapeJson);
      TSerialTextKind.stError:
        Add(F.Key, Text, -1);
    else
      Add(F.Key, F.Value, -1);
    end;
  end;
end;

procedure TLogLayout.AddFields(const Fields: TArray<TLogField>);
begin
  for var F in Fields do
    AddField(F);
end;

procedure TLogLayout.Finish;
begin
  SetLength(Keys, Count);
  SetLength(Values, Count);
  SetLength(Shape, Count);
end;
