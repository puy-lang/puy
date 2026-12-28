// The line of an exception raised by a value that is read without counting
// (the line table in docs/spec/bytecode.md 3.2): the line of the smallest expression that makes the
// instruction, not the line of the expression or statement that uses the value.
program BorrowedReadLines;

uses
  System.SysUtils, Puy.Isolates;

type
  IThing = interface
    ['{5B2F0A3C-1D4E-4222-8333-444455556666}']
  end;

  TLeaf = class
    Name: string;
    procedure Touch;
  end;

  TNode = class
    Name: string;
    Raw: UTF8String;
    Items: TArray<Integer>;
    Names: TArray<string>;
    Leaf: TLeaf;
    Any: TObject;
    Cls: TClass;
    Thing: IThing;
  end;

  TPoint = record
    X, Y: Integer;
  end;

  THolder = record
    Names: TArray<string>;
    Points: TArray<TPoint>;
  end;

procedure TLeaf.Touch;
begin
  WriteLn('touched');
end;

var
  Node: TNode;
  Holder: THolder;
  Empty: TShared<THolder>;
  Zero: Integer;
  [weak] Watch: IThing;
  S: string = 'a';

// The innermost frame of the trace: `at <name> (<file>:<line>)`
procedure Show(const What: string; E: Exception);
begin
  var Trace := E.StackTrace;
  var Stop := Pos(#10, Trace);
  if Stop > 0 then
    Trace := Copy(Trace, 1, Stop - 1);
  WriteLn(What, ': ', E.ClassName, ' ', Trace.Trim);
end;

procedure LengthOfField;
begin
  WriteLn(
    Length(
      Node.Name));
end;

procedure LengthOfElement;
begin
  WriteLn(
    Length(
      Holder.Names[
        Zero + 5]));
end;

procedure HighOfField;
begin
  WriteLn(
    High(
      Node.Items));
end;

procedure CompareWithEmpty;
begin
  WriteLn(
    'x' <>
    '', ' ',
    Node.Name =
    '');
end;

procedure CompareRight;
begin
  if S =
    Node.Name then
    WriteLn('equal');
end;

procedure ConcatRight;
begin
  WriteLn(
    S +
    Node.Name);
end;

procedure IndexOfField;
begin
  WriteLn(
    Ord(
      Node.Name[1]));
end;

procedure MethodTarget;
begin
  WriteLn(
    'x'); Node.Leaf.
    Touch;
end;

procedure ClassNameOfField;
begin
  WriteLn(
    'class ' +
    Node.Any.ClassName);
end;

procedure TestOfField;
begin
  WriteLn(
    True and
    (Node.Any is TLeaf));
end;

procedure SupportsOfField;
begin
  WriteLn(
    Supports(
      Node.Any,
      IThing));
end;

procedure InheritsFromField;
begin
  WriteLn(
    TObject.InheritsFrom(
      Node.Cls));
end;

procedure WeakAssignment;
begin
  Watch :=
    Node.Thing;
end;

procedure LengthOfUtf8Field;
begin
  WriteLn(
    Length(
      Node.Raw));
end;

procedure LengthOfFrozen;
begin
  WriteLn(
    Length(
      Empty.Value.Names));
end;

// A record held in registers is filled slot by slot from the place it is read from
procedure RecordOfElement;
begin
  var P: TPoint;
  P :=
    Holder.Points[Zero + 3];
  WriteLn(P.X + P.Y);
end;

procedure RecordOfFrozen;
begin
  var P: TPoint;
  P :=
    Empty.Value.Points[0];
  WriteLn(P.X + P.Y);
end;

// The instruction after the read keeps its own line: the division fails on the line of its
// operator, not on the line of the text read before it
procedure UseKeepsItsLine(const Names: TArray<string>);
begin
  WriteLn(
    Length(
      Names[0])
    div
    Zero);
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
  Run('Length of a field', LengthOfField);
  Run('Length of an element', LengthOfElement);
  Run('High of a field', HighOfField);
  Run('comparison with an empty string', CompareWithEmpty);
  Run('right side of a comparison', CompareRight);
  Run('right side of a concatenation', ConcatRight);
  Run('index of a field', IndexOfField);
  Run('target of a method', MethodTarget);
  Run('ClassName of a field', ClassNameOfField);
  Run('is on a field', TestOfField);
  Run('Supports on a field', SupportsOfField);
  Run('InheritsFrom of a field', InheritsFromField);
  Run('assignment to a weak variable', WeakAssignment);
  Run('Length of a UTF8String field', LengthOfUtf8Field);
  Run('Length of a frozen field', LengthOfFrozen);
  Run('record of an element', RecordOfElement);
  Run('record of a frozen element', RecordOfFrozen);
  try
    UseKeepsItsLine(['abc']);
  except
    on E: Exception do
      Show('use of the value', E);
  end;
end.
