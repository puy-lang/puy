unit Puy.Collections;

// Collections of Puy's own: the dictionary and the set that cannot change once made, kept as
// frozen values that isolates share without copying (docs/spec/isolates.md chapter 6,
// docs/spec/stdlib/Puy.Collections/README.md). Their type arguments are checked by the
// compiler, which knows the types by their full names (isolates.md 1.3).
//
// A frozen dictionary is a TShared<T> of the record of its hash table: the buckets, the hashes
// and the next entries (as THashSet<T> and TDictionary<K, V> keep them; spec/bytecode.md 2.23),
// the keys and the values, made here and frozen whole. A lookup hashes the key here and walks
// the frozen table with FrozenLookup, which compares the keys in the frozen value when
// IsFrozenKey holds (strings, scalars and the records of them), or with FrozenFind, the keys of
// the other types made again one by one and compared with KeyEquals. Only what is found is
// read out of the frozen value (spec/bytecode.md 2.26).

interface

uses
  Puy.Isolates,
  System.Generics.Collections,
  System.SysUtils;

type
  // The hash table of a TFrozenDictionary<K, V>, frozen whole: the first four fields are read by
  // FrozenFind and FrozenLookup, in this order. For the implementation only.
  TFrozenDictionaryTable<K, V> = record
    Buckets: TArray<Integer>;
    Hashes: TArray<Int64>;
    Next: TArray<Integer>;
    Keys: TArray<K>;
    Values: TArray<V>;
  end;

  // The hash table of a TFrozenSet<T>, as TFrozenDictionaryTable<K, V> without the values. For
  // the implementation only.
  TFrozenSetTable<T> = record
    Buckets: TArray<Integer>;
    Hashes: TArray<Int64>;
    Next: TArray<Integer>;
    Keys: TArray<T>;
  end;

  TFrozenDictionaryEnumerator<K, V> = record
  private
    FTable: TShared<TFrozenDictionaryTable<K, V>>;
    FIndex: Integer;
    FCount: Integer;
    function GetCurrent: TPair<K, V>;
  public
    function MoveNext: Boolean;
    property Current: TPair<K, V> read GetCurrent;
  end;

  TFrozenSetEnumerator<T> = record
  private
    FTable: TShared<TFrozenSetTable<T>>;
    FIndex: Integer;
    FCount: Integer;
    function GetCurrent: T;
  public
    function MoveNext: Boolean;
    property Current: T read GetCurrent;
  end;

  TFrozenDictionary<K, V> = record
  private
    // Empty for no entry (the default value)
    FTable: TShared<TFrozenDictionaryTable<K, V>>;
    function IndexOf(const Key: K): Integer;
    function GetItem(const Key: K): V;
    function GetCount: Integer;
    function GetKeys: TArray<K>;
    function GetValues: TArray<V>;
    class function Freeze(const Keys: TArray<K>; const Values: TArray<V>): TFrozenDictionary<K, V>;
        static;
    class function TypeName: string; static;
  public
    class function Create(const Source: TDictionary<K, V>): TFrozenDictionary<K, V>; overload;
        static;
    class function Create(const Items: array of TPair<K, V>): TFrozenDictionary<K, V>; overload;
        static;
    function TryGetValue(const Key: K; out Value: V): Boolean;
    function ContainsKey(const Key: K): Boolean;
    function ToArray: TArray<TPair<K, V>>;
    function GetEnumerator: TFrozenDictionaryEnumerator<K, V>;
    property Items[const Key: K]: V read GetItem; default;
    property Count: Integer read GetCount;
    property Keys: TArray<K> read GetKeys;
    property Values: TArray<V> read GetValues;
  end;

  TFrozenSet<T> = record
  private
    // Empty for no element (the default value)
    FTable: TShared<TFrozenSetTable<T>>;
    function GetCount: Integer;
    class function Freeze(const Items: TArray<T>): TFrozenSet<T>; static;
  public
    class function Create(const Source: THashSet<T>): TFrozenSet<T>; overload; static;
    class function Create(const Items: array of T): TFrozenSet<T>; overload; static;
    function Contains(const Item: T): Boolean;
    function ToArray: TArray<T>;
    function GetEnumerator: TFrozenSetEnumerator<T>;
    property Count: Integer read GetCount;
  end;

implementation

// The number of buckets for Count entries: a power of 2 at least Count (1 for none).
function BucketCount(Count: Integer): Integer;
begin
  Result := 1;
  while Result < Count do
    Result := Result * 2;
end;

{ TFrozenDictionaryEnumerator<K, V> }

function TFrozenDictionaryEnumerator<K, V>.MoveNext: Boolean;
begin
  Inc(FIndex);
  Result := FIndex < FCount;
end;

function TFrozenDictionaryEnumerator<K, V>.GetCurrent: TPair<K, V>;
begin
  Result := Default(TPair<K, V>);
  Result.Key := FTable.Value.Keys[FIndex];
  Result.Value := FTable.Value.Values[FIndex];
