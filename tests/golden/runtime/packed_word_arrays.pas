program PackedWordArrays;

// Dynamic arrays held four bytes per element (types.md 9; requirements §5.5): `Integer`,
// `Cardinal`, `Single`, their distinct types and the subranges of the first two. Every operation
// gives what an array of another type gives (`Wide`, of `Int64` or `Double`), at the ends of the
// ranges too, alone and in generic code.

uses
  System.SysUtils, System.Math, System.Generics.Collections, Puy.Collections;

type
  TOffset = -5..100;
  TBig = 0..4000000000;
  TId = type Integer;
  TAddr = type Cardinal;
  TCoord = type Single;
  TThree<T> = array[0..2] of T;

function Text<T>(const A: array of T): string;
begin
  Result := IntToStr(Length(A)) + ':';
  for var X in A do
    Result := Result + ' ' + Format('%s', [TValue.From<T>(X).ToString]);
end;

procedure Bump<T>(var X: T; const V: T);
begin
  X := V;
end;

// A value open array parameter is a copy
function Changed<T>(A: array of T; const V: T): string;
begin
  A[0] := V;
  Result := Text<T>(A);
end;

// A, B and C are values of T in ascending order
procedure Check<T>(const Name: string; const A, B, C: T);
begin
  WriteLn('-- ', Name);
  var X: TArray<T> := [C, A, B];
  var Y := X;
  X[1] := B;
  WriteLn('shared ', Text<T>(Y), ' ', KeyEquals(X, Y));
  SetLength(Y, 5);
  Y[4] := C;
  WriteLn('grown ', Text<T>(Y), ' / ', Text<T>(X));
  SetLength(Y, 2);
  WriteLn('cut ', Text<T>(Y));
  WriteLn('joined ', Text<T>(X + Y), ' / ', Text<T>(Concat(Y, X, Y)));
  WriteLn('copy ', Text<T>(Copy(X, 1, 2)), ' slice ', Text<T>(X[..1]));
  Insert(A, X, 1);
  Insert(Y, X, 0);
  Insert(X, X, Length(X));
  WriteLn('inserted ', Text<T>(X));
  Delete(X, 1, 8);
  WriteLn('deleted ', Text<T>(X));
  Bump<T>(X[0], C);
  WriteLn('var ', Text<T>(X), ' value ', Changed<T>(X, A), ' ', Text<T>(X));
  var Fixed := Default(TThree<T>);
  Fixed[0] := B;
  Fixed[2] := A;
  WriteLn('static ', Text<T>(Fixed), ' ', Changed<T>(Fixed, C));

  var L := TList<T>.Create;
  for var I := 1 to 4 do
  begin
    L.Add(C);
    L.Add(A);
    L.Add(B);
  end;
  L.Sort;
  WriteLn('sorted ', Text<T>(L.ToArray));
  L.Reverse;
  L.Move(0, 11);
  L.Exchange(0, 4);
  WriteLn('moved ', Text<T>(L.ToArray), ' at ', L.IndexOf(A), ' ', L.IndexOf(B), ' ',
    L.LastIndexOf(C));
  L.Free;

  var D := TDictionary<T, T>.Create;
  D.Add(A, C);
  D.Add(C, B);
  D.AddOrSetValue(A, B);
  D.Add(B, A);
  D.Remove(C);
  var V: T;
  WriteLn('dictionary ', D.Count, ' ', D.TryGetValue(A, V), ' ', TValue.From<T>(V).ToString, ' ',
    D.ContainsKey(C), ' ', Text<T>(D.Keys.ToArray), ' ', Text<T>(D.Values.ToArray), ' ',
    D.ContainsValue(A));
  var F := TFrozenDictionary<T, T>.Create(D);
  WriteLn('frozen ', TValue.From<T>(F[A]).ToString, ' ', TValue.From<T>(F[B]).ToString, ' ',
    F.ContainsKey(C), ' ', Text<T>(F.Keys));
  D.Free;
  try
    WriteLn(TValue.From<T>(X[Length(X)]).ToString);
  except
    on E: ERangeError do
      WriteLn(E.Message);
  end;
end;

// A subrange keeps a value out of its range under {$R-}, so it is held at the size of its base
// type
{$R-}
procedure OutOfRange;
begin
  var N := 1000000;
  var M: Int64 := 4294967295;
  var A: TArray<TOffset> := [N, -N];
  var B: TArray<TBig> := [M];
  WriteLn('out of range ', Integer(A[0]), ' ', Integer(A[1]), ' ', Cardinal(B[0]));
  // A distinct type wraps around as its root does
  var W: TArray<TAddr> := [High(Cardinal), 0, TAddr(M + 6)];
  {$Q-}
  Inc(W[0]);
  Dec(W[1]);
  {$Q+}
  WriteLn('wrapped ', W[0], ' ', W[1], ' ', W[2]);
end;
{$R+}

procedure Singles;
begin
  var A: TArray<Single> := [NaN, -0.0, NegInfinity, 1.5, 0.0, Infinity];
  WriteLn(IsNan(A[0]), ' ', Sign(A[1]), ' ', 1 / A[2] = 0, ' ', A[5]);
  TArray.Sort<Single>(A);
  WriteLn(Text<Single>(A));
end;

begin
  Check<Integer>('Integer', Low(Integer), -1, High(Integer));
  Check<Cardinal>('Cardinal', 0, 2147483648, High(Cardinal));
  Check<Single>('Single', -1.5, 0.1, 3.0e38);
  Check<TOffset>('TOffset', -5, 0, 100);
  Check<TBig>('TBig', 0, 3000000000, 4000000000);
  Check<TId>('TId', -7, 0, 7);
  Check<TAddr>('TAddr', 1, 2, 4000000000);
  Check<TCoord>('TCoord', -2.5, 0, 2.5);
  Check<Int64>('Int64', Low(Int64), -1, High(Int64));
  OutOfRange;
  Singles;
end.
