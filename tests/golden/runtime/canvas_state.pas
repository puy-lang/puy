program CanvasState;

// What Save keeps, what is not given to the backend, and how images are cut to their pixels
// (docs/spec/stdlib/Puy.Canvas/README.md 2 and 6).

uses
  Puy.Canvas, Puy.Canvas.Recording, Puy.Imaging, System.Math, System.SysUtils;

type
  // Leaves a Save open and the properties changed
  TUntidyPicture = class(TRefObject, IPicture)
    function GetWidth: Double;
    function GetHeight: Double;
    procedure Draw(const Canvas: TCanvas; const Dest: TRectD);
  end;

type
  // Restores more than it saved
  TGreedyPicture = class(TUntidyPicture, IPicture)
    procedure Draw(const Canvas: TCanvas; const Dest: TRectD);
  end;

procedure TGreedyPicture.Draw(const Canvas: TCanvas; const Dest: TRectD);
begin
  Canvas.Restore;
  Canvas.Restore;
  Canvas.LineWidth := 77;
end;

function TUntidyPicture.GetWidth: Double;
begin
  Result := 10;
end;

function TUntidyPicture.GetHeight: Double;
begin
  Result := 20;
end;

procedure TUntidyPicture.Draw(const Canvas: TCanvas; const Dest: TRectD);
begin
  Canvas.Save;
  Canvas.FillColor := $FF0000FF;
  Canvas.FillRect(Dest.X, Dest.Y, Dest.Width, Dest.Height);
end;

