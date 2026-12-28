unit Puy.Canvas.Recording;

// A backend of Puy.Canvas that keeps the commands: a test compares them as text, and they can be
// drawn again on another backend (docs/spec/stdlib/Puy.Canvas.Recording/README.md).

interface

uses
  Puy.Canvas;

type
  TRecordingBackend = class(TCanvasBackend)
  private
    type
      TCommandKind = (Save, Restore, Transform, Clip, Fill, Stroke, Text, Bitmap);
      TCommand = record
        Kind: TCommandKind;
        Matrix: TMatrix2D;
        Path: TPath2D;
        Rule: TFillRule;
        Line: TLineStyle;
        Paint: TPaint;
        Alpha: Double;
        Text: string;
        X, Y: Double;
        Align: TTextAlign;
        Font: TFont;
        Bitmap: TBitmapPicture;
        Source, Dest: TRectD;
        Smooth: Boolean;
        function ToText: string;
      end;
  private
    FMeasurer: TCanvasBackend;
    FCommands: TArray<TCommand>;
    FCount: Integer;
    procedure Add(const Command: TCommand);
  public
    // Measurer answers MeasureText and PixelScale. Without it a character of ASCII is half as
    // wide as the font is high and any other is as wide, on every machine
    constructor Create(const Measurer: TCanvasBackend = nil);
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
    procedure Clear;
    // Gives the commands to another backend, with their opacity times Alpha. A Save without its
    // Restore gets one at the end, also after an exception, and a Restore without its Save is left out
    procedure Replay(const Target: TCanvasBackend; const Alpha: Double = 1);
    // One command in each line
    function ToText: string;
    property Count: Integer read FCount;
  end;

  // A recording as a picture: what was drawn from (0, 0) to (Width, Height)
  TRecordedPicture = class(TRefObject, IPicture)
  private
    FRecording: TRecordingBackend;
    FWidth, FHeight: Double;
    function GetWidth: Double;
    function GetHeight: Double;
  public
    constructor Create(const Recording: TRecordingBackend; const Width, Height: Double);
    procedure Draw(const Canvas: TCanvas; const Dest: TRectD);
    property Width: Double read GetWidth;
    property Height: Double read GetHeight;
  end;

implementation

uses
  Puy.Imaging,
  System.Math,
  System.SysUtils;

// N rounded to so many decimals, without zeros at the end
function Number(const N: Double; const Scale: Double): string;
begin
  // Also NaN, the infinities, and what has no decimals to round
  if not (Abs(N) < 1E12) then
    Exit(FloatToStr(N));
  Result := FloatToStr(Round(N * Scale) / Scale);
end;

// A coordinate or a length
function Coord(const N: Double): string;
begin
  Result := Number(N, 100);
end;

// A factor, whose small differences count for more
function Ratio(const N: Double): string;
begin
  Result := Number(N, 10000);
end;

function Coords(const Values: TArray<Double>): string;
begin
  Result := '';
  for var N in Values do
    Result := Result + ' ' + Coord(N);
end;

