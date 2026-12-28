program DumpPlaceLines;

// The instructions that read and write back a place are on the line the place starts at, and the
// one that changes the value on the line of the statement (docs/spec/bytecode.md 3.2). The
// parentheses an expression starts with do not count, and a binary operator is on its own line.

type
  TNode = class
    Items: TArray<Integer>;
    Num: Integer;
  end;

var
  Items: TArray<Integer>;
  Node: TNode;

procedure OfGlobal;
begin
  SetLength(
    Items, 3);
end;

procedure OfField;
begin
  Inc(
    Node.Num);
end;

function InParentheses: Integer;
begin
  Result := 1 + (
    Node.Num);
end;

function OfOperator(X, Y: Integer): Integer;
begin
  Result :=
    X
    div
    Y;
end;

begin
  Node := TNode.Create;
  OfGlobal;
  OfField;
  WriteLn(Length(Items), ' ', InParentheses, ' ', OfOperator(7, 2));
  Node.Free;
end.
