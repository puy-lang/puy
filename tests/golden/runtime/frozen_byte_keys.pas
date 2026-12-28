program FrozenByteKeys;

// Looking up `TFrozenDictionary<Byte, V>` and `TFrozenSet<Byte>` (docs/spec/bytecode.md 2.26),
// whose keys are held one byte each: keys present and missing, 0 and 255, an empty table, every
// value. The other ordinal types near `Byte` hold their keys in four bytes (the subranges of
// numbers) or in slots of 64 bits (a distinct type, `ShortInt`, `Boolean`, `Char`, enumerations)
// and give the same results.

uses
  System.SysUtils, System.Generics.Collections, Puy.Collections;

type
  TSmall = 0..200;
  TOffset = 10..20;
  TOctet = type Byte;
  TColor = (Red, Green, Blue);
  TWarm = TColor.Red..TColor.Green;
  TBox = record
    B: Byte;
  end;

// Every key of `Present` is found with its index as the value, `Missing` is not
procedure Check<K>(const Name: string; const Present: TArray<K>; const Missing: K);
var
  D: TFrozenDictionary<K, Integer>;
  S: TFrozenSet<K>;
  Pairs: TArray<TPair<K, Integer>>;
  I, V: Integer;
begin
  SetLength(Pairs, Length(Present));
  for I := 0 to High(Present) do
    Pairs[I] := TPair<K, Integer>.Create(Present[I], I);
  D := TFrozenDictionary<K, Integer>.Create(Pairs);
  S := TFrozenSet<K>.Create(Present);
  Write(Name, ': ', D.Count, ' ', S.Count, ' |');
  for I := 0 to High(Present) do
    Write(' ', D[Present[I]], ' ', S.Contains(Present[I]));
  V := 99;
  WriteLn(' | ', D.TryGetValue(Missing, V), ' ', V, ' ', D.ContainsKey(Missing), ' ',
    S.Contains(Missing));
end;

var
  Source: TDictionary<Byte, Integer>;
  D: TFrozenDictionary<Byte, Integer>;
  S: TFrozenSet<Byte>;
  All: TArray<Byte>;
  I, V, Found: Integer;
  Full, Empty: TBox;

begin
  // From a TDictionary
  Source := TDictionary<Byte, Integer>.Create;
  try
    Source.Add(9, 8);
    Source.Add(0, 1);
    Source.Add(255, 2);
    D := TFrozenDictionary<Byte, Integer>.Create(Source);
  finally
    Source.Free;
  end;
  if D.TryGetValue(9, V) then
    WriteLn(D.Count, ' ', V, ' ', D[0], ' ', D[255], ' ', D.ContainsKey(1), ' ',
      D.ContainsKey(254));
  try
    WriteLn(D[1]);
  except
    on E: EKeyNotFound do
      WriteLn(E.ClassName);
  end;

  // Duplicate keys
  S := TFrozenSet<Byte>.Create([7, 0, 7, 255, 0]);
  WriteLn(S.Count, ' ', S.Contains(7), ' ', S.Contains(0), ' ', S.Contains(255), ' ',
    S.Contains(8));
  try
    D := TFrozenDictionary<Byte, Integer>.Create([TPair<Byte, Integer>.Create(5, 1),
      TPair<Byte, Integer>.Create(5, 2)]);
  except
    on E: EListError do
      WriteLn(E.ClassName);
  end;

  // Empty tables: made from nothing, and the default value
  D := TFrozenDictionary<Byte, Integer>.Create([]);
  S := TFrozenSet<Byte>.Create([]);
  WriteLn(D.Count, ' ', D.ContainsKey(0), ' ', S.Count, ' ', S.Contains(0));
  D := Default(TFrozenDictionary<Byte, Integer>);
  S := Default(TFrozenSet<Byte>);
  WriteLn(D.Count, ' ', D.ContainsKey(0), ' ', S.Count, ' ', S.Contains(0));

  // Every value, then every even one
  SetLength(All, 256);
  for I := 0 to 255 do
    All[I] := I;
  S := TFrozenSet<Byte>.Create(All);
  Found := 0;
  for I := 0 to 255 do
    if S.Contains(I) then
      Inc(Found);
  Write(S.Count, ' ', Found);
  for I := 0 to 255 do
    All[I] := I and $FE;
  S := TFrozenSet<Byte>.Create(All);
  Found := 0;
  for I := 0 to 255 do
    if S.Contains(I) = not Odd(I) then
      Inc(Found);
  WriteLn(' ', S.Count, ' ', Found);

  // Byte and the types near it
  Check<Byte>('Byte', [0, 9, 255], 1);
  Check<TSmall>('0..200', [0, 9, 200], 1);
  Check<TOffset>('10..20', [10, 20], 11);
  Check<TOctet>('type Byte', [0, 9, 255], 1);
  Check<ShortInt>('ShortInt', [-128, -1, 0, 127], 1);
  Check<Boolean>('Boolean', [True], False);
  Check<Char>('Char', [#0, 'a', #255, #$3042], 'b');
  Check<TColor>('TColor', [TColor.Blue, TColor.Red], TColor.Green);
  Check<TWarm>('Red..Green', [TColor.Red], TColor.Green);
  Full.B := 255;
  Empty.B := 0;
  Check<TBox>('record of a Byte', [Full], Empty);
end.
