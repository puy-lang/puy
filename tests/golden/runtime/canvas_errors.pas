program CanvasErrors;

// The values that are refused where they are set (docs/spec/stdlib/Puy.Canvas/README.md 7), and
// that a refused one changes nothing.

uses
  Puy.Canvas, Puy.Canvas.Recording, Puy.Imaging, System.Math, System.SysUtils;

procedure Check(const Name: string; const Body: TProc);
begin
  try
    Body();
    WriteLn(Name, ': no error');
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Canvas := TCanvas.Create(TRecordingBackend.Create);

  Check('no backend', procedure begin TCanvas.Create(nil); end);
  Check('empty image', procedure begin TBitmapPicture.Create(Default(TPixelImage)); end);
  Check('gradient NaN', procedure begin TPaint.Linear(0, NaN, 1, 1, [], []); end);
  Check('gradient infinite', procedure begin TPaint.Radial(0, 0, 0, 0, 0, Infinity, [], []); end);
  Check('gradient radius', procedure begin TPaint.Radial(0, 0, -1, 0, 0, 1, [], []); end);
  Check('gradient count', procedure begin TPaint.Linear(0, 0, 1, 1, [0, 1], [$FF]); end);
  Check('gradient offset', procedure begin TPaint.Linear(0, 0, 1, 1, [1.5], [$FF]); end);
  Check('gradient offset NaN', procedure begin TPaint.Linear(0, 0, 1, 1, [NaN], [$FF]); end);
  Check('arc radius', procedure begin TPath2D.Create.Arc(0, 0, -1, 0, 1); end);
  Check('round radius', procedure begin TPath2D.Create.RoundRect(0, 0, 1, 1, -1); end);

  Check('width -1', procedure begin Canvas.LineWidth := -1; end);
  Check('width NaN', procedure begin Canvas.LineWidth := NaN; end);
  Check('miter 0', procedure begin Canvas.MiterLimit := 0; end);
  Check('dash -1', procedure begin Canvas.LineDash := [1, -1]; end);
  Check('dash infinite', procedure begin Canvas.LineDash := [Infinity]; end);
  Check('dash offset', procedure begin Canvas.LineDashOffset := NaN; end);
  Check('font size 0', procedure begin Canvas.Font := TFont.Create('serif', 0); end);
  Check('font weight 0', procedure begin Canvas.Font := TFont.Create('serif', 10, 0); end);
  Check('font weight 1001', procedure begin Canvas.Font := TFont.Create('serif', 10, 1001); end);
  Check('opacity 1.1', procedure begin Canvas.GlobalAlpha := 1.1; end);
  Check('opacity NaN', procedure begin Canvas.GlobalAlpha := NaN; end);
  Check('style', procedure
  begin
    var Style := TLineStyle.Create(5);
    Style.Cap := TLineCap.Round;
    Style.DashOffset := NaN;
    Canvas.LineStyle := Style;
  end);
  WriteLn(Canvas.LineWidth:0:0, ' ', Canvas.LineCap = TLineCap.Butt, ' ', Canvas.Font.Size:0:0, ' ',
      Canvas.GlobalAlpha:0:0);

  Check('replay 1.1', procedure begin
    TRecordingBackend.Create.Replay(TRecordingBackend.Create, 1.1);
  end);
  Check('replay NaN', procedure begin
    TRecordingBackend.Create.Replay(TRecordingBackend.Create, NaN);
  end);
  Check('picture size', procedure begin TRecordedPicture.Create(TRecordingBackend.Create, 0, 1); end);
  Check('picture NaN', procedure begin TRecordedPicture.Create(TRecordingBackend.Create, 1, NaN); end);
end.
