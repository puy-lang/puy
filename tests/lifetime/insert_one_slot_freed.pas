program InsertOneSlotFreed;

// Insert and A := A + [X] of a record that holds one reference count it once for the array
// (types.md 8.6, 9.1): the object outlives the variable, a weak reference does not keep it, and
// it goes with the last array that holds it.

type
  TNode = class(TInterfacedObject)
  public
    Id: Integer;
    constructor Create(AId: Integer);
    destructor Destroy; override;
  end;
  TOwner = record
    Node: TNode;
  end;
  TWatcher = record
    [weak] Node: TNode;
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

function Own(Id: Integer): TOwner;
begin
  Result := Default(TOwner);
  Result.Node := TNode.Create(Id);
end;

var
  A, B: TArray<TOwner>;
  W: TArray<TWatcher>;

procedure AddFirst;
var
  Q: TOwner;
begin
  Q := Own(1);
  A := A + [Q];
  Insert(Q, A, 0);
end;

procedure AddShared;
var
  Q: TOwner;
begin
  Q := Own(2);
  B := A;
  Insert(Q, A, 1);
  A := A + [Own(3)];
  Insert(Own(4), A, 0);
end;

procedure ShowOwners;
begin
  for var V in A do
    Write(V.Node.Id, ' ');
  WriteLn(Length(B), ' ', B[0].Node.Id, ' ', B[1].Node.Id);
end;

procedure Watch;
var
  N: TNode;
  Q: TWatcher;
begin
  N := TNode.Create(5);
  Q := Default(TWatcher);
  Q.Node := N;
  W := W + [Q];
  Insert(Q, W, 0);
  Insert(Q, W, 1);
  WriteLn(W[0].Node.Id, ' ', W[1].Node.Id, ' ', W[2].Node.Id);
end;

begin
  AddFirst;
  WriteLn('one array');
  AddShared;
  ShowOwners;
  A := nil;
  WriteLn('the first array is gone');
  B := nil;
  WriteLn('no array');
  Watch;
  WriteLn(W[0].Node = nil, ' ', W[1].Node = nil, ' ', W[2].Node = nil);
end.
