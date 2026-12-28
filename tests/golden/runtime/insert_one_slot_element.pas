program InsertOneSlotElement;

// Insert and A := A + [X] put the value of X in the array when X is a record or static array laid
// out in one slot (types.md 8.6, 9.1; bytecode.md 2.15), whatever the slot holds: at the start, in
// the middle and at the end (in place, or into a new array when the array is shared), in a generic
// routine and into an array that is a field or an element.

uses System.SysUtils, System.Generics.Collections;

type
  TNum = record
    X: Integer;
  end;
  TReal = record
    X: Double;
  end;
  TText = record
    S: string;
  end;
  TList1 = record
    A: TArray<Integer>;
  end;
  TOuter = record
    Inner: TText;
  end;
  TOne = array[0..0] of Integer;
  TOneText = array[0..0] of TText;
  TByte = record
    B: Byte;
  end;
  // Too big to be laid out flat, so what holds one holds a block in its only slot
  TBig = record
    Items: array[0..99] of Integer;
  end;
  TWrap = record
    Big: TBig;
  end;
  TOneBig = array[0..0] of TBig;
  THolder = class
  public
    Items: TArray<TNum>;
  end;

function Num(X: Integer): TNum;
begin
  Result := Default(TNum);
  Result.X := X;
end;

function Text(const S: string): TText;
begin
  Result := Default(TText);
  Result.S := S + IntToStr(Length(S));
end;

procedure ShowNums(const What: string; const A: TArray<TNum>);
begin
  Write(What, ':');
  for var V in A do
    Write(' ', V.X);
  WriteLn;
end;

procedure Nums;
var
  A, B: TArray<TNum>;
  Q: TNum;
begin
  A := nil;
  Q := Num(77);
  A := A + [Q];
  Insert(Q, A, 0);
  Q.X := 78;
  Insert(Q, A, 1);
  Insert(Q, A, Length(A));
  A := A + [Num(79)];
  Insert(Default(TNum), A, 2);
  ShowNums('nums', A);
  B := A;
  Q.X := -1;
  A := A + [Q];
  ShowNums('shared', B);
  B := A;
  Insert(Q, A, Length(A));
  Insert(A[1], A, 0);
  A := A + [A[0]];
  ShowNums('from', B);
  ShowNums('to', A);
end;

procedure Reals;
var
  A: TArray<TReal>;
  Q: TReal;
begin
  Q := Default(TReal);
  Q.X := 1.5;
  A := [Q];
  Q.X := 2.25;
  A := A + [Q];
  Insert(Q, A, 0);
  for var V in A do
    Write(V.X:0:2, ' ');
  WriteLn;
end;

procedure Texts;
var
  A, B: TArray<TText>;
  Q: TText;
begin
  A := nil;
  Q := Text('one');
  A := A + [Q];
  Insert(Q, A, 0);
  Insert(Text('mid'), A, 1);
  B := A;
  A := A + [Text('end')];
  Insert(Default(TText), A, 0);
  Q.S := Q.S + '!';
  B[0].S := B[0].S + '?';
  for var V in A do
    Write('[', V.S, '] ');
  WriteLn(Q.S, ' ', B[0].S, ' ', B[2].S);
end;

procedure Arrays;
var
  A: TArray<TList1>;
  Q: TList1;
begin
  A := nil;
  Q := Default(TList1);
  Q.A := [1, 2, 3];
  A := A + [Q];
  Insert(Q, A, 0);
  A[0].A[0] := 10;
  Q.A := Q.A + [4];
  WriteLn(A[0].A[0], ' ', Length(A[1].A), ' ', Length(Q.A));
end;

procedure Nested;
var
  A: TArray<TOuter>;
  Q: TOuter;
  E: TArray<TOne>;
  W: TOne;
  T: TArray<TOneText>;
  WT: TOneText;
begin
  A := nil;
  E := nil;
  T := nil;
  Q := Default(TOuter);
  Q.Inner := Text('in');
  A := A + [Q];
  Insert(Q, A, 0);
  WriteLn(A[0].Inner.S, ' ', A[1].Inner.S);
  W := Default(TOne);
  W[0] := 5;
  Insert(W, E, 0);
  W[0] := 6;
  E := E + [W];
  WriteLn(E[0][0], ' ', E[1][0]);
  WT := Default(TOneText);
  WT[0] := Text('arr');
  Insert(WT, T, 0);
  T := T + [WT];
  WriteLn(T[0][0].S, ' ', T[1][0].S);
end;

procedure Blocks;
var
  A: TArray<TWrap>;
  Q: TWrap;
  E: TArray<TOneBig>;
  W: TOneBig;
  B: TArray<TByte>;
  Small: TByte;
begin
  A := nil;
  E := nil;
  B := nil;
  Q := Default(TWrap);
  Q.Big.Items[50] := 5;
  A := A + [Q];
  Insert(Q, A, 0);
  Q.Big.Items[50] := 6;
  A[0].Big.Items[50] := 7;
  WriteLn(A[0].Big.Items[50], ' ', A[1].Big.Items[50], ' ', Q.Big.Items[50]);
  W := Default(TOneBig);
  W[0].Items[50] := 8;
  E := E + [W];
  Insert(W, E, 0);
  E[1][0].Items[50] := 9;
  WriteLn(E[0][0].Items[50], ' ', E[1][0].Items[50], ' ', W[0].Items[50]);
  Small := Default(TByte);
  Small.B := 200;
  B := B + [Small];
  Insert(Small, B, 0);
  WriteLn(B[0].B, ' ', B[1].B);
end;

function Joined<T>(const A: TArray<T>; const V: T): TArray<T>;
begin
  Result := A;
  Result := Result + [V];
  Insert(V, Result, 0);
end;

procedure Generics;
begin
  ShowNums('generic', Joined<TNum>([Num(1)], Num(2)));
  for var V in Joined<TText>([Text('a')], Text('b')) do
    Write(V.S, ' ');
  for var V in Joined<Integer>([1], 2) do
    Write(V, ' ');
  for var V in Joined<string>(['a'], 'b') do
    Write(V, ' ');
  WriteLn;
end;

procedure Places;
var
  H: THolder;
  M: TArray<TArray<TNum>>;

  // The operand changes the array, so the element goes to a copy taken before it
  function Clearing: TNum;
  begin
    H.Items := nil;
    Result := Num(3);
  end;

begin
  M := nil;
  H := THolder.Create;
  H.Items := H.Items + [Num(1)];
  Insert(Num(2), H.Items, 0);
  H.Items := H.Items + [Clearing];
  ShowNums('field', H.Items);
  SetLength(M, 1);
  M[0] := M[0] + [Num(4)];
  Insert(Num(5), M[0], 0);
  ShowNums('element', M[0]);
  H.Free;
end;

begin
  Nums;
  Reals;
  Texts;
  Arrays;
  Nested;
  Blocks;
  Generics;
  Places;
end.
