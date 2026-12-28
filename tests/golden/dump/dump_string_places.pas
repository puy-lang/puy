program DumpStringPlaces;

// Two texts read from fields, elements and globals are compared without counting (bytecode.md
// 2.4), in a condition and as a value; the left one is counted when the right one calls code. A
// UTF8String is compared with a constant without `U8ToStr`, unless the constant has an unpaired
// surrogate (bytecode).

type
  TNode = class
    Name: string;
    Bytes: UTF8String;
    function Title: string;
    function Texts(Other: TNode; const Items: TArray<string>): Integer;
    function Constants: Integer;
  end;

resourcestring
  Greeting = 'hello';

var
  G: string;

function TNode.Title: string;
begin
  Result := Name;
end;

function TNode.Texts(Other: TNode; const Items: TArray<string>): Integer;
var
  B: Boolean;
begin
  Result := 0;
  if Name = Other.Name then
    Inc(Result);
  if G < Items[0] then
    Inc(Result);
  if Bytes <> Other.Bytes then
    Inc(Result);
  B := Name <> G;
  if B then
    Inc(Result);
  if Name = Greeting then
    Inc(Result);
  if Name = Other.Title then
    Inc(Result);
  if Other.Title = Name then
    Inc(Result);
end;

function TNode.Constants: Integer;
var
  B: Boolean;
begin
  Result := 0;
  if Bytes = 'a' then
    Inc(Result);
  if 'b' <= Bytes then
    Inc(Result);
  B := Bytes <> 'é';
  if B then
    Inc(Result);
  if Bytes = #$D800 then
    Inc(Result);
end;

var
  Node: TNode;
begin
  Node := TNode.Create;
  WriteLn(Node.Texts(Node, ['a']), ' ', Node.Constants);
  Node.Free;
end.
