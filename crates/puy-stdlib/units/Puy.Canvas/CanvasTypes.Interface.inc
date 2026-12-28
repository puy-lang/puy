type
  TFillRule = (NonZero, EvenOdd);
  TLineCap = (Butt, Round, Square);
  TLineJoin = (Miter, Round, Bevel);
  TTextAlign = (Left, Center, Right);

  TRectD = record
    X, Y, Width, Height: Double;
    constructor Create(const X, Y, Width, Height: Double);
  end;

  // X' = A*X + C*Y + E, Y' = B*X + D*Y + F
  TMatrix2D = record
    A, B, C, D, E, F: Double;
    constructor Create(const A, B, C, D, E, F: Double);
  end;

  TPaintKind = (Solid, Linear, Radial);

  // What a shape or a text is filled with. Default(TPaint) is transparent
  TPaint = record
  private
    FKind: TPaintKind;
    FColor: TRgbaColor;
    FPoints: TArray<Double>;
    FOffsets: TArray<Double>;
    FColors: TArray<TRgbaColor>;
    function GetPoints: TArray<Double>;
    function GetOffsets: TArray<Double>;
    function GetColors: TArray<TRgbaColor>;
    procedure SetStops(const Offsets: TArray<Double>; const Colors: TArray<TRgbaColor>);
  public
    class function Solid(const Color: TRgbaColor): TPaint; static;
    // From (X0, Y0) to (X1, Y1). Each color is at the offset, from 0 to 1, of the same index
    class function Linear(
      const X0, Y0, X1, Y1: Double;
      const Offsets: TArray<Double>;
      const Colors: TArray<TRgbaColor>
    ): TPaint; static;
    // From the circle of radius R0 around (X0, Y0) to that of R1 around (X1, Y1)
    class function Radial(
      const X0, Y0, R0, X1, Y1, R1: Double;
      const Offsets: TArray<Double>;
      const Colors: TArray<TRgbaColor>
    ): TPaint; static;
    // Whether it draws nothing whatever it fills: a gradient without colors, or that ends where it
    // starts
    function IsEmpty: Boolean;
    property Kind: TPaintKind read FKind;
    // Of a solid paint
    property Color: TRgbaColor read FColor;
    // Of a gradient: X0, Y0, X1, Y1 of a linear one, X0, Y0, R0, X1, Y1, R1 of a radial one. Each
    // of the three is a copy
    property Points: TArray<Double> read GetPoints;
    // From the smallest to the largest
    property Offsets: TArray<Double> read GetOffsets;
    property Colors: TArray<TRgbaColor> read GetColors;
  end;

  TLineStyle = record
    Width: Double;
    Cap: TLineCap;
    Join: TLineJoin;
    // How long a corner of TLineJoin.Miter may be, in widths of the line; beyond, it is beveled
    MiterLimit: Double;
    // The lengths of the dashes and of the gaps between them, in turn; none for a solid line
    Dash: TArray<Double>;
    DashOffset: Double;
    constructor Create(const Width: Double);
  end;

  TFont = record
    // The names in the order they are tried, separated by commas
    Families: string;
    Size: Double;
    // From 1 to 1000: 400 is regular, 700 is bold
    Weight: Integer;
    Italic: Boolean;
    constructor Create(const Families: string; const Size: Double; Weight: Integer = 400);
  end;

  // Ascent and Descent are of the font, not of the letters of the text
  TTextMetrics = record
    Width, Ascent, Descent: Double;
  end;
