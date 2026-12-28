program SixDigitColor;

// W0050 (docs/spec/stdlib/Puy.Imaging/README.md 2.1): a hexadecimal literal of six digits where a
// TRgbaColor is expected is read as $00RRGGBB, so the color and its opacity are not those meant.
// Not for eight digits, other forms of the number, a constant with a name, or another type.

uses
  Puy.Canvas, Puy.Canvas.Recording, Puy.Imaging;

const
  Named = $3366CC;

type
  // A type of the program with the same conversion
  TOther = record
    Value: Cardinal;
    class operator Implicit(Value: Cardinal): TOther;
  end;

class operator TOther.Implicit(Value: Cardinal): TOther;
begin
  Result := Default(TOther);
  Result.Value := Value;
end;

procedure Show(const Color: TRgbaColor);
begin
  WriteLn(Color.R, ' ', Color.G, ' ', Color.B, ' ', Color.A);
end;

function Make: TRgbaColor;
begin
  Exit($123456);
end;

// Reported once, however many types the body is made for
type
  TBox<T> = record
    class procedure Run; static;
  end;

class procedure TBox<T>.Run;
begin
  Show($654321);
end;

begin
  Show(Make);
  TBox<Integer>.Run;
  TBox<string>.Run;
  var Canvas := TCanvas.Create(TRecordingBackend.Create);
  Canvas.FillColor := $3366CC;
  Canvas.StrokePaint := TPaint.Linear(0, 0, 1, 0, [0, 1], [$FF_00_00, $FF0000FF]);
  Show($ff0000);
  Show(TRgbaColor($3366CC));
  var Color: TRgbaColor := $000000;
  Show(Color);

  Show($003366CC);
  Show($3366CCFF);
  Show($3366C);
  Show(($3366CC));
  Show(3368652);
  Show(Named);
  Show(0);
  var Other: TOther := $3366CC;
  WriteLn(Other.Value);
  {$WARN six-digit-color OFF}
  Show($3366CC);
end.
