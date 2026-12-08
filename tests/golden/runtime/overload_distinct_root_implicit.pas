program OverloadDistinctRootImplicit;

// Overload resolution passes a value of a distinct type to an `Implicit` taking its root type
// (semantics.md 4.7 stage 3.5, objects.md 11.4), as the assignment does: `Q(M)` with `M: TM`
// (`TM = type Double`) picks `Q(const K: TK)` through `TK.Implicit(const A: Double)`, and
// `P(Stamp)` (`Stamp: TDateTime`) picks `P(const V: TValue)` through `TValue.Implicit(Double)`.
// An `Implicit` taking the type as written comes first (stage 3), so `R(Stamp)` picks the
// `Nullable<TDateTime>` version over the `Nullable<Double>` one instead of an ambiguity.
// A built-in conversion still comes first. An operator's operand is chosen the same way (`K + M`),
// and so is a default array property's index (`T[M]`).

uses System.SysUtils, System.Rtti;

type
  TM = type Double;

  TK = record
    V: Double;
    class operator Implicit(const A: Double): TK;
    class operator Add(const A, B: TK): TK;
  end;

class operator TK.Implicit(const A: Double): TK;
begin
  Result := Default(TK);
  Result.V := A;
end;

class operator TK.Add(const A, B: TK): TK;
begin
  Result := Default(TK);
  Result.V := A.V + B.V;
end;

function Stamp: TDateTime;
begin
  Result := 1.0;
end;

type
  TTable = class
    function ByKey(const K: TK): string;
    function ByName(const S: string): string;
    property Items[const K: TK]: string read ByKey; default;
    property Items[const S: string]: string read ByName; default;
  end;

function TTable.ByKey(const K: TK): string;
begin
  Result := 'key ' + FloatToStr(K.V);
end;

function TTable.ByName(const S: string): string;
begin
  Result := 'name ' + S;
end;

procedure Q(const K: TK); overload;
begin
  WriteLn('TK ', K.V:0:1);
end;

procedure Q(const S: string); overload;
begin
  WriteLn('string ', S);
end;

procedure P(const V: TValue); overload;
begin
  WriteLn('TValue ', V.Kind = TTypeKind.tkFloat);
end;

procedure P(const S: string); overload;
begin
  WriteLn('string ', S);
end;

procedure R(const N: Nullable<TDateTime>); overload;
begin
  WriteLn('Nullable<TDateTime> ', N.HasValue);
end;

procedure R(const N: Nullable<Double>); overload;
begin
  WriteLn('Nullable<Double> ', N.HasValue);
end;

procedure B(const K: TK); overload;
begin
  WriteLn('TK ', K.V:0:1);
end;

procedure B(const D: Double); overload;
begin
  WriteLn('Double ', D:0:1);
end;

var
  M: TM;
  K: TK;
  X: Double;
  T: TTable;
begin
  M := 2.5;
  K := M;
  WriteLn('assigned ', K.V:0:1);
  Q(M);
  Q('s');
  P(Stamp);
  P(M);
  R(Stamp);
  X := 1.5;
  R(X);
  B(M);
  K := K + M;
  WriteLn('added ', K.V:0:1);
  T := TTable.Create;
  WriteLn(T[M]);
  WriteLn(T['n']);
  T.Free;
end.
