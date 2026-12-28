program CanvasReplay;

// The same drawing code on a recording and on a backend of the program, a recording drawn again
// on another backend and as a picture, and who answers MeasureText
// (docs/spec/stdlib/Puy.Canvas.Recording/README.md 3 and 4, Puy.Canvas/README.md 8).

uses
  Puy.Canvas, Puy.Canvas.Recording, Puy.Imaging, System.Math, System.SysUtils;

type
  // A backend of a program: it writes the names of the commands and measures its own way
  TNamesBackend = class(TCanvasBackend)
    procedure Save; override;
    procedure Restore; override;
    procedure Transform(const Matrix: TMatrix2D); override;
    procedure Clip(const Path: TPath2D; Rule: TFillRule); override;
    procedure Fill(
      const Path: TPath2D;
      Rule: TFillRule;
      const Paint: TPaint;
      const Alpha: Double
    ); override;
    procedure Stroke(
      const Path: TPath2D;
      const Style: TLineStyle;
      const Paint: TPaint;
      const Alpha: Double
    ); override;
    procedure FillText(
      const Text: string;
      const X, Y: Double;
      Align: TTextAlign;
      const Font: TFont;
      const Paint: TPaint;
      const Alpha: Double
    ); override;
    procedure DrawBitmap(
      const Bitmap: TBitmapPicture;
      const Source, Dest: TRectD;
      Smooth: Boolean;
      const Alpha: Double
    ); override;
    function MeasureText(const Text: string; const Font: TFont): TTextMetrics; override;
    function PixelScale: Double; override;
  end;

  // Cannot draw text
  TTextlessBackend = class(TRecordingBackend)
    procedure FillText(
      const Text: string;
      const X, Y: Double;
      Align: TTextAlign;
      const Font: TFont;
      const Paint: TPaint;
      const Alpha: Double
    ); override;
  end;

  TForm = class(TRefObject)
    Uses_: Integer;
  end;

procedure TTextlessBackend.FillText(
  const Text: string;
  const X, Y: Double;
  Align: TTextAlign;
  const Font: TFont;
  const Paint: TPaint;
  const Alpha: Double
);
begin
  raise ENotSupportedException.Create('no text');
end;

procedure TNamesBackend.Save;
begin
  WriteLn('Save');
end;

procedure TNamesBackend.Restore;
begin
  WriteLn('Restore');
end;

procedure TNamesBackend.Transform(const Matrix: TMatrix2D);
begin
  WriteLn('Transform');
end;

procedure TNamesBackend.Clip(const Path: TPath2D; Rule: TFillRule);
begin
  WriteLn('Clip ', Length(Path.Ops));
end;

procedure TNamesBackend.Fill(
  const Path: TPath2D;
  Rule: TFillRule;
  const Paint: TPaint;
  const Alpha: Double
);
begin
  WriteLn('Fill ', Length(Path.Points), ' ', Alpha:0:2);
end;

procedure TNamesBackend.Stroke(
  const Path: TPath2D;
  const Style: TLineStyle;
  const Paint: TPaint;
  const Alpha: Double
);
begin
  WriteLn('Stroke ', Style.Width:0:1, ' ', Alpha:0:2);
end;

procedure TNamesBackend.FillText(
  const Text: string;
  const X, Y: Double;
  Align: TTextAlign;
  const Font: TFont;
  const Paint: TPaint;
  const Alpha: Double
);
begin
  WriteLn('FillText ', Text, ' ', X:0:1, ' ', Alpha:0:2);
end;

procedure TNamesBackend.DrawBitmap(
  const Bitmap: TBitmapPicture;
  const Source, Dest: TRectD;
  Smooth: Boolean;
  const Alpha: Double
);
begin
  // The form made for the first time is there for the second
  var Form := Bitmap.Prepared('names') as TForm;
  if Form = nil then
  begin
    Form := TForm.Create;
    Bitmap.Prepare('names', Form);
  end;
  Inc(Form.Uses_);
  WriteLn('DrawBitmap ', Form.Uses_, ' ', Bitmap.Prepared('other') = nil, ' ', Alpha:0:2);
end;

function TNamesBackend.MeasureText(const Text: string; const Font: TFont): TTextMetrics;
begin
  Result := Default(TTextMetrics);
  Result.Width := Length(Text) * 100;
end;

