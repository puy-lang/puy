// Several names in one inline variable declaration (docs/spec/grammar.md 1.4)
type
  INode = interface
  end;
  TNode = class(TInterfacedObject, INode)
  end;
  TPair = record
    X, Y: Integer;
  end;

function Sum(N: Integer): Integer;
begin
  var A, B: Integer;
  A := N;
  B := N * 2;
  if N > 0 then
  begin
    // The names of a block that has ended can be declared again
    var C, D: TPair;
    C := Default(TPair);
    C.X := 1;
    D := C;
    D.X := 10;
    A := A + C.X + D.X;
  end;
  begin
    var C, D: TArray<Integer>;
    C := [3, 4];
    D := [30];
    B := B + C[0] + D[0];
  end;
  Result := A * 1000 + B;
end;

begin
  WriteLn(Sum(1));

  // Each run of the declaration makes new variables for an anonymous method
  var Gets: TArray<TFunc<Integer>> := nil;
  for var I := 1 to 3 do
  begin
    var A, B: Integer;
    A := I;
    B := I * 10;
    Gets := Gets + [function: Integer begin Result := A + B; end];
  end;
  for var Get in Gets do
    WriteLn(Get());

  // An attribute applies to every name
  var Node: INode := TNode.Create;
  var [weak] W1, W2: INode;
  W1 := Node;
  W2 := Node;
  WriteLn(W1 <> nil, ' ', W2 <> nil);
  Node := nil;
  WriteLn(W1 = nil, ' ', W2 = nil);
end;

// At the top level of a script this is a `var` section
var P, Q: string;
P := 'p';
Q := 'q';
WriteLn(P + Q);
