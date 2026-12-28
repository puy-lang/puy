program StdlibTArrayFill;

// TArray.Fill<T> sets the elements of an array, or of a range of it, to one value in place
// (collections.md 10.4): the variables that share the array see it, and an empty range changes
// nothing. The value may be an element of the array itself. The instances written over are
// destroyed once the range is written.

uses System.SysUtils, System.Rtti, System.Generics.Collections;

type
  TColor = (Red, Green, Blue);
  TItem = record
    Name: string;
    N: Integer;
  end;
  TNode = class(TInterfacedObject)
  public
    Id: Integer;
    constructor Create(AId: Integer);
    destructor Destroy; override;
  end;
  TId = record
    V: Int64;
  end;
  TText = record
    S: string;
  end;
  TTexts = array[0..1] of TText;
  TOwner = record
    Node: TNode;
  end;
  TOne = array[0..0] of Integer;

constructor TNode.Create(AId: Integer);
begin
  Id := AId;
end;

destructor TNode.Destroy;
begin
  WriteLn('destroy ', Id);
  inherited;
end;

procedure Show<T>(const What: string; const A: array of T);
begin
  Write(What, ':');
  for var X in A do
    Write(' ', TValue.From<T>(X).ToString);
  WriteLn;
end;

procedure Items;
var
  A: TArray<TItem>;
  V: TItem;
begin
  SetLength(A, 4);
  V := Default(TItem);
  V.Name := 'v' + IntToStr(1);
  V.N := 1;
  TArray.Fill<TItem>(A, V, 0, 3);
  V.Name := 'changed';
  A[1].N := 2;
  A[2].Name := 'own';
  for var X in A do
    Write(' [', X.Name, ' ', X.N, ']');
  WriteLn;
  TArray.Fill<TItem>(A, A[1]);
  for var X in A do
    Write(' [', X.Name, ' ', X.N, ']');
  WriteLn;
  TArray.Fill<TItem>(A, Default(TItem), 1, 2);
  for var X in A do
    Write(' [', X.Name, ' ', X.N, ']');
  WriteLn;
end;

function MakeNodes(First, Count: Integer): TArray<TNode>;
begin
  SetLength(Result, Count);
  for var I := 0 to Count - 1 do
    Result[I] := TNode.Create(First + I);
end;

// A record of one field and a static array of one element take one slot in an array
procedure OneSlot;
var
  A: TArray<TId>;
  S: TArray<TText>;
  N: TArray<TOwner>;
  L: TArray<TOne>;
  Fixed: TTexts;
  Id: TId;
  Text: TText;
  Owner: TOwner;
  One: TOne;
begin
  Id := Default(TId);
  Id.V := 77;
  SetLength(A, 2);
  TArray.Fill<TId>(A, Id);
  WriteLn(A[0].V, ' ', A[1].V);
  Text := Default(TText);
  Text.S := 'text' + IntToStr(1);
  SetLength(S, 2);
  TArray.Fill<TText>(S, Text, 1, 1);
  Fixed := Default(TTexts);
  TArray.Fill<TText>(Fixed, S[1]);
  Text.S := 'changed';
  WriteLn('[', S[0].S, '] [', S[1].S, '] [', Fixed[0].S, '] [', Fixed[1].S, ']');
  TArray.Fill<TText>(S, Default(TText));
  WriteLn('[', S[1].S, ']');
  Owner := Default(TOwner);
  Owner.Node := TNode.Create(10);
  SetLength(N, 2);
  TArray.Fill<TOwner>(N, Owner);
  Owner.Node := nil;
  WriteLn(N[0].Node.Id, ' ', N[1].Node.Id);
  One := Default(TOne);
  One[0] := 5;
  SetLength(L, 2);
  TArray.Fill<TOne>(L, One);
  WriteLn(L[0][0], ' ', L[1][0]);
end;

procedure Nodes;
var
  A: TArray<TNode>;
begin
  A := MakeNodes(1, 3);
  TArray.Fill<TNode>(A, A[2], 0, 2);
  WriteLn('filled ', A[0].Id, ' ', A[1].Id, ' ', A[2].Id);
  TArray.Fill<TNode>(A, nil);
  WriteLn('cleared');
end;

var
  B, C: TBytes;
  I: TArray<Integer>;
  D: TArray<Double>;
  Q: TArray<Int64>;
  S: TArray<string>;
  E: TArray<TColor>;
  Fixed, Other: array[1..4] of string;
  Row: TArray<TArray<Integer>>;
begin
  SetLength(B, 5);
  C := B;
  TArray.Fill<Byte>(B, 200, 1, 3);
  Show<Byte>('bytes', C);
  TArray.Fill<Byte>(B, 7);
  Show<Byte>('all', C);
  TArray.Fill<Byte>(B, 1, 5, 0);
  TArray.Fill<Byte>(B, 1, 0, 0);
  Show<Byte>('nothing', C);
  B := nil;
  TArray.Fill<Byte>(B, 1);
  WriteLn(Length(B));

  I := [1, 2, 3];
  TArray.Fill<Integer>(I, -5, 2, 1);
  Show<Integer>('integers', I);
  SetLength(Q, 3);
  TArray.Fill<Int64>(Q, Low(Int64), 0, 2);
  Show<Int64>('int64', Q);
  SetLength(D, 2);
  TArray.Fill<Double>(D, 0.5);
  WriteLn(D[0]:0:2, ' ', D[1]:0:2);
  SetLength(E, 3);
  TArray.Fill<TColor>(E, TColor.Blue, 1, 2);
  WriteLn(Ord(E[0]), ' ', Ord(E[1]), ' ', Ord(E[2]));

  S := ['a', 'b' + IntToStr(2), 'c'];
  TArray.Fill<string>(S, S[1]);
  Show<string>('strings', S);

  // A static array; a copy taken before is not written
  Fixed := ['p', 'q', 'r', 's'];
  Other := Fixed;
  TArray.Fill<string>(Fixed, 'z', 1, 2);
  Show<string>('static', Fixed);
  Show<string>('its copy', Other);

  // One array in every element
  SetLength(Row, 2);
  TArray.Fill<TArray<Integer>>(Row, [1, 2]);
  Row[0][0] := 9;
  WriteLn(Row[1][0]);

  Items;
  OneSlot;
  Nodes;
end.
