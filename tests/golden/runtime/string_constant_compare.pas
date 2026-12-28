program StringConstantCompare;

// A text compared with a constant, or selecting a `case`, is read without counting
// (`docs/spec/bytecode.md` 2.4): the result, the order of evaluation and the exceptions are those
// of counted reads, also when the body of the `if` or the arm of the `case` replaces the text.
uses
  System.SysUtils, Puy.Isolates;

type
  TNode = class
    Name: string;
    Bytes: UTF8String;
    Items: TArray<string>;
    Next: TNode;
    function Title: string;
    property Heading: string read Title;
  end;

  TPart = record
    Text: string;
  end;

var
  Calls: Integer;
  G: string;

function TNode.Title: string;
begin
  Inc(Calls);
  Result := Name;
end;

function MakeNode(const Name: string): TNode;
begin
  Inc(Calls);
  Result := nil;
  if Name <> '' then
  begin
    Result := TNode.Create;
    Result.Name := Name;
  end;
end;

function MakeItems: TArray<string>;
begin
  Inc(Calls);
  Result := ['a' + Calls.ToString, 'b'];
end;

function MakePart: TPart;
begin
  Inc(Calls);
  Result := Default(TPart);
  Result.Text := 'p' + Calls.ToString;
end;

procedure Show(const What: string; const Results: array of Boolean);
var
  B: Boolean;
begin
  Write(What, ':');
  for B in Results do
    Write(' ', B);
  WriteLn;
end;

procedure ByRef(var S: string; const T: string);
begin
  Show('var', [S = 'abc', 'abc' = S, S < 'abd', 'abd' <= S]);
  Show('const', [T = 'abc', T <> 'abc']);
  if S = 'abc' then
    S := S + '!';
  WriteLn(S);
end;

procedure Captured;
var
  S: string;
  Check: TFunc<Boolean>;
begin
  S := 'a';
  Check := function: Boolean
    begin
      Result := S = 'a';
      S := S + 'x';
    end;
  WriteLn('captured: ', Check(), ' ', Check(), ' ', S = 'axx');
end;

// The selector's text loses its last reference in the arm
function Step(Node: TNode): Boolean;
begin
  Result := True;
  case Node.Name of
    'one': Node.Name := Node.Name + 'two';
    'onetwo', 'two':
      begin
        Node.Name := '';
        Node.Name := 'th' + 'ree'.ToUpper;
      end;
    'thREE': Node.Name := 'end';
  else
    Result := False;
  end;
end;

procedure Raises(Node: TNode);
begin
  try
    if Node.Next.Name = 'a' then
      WriteLn('wrong');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
  try
    if 'a' < Node.Items[2] then
      WriteLn('wrong');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
  Calls := 0;
  try
    if (MakeNode('').Name <> 'a') or (Node.Heading = 'a') then
      WriteLn('wrong');
  except
    on E: Exception do
      WriteLn(E.ClassName, ' after ', Calls);
  end;
  try
    case Node.Next.Name of
      'a': WriteLn('wrong');
    else
      WriteLn('wrong');
    end;
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
end;

var
  Node, Other: TNode;
  Part: TPart;
  Frozen: TShared<TPart>;
  B: Boolean;
begin
  Node := TNode.Create;
  Node.Name := 'abc';
  Node.Bytes := 'é';
  Node.Items := ['b', 'é'];
  G := 'abc';
  Part.Text := 'abc';
  Show('field', [Node.Name = 'abc', Node.Name <> 'abc', Node.Name = 'abd', Node.Name = 'ab']);
  Show('left', ['abc' = Node.Name, 'abd' <> Node.Name, 'abd' > Node.Name, 'abc' < Node.Name]);
  Show('order', [Node.Name < 'abd', Node.Name <= 'abc', Node.Name > 'ab', Node.Name >= 'b']);
  Show('elements', [Node.Items[0] = 'b', 'é' = Node.Items[1], Node.Items[1] > 'z']);
  Show('global', [G = 'abc', 'abc' <> G]);
  Show('record', [Part.Text = 'abc', Part.Text < 'abc']);
  Show('bytes', [Node.Bytes = 'é', Node.Bytes = UTF8String('é'), UTF8String('z') < Node.Bytes]);
  Show('property', [Node.Heading = 'abc', Node.Heading > 'abc']);
  WriteLn('calls: ', Calls);
  Frozen := TShared<TPart>.Create(Part);
  Show('frozen', [Frozen.Value.Text = 'abc', 'abd' > Frozen.Value.Text]);
  // The comparison goes on in a longer expression
  B := (Node.Name = 'abc') xor (G < 'abc');
  WriteLn('longer: ', B, ' ', Node.Name = 'abc' = True, ' ', Node.Name + 'd' = 'abcd');
  ByRef(Node.Name, Node.Items[0]);
  Captured;
  Node.Name := 'one';
  while Step(Node) do
    WriteLn(Node.Name);
  // Only a value that the expression made holds the text
  Calls := 0;
  Show('made', [MakeItems[0] = 'a1', 'a2' = MakeItems[0], MakePart.Text = 'p3', 'p5' > MakePart.Text]);
  case MakeItems[0] of
    'a4': WriteLn('wrong');
    'a5': WriteLn('made: a5');
  end;
  Other := MakeNode('made');
  Node.Next := Other;
  WriteLn(Node.Next.Name = 'made');
  Other.Free;
  Node.Next := nil;
  Raises(Node);
  Node.Free;
end.
