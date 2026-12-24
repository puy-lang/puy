/// Points and the distance between them.
///
/// # Notes
///
/// The coordinates are in metres.
unit Acme.Geo;

interface

uses
  System.SysUtils, System.Math;

// An ordinary comment is not shown
const
  /// The name of the unit of length.
  UnitName = 'm'; /// not the comment of the next one
  Origins: array[0..1] of Integer = (0, 1);

/// On the line of the keyword.
const Limit = 10;

/// Not next to the declaration.

resourcestring
  SBad = 'bad %s';

type
  TPoint = class;

  /// The kinds of path.
  TKind = (
    /// As the crow flies.
    kStraight,
    kRoad = 3);

  IShape = interface
    ['{5B0C1B0E-3F0B-4B7E-9C39-0E3C2C4A3B11}']
    /// The area.
    function Area: Double;
  end;

  /// A point.
  [Table('points')]
  TPoint = class(TObject)
  private
    /// Not shown: private.
    FX, FY: Double;
    function GetNorm: Double;
  protected
    class var FCount: Integer;
  public
    type
      /// A pair of points.
      TPair = record
        A, B: TPoint;
      end;
    /// Creates a point.
    ///
    /// # Parameters
    ///
    /// - `X`: the first coordinate,
    ///   from the west.
    /// - `Y`: the second.
    ///
    /// # Raises
    ///
    /// - `EArgumentException`: `X` is not a number.
    ///
    /// # Examples
    ///
    /// ```pascal
    /// //# uses Acme.Geo;
    /// var P := TPoint.Create(1, 2);
    /// ```
    constructor Create(X: Double = 0;
      Y: Double = 0);
    class function Count: Integer; static;
    procedure Move(const DX: Double; var Moved: Boolean); virtual;
    [Column('norm')]
    /// The distance from the origin.
    property Norm: Double read GetNorm;
    property X: Double read FX write FX;
  end;

  TPointHelper = class helper for TPoint
    function Twice: Double;
  end;

  TList<T: class> = record
    Items: TArray<T>;
  end;

  TVisit = reference to procedure(P: TPoint);

{$IFDEF NO_SUCH_SYMBOL}
procedure Hidden;
{$ENDIF}

/// The distance.
///
/// # Returns
///
/// The distance in metres.
function Distance(A, B: TPoint; Kind: TKind = kStraight): Double; overload;
function Distance(A: TPoint): Double; overload; deprecated 'use the other one';

implementation

end.
