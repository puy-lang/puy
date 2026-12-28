program StringPlaceCompare;

// Two texts read from variables, fields and elements are compared without counting while the
// right one runs no code, and a UTF8String is compared with a constant without making a string
// (`docs/spec/bytecode.md` 2.4): the results, the order of evaluation and the exceptions are
// those of counted reads, also when code on the right lets go of the text on the left.
uses
  System.SysUtils, Puy.Isolates;

type
  IThing = interface
  end;

  TNode = class
    Name: string;
    Bytes: UTF8String;
    Items: TArray<string>;
    Next: TNode;
    function Rename(const S: string): string;
    property Renamed[const S: string]: string read Rename;
  end;

  // Its destructor replaces G
  TThing = class(TInterfacedObject, IThing)
    destructor Destroy; override;
  end;

  TPart = record
    Text: string;
    Bytes: UTF8String;
  end;

resourcestring
  Greeting = 'hello';

var
  G, H: string;
  Calls: Integer;

function TNode.Rename(const S: string): string;
begin
  Name := '';
  Name := S + S;
  Result := S;
end;

destructor TThing.Destroy;
begin
  G := '';
  G := 'changed ' + Calls.ToString;
  inherited;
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

function MakeItems: TArray<string>;
begin
  Inc(Calls);
  Result := ['m' + Calls.ToString];
end;

function MakeBytes: UTF8String;
begin
  Inc(Calls);
  Result := 'b' + Calls.ToString;
end;

procedure ByRef(var S, T: string; var B: UTF8String);
begin
  Show('var', [S = T, S <> T, S < T, S >= T, B = 'é', 'z' < B]);
end;

procedure Raises(Node: TNode);
begin
  try
    if Node.Name = Node.Next.Name then
      WriteLn('wrong');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
  try
    if Node.Next.Name = Node.Items[9] then
      WriteLn('wrong');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
  try
    if Node.Items[9] < Node.Next.Name then
      WriteLn('wrong');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
  try
    if Node.Next.Bytes = 'a' then
      WriteLn('wrong');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
end;

// The right operand lets go of the last reference to the text on the left
procedure Replaced(Node: TNode);
var
  T: IThing;
begin
  Node.Name := 'x' + Calls.ToString;
  WriteLn('call: ', Node.Name = Node.Rename('x' + Calls.ToString), ' ', Node.Name);
  Node.Name := 'y' + Calls.ToString;
  if Node.Name <> Node.Renamed['y' + Calls.ToString] then
    WriteLn('wrong');
  WriteLn(Node.Name);
  T := TThing.Create;
  G := 'old ' + Calls.ToString;
  if G = 'old ' + Supports(TObject(nil), IThing, T).ToString then
    WriteLn('wrong');
  WriteLn(G);
end;

// U+FFFD is after an emoji by UTF-16 code units, and before it by code points
procedure Order;
var
  Bytes: UTF8String;
begin
  Bytes := #$FFFD;
  Show('code points', [Bytes < #$1F600, Bytes >= #$1F600, #$1F600 > Bytes, #$1F600 <= Bytes]);
  Show('replacement', [Bytes = #$FFFD, #$FFFD <> Bytes]);
  // An unpaired surrogate is equal to no UTF8String
  Show('surrogate', [Bytes = #$D800, #$D800 <> Bytes, Bytes < #$D800, #$D800 < Bytes]);
end;

var
  Node, Other: TNode;
  Part: TPart;
  Frozen: TShared<TPart>;
  I: Integer;
begin
  Node := TNode.Create;
  Other := TNode.Create;
  Node.Name := 'ab' + 'c'.ToLower;
  Other.Name := 'abc';
  Node.Bytes := 'é';
  Other.Bytes := 'é';
  Node.Items := ['abc', 'abd', 'é'];
  G := 'abc';
  H := 'abd';
  Part.Text := 'abc';
  Part.Bytes := 'é';
  Show('fields', [Node.Name = Other.Name, Node.Name <> Other.Name, Node.Name < Other.Name]);
  Show('elements', [Node.Items[0] = Node.Items[1], Node.Items[0] < Node.Items[1]]);
  Show('globals', [G = H, G <> H, G < H, G > H]);
  Show('mixed', [Part.Text = Node.Items[0], G = Node.Name, Other.Name <= H]);
  Show('bytes', [Node.Bytes = Other.Bytes, Node.Bytes < Other.Bytes, Part.Bytes >= Node.Bytes]);
  Show('constant', [Node.Bytes = 'é', 'é' <> Node.Bytes, Node.Bytes > 'z', 'z' >= Node.Bytes,
    Node.Bytes <= 'é', 'e' < Node.Bytes]);
  Show('string', [Node.Bytes = Node.Items[2], Node.Items[2] <> Node.Bytes]);
  Show('resource', [Node.Name = Greeting, Greeting > Node.Name]);
  Show('joined', [Node.Name = 'a' + Other.Name, Node.Name < Other.Name + 'a']);
  Frozen := TShared<TPart>.Create(Part);
  Show('frozen', [Frozen.Value.Text = Node.Name, Node.Name <> Frozen.Value.Text,
    Frozen.Value.Bytes = 'é']);
  ByRef(Node.Name, Node.Items[1], Node.Bytes);
  // Only a value that the expression made holds the text
  for I := 1 to 2 do
    Show('made', [MakeItems[0] = MakeItems[0], MakeItems[0] < Node.Name, MakeBytes = 'b4']);
  Order;
  Replaced(Node);
  Raises(Node);
  Other.Free;
  Node.Free;
end.
