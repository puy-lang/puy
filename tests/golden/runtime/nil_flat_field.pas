program NilFlatField;

// Fields of `nil` whose record or static array is laid out inside the instance (objects.md 2.2,
// 14.4): reading or writing one whole, or an element at an index known only at run time, is an
// `EAccessViolation` like the access to a field of a simple type, in every place such a field may
// stand.

uses
  System.SysUtils;

type
  TInner = record
    A, B: Integer;
  end;

  TPoint = record
    X, Y: Integer;
    Inner: TInner;
    Name: string;
  end;

  TCounts = array[0..3] of Integer;

  TNode = class
    P: TPoint;
    Counts: TCounts;
    Next: TNode;
  end;

procedure ByConst(const P: TPoint);
begin
  WriteLn('not here ', P.X);
end;

procedure InnerByConst(const P: TInner);
begin
  WriteLn('not here ', P.A);
end;

procedure ByValue(P: TPoint);
begin
  P.X := 1;
  WriteLn('not here ', P.X);
end;

procedure ByVar(var P: TPoint);
begin
  P.X := 1;
  WriteLn('not here');
end;

procedure InnerByVar(var P: TInner);
begin
  P.A := 1;
  WriteLn('not here');
end;

procedure ElementByVar(var X: Integer);
begin
  X := 1;
  WriteLn('not here');
end;

procedure OpenByConst(const A: array of Integer);
begin
  WriteLn('not here ', Length(A));
end;

procedure OpenByVar(var A: array of Integer);
begin
  A[0] := 1;
  WriteLn('not here');
end;

function MakePoint: TPoint;
begin
  Write('[right side] ');
  Result := Default(TPoint);
end;

function NoNode: TNode;
begin
  Result := nil;
end;

function IndexOf(I: Integer): Integer;
begin
  Write('[index] ');
  Result := I;
end;

procedure Access(Step: Integer);
var
  N, M: TNode;
  P: TPoint;
  C: TCounts;
  I, K: Integer;
begin
  N := nil;
  M := TNode.Create;
  P := Default(TPoint);
  C := Default(TCounts);
  I := Step mod 4;
  try
    case Step of
      0: ByConst(N.P);
      1: InnerByConst(N.P.Inner);
      2: ByValue(N.P);
      3: ByVar(N.P);
      4: InnerByVar(N.P.Inner);
      5: ElementByVar(N.Counts[I]);
      6: OpenByConst(N.Counts);
      7: OpenByVar(N.Counts);
      8: P := N.P;
      9: P.Inner := N.P.Inner;
      10: C := N.Counts;
      11: N.P := P;
      12: N.P := Default(TPoint);
      // The right-hand side runs before the target is written
      13: N.P := MakePoint;
      14: N.P.Inner := P.Inner;
      15: N.Counts := C;
      16: N.P := N.P;
      17: M.P := N.P;
      18: N.P := M.P;
      19: WriteLn(N.Counts[I]);
      20: N.Counts[I] := 1;
      21: Inc(N.Counts[I]);
      22:
        for K in N.Counts do
          WriteLn('not here ', K);
      23: ByConst(NoNode.P);
      24: ByConst(M.Next.P);
      25: M.Next.P := P;
      26: P := M.Next.P;
      // The instance is read before the index
      27: WriteLn(N.Counts[IndexOf(1)]);
      28: WriteLn(N.Counts[Step]);
    end;
    WriteLn('not here ', P.X, C[0]);
  finally
    M.Free;
  end;
end;

var
  Step: Integer;
begin
  for Step := 0 to 28 do
  begin
    Write(Step, ': ');
    try
      Access(Step);
    except
      on E: Exception do
        WriteLn(E.ClassName, ': ', E.Message);
    end;
  end;
end.
