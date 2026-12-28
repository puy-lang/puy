program StringEmptyCompare;

// `X = ''` and `X <> ''` look at the length of `X` only (`docs/spec/bytecode.md` 2.4): the result,
// the order of evaluation and the exceptions are those of comparing the contents.
uses
  System.SysUtils;

const
  Nothing = '';

type
  TNode = class
    Name: string;
    Bytes: UTF8String;
    Items: TArray<string>;
    Next: TNode;
    function IsEmpty: Boolean;
    function Title: string;
    property Heading: string read Title;
  end;

  TPart = record
    Text: string;
  end;

var
  Calls: Integer;
  Last: string;

function TNode.IsEmpty: Boolean;
begin
  Result := Name = '';
end;

function TNode.Title: string;
begin
  Inc(Calls);
  Result := Name;
end;

function Make(const S: string): string;
begin
  Inc(Calls);
  Result := S + '';
end;

function MakeNode: TNode;
begin
  Inc(Calls);
  Result := nil;
end;

procedure Show(const What: string; Equal, Other: Boolean);
begin
  WriteLn(What, ': ', Equal, ' ', Other);
end;

procedure ByRef(var S: string; const T: string; out U: string);
begin
  U := '';
  Show('var', S = '', S <> '');
  Show('const', T = '', T <> '');
  Show('out', U = '', U <> '');
  S := 'written';
  if S = '' then
    WriteLn('wrong');
end;

procedure Captured;
var
  S: string;
  Check: TFunc<Boolean>;
begin
  S := '';
  Check := function: Boolean
    begin
      Result := S <> '';
      S := S + 'x';
    end;
  WriteLn('captured: ', Check(), ' ', Check(), ' ', S = '');
end;

procedure Loop;
var
  S: string;
  N: Integer;
begin
  S := 'abc';
  N := 0;
  while S <> '' do
  begin
    Delete(S, 1, 1);
    Inc(N);
  end;
  repeat
    S := S + 'é';
    Inc(N);
  until not (S = '') and (N > 4);
  WriteLn('loop: ', N, ' ', S);
end;

procedure Raises(Node: TNode);
begin
  try
    if Node.Next.Name = '' then
      WriteLn('wrong');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
  try
    if ('' <> MakeNode.Name) or (Make('never') = '') then
      WriteLn('wrong');
  except
    on E: Exception do
      WriteLn(E.ClassName, ' after ', Calls);
  end;
  try
    if Node.Items[2] = '' then
      WriteLn('wrong');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
end;

var
  Node: TNode;
  Part: TPart;
  C: Char;
  S: string;
  U: UTF8String;
  B: Boolean;
begin
  Node := TNode.Create;
  Show('empty field', Node.Name = '', Node.Name <> '');
  Show('method', Node.IsEmpty, not Node.IsEmpty);
  Show('empty bytes', Node.Bytes = '', Node.Bytes <> '');
  Node.Name := 'a';
  Node.Bytes := 'é';
  Node.Items := ['', 'b'];
  Show('field', Node.Name = '', Node.Name <> '');
  Show('left', '' = Node.Name, '' <> Node.Name);
  Show('named constant', Node.Name = Nothing, Nothing <> Node.Name);
  Show('bytes', Node.Bytes = '', '' <> Node.Bytes);
  Show('elements', Node.Items[0] = '', Node.Items[1] = '');
  Show('record', Part.Text = '', Part.Text <> '');
  Show('property', Node.Heading = '', Node.Heading <> '');
  Show('call', Make('') = '', Make('a') <> '');
  WriteLn('calls: ', Calls);
  // A text cut to nothing keeps a block
  S := 'abc';
  SetLength(S, 0);
  Show('cut', S = '', S <> '');
  U := 'abc';
  SetLength(U, 0);
  Show('cut bytes', U = '', U <> '');
  // The order of empty texts
  S := '';
  Last := '';
  U := '';
  Show('both empty', S = Last, S < Last);
  Show('before', S < Node.Name, S > Node.Name);
  Show('bytes before', U < Node.Bytes, Node.Bytes <= U);
  Show('bytes both', U = UTF8String(Last), U < UTF8String(Last));
  // A character is a string of one character, also #0
  C := #0;
  Show('char', C = '', C <> '');
  // The result goes on in a longer expression
  B := (Node.Name = '') = False;
  WriteLn('step: ', B, ' ', Node.Name = '' = True, ' ', Node.Name + S = '');
  B := (Last = '') xor (Node.Name = '');
  WriteLn('xor: ', B);
  S := '';
  ByRef(S, Last, Node.Name);
  WriteLn(S);
  Captured;
  Loop;
  Calls := 0;
  Raises(Node);
  Node.Free;
end.
