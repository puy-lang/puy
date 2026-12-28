program StdlibTArrayCopy;

// TArray.Copy<T> writes a range of an array over a range of another in place (collections.md
// 10.4): the variables that share the destination see it, a range may be empty, and the ranges
// of one array may overlap. Every way of holding the elements is covered: packed (Byte,
// Integer, Single), slots (Int64, string, a class), flat records, and static arrays, whose
// elements are not packed. The instances written over are destroyed once the range is written.

uses System.SysUtils, System.Rtti, System.Generics.Collections;

type
  TPair2 = record
    Name: string;
    N: Integer;
  end;
  TText = record
    S: string;
  end;
  TNode = class(TInterfacedObject)
  public
    Id: Integer;
    constructor Create(AId: Integer);
    destructor Destroy; override;
  end;

constructor TNode.Create(AId: Integer);
begin
  Id := AId;
end;

destructor TNode.Destroy;
begin
  WriteLn('destroy ', Id);
  inherited;
end;

function MakePair(const Name: string; N: Integer): TPair2;
begin
  Result := Default(TPair2);
  Result.Name := Name;
  Result.N := N;
end;

procedure Show<T>(const What: string; const A: array of T);
begin
  Write(What, ':');
  for var X in A do
    Write(' ', TValue.From<T>(X).ToString);
  WriteLn;
end;

procedure Pairs;
var
  A, B: TArray<TPair2>;
begin
  A := [MakePair('a', 1), MakePair('b', 2), MakePair('c', 3)];
  SetLength(B, 4);
  TArray.Copy<TPair2>(A, B, 1, 2, 2);
  A[1].Name := 'changed';
  TArray.Copy<TPair2>(B, B, 2, 1, 2);
  for var P in B do
    Write(' [', P.Name, ' ', P.N, ']');
  WriteLn;
end;

// A record of one field takes one slot in an array
procedure Texts;
var
  A, B: TArray<TText>;
begin
  SetLength(A, 2);
  A[0].S := 'text' + IntToStr(1);
  SetLength(B, 2);
  TArray.Copy<TText>(A, B, 0, 1, 1);
  A[0].S := 'changed';
  WriteLn('[', B[0].S, '] [', B[1].S, ']');
end;

function MakeNodes(First, Count: Integer): TArray<TNode>;
begin
  SetLength(Result, Count);
  for var I := 0 to Count - 1 do
    Result[I] := TNode.Create(First + I);
end;

procedure Nodes;
var
  A, B: TArray<TNode>;
begin
  A := MakeNodes(1, 2);
  B := MakeNodes(3, 3);
  TArray.Copy<TNode>(A, B, 2);
  WriteLn('copied');
  TArray.Copy<TNode>(B, B, 0, 1, 2);
  WriteLn('moved');
  WriteLn(B[0].Id, ' ', B[1].Id, ' ', B[2].Id);
end;

var
  B, C: TBytes;
  I, J: TArray<Integer>;
  S: TArray<Single>;
  Q: TArray<Int64>;
  T, U: TArray<string>;
  Fixed, Other: array[1..5] of Integer;
  Grid: array[0..1] of array[0..2] of Integer;
  Row: TArray<TArray<Integer>>;
begin
  B := [1, 2, 3, 4, 5, 6];
  C := B;
  TArray.Copy<Byte>([7, 8, 9], B, 1, 3, 2);
  Show<Byte>('bytes', B);
  Show<Byte>('shared', C);
  TArray.Copy<Byte>(B, B, 0, 2, 4);
  Show<Byte>('to the right', B);
  TArray.Copy<Byte>(B, B, 3, 0, 3);
  Show<Byte>('to the left', B);
  TArray.Copy<Byte>(B, B, 6, 6, 0);
  TArray.Copy<Byte>(nil, C, 0);

  I := [1, -2, 3];
  J := [0, 0, 0, 0];
  TArray.Copy<Integer>(I, J, 0, 1, 3);
  Show<Integer>('integers', J);
  SetLength(S, 3);
  TArray.Copy<Single>([1.5, -2.5], S, 0, 1, 2);
  WriteLn(S[0]:0:1, ' ', S[1]:0:1, ' ', S[2]:0:1);
  Q := [1, 2, 3, 4];
  TArray.Copy<Int64>(Q, Q, 0, 1, 3);
  Show<Int64>('int64', Q);

  T := ['a', 'b', 'c', 'd'];
  U := T;
  TArray.Copy<string>(T, T, 0, 1, 3);
  Show<string>('strings', U);
  TArray.Copy<string>(['x' + IntToStr(1), 'y'], T, 2);
  Show<string>('strings', T);

  // Static arrays, to and from dynamic ones; a copy taken before is not written
  Fixed := [1, 2, 3, 4, 5];
  Other := Fixed;
  TArray.Copy<Integer>(I, Fixed, 1, 3, 2);
  Show<Integer>('static', Fixed);
  Show<Integer>('its copy', Other);
  TArray.Copy<Integer>(Fixed, J, 2, 0, 3);
  Show<Integer>('from static', J);
  TArray.Copy<Integer>(Fixed, Fixed, 0, 1, 4);
  Show<Integer>('overlapping', Fixed);
  TArray.Copy<Integer>(Fixed, Grid[1], 1, 0, 3);
  Show<Integer>('row 0', Grid[0]);
  Show<Integer>('row 1', Grid[1]);

  // The arrays inside are shared, not copied
  Row := [[1], [2]];
  TArray.Copy<TArray<Integer>>(Row, Row, 0, 1, 1);
  Row[0][0] := 9;
  WriteLn(Row[1][0]);

  Pairs;
  Texts;
  Nodes;
end.
