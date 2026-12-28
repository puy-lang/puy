program DumpBorrowedReadLines;

// A value read without counting is on the line of its own expression, and the instruction that
// uses it on the line of the expression that uses it (docs/spec/bytecode.md 3.2): a global
// variable, a field and an element as the argument of `Length`.

type
  TNode = class
    Name: string;
  end;

var
  Text: string;
  Node: TNode;

function OfGlobal: Integer;
begin
  Result :=
    Length(
      Text);
end;

function OfField: Integer;
begin
  Result :=
    Length(
      Node.Name);
end;

function OfElement(const Names: TArray<string>; I: Integer): Integer;
begin
  Result :=
    Length(
      Names[
        I]);
end;

begin
  Text := 'abc';
  Node := TNode.Create;
  Node.Name := 'de';
  WriteLn(OfGlobal, ' ', OfField, ' ', OfElement(['f'], 0));
  Node.Free;
end.