function TNamesBackend.PixelScale: Double;
begin
  Result := 2;
end;

procedure DrawSign(const Canvas: TCanvas; const Logo: IPicture);
begin
  Canvas.Save;
  Canvas.ClipRect(0, 0, 100, 40);
  Canvas.FillColor := $FFFFFFFF;
  Canvas.FillRect(0, 0, 100, 40);
  Canvas.GlobalAlpha := 0.5;
  Canvas.FillColor := $222222FF;
  Canvas.FillText('Puy', (100 - Canvas.MeasureText('Puy').Width) / 2, 25);
  Canvas.Line(0, 30, 100, 30);
  Canvas.DrawPicture(Logo, TRectD.Create(80, 0, 20, 20));
  Canvas.Restore;
end;

begin
  var Logo: IPicture := TBitmapPicture.Create(TPixelImage.Create(2, 2));
  WriteLn('-- the backend of the program');
  DrawSign(TCanvas.Create(TNamesBackend.Create), Logo);

  WriteLn('-- a recording');
  var Recording := TRecordingBackend.Create;
  DrawSign(TCanvas.Create(Recording), Logo);
  Write(Recording.ToText);

  WriteLn('-- the recording drawn again');
  Recording.Replay(TNamesBackend.Create);
  var Second := TRecordingBackend.Create;
  Recording.Replay(Second);
  WriteLn(Second.ToText = Recording.ToText);
  var Before := Recording.Count;
  Recording.Replay(Recording);
  WriteLn(Recording.Count = 2 * Before);

  WriteLn('-- the measures of another backend');
  var Measured := TCanvas.Create(TRecordingBackend.Create(TNamesBackend.Create));
  WriteLn(Measured.MeasureText('Puy').Width:0:1, ' ', Measured.PixelScale:0:1);
  var Alone := TCanvas.Create(TRecordingBackend.Create);
  Alone.Font := TFont.Create('any', 20);
  var M := Alone.MeasureText('aé月😀');
  WriteLn(M.Width:0:1, ' ', M.Ascent:0:1, ' ', M.Descent:0:1, ' ', Alone.PixelScale:0:1);

  WriteLn('-- a path changed after it was drawn');
  var Path := TPath2D.Create;
  Path.LineTo(0, 0);
  Path.LineTo(1, 1);
  Second.Clear;
  Second.Clip(Path, TFillRule.NonZero);
  Path.LineTo(2, 2);
  Write(Second.ToText);

  WriteLn('-- Save and Restore made to match');
  Second.Clear;
  Second.Restore;
  Second.Save;
  Second.Save;
  Second.Restore;
  Second.Transform(TMatrix2D.Create(1, 0, 0, 1, 5, 5));
  var Third := TRecordingBackend.Create;
  Second.Replay(Third);
  Write(Third.ToText);

  WriteLn('-- a recording as a picture');
  Second.Clear;
  var Small := TCanvas.Create(Second);
  Small.GlobalAlpha := 0.5;
  Small.FillRect(0, 0, 10, 10);
  Third.Clear;
  var Canvas := TCanvas.Create(Third);
  Canvas.GlobalAlpha := 0.5;
  var Picture: IPicture := TRecordedPicture.Create(Second, 10, 20);
  WriteLn(Picture.Width:0:0, 'x', Picture.Height:0:0);
  Canvas.DrawPicture(Picture, TRectD.Create(100, 200, 20, 20));
  Write(Third.ToText);
  WriteLn('-- as from the opposite corner, not mirrored');
  Third.Clear;
  Canvas.DrawPicture(Picture, TRectD.Create(100, 200, -20, -20));
  Write(Third.ToText);
  Third.Clear;
  Canvas.DrawPicture(Picture, TRectD.Create(100, NaN, 20, 20));
  Canvas.DrawPicture(Picture, TRectD.Create(100, 200, Infinity, 20));
  WriteLn(Third.Count);

  WriteLn('-- an exception inside a Save of the recording');
  Second.Clear;
  Small := TCanvas.Create(Second);
  Small.Save;
  Small.FillText('x', 0, 0);
  Small.Restore;
  var Textless := TTextlessBackend.Create;
  try
    TCanvas.Create(Textless).DrawPicture(Picture, TRectD.Create(0, 0, 10, 20));
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;
  Write(Textless.ToText);
end.
