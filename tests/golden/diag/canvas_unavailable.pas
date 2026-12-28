program CanvasUnavailable;

// The members of Delphi's TCanvas and of the canvas of HTML that Puy.Canvas does not provide are
// E3022 with what to use instead (docs/spec/stdlib/Puy.Canvas/README.md 9).

uses
  Puy.Canvas, Puy.Canvas.Recording;

begin
  var Canvas := TCanvas.Create(TRecordingBackend.Create);
  Canvas.Brush.Color := 0;
  Canvas.TextOut(10, 20, 'Hello');
  Canvas.MoveTo(0, 0);
  Canvas.Pixels[0, 0] := 0;
  Canvas.FillStyle := '#3366CC';
  Canvas.BeginPath;
end.
