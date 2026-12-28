program RepeatedFieldReads;

uses
  System.SysUtils;

// A field read again in a block is read once only while nothing between may change it (design/
// vm.md 3.15, rule 17): writes through another variable of the same instance, a `var` argument,
// a destructor, a routine, and a new array in the field are all seen by the next read

type
  TNode = class
    Next: TNode;
    Count: Integer;
    Other: Integer;
  end;

  // Counted: letting go of the last reference runs the destructor
  TCounted = class(TInterfacedObject)
    Target: TNode;
    destructor Destroy; override;
  end;

  TPoint = record
    X, Y: Integer;
  end;

  TBox = class
  private
    FItems: TArray<Integer>;
    FMore: TArray<Integer>;
    FNames: TArray<string>;
    FPoint: TPoint;
    FGrid: array[0..2] of Integer;
    FNode: TNode;
    FCount: Integer;
    FHeld: TCounted;
    function Grow: Integer;
    function Three(A, B, C: Integer): Integer;
  public
    constructor Create;
    destructor Destroy; override;
    function Square(I: Integer): Integer;
    function Sum(I, J, K: Integer): Integer;
    function AcrossCall: Integer;
    function Swapped: Integer;
    function Arguments: Integer;
    function Chain: Integer;
    function Relinked(N: TNode): Integer;
    function Points: Integer;
    function Grid(I: Integer): Integer;
    function GridAround(I: Integer): Integer;
    function Two(I, J, K: Integer): Integer;
    function Replaced(const Fresh: TArray<Integer>): Integer;
    function Names: string;
    function Branches: Integer;
    procedure Hold;
    function Held: Integer;
    procedure Bump(var N: Integer);
    procedure Lent;
  end;

destructor TCounted.Destroy;
begin
  Target.Count := Target.Count + 1000;
  inherited;
end;

constructor TBox.Create;
begin
  FItems := [2, 3, 5, 7];
  FMore := [1, 2, 3, 4];
  FNames := ['a', 'b'];
  FPoint.X := 4;
  FPoint.Y := 6;
  FGrid[0] := 1;
  FGrid[1] := 2;
  FGrid[2] := 3;
  FCount := 10;
  FNode := TNode.Create;
  FNode.Count := 1;
  FNode.Next := TNode.Create;
  FNode.Next.Count := 20;
end;

destructor TBox.Destroy;
begin
  FNode.Next.Free;
  FNode.Free;
  inherited;
end;

function TBox.Grow: Integer;
begin
  FCount := FCount + 1;
  FItems := [FCount, 0, 0, 0];
  Result := 0;
end;

function TBox.Three(A, B, C: Integer): Integer;
begin
  Result := A * 100 + B * 10 + C;
end;

function TBox.Square(I: Integer): Integer;
begin
  Result := FItems[I] * FItems[I];
end;

function TBox.Sum(I, J, K: Integer): Integer;
begin
  Result := FItems[I] * FItems[J] + FItems[K] * (FItems[I] + FCount) - FCount;
end;

// `Grow` changes both fields between the reads
function TBox.AcrossCall: Integer;
begin
  Result := FItems[0] + FCount + Grow + FItems[0] * 1000 + FCount * 1000;
end;

// The field gets another array between the reads
function TBox.Swapped: Integer;
begin
  var A := FItems[1];
  var Fresh: TArray<Integer> := [40, 50];
  FItems := Fresh;
  Result := A * 100 + FItems[1];
end;

// The reads go to a call's arguments, each to its own register
function TBox.Arguments: Integer;
begin
  Result := Three(FCount, FCount, FCount) + FCount;
end;

function TBox.Chain: Integer;
begin
  Result := FNode.Next.Count * FNode.Next.Count + FNode.Count;
end;

// `N` is `FNode`: a write through it changes what the chain gives
function TBox.Relinked(N: TNode): Integer;
begin
  var A := FNode.Next.Count;
  var Last := N.Next;
  N.Next := N;
  var B := FNode.Next.Count;
  N.Next := Last;
  Result := A * 10 + B;
end;

function TBox.Points: Integer;
begin
  Result := FPoint.X * FPoint.Y;
  FPoint.X := FPoint.X + FPoint.Y;
  Result := Result * 100 + FPoint.X + FPoint.Y;
end;

function TBox.Grid(I: Integer): Integer;
begin
  Result := FGrid[I] * FGrid[I];
  FGrid[I] := FGrid[I] + 1;
  Result := Result * 10 + FGrid[I];
end;

// An element read by its number, with a write by a computed index between
function TBox.GridAround(I: Integer): Integer;
begin
  Result := FGrid[0];
  FGrid[I] := 8;
  Result := Result * 10 + FGrid[0];
end;