function Quoted(const S: string): string;
begin
  Result := '"';
  for var C in S do
    if (C = '"') or (C = '\') then
      Result := Result + '\' + C
    else if C < ' ' then
      Result := Result + '\u' + IntToHex(Ord(C), 4)
    else
      Result := Result + C;
  Result := Result + '"';
end;

function ColorText(const C: TRgbaColor): string;
begin
  Result := '$' + IntToHex(C.R, 2) + IntToHex(C.G, 2) + IntToHex(C.B, 2) + IntToHex(C.A, 2);
end;

function RectText(const R: TRectD): string;
begin
  Result := Coords([R.X, R.Y, R.Width, R.Height]);
end;

function PathText(const Path: TPath2D): string;
const
  Letters: array[TPathOp] of string = ('M', 'L', 'Q', 'C', 'Z');
  Numbers: array[TPathOp] of Integer = (2, 2, 4, 6, 0);
begin
  if Path.IsEmpty then
    Exit(' empty');
  var Text := TStringBuilder.Create;
  try
    Text.Append(' ');
    var Points := Path.Points;
    var At := 0;
    for var Code in Path.Ops do
    begin
      var Op := TPathOp(Code);
      Text.Append(Letters[Op]);
      for var I := 1 to Numbers[Op] do
      begin
        if I > 1 then
          Text.Append(',');
        Text.Append(Coord(Points[At]));
        Inc(At);
      end;
    end;
    Result := Text.ToString;
  finally
    Text.Free;
  end;
end;

function AlphaText(const Alpha: Double): string;
begin
  Result := '';
  if Alpha <> 1 then
    Result := ' alpha ' + Ratio(Alpha);
end;

function PaintText(const Paint: TPaint): string;
begin
  Result := '';
  case Paint.Kind of
    TPaintKind.Solid: Exit(' ' + ColorText(Paint.Color));
    TPaintKind.Linear: Result := ' linear';
    TPaintKind.Radial: Result := ' radial';
  end;
  Result := Result + '(' + Coords(Paint.Points).Substring(1);
  for var I := 0 to High(Paint.Colors) do
    Result := Result + ', ' + Ratio(Paint.Offsets[I]) + ' ' + ColorText(Paint.Colors[I]);
  Result := Result + ')';
end;

{ TRecordingBackend.TCommand }

function TRecordingBackend.TCommand.ToText: string;
const
  // Nothing for what is the default
  Rules: array[TFillRule] of string = ('', ' evenodd');
  Caps: array[TLineCap] of string = ('', ' round-cap', ' square-cap');
  Joins: array[TLineJoin] of string = ('', ' round-join', ' bevel-join');
  Aligns: array[TTextAlign] of string = ('', ' center', ' right');
begin
  Result := '';
  case Kind of
    TCommandKind.Save: Result := 'save';
    TCommandKind.Restore: Result := 'restore';
    TCommandKind.Transform:
    begin
      Result := 'transform';
      for var N in [Matrix.A, Matrix.B, Matrix.C, Matrix.D] do
        Result := Result + ' ' + Ratio(N);
      Result := Result + Coords([Matrix.E, Matrix.F]);
    end;
    TCommandKind.Clip: Result := 'clip' + PathText(Path) + Rules[Rule];
    TCommandKind.Fill:
      Result := 'fill' + PathText(Path) + Rules[Rule] + PaintText(Paint) + AlphaText(Alpha);
    TCommandKind.Stroke:
    begin
      Result := 'stroke' + PathText(Path) + ' width ' + Coord(Line.Width) + Caps[Line.Cap] +
          Joins[Line.Join];
      if Line.MiterLimit <> 10 then
        Result := Result + ' miter ' + Coord(Line.MiterLimit);
      if Length(Line.Dash) > 0 then
        Result := Result + ' dash' + Coords(Line.Dash);
      if Line.DashOffset <> 0 then
        Result := Result + ' offset ' + Coord(Line.DashOffset);
      Result := Result + PaintText(Paint) + AlphaText(Alpha);
    end;
    TCommandKind.Text:
    begin
      Result := 'text ' + Quoted(Text) + Coords([X, Y]) + Aligns[Align] + ' font ' +
          Quoted(Font.Families) + ' ' + Coord(Font.Size);
      if Font.Weight <> 400 then
        Result := Result + ' weight ' + Font.Weight.ToString;
      if Font.Italic then
        Result := Result + ' italic';
      Result := Result + PaintText(Paint) + AlphaText(Alpha);
    end;
    TCommandKind.Bitmap:
    begin
      Result := 'bitmap ' + Bitmap.Image.Width.ToString + 'x' + Bitmap.Image.Height.ToString;
      if (Source.X <> 0) or (Source.Y <> 0) or (Source.Width <> Bitmap.Width) or
          (Source.Height <> Bitmap.Height) then
        Result := Result + ' from' + RectText(Source);
      Result := Result + ' to' + RectText(Dest);
      if not Smooth then
        Result := Result + ' unsmoothed';
      Result := Result + AlphaText(Alpha);
    end;
  end;
end;

{ TRecordingBackend }

constructor TRecordingBackend.Create(const Measurer: TCanvasBackend);
begin
  inherited Create;
  FMeasurer := Measurer;
end;

procedure TRecordingBackend.Add(const Command: TCommand);
begin
  if FCount = Length(FCommands) then
    SetLength(FCommands, 16 + 2 * FCount);
  FCommands[FCount] := Command;
  Inc(FCount);
end;

procedure TRecordingBackend.Save;
begin
  var C := Default(TCommand);
  C.Kind := TCommandKind.Save;
  Add(C);
end;

procedure TRecordingBackend.Restore;
begin
  var C := Default(TCommand);
  C.Kind := TCommandKind.Restore;
  Add(C);
end;

procedure TRecordingBackend.Transform(const Matrix: TMatrix2D);
begin
  var C := Default(TCommand);
  C.Kind := TCommandKind.Transform;
  C.Matrix := Matrix;
  Add(C);
end;

// The paths are cloned: the program may add to its own after this

procedure TRecordingBackend.Clip(const Path: TPath2D; Rule: TFillRule);
begin
  var C := Default(TCommand);
  C.Kind := TCommandKind.Clip;
  C.Path := Path.Clone;
  C.Rule := Rule;
  Add(C);
end;

procedure TRecordingBackend.Fill(
  const Path: TPath2D;
  Rule: TFillRule;
  const Paint: TPaint;
  const Alpha: Double
);
begin
  var C := Default(TCommand);
  C.Kind := TCommandKind.Fill;
  C.Path := Path.Clone;
  C.Rule := Rule;
  C.Paint := Paint;
  C.Alpha := Alpha;
  Add(C);
end;

procedure TRecordingBackend.Stroke(
  const Path: TPath2D;
  const Style: TLineStyle;
  const Paint: TPaint;
  const Alpha: Double
);
begin
  var C := Default(TCommand);
  C.Kind := TCommandKind.Stroke;
  C.Path := Path.Clone;
  C.Line := Style;
  C.Paint := Paint;
  C.Alpha := Alpha;
  Add(C);
end;

procedure TRecordingBackend.FillText(
  const Text: string;
  const X, Y: Double;
  Align: TTextAlign;
  const Font: TFont;
  const Paint: TPaint;
  const Alpha: Double
);
begin
  var C := Default(TCommand);
  C.Kind := TCommandKind.Text;
  C.Text := Text;
  C.X := X;
  C.Y := Y;
  C.Align := Align;
  C.Font := Font;
  C.Paint := Paint;
  C.Alpha := Alpha;
  Add(C);
end;

procedure TRecordingBackend.DrawBitmap(
  const Bitmap: TBitmapPicture;
  const Source, Dest: TRectD;
  Smooth: Boolean;
  const Alpha: Double
);
begin
  var C := Default(TCommand);
  C.Kind := TCommandKind.Bitmap;
  C.Bitmap := Bitmap;
  C.Source := Source;
  C.Dest := Dest;
  C.Smooth := Smooth;
  C.Alpha := Alpha;
  Add(C);
end;

function TRecordingBackend.MeasureText(const Text: string; const Font: TFont): TTextMetrics;
begin
  if FMeasurer <> nil then
    Exit(FMeasurer.MeasureText(Text, Font));
  var Halves := 0;
  // A surrogate pair is one character
  for var C in Text do
    if C < #128 then
      Inc(Halves)
    else if (C < #$DC00) or (C > #$DFFF) then
      Inc(Halves, 2);
  Result := Default(TTextMetrics);
  Result.Width := Halves * Font.Size / 2;
  Result.Ascent := Font.Size * 0.8;
  Result.Descent := Font.Size * 0.2;
end;

function TRecordingBackend.PixelScale: Double;
begin
  if FMeasurer <> nil then
    Result := FMeasurer.PixelScale
  else
    Result := inherited PixelScale;
end;

procedure TRecordingBackend.Clear;
begin
  FCommands := nil;
  FCount := 0;
end;

procedure TRecordingBackend.Replay(const Target: TCanvasBackend; const Alpha: Double);
begin
  if not ((Alpha >= 0) and (Alpha <= 1)) then
    raise EArgumentException.Create('TRecordingBackend.Replay: the opacity is not from 0 to 1');
  var Depth := 0;
  try
    // As many as there are now: Target may be this recording
    for var I := 0 to FCount - 1 do
    begin
      var C := FCommands[I];
      case C.Kind of
        TCommandKind.Save:
        begin
          Inc(Depth);
          Target.Save;
        end;
        TCommandKind.Restore:
          if Depth > 0 then
          begin
            Dec(Depth);
            Target.Restore;
          end;
        TCommandKind.Transform: Target.Transform(C.Matrix);
        TCommandKind.Clip: Target.Clip(C.Path, C.Rule);
        TCommandKind.Fill: Target.Fill(C.Path, C.Rule, C.Paint, C.Alpha * Alpha);
        TCommandKind.Stroke: Target.Stroke(C.Path, C.Line, C.Paint, C.Alpha * Alpha);
        TCommandKind.Text:
          Target.FillText(C.Text, C.X, C.Y, C.Align, C.Font, C.Paint, C.Alpha * Alpha);
        TCommandKind.Bitmap:
          Target.DrawBitmap(C.Bitmap, C.Source, C.Dest, C.Smooth, C.Alpha * Alpha);
      end;
    end;
  finally
    for var I := 1 to Depth do
      Target.Restore;
  end;
end;

function TRecordingBackend.ToText: string;
begin
  var Text := TStringBuilder.Create;
  try
    for var I := 0 to FCount - 1 do
      Text.Append(FCommands[I].ToText).Append(#10);
    Result := Text.ToString;
  finally
    Text.Free;
  end;
end;

{ TRecordedPicture }

constructor TRecordedPicture.Create(
  const Recording: TRecordingBackend;
  const Width, Height: Double
);
begin
  inherited Create;
  if not ((Width > 0) and (Height > 0)) or IsInfinite(Width) or IsInfinite(Height) then
    raise EArgumentException.Create('TRecordedPicture.Create: the size is not positive and finite');
  FRecording := Recording;
  FWidth := Width;
  FHeight := Height;
end;

function TRecordedPicture.GetWidth: Double;
begin
  Result := FWidth;
end;

function TRecordedPicture.GetHeight: Double;
begin
  Result := FHeight;
end;

procedure TRecordedPicture.Draw(const Canvas: TCanvas; const Dest: TRectD);
begin
  Canvas.Translate(Dest.X, Dest.Y);
  Canvas.Scale(Dest.Width / FWidth, Dest.Height / FHeight);
  Canvas.ClipRect(0, 0, FWidth, FHeight);
  FRecording.Replay(Canvas.Backend, Canvas.GlobalAlpha);
end;

end.
