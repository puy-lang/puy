program DumpStringEmpty;

// `X = ''` and `X <> ''` become a test of the length (`StrLen`, `U8Len`; bytecode.md 2.4): a
// field, an element and a global are read without counting, on either side of the operator, in a
// condition and as a value. A constant that is not empty is still compared by content (bytecode).
// The read is on the line of the operand, as when an exception reports it.

type
  TNode = class
    Name: string;
    Bytes: UTF8String;
    function Check(const Items: TArray<string>): Integer;
  end;

function TNode.Check(const Items: TArray<string>): Integer;
var
  Empty: Boolean;
begin
  Result := 0;
  if Name <> '' then
    Inc(Result);
  if '' = Bytes then
    Inc(Result);
  while Items[Result] = '' do
    Inc(Result);
  Empty := Name = '';
  if Empty then
    Inc(Result);
  Empty := Items[0] <> '';
  if Empty then
    Inc(Result);
  if Name = 'a' then
    Inc(Result);
  if '' =
    Name then
    Inc(Result);
  Empty := '' <>
    Items[0];
  if Empty then
    Inc(Result);
end;

var
  Node: TNode;
  G: string;
begin
  Node := TNode.Create;
  if G = '' then
    WriteLn(Node.Check(['', 'b', 'c', 'd']));
  Node.Free;
end.