end;

{ TFrozenSetEnumerator<T> }

function TFrozenSetEnumerator<T>.MoveNext: Boolean;
begin
  Inc(FIndex);
  Result := FIndex < FCount;
end;

function TFrozenSetEnumerator<T>.GetCurrent: T;
begin
  Result := FTable.Value.Keys[FIndex];
end;

{ TFrozenDictionary<K, V> }

// The name in the messages: that of the instantiation without the unit (spec/collections.md 3.2)
class function TFrozenDictionary<K, V>.TypeName: string;
begin
  Result := FullTypeName(Default(TFrozenDictionary<K, V>));
  if Result.StartsWith('Puy.Collections.') then
    Result := Result.Substring(Length('Puy.Collections.'));
end;

// The table of Keys and Values, frozen: the hashes of the keys, their chains, and EListError for
// two keys equal by KeyEquals. The table is a temporary value, whose arrays the frozen value
// takes over (isolates.md 5.2).
class function TFrozenDictionary<K, V>.Freeze(
  const Keys: TArray<K>;
  const Values: TArray<V>
): TFrozenDictionary<K, V>;
  function Table: TFrozenDictionaryTable<K, V>;
  var
    I, J, Mask: Integer;
    H: Int64;
  begin
    Result := Default(TFrozenDictionaryTable<K, V>);
    SetLength(Result.Buckets, BucketCount(Length(Keys)));
    for I := 0 to High(Result.Buckets) do
      Result.Buckets[I] := -1;
    SetLength(Result.Hashes, Length(Keys));
    SetLength(Result.Next, Length(Keys));
    Mask := Length(Result.Buckets) - 1;
    for I := 0 to High(Keys) do
    begin
      H := KeyHash<K>(Keys[I]);
      J := HashFind(H, Result.Buckets, Result.Hashes, Result.Next, -1);
      while J >= 0 do
      begin
        if KeyEquals<K>(Keys[J], Keys[I]) then
          raise EListError.Create('duplicate key in `' + TypeName + '`');
        J := HashFind(H, Result.Buckets, Result.Hashes, Result.Next, J);
      end;
      Result.Hashes[I] := H;
      Result.Next[I] := Result.Buckets[Integer(H and Mask)];
      Result.Buckets[Integer(H and Mask)] := I;
    end;
    Result.Keys := Keys;
    Result.Values := Values;
  end;

begin
  Result := Default(TFrozenDictionary<K, V>);
  if Length(Keys) > 0 then
    Result.FTable := TShared<TFrozenDictionaryTable<K, V>>.Create(Table);
end;

class function TFrozenDictionary<K, V>.Create(const Source: TDictionary<K, V>): TFrozenDictionary<
  K,
  V
>;
var
  Items: TArray<TPair<K, V>>;
  Keys: TArray<K>;
  Values: TArray<V>;
  I: Integer;
begin
  // nil raises EAccessViolation, as TDictionary<K, V>.Create(Source) does
  Items := Source.ToArray;
  SetLength(Keys, Length(Items));
  SetLength(Values, Length(Items));
  for I := 0 to High(Items) do
  begin
    Keys[I] := Items[I].Key;
    Values[I] := Items[I].Value;
  end;
  Result := Freeze(Keys, Values);
end;

class function TFrozenDictionary<K, V>.Create(const Items: array of TPair<K, V>): TFrozenDictionary<
  K,
  V
>;
var
  Keys: TArray<K>;
  Values: TArray<V>;
  I: Integer;
begin
  SetLength(Keys, Length(Items));
  SetLength(Values, Length(Items));
  for I := 0 to High(Items) do
  begin
    Keys[I] := Items[I].Key;
    Values[I] := Items[I].Value;
  end;
  Result := Freeze(Keys, Values);
end;

// The entry of Key, or -1. The keys FrozenLookup does not compare are made again one by one
// and compared here.
function TFrozenDictionary<K, V>.IndexOf(const Key: K): Integer;
var
  H: Int64;
begin
  H := KeyHash<K>(Key);
  Result := FrozenLookup(FTable, H, Key);
  if not IsFrozenKey(Key) then
    while Result >= 0 do
    begin
      if KeyEquals<K>(FTable.Value.Keys[Result], Key) then
        Exit;
      Result := FrozenFind(FTable, H, Result);
    end;
end;

function TFrozenDictionary<K, V>.TryGetValue(const Key: K; out Value: V): Boolean;
var
  I: Integer;
begin
  I := IndexOf(Key);
  Result := I >= 0;
  if Result then
    Value := FTable.Value.Values[I]
  else
    Value := Default(V);
end;

function TFrozenDictionary<K, V>.ContainsKey(const Key: K): Boolean;
begin
  Result := IndexOf(Key) >= 0;
end;

function TFrozenDictionary<K, V>.GetItem(const Key: K): V;
var
  I: Integer;
begin
  I := IndexOf(Key);
  if I < 0 then
    raise EKeyNotFound.Create('key not found in `' + TypeName + '`');
  Result := FTable.Value.Values[I];
