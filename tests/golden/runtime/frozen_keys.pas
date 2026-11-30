program FrozenKeys;

// The keys of `TFrozenDictionary<K, V>` and `TFrozenSet<T>` (docs/spec/isolates.md chapter 6)
// are compared by the default key equality of their type: strings by content whatever their
// form, scalars, and records of them (in the frozen value); `Double` (0.0 equal to -0.0, NaN to
// NaN), a record with a `Double`, `UTF8String`, dynamic arrays, a record with its own `Equal`
// and `TShared<T>` or a frozen set (its identity) by `KeyEquals` on each candidate made again.
// The comparer of a source `TDictionary<K, V>` is not kept: keys equal by default are
// duplicates.

uses
  System.SysUtils, System.Generics.Defaults, System.Generics.Collections, Puy.Collections,
  Puy.Isolates;

type
  TColor = (Red, Green, Blue);
  TInner = record
    A: Integer;
    B: string;
  end;
  TKey = record
    Name: string;
    Id: Int64;
    Inner: TInner;
    Color: TColor;
  end;
  TPoint = record
    X: Integer;
    Y: Int64;
    C: Char;
  end;
  TMeasure = record
    Name: string;
    Value: Double;
  end;
  // Equal ignoring the case of the name
  TName = record
    Text: string;
    class operator Equal(const A, B: TName): Boolean;
    function GetHashCode: Int64;
  end;

class operator TName.Equal(const A, B: TName): Boolean;
begin
  Result := SameText(A.Text, B.Text);
end;

function TName.GetHashCode: Int64;
begin
  Result := KeyHash(UpperCase(Text));
end;

function Key(const Name: string; Id: Int64; const B: string): TKey;
begin
  Result := Default(TKey);
  Result.Name := Name;
  Result.Id := Id;
  Result.Inner.A := Length(B);
  Result.Inner.B := B;
end;

function Point(X: Integer; Y: Int64): TPoint;
begin
  Result := Default(TPoint);
  Result.X := X;
  Result.Y := Y;
  Result.C := 'p';
end;

function Measure(const Name: string; Value: Double): TMeasure;
begin
  Result := Default(TMeasure);
  Result.Name := Name;
  Result.Value := Value;
end;

function Name(const Text: string): TName;
begin
  Result := Default(TName);
  Result.Text := Text;
end;

var
  Ints: TFrozenDictionary<Integer, string>;
  Strs: TFrozenSet<string>;
  Chars: TFrozenSet<Char>;
  Colors: TFrozenSet<TColor>;
  Keys: TFrozenDictionary<TKey, Integer>;
  Measures: TFrozenSet<TMeasure>;
  Points: TFrozenSet<TPoint>;
  Doubles: TFrozenSet<Double>;
  Names: TFrozenDictionary<TName, Integer>;
  Utf8: TFrozenSet<UTF8String>;
  Arrays: TFrozenSet<TArray<Integer>>;
  A, B: TShared<string>;
  SharedKeys: TFrozenSet<TShared<string>>;
  One, Other: TFrozenSet<Integer>;
  Sets: TFrozenSet<TFrozenSet<Integer>>;
  Source: TDictionary<string, Integer>;
  Folded: TFrozenDictionary<string, Integer>;
  Many: TArray<TPair<Integer, string>>;
  I, Found: Integer;
  Zero, NaN: Double;
  Wide: string;

