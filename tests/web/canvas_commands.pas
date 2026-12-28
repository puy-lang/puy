program CanvasCommands;

// Each command of TBrowserCanvas reaches the canvas of the page as it should (docs/spec/web.md 3.13,
// docs/spec/stdlib/Puy.Canvas.Browser/README.md): the lines `[page] …` are what the canvas of
// crates/puy-testsuite/web/run.mjs was told. Then the failures: a canvas that cannot be opened, and
// a command that fails, which the next Flush or the next answer says.

uses
  Puy.Canvas,
  Puy.Canvas.Browser,
  Puy.Imaging,
  System.Math,
  System.SysUtils;

procedure Attempt(const What: string; const Proc: TProc);
begin
  try
    Proc();
    WriteLn(What, ': done');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure Draw;
begin
  var Page := TBrowserCanvas.Open('page');
  WriteLn(Page.Width, ' ', Page.Height, ' ', Page.PixelScale);
  var Canvas := TCanvas.Create(Page);

  // The same color is not set twice, and Restore brings back what is set
  Canvas.FillColor := $11223344;
  Canvas.FillRect(1, 2, 3, 4);
  Canvas.Save;
  Canvas.Translate(5, 6);
  Canvas.GlobalAlpha := 0.5;
  Canvas.FillRect(0, 0, 1, 1);
  Canvas.Restore;
  Canvas.FillRect(0, 0, 1, 1);

  var Path := TPath2D.Create;
  Path.MoveTo(0, 0);
  Path.QuadTo(1, 1, 2, 0);
  Path.CurveTo(3, 1, 4, 1, 5, 0);
  Path.Close;
  Canvas.LineWidth := 2;
  Canvas.LineCap := TLineCap.Round;
  Canvas.LineJoin := TLineJoin.Bevel;
  Canvas.MiterLimit := 4;
  Canvas.LineDash := [3, 1];
  Canvas.LineDashOffset := 0.5;
  Canvas.StrokePaint := TPaint.Linear(0, 0, 0, 9, [0, 1], [$FF0000FF, $0000FF80]);
  Canvas.Stroke(Path);
  Canvas.FillPaint := TPaint.Radial(1, 1, 0, 1, 1, 5, [0.5], [$00FF00FF]);
  Canvas.Fill(Path, TFillRule.EvenOdd);
  Canvas.Clip(Path);

  // A coordinate that is not finite leaves out the whole command
  Path := TPath2D.Create;
  Path.MoveTo(0, 0);
  Path.LineTo(NaN, 1);
  Canvas.Fill(Path);
  Canvas.Stroke(Path);
  Canvas.Clip(Path);

  // The names of the fonts are quoted, but for the words of CSS
  Canvas.FillColor := $000000FF;
  Canvas.Font := TFont.Create('Foo 3, "Bar, "a\b", ''Baz'', Sans-Serif,', 12.5);
  Canvas.TextAlign := TTextAlign.Center;
  Canvas.FillText('Grüße 日本', 7, 8);
  var Font := TFont.Create(' , ', 9, 700);
  Font.Italic := True;
  Canvas.Font := Font;
  Canvas.TextAlign := TTextAlign.Right;
  Canvas.FillText('x', 0, 0);
  var Size := Canvas.MeasureText('four');
  WriteLn(Size.Width, ' ', Size.Ascent, ' ', Size.Descent);

  // The pixels go to the page once
  var Picture := TBitmapPicture.Create(TPixelImage.FromPixels(2, 1, [1, 2, 3, 4, 5, 6, 7, 8]));
  Canvas.DrawImage(Picture, 1, 1);
  Canvas.ImageSmoothingEnabled := False;
  Canvas.GlobalAlpha := 0.25;
  Canvas.DrawImage(Picture, TRectD.Create(1, 0, 1, 1), TRectD.Create(0, 0, 8, 8));

  var Image := Page.ToImage;
  WriteLn(Image.Width, 'x', Image.Height, ' ', Image.Colors[3, 1].A);

  Attempt(
    'a second time',
    procedure
    begin
      TBrowserCanvas.Open('page');
    end
  );
  Attempt(
    'an image too large',
    procedure
    begin
      Canvas.DrawImage(TBitmapPicture.Create(TPixelImage.Create(101, 1)), 0, 0);
    end
  );
  Canvas.Flush;
  Canvas.FillText('fail', 0, 0);
  Canvas.FillText('fail', 0, 0);
  Attempt('Flush', Canvas.Flush);
  Attempt('Flush again', Canvas.Flush);
  Canvas.FillText('fail', 0, 0);
  Attempt(
    'MeasureText',
    procedure
    begin
      Canvas.MeasureText('');
    end
  );
  Canvas.FillText('fail', 0, 0);
  Attempt(
    'ToImage',
    procedure
    begin
      Page.ToImage;
    end
  );

  // Left without their Restore: the page gets the canvas back as it was
  Canvas.Save;
  Canvas.Scale(3, 3);
  WriteLn(Page.PixelScale);
end;

begin
  Draw;
  WriteLn('released');
  for var Name in ['missing', 'webgl', 'broken'] do
    Attempt(
      Name,
      procedure
      begin
        TBrowserCanvas.Open(Name);
      end
    );
  // Open at the end of the program
  var Page := TBrowserCanvas.Open('page');
  Page.Save;
  WriteLn('stopping');
  Halt(0);
end.
