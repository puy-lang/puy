program Classes;
type
  TShape = class(TObject)
    FName: string;
  private
    FArea: Double;
    class var
      FCount: Integer;
  protected
    function GetArea: Double; virtual; abstract;
  public
    constructor Create(const AName: string);
    procedure Draw(
      Canvas: TCanvas;
      X, Y: Integer;
      const Options: TDrawOptions;
      Scale: Double = 1.0
    ); virtual;
    property Area: Double read GetArea;
    property Name: string read FName write FName;
  end;
  TCircle = class(TShape)
    type
      TKind = (Small, Large);
    const
      Pi2 = 6.28;
  strict private
    FRadius: Double;
  end;
  TEmpty = class(TObject)
  end;
  EShapeError = class(Exception);
  TForward = class;
  TPair = class(TInterfacedObject, IComparable, IEquatable)
  end;
begin
end.