begin
  // Scalars, many entries in each chain
  SetLength(Many, 1000);
  for I := 0 to High(Many) do
    Many[I] := TPair<Integer, string>.Create(I * 1024 - 500, IntToStr(I));
  Ints := TFrozenDictionary<Integer, string>.Create(Many);
  Found := 0;
  for I := -2000 to 1100000 do
    if Ints.ContainsKey(I) then
      Inc(Found);
  WriteLn(Ints.Count, ' ', Found, ' ', Ints[-500], ' ', Ints[999 * 1024 - 500]);
  Chars := TFrozenSet<Char>.Create(['a', 'Z', #$3042]);
  Colors := TFrozenSet<TColor>.Create([TColor.Blue, TColor.Red, TColor.Blue]);
  WriteLn(Chars.Contains(#$3042), ' ', Chars.Contains('z'), ' ', Colors.Count, ' ',
    Colors.Contains(TColor.Green));

  // Strings in any form, the empty string a key like any other
  Wide := 'caf' + #$E9;
  Strs := TFrozenSet<string>.Create(['', 'short', 'a longer string than a short one', Wide,
    #$3042#$3044]);
  WriteLn(Strs.Contains(''), ' ', Strs.Contains('sh' + 'ort'), ' ',
    Strs.Contains('a longer string than a short ' + 'one'), ' ', Strs.Contains('caf' + #$E9),
    ' ', Strs.Contains(#$3042 + #$3044), ' ', Strs.Contains('Short'));

  // Records of strings and scalars, the default value a key like any other
  Keys := TFrozenDictionary<TKey, Integer>.Create([TPair<TKey, Integer>.Create(Key('a', 1, 'x'), 10),
    TPair<TKey, Integer>.Create(Key('a', 2, 'x'), 20), TPair<TKey, Integer>.Create(Default(TKey), 0),
    TPair<TKey, Integer>.Create(Key('a', 1, ''), 30)]);
  WriteLn(Keys[Key('a', 1, 'x')], ' ', Keys[Key('a', 2, 'x')], ' ', Keys[Key('', 0, '')], ' ',
    Keys[Key('a', 1, '')], ' ', Keys.ContainsKey(Key('a', 1, 'y')), ' ',
    Keys.ContainsKey(Key('b', 1, 'x')));

  // Records of scalars only (their keys kept as plain words)
  Points := TFrozenSet<TPoint>.Create([Point(1, 2), Point(2, 1), Default(TPoint)]);
  WriteLn(Points.Contains(Point(1, 2)), ' ', Points.Contains(Default(TPoint)), ' ',
    Points.Contains(Point(1, 3)), ' ', Points.Count);

  // Double, and a record with one: compared with KeyEquals
  Zero := 0;
  NaN := Zero / Zero;
  Doubles := TFrozenSet<Double>.Create([0.0, NaN, 1.5, -Zero, NaN]);
  WriteLn(Doubles.Count, ' ', Doubles.Contains(-Zero), ' ', Doubles.Contains(NaN), ' ',
    Doubles.Contains(2.5));
  Measures := TFrozenSet<TMeasure>.Create([Measure('m', 0.0), Measure('n', 1.25)]);
  WriteLn(Measures.Contains(Measure('m', -Zero)), ' ', Measures.Contains(Measure('n', 1.5)));

  // A record with its own Equal
  Names := TFrozenDictionary<TName, Integer>.Create([TPair<TName, Integer>.Create(Name('Ada'), 1),
    TPair<TName, Integer>.Create(Name('Grace'), 2)]);
  WriteLn(Names[Name('ADA')], ' ', Names[Name('grace')], ' ', Names.ContainsKey(Name('Alan')));
  try
    Names := TFrozenDictionary<TName, Integer>.Create([TPair<TName, Integer>.Create(Name('x'), 1),
      TPair<TName, Integer>.Create(Name('X'), 2)]);
  except
    on E: EListError do
      WriteLn(E.Message);
  end;

  // UTF8String and dynamic arrays
  Utf8 := TFrozenSet<UTF8String>.Create([UTF8String('one'), UTF8String('two')]);
  WriteLn(Utf8.Contains(UTF8String('tw') + UTF8String('o')), ' ', Utf8.Contains(UTF8String('three')));
  Arrays := TFrozenSet<TArray<Integer>>.Create([[1, 2], [2, 1], []]);
  WriteLn(Arrays.Count, ' ', Arrays.Contains([2, 1]), ' ', Arrays.Contains([]), ' ',
    Arrays.Contains([1]));

  // TShared<T> by its identity
  A := TShared<string>.Create('same');
  B := TShared<string>.Create('same');
  SharedKeys := TFrozenSet<TShared<string>>.Create([A]);
  WriteLn(SharedKeys.Contains(A), ' ', SharedKeys.Contains(B));
  One := TFrozenSet<Integer>.Create([1]);
  Other := TFrozenSet<Integer>.Create([1]);
  Sets := TFrozenSet<TFrozenSet<Integer>>.Create([One, Default(TFrozenSet<Integer>)]);
  WriteLn(Sets.Contains(One), ' ', Sets.Contains(Other), ' ',
    Sets.Contains(TFrozenSet<Integer>.Create([])));

  // The comparer of the source is not kept
  Source := TDictionary<string, Integer>.Create(TStringComparer.OrdinalIgnoreCase);
  try
    Source.Add('Key', 1);
    Folded := TFrozenDictionary<string, Integer>.Create(Source);
    WriteLn(Folded.ContainsKey('Key'), ' ', Folded.ContainsKey('KEY'));
  finally
    Source.Free;
  end;
  // A comparer for which no two keys are equal: keys equal by default are duplicates
  Source := TDictionary<string, Integer>.Create(TEqualityComparer<string>.Construct(
    function(const L, R: string): Boolean begin Result := False end,
    function(const S: string): Int64 begin Result := 0 end));
  try
    Source.Add('k', 1);
    Source.Add('k', 2);
    try
      Folded := TFrozenDictionary<string, Integer>.Create(Source);
    except
      on E: EListError do
        WriteLn(Source.Count, ' ', E.Message);
    end;
  finally
    Source.Free;
  end;
end.
