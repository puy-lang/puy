// puy-test: memory-limit=1m
program StringConstantCompareMemory;

// A text read to be compared with a constant is not kept when the comparison does not happen
// (`docs/design/lifetime.md` 3.5): the instance is `nil`, or there is no memory to make the
// constant on its first use. Each round has a text of 100 KB, so the 1 MB limit would be passed
// if any were kept. The constant is made by a later comparison, once there is memory.
uses
  System.SysUtils;

const
  Ten = '0123456789';
  Hundred = Ten + Ten + Ten + Ten + Ten + Ten + Ten + Ten + Ten + Ten;
  Thousand = Hundred + Hundred + Hundred + Hundred + Hundred + Hundred + Hundred + Hundred +
    Hundred + Hundred;
  Long = Thousand + Thousand + Thousand + Thousand + Thousand + Thousand + Thousand + Thousand;

type
  TNode = class
    Name: string;
    Next: TNode;
  end;

var
  Filler: TArray<string>;
  Fills: Integer;

function Compare(Node: TNode): string;
begin
  try
    if Node.Name = Long then
      Result := 'equal'
    else
      Result := 'different';
  except
    on E: Exception do
      Result := E.ClassName;
  end;
end;

function Select(Node: TNode): string;
begin
  try
    case Node.Name of
      Long + 'x': Result := 'equal';
    else
      Result := 'different';
    end;
  except
    on E: Exception do
      Result := E.ClassName;
  end;
end;

// Takes the memory that is left, but for less than the constant needs
procedure Fill;
var
  N: Integer;
begin
  SetLength(Filler, 1000);
  N := 0;
  try
    while True do
    begin
      Filler[N] := StringOfChar('f', 2000);
      Inc(N);
    end;
  except
    on EOutOfMemory do
      Inc(Fills);
  end;
end;

var
  Node: TNode;
  I: Integer;
  Last, LastCase: string;
begin
  Node := TNode.Create;
  for I := 1 to 30 do
  begin
    Node.Name := StringOfChar('n', 100000);
    Last := Compare(Node.Next);
    LastCase := Select(Node.Next);
  end;
  WriteLn(Last, ' ', LastCase);
  for I := 1 to 30 do
  begin
    Node.Name := '';
    Node.Name := StringOfChar('n', 100000);
    Fill;
    Last := Compare(Node);
    LastCase := Select(Node);
    Filler := nil;
  end;
  WriteLn(Last, ' ', LastCase);
  WriteLn(Fills, ' ', Compare(Node), ' ', Select(Node));
  Node.Name := Long;
  WriteLn(Compare(Node), ' ', Select(Node));
  Node.Free;
end.