// Two arrays, both read again after their registers are used for something else
function TBox.Two(I, J, K: Integer): Integer;
begin
  Result := FItems[I] + FMore[I] * 10 + FItems[J] + FMore[J] * 10 + FItems[K] + FMore[K] * 10;
end;

function TBox.Replaced(const Fresh: TArray<Integer>): Integer;
begin
  Result := FItems[1];
  FItems := Fresh;
  Result := Result * 100 + FItems[1];
end;

function TBox.Names: string;
begin
  Result := FNames[0] + FNames[1] + FNames[0];
  FNames[0] := FNames[1];
  Result := Result + FNames[0] + FNames[1];
end;

// Reads used by the branch and after it
function TBox.Branches: Integer;
begin
  Result := 0;
  while (FCount > 5) and (FCount > Result) do
  begin
    Result := Result + FCount;
    FCount := FCount - 1;
    if FCount < 8 then
      Result := Result + FCount * FCount;
  end;
end;

procedure TBox.Hold;
begin
  FHeld := TCounted.Create;
  FHeld.Target := FNode;
end;

// Letting go of the old value of `FHeld` runs a destructor that writes `FNode.Count`
function TBox.Held: Integer;
begin
  Hold;
  var A := FNode.Count;
  FHeld := nil;
  Result := A * 1000 + FNode.Count;
end;

procedure TBox.Bump(var N: Integer);
begin
  N := N + 1;
  try
    WriteLn(FCount + FCount);
  except
    on E: EAliasError do
      WriteLn('lent');
  end;
end;

procedure TBox.Lent;
begin
  var A := FCount;
  Bump(FCount);
  WriteLn(A, ' ', FCount, ' ', FCount);
end;

// Two variables holding one instance, and two instances
procedure Aliases(A, B, C: TNode);
begin
  A.Count := 1;
  C.Count := 5;
  var X := A.Count;
  B.Count := 2;
  var Y := A.Count;
  C.Count := 6;
  var Z := A.Count;
  B.Other := 9;
  WriteLn(X, Y, Z, A.Count, A.Other, C.Count);
end;

// A `var` parameter that is no field: the write goes past the reads
procedure Through(A: TNode; var N: Integer);
begin
  var X := A.Count + N;
  N := A.Count + 1;
  var Y := A.Count + N;
  WriteLn(X, ' ', Y, ' ', A.Count);
end;

// The variable holding the instance changes between the reads
procedure Moves(A, B: TNode);
begin
  var N := A;
  var X := N.Count;
  N := B;
  var Y := N.Count;
  N := N.Next;
  WriteLn(X, ' ', Y, ' ', N.Count, ' ', N.Count);
end;

// Freed through another variable between the reads: the second one raises
procedure Freed;
begin
  var N := TNode.Create;
  var Same := N;
  N.Count := 3;
  var X := 0;
  try
    X := N.Count;
    Same.Free;
    X := X + N.Count;
    WriteLn('not reached');
  except
    on E: EAccessViolation do
      WriteLn('freed ', X);
  end;
end;

// Letting go of a counted instance between the reads runs its destructor
procedure Released(N: TNode);
begin
  var C := TCounted.Create;
  C.Target := N;
  N.Count := 1;
  var X := N.Count;
  C := nil;
  WriteLn(X, ' ', N.Count);
end;

// A value of a read stays the old one after a write
procedure Old(A: TNode);
begin
  A.Count := 7;
  var X := A.Count;
  var Y := A.Count;
  A.Count := X + Y;
  WriteLn(X, ' ', Y, ' ', A.Count + X * A.Count);
  try
    Y := A.Count div (A.Count - 14);
  except
    on E: EDivByZero do
      WriteLn(Y, ' ', A.Count);
  end;
end;

begin
  var B := TBox.Create;
  WriteLn(B.Square(2));
  WriteLn(B.Sum(0, 1, 3));
  WriteLn(B.Chain);
  WriteLn(B.Relinked(B.FNode));
  WriteLn(B.Points);
  WriteLn(B.Grid(1), ' ', B.Grid(1));
  WriteLn(B.GridAround(1), ' ', B.GridAround(0));
  WriteLn(B.Two(0, 1, 2));
  WriteLn(B.Names);
  WriteLn(B.Arguments);
  WriteLn(B.Held);
  B.Lent;
  WriteLn(B.Swapped);
  WriteLn(B.Replaced([60, 70]));
  WriteLn(B.AcrossCall);
  WriteLn(B.Branches);
  B.Free;

  var N := TNode.Create;
  var M := TNode.Create;
  M.Next := N;
  Aliases(N, N, M);
  var V := 1;
  Through(N, V);
  Moves(N, M);
  Old(N);
  Freed;
  Released(N);
  M.Free;
  N.Free;
end.
