program AppendOrderClassField;

// T := T + X1 + ... on a field of a class instance appends in place (types.md 9.1, M5-238), with
// the value of the left-to-right order: the instance and the field are read before the operands
// run, so an operand that changes the field, or puts another instance in the variable naming
// the instance, does not change what is appended to, and the result goes to the instance read
// first (objects.md 2.2). A field named bare in a method, a property reading and writing a field,
// and the Message of an exception append the same way.

uses System.SysUtils;

type
  TNode = class(TRefObject)
  private
    FName: string;
  public
    S: string;
    Next: TNode;
    procedure Add(const X: string);
    property Name: string read FName write FName;
  end;

var
  O, First: TNode;

procedure TNode.Add(const X: string);
begin
  S := S + X;
  Self.S := Self.S + X;
end;

function Grow: string;
begin
  O.S := O.S + '+';
  Result := '[' + O.S + ']';
end;

function Swap: string;
begin
  O := TNode.Create;
  O.S := 'other';
  Result := '!';
end;

var
  E: Exception;
begin
  O := TNode.Create;
  First := O;
  O.S := 'o';
  O.S := O.S + Grow + 'x';
  WriteLn(O.S);
  O.S := O.S + Swap;
  WriteLn(First.S, ' ', O.S);
  First.Add('ab');
  WriteLn(First.S);
  First.Next := TNode.Create;
  First.Next.S := 'n';
  First.Next.S := First.Next.S + 'm' + 'k';
  WriteLn(First.Next.S);
  First.Name := 'p';
  First.Name := First.Name + 'q';
  WriteLn(First.Name);
  E := Exception.Create('e');
  E.Message := E.Message + '?';
  WriteLn(E.Message);
end.
