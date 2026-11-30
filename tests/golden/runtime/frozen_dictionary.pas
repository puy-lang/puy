program FrozenDictionary;

// `TFrozenDictionary<K, V>` (docs/spec/stdlib/Puy.Collections/README.md 2): made from a
// `TDictionary<K, V>` (in its order, the source left as it was) or an array of pairs, read with
// `TryGetValue`, `ContainsKey`, `Items[]`, `Count`, `Keys`, `Values`, `ToArray` and `for..in` in
// the order it was made from; a missing key raises `EKeyNotFound`, a duplicate key `EListError`;
// the default value is empty; values read out are copies; it can be held in a `TShared<T>`; a
// nil source raises `EAccessViolation`, as `TDictionary<K, V>.Create(Source)` does.

uses
  System.SysUtils, System.Generics.Collections, Puy.Collections, Puy.Isolates;

type
  TUser = record
    Name: string;
    Age: Integer;
    Tags: TArray<string>;
  end;

function User(const Name: string; Age: Integer): TUser;
begin
  Result := Default(TUser);
  Result.Name := Name;
  Result.Age := Age;
  Result.Tags := [Name + '!'];
end;

var
  Source: TDictionary<string, Integer>;
  D, Empty: TFrozenDictionary<string, Integer>;
  P: TPair<string, Integer>;
  V: Integer;
  Users: TFrozenDictionary<Integer, TUser>;
  U: TUser;
  Shared: TShared<TFrozenDictionary<string, Integer>>;
  Pairs: TArray<TPair<string, Integer>>;
  Missing: TDictionary<string, Integer>;

begin
  Source := TDictionary<string, Integer>.Create;
  try
    Source.Add('one', 1);
    Source.Add('two', 2);
    Source.Add('three', 3);
    Source.Add('four', 4);
    Source.Remove('two');
    D := TFrozenDictionary<string, Integer>.Create(Source);
    Source.Add('five', 5);
    WriteLn(Source.Count, ' ', D.Count);
  finally
    Source.Free;
  end;

  // Lookups
  WriteLn(D['three'], ' ', D.ContainsKey('one'), ' ', D.ContainsKey('two'));
  if D.TryGetValue('fo' + 'ur', V) then
    WriteLn('four = ', V);
  V := 99;
  WriteLn(D.TryGetValue('zero', V), ' ', V);
  try
    WriteLn(D['two']);
  except
    on E: EKeyNotFound do
      WriteLn(E.ClassName, ': ', E.Message);
  end;

  // The order it was made from
  for P in D do
    WriteLn(P.Key, ' => ', P.Value);
  WriteLn(string.Join(',', D.Keys), ' ', Length(D.Values), ' ', D.Values[2]);
  Pairs := D.ToArray;
  WriteLn(Length(Pairs), ' ', Pairs[0].Key, '=', Pairs[0].Value);

  // The default value is empty
  WriteLn(Empty.Count, ' ', Empty.ContainsKey('one'), ' ', Length(Empty.Keys),
    ' ', Length(Empty.ToArray));
  for P in Empty do
    WriteLn('never');
  try
    WriteLn(Empty['one']);
  except
    on E: EKeyNotFound do
      WriteLn(E.Message);
  end;
  Empty := TFrozenDictionary<string, Integer>.Create([]);
  WriteLn(Empty.Count);

  // An array of pairs, its keys checked
  D := TFrozenDictionary<string, Integer>.Create([TPair<string, Integer>.Create('b', 2),
    TPair<string, Integer>.Create('a', 1)]);
  WriteLn(string.Join(',', D.Keys), ' ', D['a']);
  try
    D := TFrozenDictionary<string, Integer>.Create([TPair<string, Integer>.Create('x', 1),
      TPair<string, Integer>.Create('y', 2), TPair<string, Integer>.Create('x', 3)]);
  except
    on E: EListError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn(D.Count);

  // Values read out are copies
  Users := TFrozenDictionary<Integer, TUser>.Create([TPair<Integer, TUser>.Create(7, User('ann', 30)),
    TPair<Integer, TUser>.Create(-1, User('bob', 40))]);
  U := Users[7];
  U.Name := 'changed';
  U.Tags[0] := 'changed';
  WriteLn(Users[7].Name, ' ', Users[7].Tags[0], ' ', Users[-1].Age, ' ', Users.ContainsKey(8));

  // Held in a TShared<T>
  Shared := TShared<TFrozenDictionary<string, Integer>>.Create(
    TFrozenDictionary<string, Integer>.Create([TPair<string, Integer>.Create('k', 42)]));
  WriteLn(Shared.Value['k'], ' ', Shared.Value.Count, ' ', Shared.Value.ContainsKey('j'));
  if Shared.Value.TryGetValue('k', V) then
    WriteLn(V);

  // A nil source
  Missing := nil;
  try
    D := TFrozenDictionary<string, Integer>.Create(Missing);
  except
    on E: EAccessViolation do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
