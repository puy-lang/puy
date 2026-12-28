program SupportsGuidInLoop;

// `Supports` with a `TGUID` variable (objects.md 7.6, 14.7) inside a loop, for an instance and
// for a class reference: whether the operand is a class reference is a constant the operation
// reads next to it, which must be loaded there on every iteration.

uses System.SysUtils;

type
  IA = interface
    ['{11111111-2222-3333-4444-555555555555}']
    procedure Hi;
  end;

  IB = interface
    ['{11111111-2222-3333-4444-666666666666}']
    procedure Hi;
  end;

  TA = class(TInterfacedObject, IA)
    procedure Hi;
  end;

procedure TA.Hi;
begin
end;

// Leaves other values in the registers of the calls
function Sum(A, B, C, D, E, F: Integer): Integer;
begin
  if A > 100 then
    Exit(Sum(B, C, D, E, F, A));
  Result := A + B + C + D + E + F;
end;

procedure Run;
var
  O: TA;
  T: TClass;
  G, H: TGUID;
begin
  O := TA.Create;
  T := TA;
  G := IA;
  H := IB;
  for var I := 1 to 2 do
  begin
    WriteLn(Sum(1, 2, 3, 4, 5, 6));
    WriteLn('instance: ', Supports(O, G), ' ', Supports(O, H));
    WriteLn('class: ', Supports(T, G), ' ', Supports(T, H));
  end;
end;

begin
  Run;
end.
