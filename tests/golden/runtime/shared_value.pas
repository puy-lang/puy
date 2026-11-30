program SharedValue;

// `TShared<T>` (docs/spec/isolates.md chapter 5): `Create` freezes the value (a variable is
// copied, so changing it later is not seen), `S.Value` and the fields and elements after it are
// read through the frozen value, `Length` / `High` and comparisons read it in place, a string
// read out can be changed like any other, records and arrays read out are copies, a nested
// `TShared<T>` is shared, `for..in` over an array in it reads element by element, and an empty
// one raises `EInvalidOperation` on `Value`.

uses
  System.SysUtils, System.Generics.Collections, Puy.Isolates;

type
  TPoint = record
    X, Y: Integer;
  end;
  TInner = record
    Title: string;
  end;
  TLine = record
    Name: string;
    Nums: TArray<Integer>;
  end;
  TConfig = record
    Name: string;
    Port: Integer;
    Lines: TArray<TLine>;
    Tags: TArray<string>;
    Fixed: array[0..2] of Integer;
    Grid: array[0..1, 0..1] of string;
    Points: TArray<TPoint>;
    Inner: TShared<TInner>;
    U: UTF8String;
  end;

function MakeInner: TInner;
begin
  Result := Default(TInner);
  Result.Title := 'inner';
end;

function Load: TConfig;
begin
  Result := Default(TConfig);
  Result.Name := 'server-' + IntToStr(42);
  Result.Port := 8080;
  SetLength(Result.Lines, 2);
  Result.Lines[0].Name := 'first';
  Result.Lines[1].Name := 'second';
  Result.Lines[1].Nums := [1, 2, 3];
  Result.Tags := ['a', 'bé', 'c'];
  Result.Fixed[1] := 7;
  Result.Grid[1, 0] := 'g10';
  Result.Points := [Default(TPoint), Default(TPoint)];
  Result.Points[1].X := 3;
  Result.Points[1].Y := 4;
  Result.Inner := TShared<TInner>.Create(MakeInner);
  Result.U := 'utf8 é';
end;

// `Value` with `T` a type parameter: the whole value
function Get<T>(const S: TShared<T>): T;
begin
  Result := S.Value;
end;

// Records read out into local variables (kept field by field)
procedure ReadLocal(const S: TShared<TConfig>);
var
  L: TLine;
  P: TPoint;
begin
  L := S.Value.Lines[1];
  P := S.Value.Points[1];
  L.Nums[0] := 9;
  WriteLn(L.Name, ' ', L.Nums[0], ' ', L.Nums[2], ' ', P.X + P.Y, ' ', S.Value.Lines[1].Nums[0]);
end;

var
  S, S2: TShared<TConfig>;
  E: TShared<string>;
  SA: TShared<TArray<Integer>>;
  SI: TShared<Integer>;
  C: TConfig;
  P: TPoint;
  A: TArray<Integer>;
  D: TDictionary<TShared<Integer>, string>;
  N, G: string;
  I: Integer;

begin
  WriteLn(S.IsEmpty);
  S := TShared<TConfig>.Create(Load);
  WriteLn(S.IsEmpty);
  // Paths, lengths and comparisons
  WriteLn(S.Value.Name, ' ', S.Value.Port, ' ', S.Value.Fixed[1], ' ', S.Value.Grid[1, 0]);
  WriteLn(Length(S.Value.Lines), ' ', S.Value.Lines[1].Name, ' ', S.Value.Lines[1].Nums[2]);
  WriteLn(Length(S.Value.Lines[1].Nums), ' ', High(S.Value.Tags), ' ', S.Value.Tags[1],
    ' ', Length(S.Value.Name));
  WriteLn(S.Value.Name = 'server-42', ' ', S.Value.Port > 80, ' ', S.Value.Name[1]);
  WriteLn(S.Value.Inner.Value.Title, ' ', S.Value.U, ' ', Length(S.Value.U));
  // A string read out is changed like any other, and the frozen value stays the same
  N := S.Value.Name;
  N[1] := 'S';
  N := N + '!';
  WriteLn(N, ' ', S.Value.Name);
  // Records and arrays read out are copies
  C := S.Value;
  C.Name := 'changed';
  C.Lines[1].Nums[0] := 100;
  WriteLn(C.Name, ' ', C.Lines[1].Nums[0], ' ', S.Value.Name, ' ', S.Value.Lines[1].Nums[0]);
  P := S.Value.Points[1];
  P.X := 30;
  WriteLn(P.X, ' ', P.Y, ' ', S.Value.Points[1].X);
  WriteLn(Get<TConfig>(S).Points[1].Y, ' ', Get<TInner>(S.Value.Inner).Title);
  ReadLocal(S);
  // Copies of `TShared<T>` share the frozen value
  S2 := S;
  WriteLn(S2.Value.Tags[2]);
  for I := 0 to High(S.Value.Lines) do
    WriteLn(I, ' ', S.Value.Lines[I].Name);
  // `for..in` over an array in the frozen value
  for var T in S.Value.Tags do
    Write(T, Length(T), ' ');
  WriteLn;
  for var Q in S.Value.Points do
    Write(Q.X, ',', Q.Y, ' ');
  WriteLn;
  for G in S.Value.Tags do
    if G = 'bé' then
      Break;
  WriteLn(G);
  // A variable given to `Create` is copied
  A := [1, 2, 3];
  SA := TShared<TArray<Integer>>.Create(A);
  A[0] := 10;
  WriteLn(SA.Value[0], ' ', A[0]);
  A := SA.Value;
  A[1] := 20;
  WriteLn(A[1], ' ', SA.Value[1], ' ', Length(SA.Value));
  for var X in SA.Value do
    Write(X, ' ');
  WriteLn;
  SI := TShared<Integer>.Create(5);
  WriteLn(SI.Value + 1);
  // As a key, `TShared<T>` is the frozen value it holds
  D := TDictionary<TShared<Integer>, string>.Create;
  D.Add(SI, 'five');
  WriteLn(D.ContainsKey(SI), ' ', D.ContainsKey(TShared<Integer>.Create(5)), ' ', D[SI]);
  D.Free;
  // Errors
  try
    WriteLn(S.Value.Lines[5].Name);
  except
    on X: ERangeError do
      WriteLn(X.ClassName, ': ', X.Message);
  end;
  try
    WriteLn(E.Value);
  except
    on X: EInvalidOperation do
      WriteLn(X.ClassName, ': ', X.Message);
  end;
  E := TShared<string>.Create('hello ' + IntToStr(1));
  WriteLn(E.Value, ' ', Length(E.Value));
end.