begin
  var Recording := TRecordingBackend.Create;
  var Canvas := TCanvas.Create(Recording);
  var Flush: TProc<string> := procedure(Name: string)
    begin
      WriteLn('-- ', Name);
      Write(Recording.ToText);
      Recording.Clear;
    end;

  // Everything comes back, also after more levels than the first room for them
  for var I := 1 to 6 do
  begin
    Canvas.Save;
    Canvas.LineWidth := I + 1;
  end;
  Canvas.FillColor := $FF0000FF;
  Canvas.StrokeColor := $00FF00FF;
  Canvas.LineDash := [1];
  Canvas.Font := TFont.Create('serif', 99);
  Canvas.TextAlign := TTextAlign.Right;
  Canvas.GlobalAlpha := 0.5;
  Canvas.ImageSmoothingEnabled := False;
  for var I := 1 to 5 do
    Canvas.Restore;
  WriteLn(Canvas.LineWidth:0:0);
  Canvas.Restore;
  WriteLn(Canvas.LineWidth:0:0, ' ', Length(Canvas.LineDash), ' ', Canvas.Font.Families, ' ',
      Canvas.Font.Size:0:0, ' ', Canvas.TextAlign = TTextAlign.Left, ' ', Canvas.GlobalAlpha:0:0,
      ' ', Canvas.ImageSmoothingEnabled, ' ', Canvas.FillPaint.Color.R, ' ',
      Canvas.StrokePaint.Color.G);
  Recording.Clear;
  Canvas.Restore;
  Flush('one Restore too many');

  // An odd number of dashes is gone through twice; dashes without a length are none
  Canvas.LineDash := [1, 2, 3];
  WriteLn(Length(Canvas.LineDash));
  Canvas.LineDash := [0, 0];
  WriteLn(Length(Canvas.LineDash));
  var Dash: TArray<Double> := [1, 2];
  Canvas.LineDash := Dash;
  Dash[0] := 9;
  WriteLn(Canvas.LineDash[0]:0:0);
  Canvas.LineDash := nil;

  // The colors of a gradient are its own
  var Colors: TArray<TRgbaColor> := [$010203FF];
  var Paint := TPaint.Linear(0, 0, 1, 1, [0], Colors);
  Colors[0] := $FFFFFFFF;
  WriteLn(Paint.Colors[0].R);

  // What is read is a copy
  Canvas.LineDash := [4, 2];
  var Read := Canvas.LineStyle;
  Read.Dash[0] := 9;
  Dash := Canvas.LineDash;
  Dash[0] := 9;
  Colors := Paint.Colors;
  Colors[0] := $FFFFFFFF;
  WriteLn(Canvas.LineDash[0]:0:0, ' ', Paint.Colors[0].R);
  Canvas.LineDash := nil;

  // The colors in the order of their offsets, those of the same offset as they were given
  Paint := TPaint.Linear(0, 0, 1, 1, [1, 0.5, 0, 0.5], [$01000000, $02000000, $03000000, $04000000]);
  for var I := 0 to 3 do
    Write(Paint.Offsets[I]:0:1, ':', Paint.Colors[I].R, ' ');
  WriteLn;

  Canvas.Translate(NaN, 0);
  Canvas.Scale(Infinity, 1);
  Canvas.Rotate(NaN);
  Canvas.FillText('x', 0, NaN);
  Canvas.LineWidth := 0;
  Canvas.Line(0, 0, 1, 1);
  // Gradients without colors or without a length
  Canvas.FillPaint := TPaint.Linear(0, 0, 1, 1, [], []);
  Canvas.FillRect(0, 0, 1, 1);
  Canvas.FillText('x', 0, 0);
  Canvas.LineWidth := 1;
  Canvas.StrokePaint := TPaint.Radial(1, 2, 3, 1, 2, 3, [0], [$FF0000FF]);
  Canvas.Line(0, 0, 1, 1);
  Flush('nothing');
  Canvas.FillColor := $000000FF;
  // Different circles around the same center
  Canvas.StrokePaint := TPaint.Radial(1, 2, 3, 1, 2, 4, [0], [$FF0000FF]);
  Canvas.StrokeRect(0, 0, 10, 0);
  Canvas.StrokeRect(0, 0, 0, 10);
  Flush('flat rectangles');
  // Lines without a length, which some backends would draw as dots
  Canvas.LineCap := TLineCap.Round;
  Canvas.Line(5, 5, 5, 5);
  Canvas.StrokeRect(5, 5, 0, 0);
  var Point := TPath2D.Create;
  Canvas.Stroke(Point);
  Point.MoveTo(5, 5);
  Canvas.Stroke(Point);
  Canvas.LineCap := TLineCap.Butt;
  Flush('points');

  var Image := TBitmapPicture.Create(TPixelImage.Create(8, 4));
  Canvas.DrawImage(Image, TRectD.Create(-4, 1, 8, 2), TRectD.Create(0, 0, 80, 20));
  Canvas.DrawImage(Image, TRectD.Create(6, 2, 4, 4), TRectD.Create(100, 100, 40, 40));
  // From right to left is the same as from left to right
  Canvas.DrawImage(Image, TRectD.Create(4, 4, -2, -2), TRectD.Create(10, 10, -10, -10));
  Flush('cut to the image');
  Canvas.DrawImage(Image, TRectD.Create(8, 0, 1, 1), TRectD.Create(0, 0, 1, 1));
  Canvas.DrawImage(Image, TRectD.Create(0, 0, 0, 1), TRectD.Create(0, 0, 1, 1));
  Canvas.DrawImage(Image, TRectD.Create(0, 0, 5, 0));
  Canvas.DrawImage(Image, TRectD.Create(0, NaN, 5, 5));
  Flush('nothing of the image');

  Canvas.LineWidth := 1;
  Canvas.DrawPicture(TUntidyPicture.Create, TRectD.Create(1, 2, 3, 4));
  Canvas.FillRect(0, 0, 1, 1);
  Canvas.DrawPicture(Image, TRectD.Create(1, 2, 3, 4));
  Flush('pictures');
  Canvas.Save;
  Canvas.LineWidth := 2;
  Canvas.DrawPicture(TGreedyPicture.Create, TRectD.Create(1, 2, 3, 4));
  WriteLn(Canvas.LineWidth:0:0);
  Canvas.Restore;
  WriteLn(Canvas.LineWidth:0:0);
  Flush('a picture that restores too much');
  var Picture: IPicture := Image;
  WriteLn(Picture.Width:0:0, 'x', Picture.Height:0:0);
end.
