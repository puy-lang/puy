program CanvasPage;

// Drawn in Chromium on the canvases of the page `/canvas/` of browser.mjs, which reads what is on them:
// the first argument is what to do (docs/spec/web.md 7).

uses
  Puy.Browser,
  Puy.Canvas,
  Puy.Canvas.Browser,
  Puy.Imaging,
  System.JSON,
  System.Math,
  System.SysUtils;

function Hex(const C: TRgbaColor): string;
begin
  Result := IntToHex(C.R, 2) + IntToHex(C.G, 2) + IntToHex(C.B, 2) + IntToHex(C.A, 2);
end;

// Something of each command, in a canvas of 100 by 50
procedure DrawAll(const Canvas: TCanvas);
begin
  Canvas.FillColor := $FFFFFFFF;
  Canvas.FillRect(0, 0, 100, 50);
  Canvas.FillPaint := TPaint.Linear(0, 0, 40, 0, [0, 1], [$FF0000FF, $0000FFFF]);
  Canvas.FillRect(0, 0, 40, 10);
  Canvas.Save;
  Canvas.Translate(70, 25);
  Canvas.Rotate(Pi / 4);
  Canvas.GlobalAlpha := 0.5;
  Canvas.FillColor := $008000FF;
  Canvas.FillRect(-10, -10, 20, 20);
  Canvas.Restore;
  var Path := TPath2D.Create;
  Path.Arc(20, 30, 10, 0, 2 * Pi);
  Canvas.LineWidth := 3;
  Canvas.LineDash := [6, 2];
  Canvas.StrokeColor := $800080FF;
  Canvas.Stroke(Path);
  // Not a curve: Chromium draws the edge of one in a Worker a little differently
  Canvas.ClipRect(12, 22, 16, 16);
  Canvas.FillColor := $FFFF00FF;
  Canvas.FillRect(0, 0, 100, 50);
  Canvas.FillColor := $000000FF;
  Canvas.Font := TFont.Create('sans-serif', 12, 700);
  Canvas.TextAlign := TTextAlign.Center;
  Canvas.FillText('Ag', 20, 34);
end;

// The pixels of a canvas on which the page left a scale of 2, among other things
procedure Pixels;
begin
  var Page := TBrowserCanvas.Open('page');
  WriteLn(Page.Width, ' ', Page.Height, ' ', Page.PixelScale);
  var Canvas := TCanvas.Create(Page);
  Canvas.FillColor := $FF000080;
  Canvas.FillRect(0, 0, 10, 10);
  var Image := TPixelImage.FromPixels(2, 1, [0, 255, 0, 255, 0, 0, 255, 255]);
  Canvas.ImageSmoothingEnabled := False;
  Canvas.DrawImage(TBitmapPicture.Create(Image), TRectD.Create(20, 0, 20, 10));
  // The baseline is the default one, not the one the page left: nothing is below it
  Canvas.FillColor := $000000FF;
  Canvas.Font := TFont.Create('sans-serif', 10);
  Canvas.FillText('HHHH', 50, 20);
  var Shown := Page.ToImage;
  WriteLn(Shown.Width, 'x', Shown.Height);
  WriteLn(
    Hex(Shown.Colors[5, 5]),
    ' ',
    Hex(Shown.Colors[45, 5]),
    ' ',
    Hex(Shown.Colors[75, 5]),
    ' ',
    Hex(Shown.Colors[99, 99])
  );
  var Above := 0;
  var Below := 0;
  for var X := 100 to 199 do
  begin
    for var Y := 24 to 39 do
      Inc(Above, Ord(Shown.Colors[X, Y].A > 0));
    for var Y := 40 to 60 do
      Inc(Below, Ord(Shown.Colors[X, Y].A > 0));
  end;
  WriteLn('above the baseline: ', Above > 0, ', below: ', Below > 0);
  // The names of fonts are quoted: the browser would ignore a font of the name Test 3 without
  Canvas.Font := TFont.Create('Test 3, monospace', 10);
  var Small := Canvas.MeasureText('iiii').Width;
  Canvas.Font := TFont.Create('Test 3, monospace', 40);
  WriteLn('4 times as wide: ', SameValue(Canvas.MeasureText('iiii').Width, 4 * Small, Small / 10));
  // Without its Restore
  Canvas.Save;
  Canvas.Translate(30, 30);
end;

// Draws again whenever the page asks
procedure Wait;
begin
  var Canvas := TCanvas.Create(TBrowserCanvas.WaitFor('page'));
  var Draw: TProc :=
      procedure
      begin
        var Page := Canvas.Backend as TBrowserCanvas;
        Canvas.FillColor := $008000FF;
        Canvas.FillRect(Page.Width / 2, 0, Page.Width / 2, Page.Height);
        Canvas.Flush;
      end;
  Draw();
  TBrowser.Expose(
    'draw',
    function(const Args: TJSONArray): TJSONValue
    begin
      Draw();
      Result := nil;
    end
  );
  TBrowser.Expose(
    'stop',
    function(const Args: TJSONArray): TJSONValue
    begin
      // Left on the canvas of the size the page gave it since
      Canvas.GlobalAlpha := 0.5;
      Canvas.Translate(5, 5);
      Canvas.FillRect(0, 0, 1, 1);
      TBrowser.Stop;
      Result := nil;
    end
  );
  TBrowser.Run;
end;

begin
  if ParamStr(1) = 'pixels' then
    Pixels
  else if ParamStr(1) = 'all' then
    DrawAll(TCanvas.Create(TBrowserCanvas.Open('page')))
  else if ParamStr(1) = 'wait' then
    Wait
  else
    // Ends with an exception
    TBrowserCanvas.Open(ParamStr(1));
end.
