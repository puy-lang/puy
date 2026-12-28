program CanvasRecording;

// The text of each command of the recording backend, with every value that is not the default
// (docs/spec/stdlib/Puy.Canvas.Recording/README.md 2).

uses
  Puy.Canvas, Puy.Canvas.Recording, Puy.Imaging, System.SysUtils;

begin
  var Recording := TRecordingBackend.Create;
  var Canvas := TCanvas.Create(Recording);

  // The properties of a new canvas
  Canvas.FillRect(0, 0, 10, 20);
  Canvas.StrokeRect(0, 0, 10, 20);
  Canvas.FillText('defaults', 1, 2);

  Canvas.Save;
  Canvas.Translate(1.005, -2.5);
  Canvas.Scale(2, 1 / 3);
  Canvas.Rotate(0.01);
  Canvas.Transform(TMatrix2D.Create(1, 2, 3, 4, 5, 6));
  Canvas.Restore;

  var Path := TPath2D.Create;
  Path.MoveTo(0, 0);
  Path.LineTo(10.125, 0);
  Path.QuadTo(20, 0, 20, 10);
  Path.CurveTo(20, 15, 15, 20, 10, 20);
  Path.Close;
  Canvas.Clip(Path, TFillRule.EvenOdd);
  Canvas.ClipRect(1, 2, 3, 4);
  Canvas.Clip(TPath2D.Create);

  Canvas.GlobalAlpha := 0.25;
  Canvas.FillPaint := TPaint.Linear(0, 0, 0, 20, [0, 1 / 3, 1], [$FF0000FF, $00FF0080, $0000FF00]);
  Canvas.Fill(Path, TFillRule.EvenOdd);
  Canvas.GlobalAlpha := 1;
  Canvas.FillPaint := TPaint.Radial(1, 2, 3, 4, 5, 6, [0.5], [$FF0000FF]);
  Canvas.Fill(Path);

  Canvas.StrokeColor := TRgbaColor.Create(1, 2, 3);
  Canvas.LineWidth := 1.5;
  Canvas.LineCap := TLineCap.Round;
  Canvas.LineJoin := TLineJoin.Bevel;
  Canvas.MiterLimit := 4;
  Canvas.LineDash := [6, 4];
  Canvas.LineDashOffset := 2;
  Canvas.Line(0, 0, 5, 5);
  var Style := TLineStyle.Create(3);
  Style.Cap := TLineCap.Square;
  Style.Join := TLineJoin.Round;
  Canvas.LineStyle := Style;
  Canvas.Line(0, 0, 5, 5);

  Canvas.FillColor := $112233FF;
  Canvas.TextAlign := TTextAlign.Center;
  Canvas.Font := TFont.Create('Noto Sans JP, sans-serif', 12.5, 700);
  Canvas.FillText('売上 "2026" \', 3, 4);
  var Font := Canvas.Font;
  Font.Weight := 400;
  Font.Italic := True;
  Canvas.Font := Font;
  Canvas.TextAlign := TTextAlign.Right;
  // Each tab and line break is a space; another control character is written as its code
  Canvas.FillText('a'#9'b'#13#10'c'#1, 3, 4);

  var Image := TBitmapPicture.Create(TPixelImage.Create(8, 4));
  Canvas.DrawImage(Image, 1, 2);
  Canvas.ImageSmoothingEnabled := False;
  Canvas.DrawImage(Image, TRectD.Create(0, 0, 16, 8));
  Canvas.GlobalAlpha := 0.5;
  Canvas.DrawImage(Image, TRectD.Create(1, 1, 2, 2), TRectD.Create(0, 0, 16, 8));
  Canvas.Flush;

  Write(Recording.ToText);
  WriteLn(Recording.Count);
  Recording.Clear;
  WriteLn(Recording.Count, ' [', Recording.ToText, ']');
end.
