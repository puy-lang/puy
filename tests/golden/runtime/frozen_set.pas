program FrozenSet;

// `TFrozenSet<T>` (docs/spec/stdlib/Puy.Collections/README.md 3): made from a `THashSet<T>`
// (in its order) or an array (the first of equal elements kept, in its place), read with
// `Contains`, `Count`, `ToArray` and `for..in`; the default value is empty; it can be held in a
// `TShared<T>`, and an element read out is a copy.

uses
  System.SysUtils, System.Generics.Collections, Puy.Collections, Puy.Isolates;

var
  Source: THashSet<string>;
  S, Empty: TFrozenSet<string>;
  X: string;
  Nums: TFrozenSet<Integer>;
  N: Integer;
  Lists: TFrozenSet<TArray<string>>;
  L, M: TArray<string>;
  Shared: TShared<TFrozenSet<Integer>>;

begin
  Source := THashSet<string>.Create;
  try
    Source.Add('red');
    Source.Add('green');
    Source.Add('blue');
    Source.Remove('green');
    Source.Add('green');
    S := TFrozenSet<string>.Create(Source);
    Source.Clear;
  finally
    Source.Free;
  end;
  WriteLn(S.Count, ' ', S.Contains('green'), ' ', S.Contains('Green'));
  for X in S do
    Write(X, ' ');
  WriteLn;
  WriteLn(string.Join(',', S.ToArray));

  // An array: the first of equal elements kept in its place
  Nums := TFrozenSet<Integer>.Create([5, 3, 5, 1, 3, 9]);
  for N in Nums do
    Write(N, ' ');
  WriteLn(Nums.Count);

  // The default value is empty
  WriteLn(Empty.Count, ' ', Empty.Contains(''), ' ', Length(Empty.ToArray));
  for X in Empty do
    WriteLn('never');

  // An element read out is a copy
  Lists := TFrozenSet<TArray<string>>.Create([['a', 'b'], ['c']]);
  for L in Lists do
  begin
    M := L;
    M[0] := 'changed';
    Write(Length(M), ' ');
  end;
  WriteLn(Lists.Contains(['a', 'b']), ' ', Lists.Contains(['changed', 'b']));

  // Held in a TShared<T>
  Shared := TShared<TFrozenSet<Integer>>.Create(TFrozenSet<Integer>.Create([1, 2, 3]));
  WriteLn(Shared.Value.Contains(2), ' ', Shared.Value.Contains(4), ' ', Shared.Value.Count);
end.
