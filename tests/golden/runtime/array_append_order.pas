program ArrayAppendOrder;

// A := A + X1 + ... appends to the place A in place when nothing else refers to its array
// (types.md 9.1). What is seen is still a new array made from the values in left-to-right order
// (semantics.md 3.1): another variable that shares the array does not change, an operand that
// changes A does not change what is appended to, and the elements of A may be appended to A.

uses System.SysUtils;

type
  TPt = record
    X: Integer;
    S: string;
  end;
  TBox = class
    L: TArray<string>;
    Next: TBox;
    destructor Destroy; override;
    procedure Add(const S: string);
  end;
  INamed = interface
    ['{11111111-2222-3333-4444-555555555555}']
  end;
  TCounted = class(TInterfacedObject, INamed)
    Name: string;
    constructor Create(const AName: string);
    destructor Destroy; override;
  end;

  TChanger = class(TInterfacedObject, INamed)
    destructor Destroy; override;
  end;

var
  N: TArray<Integer>;
  NN: TArray<TArray<Integer>>;
  G, H: TArray<string>;
  M: array of TArray<string>;
  Box: TBox;

destructor TBox.Destroy;
begin
  Next.Free;
  inherited;
end;

procedure TBox.Add(const S: string);
begin
  L := L + [S];
end;

constructor TCounted.Create(const AName: string);
begin
  Name := AName;
end;

destructor TCounted.Destroy;
begin
  WriteLn('freed ', Name);
  inherited;
end;

destructor TChanger.Destroy;
begin
  N := N + [1000];
  NN := [[8], [9]];
  inherited;
end;

function Join(const A: array of string): string;
begin
  Result := IntToStr(Length(A)) + ':';
  for var S in A do
    Result := Result + ' ' + S;
end;

function Same(const S: string): string;
begin
  Result := S;
end;

function Replace(const S: string): string;
begin
  G := ['new'];
  Result := S;
end;

function Grow(const S: string): string;
begin
  G := G + ['grown'];
  Result := S;
end;

function WriteFirst(const S: string): string;
begin
  G[0] := 'written';
  Result := S;
end;

function Resize(const S: string): string;
begin
  M := nil;
  SetLength(M, 1);
  M[0] := ['z'];
  Result := S;
end;

function Swap(const S: string): string;
begin
  Box := Box.Next;
  Result := S;
end;

procedure Value(A: TArray<string>);
begin
  G := G + ['v'];
  WriteLn('value: ', Join(A), ' / ', Join(G));
end;

procedure Sharing;
begin
  G := ['a'];
  H := G;
  G := G + ['b'];
  WriteLn(Join(H), ' / ', Join(G));
  H := G;
  G := G + [Same('c')];
  WriteLn(Join(H), ' / ', Join(G));
  // An empty operand still makes an array of its own
  H := nil;
  var Empty := H;
  H := G;
  G := G + Empty;
  G[0] := 'changed';
  WriteLn(Join(H), ' / ', Join(G));
  Value(G);
  for var S in G do
    G := G + [S];
  WriteLn(Join(G));
end;

procedure Order;
begin
  G := ['a'];
  G := G + [Replace('r')];
  WriteLn(Join(G));
  G := G + [Grow('g'), 'h'];
  WriteLn(Join(G));
  G := G + [WriteFirst('w')];
  WriteLn(Join(G));
  G := G + G;
  WriteLn(Join(G));
  G := ['p', 'q'];
  G := G + [G[1]] + G + [G[0]];
  WriteLn(Join(G));
  SetLength(M, 2);
  M[0] := ['a'];
  M[0] := M[0] + [Resize('m')];
  WriteLn(Length(M), ' ', Join(M[0]));
end;

procedure Fields;
begin
  Box := TBox.Create;
  Box.Next := TBox.Create;
  var First := Box;
  First.Add('one');
  First.Add('two');
  // The instance is the one read before the operand
  Box.L := Box.L + [Swap('three')];
  WriteLn(Join(First.L), ' / ', Join(Box.L));
  First.Free;
end;

procedure Elements;
begin
  var P: TArray<TPt> := nil;
  for var I := 1 to 3 do
  begin
    var Pt := Default(TPt);
    Pt.X := I;
    Pt.S := 's' + IntToStr(I);
    P := P + [Pt];
    P := P + [Default(TPt)];
    Pt.S := 'later';
    WriteLn(Pt.S);
  end;
  P := P + P;
  for var Pt in P do
    Write(Pt.X, '=', Pt.S, ' ');
  WriteLn;
  var B: TArray<Byte> := nil;
  var Fixed: array[0..1] of Byte := [250, 251];
  for var I := 1 to 3 do
    B := B + [I] + Copy(Fixed);
  B := B + B;
  for var X in B do
    Write(X, ' ');
  WriteLn;
  var O: TArray<INamed> := nil;
  O := O + [TCounted.Create('x') as INamed];
  O := O + [TCounted.Create('y') as INamed] + O;
  WriteLn(Length(O));
  O[0] := nil;
  O[2] := nil;
  O := O + [nil];
  WriteLn(Length(O));
  O := [];
  WriteLn('done ', Length(O));
end;

// A destructor run by an operand that calls nothing changes N, but not what is appended to:
// `Supports` lets go of the old value of Old, and each `as` of the one the last time round made
procedure Destructors;
begin
  var Src: INamed := TChanger.Create;
  var Old: INamed := TChanger.Create;
  N := [1];
  N := N + [Ord(Supports(Src, INamed, Old))];
  WriteLn(Length(N), ' ', N[0], ' ', N[1]);
  Old := TChanger.Create;
  NN := [[1], [2]];
  NN[0] := NN[0] + [Ord(Supports(Src, INamed, Old))];
  WriteLn(Length(NN), ' ', Length(NN[0]), ' ', NN[0][0], ' ', NN[0][1]);
  N := [];
  for var I := 1 to 4 do
    N := N + [Ord((TChanger.Create as INamed) <> nil)];
  for var V in N do
    Write(V, ' ');
  WriteLn;
end;

// An element appended alone is held by the array only: it is freed with it
procedure Held;
begin
  var V: INamed := TCounted.Create('held');
  var O: TArray<INamed> := nil;
  O := O + [V];
  V := nil;
  WriteLn('before');
  O := nil;
  WriteLn('after ', Length(O));
end;

begin
  Sharing;
  Order;
  Fields;
  Elements;
  Destructors;
  Held;
end.
