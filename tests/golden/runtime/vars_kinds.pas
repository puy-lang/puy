// puy-test: variable-dump, skip-web
// Every kind of value a frame may have, and variables before their first assignment.
program vars_kinds;

{$WARN unused-variable OFF}

uses
  System.SysUtils;

type
  TColor = (Red, Green, Blue);
  TColors = set of TColor;
  TPoint = record
    X, Y: Integer;
  end;
  TWide = record
    Name: string;
    At: TPoint;
    Cells: array[0..19] of Integer;
  end;
  TPair = array[1..2] of TPoint;
  TFoo = class
    Tag: Integer;
    procedure Fail(const Items: array of Integer; Count: Byte);
  end;
  IThing = interface
  end;
  TThing = class(TInterfacedObject, IThing)
  end;
  TFooClass = class of TFoo;

procedure TFoo.Fail(const Items: array of Integer; Count: Byte);
var
  Late: Integer;
  LateText: string;
begin
  Tag := Items[Count];
  Late := Tag;
  LateText := IntToStr(Late);
  WriteLn(LateText);
end;

function Build(Limit: Integer; Ch: Char; const Text: string): TPoint;
var
  Color: TColor;
  Colors: TColors;
  P: TPoint;
  W: TWide;
  Dyn: TArray<Integer>;
  Points: TPair;
  Many: TArray<Integer>;
  D: Double;
  C: Currency;
  U: UInt64;
  Yes: Boolean;
  Foo, Gone, None: TFoo;
  Thing: IThing;
  Kind: TFooClass;
  Proc: TProc;
begin
  Color := TColor.Green;
  Colors := [TColor.Red, TColor.Blue];
  P := Default(TPoint);
  P.X := 1;
  P.Y := -2;
  W := Default(TWide);
  W.Name := 'it''s'#10;
  W.At := P;
  Dyn := [1, 2, 3];
  Points := Default(TPair);
  Points[1] := P;
  Points[2].X := 7;
  SetLength(Many, 12);
  D := 0.5;
  C := 1.25;
  U := High(UInt64);
  Yes := True;
  None := nil;
  Gone := TFoo.Create;
  Gone.Free;
  Thing := TThing.Create;
  Kind := TFoo;
  Proc := nil;
  Foo := TFoo.Create;
  try
    Foo.Fail(Dyn, Limit);
  finally
    Foo.Free;
  end;
  Result := P;
end;

begin
  var Started := 3;
  var P := Build(Started, 'x', 'text');
  WriteLn(P.X);
end.
