program TValueArrayOfConstWritten;

// The elements of an array of const take their values in order (semantics.md 3.1): TryStrToInt in
// a later element writes a local variable without running any code of the program, and the
// elements before it keep the value the variable had when they were evaluated

uses
  System.Rtti,
  System.SysUtils;

procedure Show(const Args: array of const);
var
  I: Integer;
begin
  Write(Length(Args), ':');
  for I := 0 to High(Args) do
    Write(' ', Args[I].ToString);
  WriteLn;
end;

type
  TRec = record
    A: Integer;
    S: string;
  end;
  TArr = array[0..1] of Integer;

procedure ShowRecs(const Args: array of const);
var
  X, Y: TRec;
begin
  X := Args[0].AsType<TRec>;
  Y := Args[2].AsType<TRec>;
  WriteLn(X.A, X.S, ' ', Y.A, Y.S);
end;

procedure ShowArrays(const Args: array of const);
var
  X, Y: TArr;
begin
  X := Args[0].AsType<TArr>;
  Y := Args[2].AsType<TArr>;
  WriteLn(X[1], ' ', Y[1]);
end;

procedure RunParts;
var
  R: TRec;
  A: TArr;
begin
  R := Default(TRec);
  A := Default(TArr);
  R.A := 1;
  R.S := 'r' + IntToStr(R.A);
  ShowRecs([R, TryStrToInt('5', R.A), R]);
  A[1] := 2;
  ShowArrays([A, TryStrToInt('6', A[1]), A]);
end;

procedure Run(P: Integer);
var
  N, M: Integer;
  S: string;
  L: Int64;
  D: Double;
begin
  // The smallest form
  N := 1;
  Show([N, Ord(TryStrToInt('5', N)), N]);

  // Elements of other types around it, one of them the string that is parsed
  N := 1;
  S := '6';
  L := 1234567890123;
  D := 2.5;
  Show([S, N, L, D, TryStrToInt(S, N), S, N, L, D]);

  // The variable written is first read after the third element, and is written twice
  N := 1;
  M := 2;
  Show([S, L, N, M, N, TryStrToInt('7', M), N, M, TryStrToInt('8', M), M]);

  // The writing element is inside parentheses, an operator or Ord
  N := 1;
  Show([N, (TryStrToInt('9', N)), N]);
  N := 1;
  Show([N, not (TryStrToInt('10', N)), N]);
  N := 1;
  Show([N, 1 + Ord((TryStrToInt('11', N))), N]);

  // A failure writes 0
  N := 1;
  Show([N, TryStrToInt('x', N), N]);

  // A value parameter
  Show([P, TryStrToInt('12', P), P]);

  // Another variable is written: the elements before it are as they were
  N := 1;
  M := 2;
  Show([N, S, TryStrToInt('13', M), N, M]);
end;

begin
  Run(3);
  // A field or an element of a local variable is written
  RunParts;
end.
