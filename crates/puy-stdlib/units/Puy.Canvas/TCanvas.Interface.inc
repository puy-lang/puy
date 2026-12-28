type
  TCanvas = class;

  // What has a size of its own and can be drawn into any rectangle
  IPicture = interface
    function GetWidth: Double;
    function GetHeight: Double;
    // Draws all of the picture into Dest. TCanvas.DrawPicture calls this between Save and
    // Restore: call that instead
    procedure Draw(const Canvas: TCanvas; const Dest: TRectD);
    property Width: Double read GetWidth;
    property Height: Double read GetHeight;
  end;

  // Pixels to draw. What a backend made of them to draw them is kept with them for the next time
  TBitmapPicture = class(TRefObject, IPicture)
  private
    FImage: TPixelImage;
    FPreparedKind: string;
    FPrepared: TRefObject;
    function GetWidth: Double;
    function GetHeight: Double;
  public
    // Shares the pixels of the image, which must not change after this
    constructor Create(const Image: TPixelImage);
    procedure Draw(const Canvas: TCanvas; const Dest: TRectD);
    // For a backend: the form given to Prepare by the last backend, or nil when that was not of
    // this kind
    function Prepared(const Kind: string): TRefObject;
    // Form must not refer to this picture or to a backend that keeps it: neither would be freed
    procedure Prepare(const Kind: string; const Form: TRefObject);
    property Image: TPixelImage read FImage;
    property Width: Double read GetWidth;
    property Height: Double read GetHeight;
  end;

  // A place to draw on. A command comes with all it needs but the transform and the clip, which
  // the backend keeps and which Save and Restore are about
  TCanvasBackend = class abstract(TRefObject)
  public
    procedure Save; virtual; abstract;
    procedure Restore; virtual; abstract;
    // Applied before the transform so far: to the coordinates of the commands that follow
    procedure Transform(const Matrix: TMatrix2D); virtual; abstract;
    // Leaves only what is inside both the path and the clip so far
    procedure Clip(const Path: TPath2D; Rule: TFillRule); virtual; abstract;
    procedure Fill(
      const Path: TPath2D;
      Rule: TFillRule;
      const Paint: TPaint;
      const Alpha: Double
    ); virtual; abstract;
    procedure Stroke(
      const Path: TPath2D;
      const Style: TLineStyle;
      const Paint: TPaint;
      const Alpha: Double
    ); virtual; abstract;
    // One line, with its baseline at Y
    procedure FillText(
      const Text: string;
      const X, Y: Double;
      Align: TTextAlign;
      const Font: TFont;
      const Paint: TPaint;
      const Alpha: Double
    ); virtual; abstract;
    // Source is in the pixels of the picture and inside it
    procedure DrawBitmap(
      const Bitmap: TBitmapPicture;
      const Source, Dest: TRectD;
      Smooth: Boolean;
      const Alpha: Double
    ); virtual; abstract;
    // The only command with an answer
    function MeasureText(const Text: string; const Font: TFont): TTextMetrics; virtual; abstract;
    // A backend that keeps commands back draws them now. Does nothing unless overridden
    procedure Flush; virtual;
    // How many pixels 1 of the coordinates is before any transform. 1 unless overridden
    function PixelScale: Double; virtual;
  end;

  // What a program draws with. It keeps the paints, the font and the like, and hands them to the
  // backend with each command
  TCanvas = class(TRefObject)
  private
    type
      TState = record
        Fill, Stroke: TPaint;
        Line: TLineStyle;
        Font: TFont;
        Align: TTextAlign;
        Alpha: Double;
        Smooth: Boolean;
      end;
  private
    FBackend: TCanvasBackend;
    FFill, FStroke: TPaint;
    FLine: TLineStyle;
    FFont: TFont;
    FAlign: TTextAlign;
    FAlpha: Double;
    FSmooth: Boolean;
    FSaved: TArray<TState>;
    FSavedCount: Integer;
    // How many of them Restore leaves: those from before the picture being drawn
    FSavedFloor: Integer;
    procedure SetFillColor(const Value: TRgbaColor);
    procedure SetStrokeColor(const Value: TRgbaColor);
    function GetLineStyle: TLineStyle;
    procedure SetLineStyle(const Value: TLineStyle);
    function GetLineWidth: Double;
    procedure SetLineWidth(const Value: Double);
    function GetLineCap: TLineCap;
    procedure SetLineCap(Value: TLineCap);
    function GetLineJoin: TLineJoin;
    procedure SetLineJoin(Value: TLineJoin);
    function GetMiterLimit: Double;
    procedure SetMiterLimit(const Value: Double);
    function GetLineDash: TArray<Double>;
    procedure SetLineDash(const Value: TArray<Double>);
    function GetLineDashOffset: Double;
    procedure SetLineDashOffset(const Value: Double);
    procedure SetFont(const Value: TFont);
    procedure SetGlobalAlpha(const Value: Double);
    function GetPixelScale: Double;
  public
    constructor Create(const Backend: TCanvasBackend);

    // ---- The properties, the transform and the clip ----
    procedure Save;
    // One without a Save does nothing
    procedure Restore;

    procedure Translate(const X, Y: Double);
    procedure Scale(const X, Y: Double);
    // In radians, clockwise
    procedure Rotate(const Angle: Double);
    procedure Transform(const Matrix: TMatrix2D);

    procedure Clip(const Path: TPath2D; Rule: TFillRule = TFillRule.NonZero);
    procedure ClipRect(const X, Y, Width, Height: Double);

    // ---- Drawing ----
    procedure Fill(const Path: TPath2D; Rule: TFillRule = TFillRule.NonZero);
    procedure Stroke(const Path: TPath2D);
    procedure FillRect(const X, Y, Width, Height: Double);
    procedure StrokeRect(const X, Y, Width, Height: Double);
    procedure Line(const X0, Y0, X1, Y1: Double);
    // In one line, with its baseline at Y
    procedure FillText(const Text: string; const X, Y: Double);
    function MeasureText(const Text: string): TTextMetrics;
    procedure DrawImage(const Image: TBitmapPicture; const X, Y: Double); overload;
    procedure DrawImage(const Image: TBitmapPicture; const Dest: TRectD); overload;
    // Only the part Source of the image, in its pixels
    procedure DrawImage(const Image: TBitmapPicture; const Source, Dest: TRectD); overload;
    // What the picture changes is as before after this
    procedure DrawPicture(const Picture: IPicture; const Dest: TRectD);
    procedure Flush;

    // ---- What Save keeps and Restore brings back ----
    property FillColor: TRgbaColor write SetFillColor;
    property FillPaint: TPaint read FFill write FFill;
    property StrokeColor: TRgbaColor write SetStrokeColor;
    property StrokePaint: TPaint read FStroke write FStroke;
    // All of the lines at once; the six below are its parts
    property LineStyle: TLineStyle read GetLineStyle write SetLineStyle;
    property LineWidth: Double read GetLineWidth write SetLineWidth;
    property LineCap: TLineCap read GetLineCap write SetLineCap;
    property LineJoin: TLineJoin read GetLineJoin write SetLineJoin;
    property MiterLimit: Double read GetMiterLimit write SetMiterLimit;
    property LineDash: TArray<Double> read GetLineDash write SetLineDash;
    property LineDashOffset: Double read GetLineDashOffset write SetLineDashOffset;
    property Font: TFont read FFont write SetFont;
    property TextAlign: TTextAlign read FAlign write FAlign;
    property GlobalAlpha: Double read FAlpha write SetGlobalAlpha;
    property ImageSmoothingEnabled: Boolean read FSmooth write FSmooth;

    property PixelScale: Double read GetPixelScale;
    // For a picture that gives the backend its commands itself
    property Backend: TCanvasBackend read FBackend;
  end;
