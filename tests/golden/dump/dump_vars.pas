// puy-test: variable-dump, skip-web
// The variable information section: the types, reference slots and unassigned ranges of the
// variables, and what the handlers catch. Nothing is inlined or expanded.
program dump_vars;

uses
  System.SysUtils;

type
  TPoint = record
    X, Y: Integer;
  end;

function Twice(N: Integer): Integer;
begin
  Result := N * 2;
end;

procedure Shift(var P: TPoint; By: Integer);
var
  Old: TPoint;
begin
  Old := P;
  try
    P.X := Old.X + Twice(By);
  except
    on E: EOverflow do
      raise;
    on E: Exception do
      WriteLn(E.Message);
  end;
end;

begin
  var P := Default(TPoint);
  Shift(P, 1);
end.
