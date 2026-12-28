// The line of `is`, of `as` and of the call of an overloaded binary operator is the operator's, not the one
// the expression starts at (the line table in docs/spec/bytecode.md 3.2).
program OperatorCallLines;

{$WARN unused-variable OFF}
{$WARN directive-placement OFF}

uses
  System.SysUtils;

type
  TBase = class
  end;

  TDerived = class(TBase)
  end;

  IThing = interface
  end;

  // The operators fail on a negative number, but for the conversion from `Integer` (on 99) and
  // `Subtract` (never)
  TNum = record
    N: Integer;
    class operator Implicit(const N: Integer): TNum;
    class operator Implicit(const V: TNum): string;
    class operator Negative(const V: TNum): TNum;
    class operator Add(const A, B: TNum): TNum;
    class operator Multiply(const A, B: TNum): TNum;
    class operator LessThan(const A, B: TNum): Boolean;
    class operator In(const A, B: TNum): Boolean;
    // Does not fail, so that the conversion of its result does
    class operator Subtract(const A, B: TNum): TNum;
  end;

function Checked(N: Integer): TNum;
begin
  Result := Default(TNum);
  if N < 0 then
    raise Exception.Create('negative');
  Result.N := N;
end;

class operator TNum.Implicit(const N: Integer): TNum;
begin
  Result := Default(TNum);
  if N = 99 then
    raise Exception.Create('99');
  Result.N := N;
end;

class operator TNum.Implicit(const V: TNum): string;
begin
  Result := Checked(V.N).N.ToString;
end;

class operator TNum.Negative(const V: TNum): TNum;
begin
  Result := Checked(-V.N);
end;

class operator TNum.Add(const A, B: TNum): TNum;
begin
  Result := Checked(A.N + B.N);
end;

class operator TNum.Multiply(const A, B: TNum): TNum;
begin
  Result := Checked(A.N * B.N);
end;

class operator TNum.LessThan(const A, B: TNum): Boolean;
begin
  Result := Checked(A.N).N < Checked(B.N).N;
end;

class operator TNum.In(const A, B: TNum): Boolean;
begin
  Result := Checked(A.N).N = Checked(B.N).N;
end;

class operator TNum.Subtract(const A, B: TNum): TNum;
begin
  Result := Default(TNum);
  Result.N := A.N - B.N;
end;

var
  A, Freed: TBase;
  One, Minus: TNum;
  R: TNum;
  Nine: Integer = 99;

// The frame of the procedure `Where` in the trace: `at <name> (<file>:<line>)`
procedure Show(const Where: string; E: Exception);
begin
  for var Line in E.StackTrace.Split([#10]) do
    if Pos('.' + Where + ' ', Line) > 0 then
      WriteLn(E.ClassName, ' ', Line.Trim);
end;

// `is` reads the instance, which has been freed
procedure IsFreed;
begin
  var B :=
    Freed
    is
    TDerived;
end;

procedure AsClass;
begin
  var B :=
    A
    as
    TDerived;
end;

procedure AsInterface;
begin
  var B :=
    A
    as
    IThing;
end;

procedure AsInParentheses;
begin
  var B := (
    (
      A
    )
    as
    TDerived).ToString;
end;

procedure AsOnOneLine;
begin
  var B :=
    A as TDerived;
end;

procedure AsTypeParam<T: TBase>;
begin
  var B :=
    A
    as
    T;
end;

procedure AddTwo;
begin
  R :=
    One
    +
    Minus;
end;

// Each operation of a long expression is on the line of its own operator
procedure AddFirst;
begin
  R :=
    One
    + Minus
    + One;
end;

procedure AddLast;
begin
  R :=
    One
    + One
    + Minus;
end;

procedure MultiplyInside;
begin
  R :=
    One
    + One
    * Minus;
end;

procedure AddParentheses;
begin
  R :=
    (One
      + One
    )
    + (
      Minus);
end;

// The operators inside the left operand (an argument, an index) are not taken for this one
procedure AddAfterCall;
begin
  R :=
    Checked(One.N
      + 1)
    + Minus;
end;

procedure AddAfterIndex;
begin
  var Nums: TArray<TNum> := [One, One];
  R :=
    Nums[Nine
      - 98]
    + Minus;
end;

// A comment and an inactive branch between the operand and the operator are skipped
procedure AddAfterTrivia;
begin
  R :=
    One // + Minus
    { * }
    {$IFDEF NOT_DEFINED}
    * Minus
    {$ELSE}
    + Minus
    {$ENDIF};
end;

procedure AddOnOneLine;
begin
  R :=
    One + Minus;
end;

procedure Condition;
begin
  if
    One
    <
    Minus
  then
    WriteLn('less');
end;

procedure Membership;
begin
  var B :=
    One
    in
    Minus;
end;

// The conversion of an operand is on the line of the operand, not of the operator
procedure ConvertLeft;
begin
  R :=
    Nine
    +
    One;
end;

procedure ConvertRight;
begin
  R :=
    One
    +
    Nine;
end;

// A unary operator, and the conversion of a whole expression, start the expression
procedure Unary;
begin
  R :=
    -
    One;
end;

procedure ConvertWhole;
begin
  var S: string :=
    Minus
    -
    One;
end;

type
  TProc = procedure;

procedure Run(const Where: string; P: TProc);
begin
  try
    P;
    WriteLn(Where, ': no exception');
  except
    on E: Exception do
      Show(Where, E);
  end;
end;

procedure AsTypeParamOfDerived;
begin
  AsTypeParam<TDerived>;
end;

begin
  A := TBase.Create;
  Freed := TBase.Create;
  Freed.Free;
  One := 1;
  Minus.N := -5;
  Run('IsFreed', IsFreed);
  Run('AsClass', AsClass);
  Run('AsInterface', AsInterface);
  Run('AsInParentheses', AsInParentheses);
  Run('AsOnOneLine', AsOnOneLine);
  Run('AsTypeParam<OperatorCallLines.TDerived>', AsTypeParamOfDerived);
  Run('AddTwo', AddTwo);
  Run('AddFirst', AddFirst);
  Run('AddLast', AddLast);
  Run('MultiplyInside', MultiplyInside);
  Run('AddParentheses', AddParentheses);
  Run('AddAfterCall', AddAfterCall);
  Run('AddAfterIndex', AddAfterIndex);
  Run('AddAfterTrivia', AddAfterTrivia);
  Run('AddOnOneLine', AddOnOneLine);
  Run('Condition', Condition);
  Run('Membership', Membership);
  Run('ConvertLeft', ConvertLeft);
  Run('ConvertRight', ConvertRight);
  Run('Unary', Unary);
  Run('ConvertWhole', ConvertWhole);
  A.Free;
end.
