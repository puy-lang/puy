unit Puy.Canvas.Browser;

// A backend of Puy.Canvas that draws on a canvas of the page
// (docs/spec/stdlib/Puy.Canvas.Browser/README.md).

interface

uses
  Puy.Canvas,
  // The Rust part of the unit (crates/puy-stdlib-ext; docs/design/stdlib.md 3.1)
  Puy.Canvas.Browser.Native,
  Puy.Imaging;

type
  // A canvas the page gave by name. While this lives, the canvas cannot be opened again; then the
  // page gets the state of the canvas back, with what was drawn on it
  TBrowserCanvas = class(TCanvasBackend)
  private
    FNative: TNativeCanvas;
    // Open and WaitFor make one
    constructor Create(const Native: TNativeCanvas);
    procedure SetPaint(const Paint: TPaint; const Alpha: Double);
    function GetWidth: Double;
    function GetHeight: Double;
  public
    // EArgumentException when the page gave no canvas under Name
    class function Open(const Name: string): TBrowserCanvas; static;
    // The same, but waits until the page gives it. The other tasks go on
    class function WaitFor(const Name: string): TBrowserCanvas; static;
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
    // The browser draws without this. Raises what made a command before this fail
    procedure Flush; override;
    // As the page set the transform of the canvas
    function PixelScale: Double; override;
    // The pixels of the whole canvas, also those the page drew. Raises as Flush does
    function ToImage: TPixelImage;
    // In coordinates before any transform: the pixels divided by PixelScale
    property Width: Double read GetWidth;
    property Height: Double read GetHeight;
  end;

implementation

uses
  System.SysUtils;

const
  // The form of a picture that is a canvas of the browser (TBitmapPicture.Prepared)
  PreparedKind = 'Puy.Canvas.Browser';

procedure CheckHost(const Method: string);
begin
  if not HasCanvases then
    raise ENotSupportedException.Create(
      'TBrowserCanvas.' + Method + ': the host has no canvases of a page'
    );
end;

constructor TBrowserCanvas.Create(const Native: TNativeCanvas);
begin
  inherited Create;
  FNative := Native;
end;

class function TBrowserCanvas.Open(const Name: string): TBrowserCanvas;
begin
  CheckHost('Open');
  var Native := OpenCanvas(Name);
  if Native = nil then
    raise EArgumentException.Create(
      'TBrowserCanvas.Open: the page gave no canvas under the name "' + Name + '"'
    );
  Result := TBrowserCanvas.Create(Native);
end;

class function TBrowserCanvas.WaitFor(const Name: string): TBrowserCanvas;
begin
  CheckHost('WaitFor');
  var Native := OpenCanvas(Name);
  // Again when the page took it back before this task ran
  while Native = nil do
  begin
    WaitForCanvas(Name);
    Native := OpenCanvas(Name);
  end;
  Result := TBrowserCanvas.Create(Native);
end;

procedure TBrowserCanvas.Save;
begin
  FNative.Save;
end;

procedure TBrowserCanvas.Restore;
begin
  FNative.Restore;
end;

procedure TBrowserCanvas.Transform(const Matrix: TMatrix2D);
begin
  FNative.Transform(Matrix.A, Matrix.B, Matrix.C, Matrix.D, Matrix.E, Matrix.F);
end;

procedure TBrowserCanvas.Clip(const Path: TPath2D; Rule: TFillRule);
begin
  FNative.Clip(Path.Ops, Path.Points, Rule = TFillRule.EvenOdd);
end;

// $RRGGBBAA
function ColorNumber(const C: TRgbaColor): Cardinal;
begin
  Result := (Cardinal(C.R) shl 24) or (Cardinal(C.G) shl 16) or (Cardinal(C.B) shl 8) or C.A;
end;

procedure TBrowserCanvas.SetPaint(const Paint: TPaint; const Alpha: Double);
begin
  if Paint.Kind = TPaintKind.Solid then
  begin
    FNative.SetColor(ColorNumber(Paint.Color), Alpha);
    Exit;
  end;
  var Colors := Paint.Colors;
  var Numbers: TArray<Cardinal>;
  SetLength(Numbers, Length(Colors));
  for var I := 0 to High(Colors) do
    Numbers[I] := ColorNumber(Colors[I]);
  FNative.SetGradient(Paint.Points, Paint.Offsets, Numbers, Alpha);
end;

procedure TBrowserCanvas.Fill(
  const Path: TPath2D;
  Rule: TFillRule;
  const Paint: TPaint;
  const Alpha: Double
);
begin
  SetPaint(Paint, Alpha);
  FNative.Fill(Path.Ops, Path.Points, Rule = TFillRule.EvenOdd);
end;

procedure TBrowserCanvas.Stroke(
  const Path: TPath2D;
  const Style: TLineStyle;
  const Paint: TPaint;
  const Alpha: Double
);
begin
  SetPaint(Paint, Alpha);
  FNative.Stroke(
    Path.Ops,
    Path.Points,
    Style.Width,
    Ord(Style.Cap),
    Ord(Style.Join),
    Style.MiterLimit,
    Style.Dash,
    Style.DashOffset
  );
end;

procedure TBrowserCanvas.FillText(
  const Text: string;
  const X, Y: Double;
  Align: TTextAlign;
  const Font: TFont;
  const Paint: TPaint;
  const Alpha: Double
);
begin
  SetPaint(Paint, Alpha);
  FNative.FillText(
    Text,
    X,
    Y,
    Ord(Align),
    Font.Families,
    Font.Size,
    Font.Weight,
    Font.Italic
  );
end;

procedure TBrowserCanvas.DrawBitmap(
  const Bitmap: TBitmapPicture;
  const Source, Dest: TRectD;
  Smooth: Boolean;
  const Alpha: Double
);
begin
  var Form := Bitmap.Prepared(PreparedKind);
  if Form = nil then
  begin
    var Image := Bitmap.Image;
    Form := TNativeCanvasImage.Create(Image.Width, Image.Height, Image.Pixels);
    Bitmap.Prepare(PreparedKind, Form);
  end;
  FNative.DrawImage(
    TNativeCanvasImage(Form),
    [
      Source.X,
      Source.Y,
      Source.Width,
      Source.Height,
      Dest.X,
      Dest.Y,
      Dest.Width,
      Dest.Height
    ],
    Smooth,
    Alpha
  );
end;

function TBrowserCanvas.MeasureText(const Text: string; const Font: TFont): TTextMetrics;
begin
  var Size := FNative.MeasureText(Text, Font.Families, Font.Size, Font.Weight, Font.Italic);
  Result := Default(TTextMetrics);
  Result.Width := Size.Width;
  Result.Ascent := Size.Ascent;
  Result.Descent := Size.Descent;
end;

procedure TBrowserCanvas.Flush;
begin
  FNative.Check;
end;

function TBrowserCanvas.PixelScale: Double;
begin
  Result := FNative.Size.Scale;
end;

function TBrowserCanvas.GetWidth: Double;
begin
  var Size := FNative.Size;
  Result := Size.Width / Size.Scale;
end;

function TBrowserCanvas.GetHeight: Double;
begin
  var Size := FNative.Size;
  Result := Size.Height / Size.Scale;
end;

function TBrowserCanvas.ToImage: TPixelImage;
begin
  var Size := FNative.Size;
  var Pixels := FNative.Read(Size.Width, Size.Height);
  if Pixels = nil then
    Exit(Default(TPixelImage));
  Result := TPixelImage.FromPixels(Size.Width, Size.Height, Pixels);
end;

end.
