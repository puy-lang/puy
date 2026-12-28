// The line of an exception raised where a place (a variable, a field or an element that is read
// and written) or an expression in parentheses starts on a later line than the statement (the line
// table in docs/spec/bytecode.md 3.2).
program PlaceAndParenLines;

uses
  System.SysUtils;

type
  TLeaf = class
    Num: Integer;
    procedure Touch;
  end;

  TPoint = record
    X, Y: Integer;
  end;

  TNode = class
    Num: Integer;
    Text: string;
    Items: TArray<Integer>;
    Point: TPoint;
    Leaf: TLeaf;
    Flags: set of 0..7;
  end;

procedure TLeaf.Touch;
begin
  WriteLn('touched');
end;

var
  Node: TNode;
  List: TArray<Integer>;
  Three: array[1..3] of Integer;
  Zero: Integer;

procedure Take(var X: Integer);
begin
  X := 1;
end;

// The innermost frame of the trace: `at <name> (<file>:<line>)`
procedure Show(const What: string; E: Exception);
begin
  var Trace := E.StackTrace;
  var Stop := Pos(#10, Trace);
  if Stop > 0 then
    Trace := Copy(Trace, 1, Stop - 1);
  WriteLn(What, ': ', E.ClassName, ' ', Trace.Trim);
end;

procedure SetLengthOfField;
begin
  SetLength(
    Node.Items, 3);
end;

// The length is checked by the statement, not by the read of the place
procedure SetLengthNegative;
begin
  SetLength(
    List,
    Zero - 1);
end;

procedure IncField;
begin
  Inc(
    Node.Num);
end;

procedure IncRecordField;
begin
  Inc(
    Node.Point.Y);
end;

procedure IncElement;
begin
  Inc(
    List[Zero + 5]);
end;

procedure IncStaticElement;
begin
  Inc(
    Three[Zero + 5]);
end;

// The check of an index is on the line the place starts at, for every kind of array and a string
procedure StaticBracket;
begin
  Inc(
    Three
    [Zero + 5]);
end;

procedure DynamicBracket;
begin
  Inc(
    List
    [Zero + 5]);
end;

procedure StringBracket;
begin
  var S: string := 'a'; if Zero = 0 then
    S
    [Zero + 5] := 'b';
end;

// The instance is copied before the call's arguments are written
procedure ClampToField;
begin
  var L: Integer;
  var R := Default(TIndexRange);
  R.Clamp(0, 5,
    L,
    Node.Num);
  WriteLn(L);
end;

// The addition is of the statement
procedure IncOverflow;
begin
  var Big := High(Integer);
  {$Q+,R+}
  Inc(
    Big);
end;

procedure FreeAndNilField;
begin
  FreeAndNil(
    Node.Leaf);
end;

procedure IncludeField;
begin
  Include(
    Node.Flags, 3);
end;

procedure InsertField;
begin
  Insert(
    'x',
    Node.Text, 1);
end;

procedure DeleteField;
begin
  Delete(
    Node.Text, 1, 1);
end;

procedure VarArgumentField;
begin
  Take(
    Node.Num);
end;

procedure VarArgumentElement;
begin
  Take(
    List[Zero + 5]);
end;

procedure OutArgumentField;
begin
  if TryStrToInt('5',
    Node.Num) then
    WriteLn('converted');
end;

procedure ParenField;
begin
  WriteLn(1 + (
    Node.Num));
end;

// Nested parentheses, with a comment after the first one
procedure ParenNested;
begin
  WriteLn(1 + (( // the number
    (Node.Num))));
end;

procedure ParenTarget;
begin
  (
    Node.Leaf).Touch;
end;

// The call itself starts with the parenthesis too
procedure ParenCall;
begin
  var X := 1; X := (
    Node).Num;
  WriteLn(X);
end;

procedure ParenIndex;
begin
  WriteLn((
    Node.Text)[1]);
end;

procedure ParenIndexOutOfRange;
begin
  WriteLn((
    List)[Zero + 5]);
end;

procedure ParenCompare;
begin
  WriteLn((
    Node.Text) = 'a');
end;

procedure ParenAssignment;
begin
  (
    Node).Num := 1;
end;

procedure ParenAppend;
begin
  (
    Node).Text := (Node).Text + 'a';
end;

procedure ParenPlace;
begin
  Inc((
    Node.Num));
end;

// A binary operator is on its own line, not on the one its left operand starts at
procedure Operator;
begin
  WriteLn(
    Zero
    div
    Zero);
end;

procedure ParenOperator;
begin
  WriteLn((
    Zero
    div Zero));
end;

type
  TProc = procedure;

procedure Run(const What: string; P: TProc);
begin
  try
    P;
  except
    on E: Exception do
      Show(What, E);
  end;
end;

begin
  Run('SetLength of a field', SetLengthOfField);
  Run('SetLength to a negative length', SetLengthNegative);
  Run('Inc of a field', IncField);
  Run('Inc of a field of a record', IncRecordField);
  Run('Inc of an element', IncElement);
  Run('Inc of an element of a static array', IncStaticElement);
  Run('index of a static array on its own line', StaticBracket);
  Run('index of a dynamic array on its own line', DynamicBracket);
  Run('index of a string on its own line', StringBracket);
  Run('field as an out argument of Clamp', ClampToField);
  Run('Inc that overflows', IncOverflow);
  Run('FreeAndNil of a field', FreeAndNilField);
  Run('Include in a field', IncludeField);
  Run('Insert into a field', InsertField);
  Run('Delete from a field', DeleteField);
  Run('field as a var argument', VarArgumentField);
  Run('element as a var argument', VarArgumentElement);
  Run('field as an out argument', OutArgumentField);
  Run('field in parentheses', ParenField);
  Run('field in nested parentheses', ParenNested);
  Run('target of a method in parentheses', ParenTarget);
  Run('instance in parentheses', ParenCall);
  Run('index of parentheses', ParenIndex);
  Run('index out of range of parentheses', ParenIndexOutOfRange);
  Run('comparison of parentheses', ParenCompare);
  Run('assignment to a field of parentheses', ParenAssignment);
  Run('append to a field of parentheses', ParenAppend);
  Run('place in parentheses', ParenPlace);
  Run('operator', Operator);
  Run('operator in parentheses', ParenOperator);
end.