end;

function TFrozenDictionary<K, V>.GetCount: Integer;
begin
  if FTable.IsEmpty then
    Result := 0
  else
    Result := Length(FTable.Value.Keys);
end;

function TFrozenDictionary<K, V>.GetKeys: TArray<K>;
begin
  if FTable.IsEmpty then
    Result := nil
  else
    Result := FTable.Value.Keys;
end;

function TFrozenDictionary<K, V>.GetValues: TArray<V>;
begin
  if FTable.IsEmpty then
    Result := nil
  else
    Result := FTable.Value.Values;
end;

function TFrozenDictionary<K, V>.ToArray: TArray<TPair<K, V>>;
var
  Keys: TArray<K>;
  Values: TArray<V>;
  I: Integer;
begin
  Keys := GetKeys;
  Values := GetValues;
  SetLength(Result, Length(Keys));
  for I := 0 to High(Keys) do
  begin
    Result[I] := Default(TPair<K, V>);
    Result[I].Key := Keys[I];
    Result[I].Value := Values[I];
  end;
end;

function TFrozenDictionary<K, V>.GetEnumerator: TFrozenDictionaryEnumerator<K, V>;
begin
  Result := Default(TFrozenDictionaryEnumerator<K, V>);
  Result.FTable := FTable;
  Result.FIndex := -1;
  Result.FCount := GetCount;
end;

{ TFrozenSet<T> }

// The table of the distinct elements of Items, the first of equal ones kept in its place,
// frozen.
class function TFrozenSet<T>.Freeze(const Items: TArray<T>): TFrozenSet<T>;
  function Table: TFrozenSetTable<T>;
  var
    I, J, N, Mask: Integer;
    H: Int64;
    Found: Boolean;
  begin
    Result := Default(TFrozenSetTable<T>);
    SetLength(Result.Buckets, BucketCount(Length(Items)));
    for I := 0 to High(Result.Buckets) do
      Result.Buckets[I] := -1;
    SetLength(Result.Hashes, Length(Items));
    SetLength(Result.Next, Length(Items));
    SetLength(Result.Keys, Length(Items));
    Mask := Length(Result.Buckets) - 1;
    N := 0;
    for I := 0 to High(Items) do
    begin
      H := KeyHash<T>(Items[I]);
      Found := False;
      J := HashFind(H, Result.Buckets, Result.Hashes, Result.Next, -1);
      while J >= 0 do
      begin
        if KeyEquals<T>(Result.Keys[J], Items[I]) then
        begin
          Found := True;
          Break;
        end;
        J := HashFind(H, Result.Buckets, Result.Hashes, Result.Next, J);
      end;
      if not Found then
      begin
        Result.Keys[N] := Items[I];
        Result.Hashes[N] := H;
        Result.Next[N] := Result.Buckets[Integer(H and Mask)];
        Result.Buckets[Integer(H and Mask)] := N;
        Inc(N);
      end;
    end;
    SetLength(Result.Hashes, N);
    SetLength(Result.Next, N);
    SetLength(Result.Keys, N);
  end;

begin
  Result := Default(TFrozenSet<T>);
  if Length(Items) > 0 then
    Result.FTable := TShared<TFrozenSetTable<T>>.Create(Table);
end;

class function TFrozenSet<T>.Create(const Source: THashSet<T>): TFrozenSet<T>;
begin
  // nil raises EAccessViolation, as THashSet<T>.Create(Source) does
  Result := Freeze(Source.ToArray);
end;

class function TFrozenSet<T>.Create(const Items: array of T): TFrozenSet<T>;
var
  A: TArray<T>;
  I: Integer;
begin
  SetLength(A, Length(Items));
  for I := 0 to High(Items) do
    A[I] := Items[I];
  Result := Freeze(A);
end;

function TFrozenSet<T>.Contains(const Item: T): Boolean;
var
  H: Int64;
  I: Integer;
begin
  H := KeyHash<T>(Item);
  I := FrozenLookup(FTable, H, Item);
  if not IsFrozenKey(Item) then
    while I >= 0 do
    begin
      if KeyEquals<T>(FTable.Value.Keys[I], Item) then
        Exit(True);
      I := FrozenFind(FTable, H, I);
    end;
  Result := I >= 0;
end;

function TFrozenSet<T>.GetCount: Integer;
begin
  if FTable.IsEmpty then
    Result := 0
  else
    Result := Length(FTable.Value.Keys);
end;

function TFrozenSet<T>.ToArray: TArray<T>;
begin
  if FTable.IsEmpty then
    Result := nil
  else
    Result := FTable.Value.Keys;
end;

function TFrozenSet<T>.GetEnumerator: TFrozenSetEnumerator<T>;
begin
  Result := Default(TFrozenSetEnumerator<T>);
  Result.FTable := FTable;
  Result.FIndex := -1;
  Result.FCount := GetCount;
end;

end.
