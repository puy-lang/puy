type
  // How many numbers each has in Points: 2, 2, 4, 6, 0
  TPathOp = (MoveTo, LineTo, QuadTo, CurveTo, Close);

  // A path. Arcs and round corners become curves as they are added, so that a backend has only
  // the five of TPathOp to draw
  TPath2D = class(TRefObject)
  private
    FOps: TBytes;
    FPoints: TArray<Double>;
    // How much of the two arrays is in use
    FOpCount, FPointCount: Integer;
    // Where the part being added began and where it is now
    FStartX, FStartY, FX, FY: Double;
    // Makes room for a command and returns the index of its first number
    function Add(Op: TPathOp; Numbers: Integer): Integer;
  public
    procedure MoveTo(const X, Y: Double);
    procedure LineTo(const X, Y: Double);
    procedure QuadTo(const CX, CY, X, Y: Double);
    procedure CurveTo(const C1X, C1Y, C2X, C2Y, X, Y: Double);
    procedure Close;
    procedure Rect(const X, Y, Width, Height: Double);
    procedure RoundRect(const X, Y, Width, Height, Radius: Double);
    // The angles are in radians, clockwise from the right. Never more than once around
    procedure Arc(
      const CX, CY, Radius, StartAngle, EndAngle: Double;
      CounterClockwise: Boolean = False
    );
    // Adds what another path has
    procedure Append(const Path: TPath2D);
    procedure Clear;
    function Clone: TPath2D;
    function IsEmpty: Boolean;
    // The commands (Ord of TPathOp) and their numbers, for a backend: only to be read. What is
    // added to the path later does not change them
    function Ops: TBytes;
    function Points: TArray<Double>;
  end;
