program DumpStringConstant;

// A text compared with a constant is read without counting (bytecode.md 2.4): a field, an
// element, a global and a `var` parameter have no `ObjGetRef`, `AssignRef` or `Release` of
// their own, on either side of the operator, in a condition and as a value, for equality and
// order; nor has the selector of a string `case` (bytecode).

type
  TNode = class
    Name: string;
    Bytes: UTF8String;
    function Check(const Items: TArray<string>; var Text: string): Integer;
    function Kind: Integer;
    function Same(Other: TNode): Boolean;
  end;

var
  G: string;

function TNode.Check(const Items: TArray<string>; var Text: string): Integer;
var
  B: Boolean;
begin
  Result := 0;
  if Name = 'a' then
    Inc(Result);
  if 'b' <> Items[0] then
    Inc(Result);
  if G = 'c' then
    Inc(Result);
  if Text < 'd' then
    Inc(Result);
  if Bytes >= UTF8String('e') then
    Inc(Result);
  B := Name <> 'f';
  if B then
    Inc(Result);
  B := 'g' <=
    Items[1];
  if B then
    Inc(Result);
end;

function TNode.Kind: Integer;
begin
  case Name of
    'a': Result := 1;
    'b', 'c': Result := 2;
  else
    Result := 3;
  end;
end;

function TNode.Same(Other: TNode): Boolean;
begin
  Result := Name = Other.Name;
end;

var
  Node: TNode;
  T: string;
begin
  Node := TNode.Create;
  T := 'x';
  WriteLn(Node.Check(['', 'b'], T), ' ', Node.Kind, ' ', Node.Same(Node));
  Node.Free;
end.
